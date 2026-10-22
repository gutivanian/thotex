//! Single build-job lifecycle: sync sources -> compile -> validate -> store.
//!
//! The compiler is spawned with an explicit argv (never a shell), in its own
//! process group, with a cleared-and-rebuilt environment, optionally dropped
//! to the `nobody` uid via setpriv (see crate docs for the dev-VM limits).

use std::ffi::OsString;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::WorkerConfig;

/// Wall-clock limit for one compilation when the project sets none
/// (`projects.compile_timeout_secs`, clamped to 10..=600).
const DEFAULT_TIMEOUT_SECS: i32 = 120;

/// Engines the worker runs; the binary sits next to xelatex.
const ENGINES: [&str; 3] = ["xelatex", "pdflatex", "lualatex"];
/// How often the supervisor checks for CANCEL_REQUESTED while compiling.
const CANCEL_POLL_MS: u64 = 500;
/// Per-stream stdout/stderr capture cap (the tail is kept).
const STREAM_CAP_BYTES: usize = 102_400;
/// Stored `builds.log` keeps at most this many trailing bytes.
const LOG_TAIL_BYTES: usize = 204_800;
/// Artifacts larger than this are rejected as invalid.
const MAX_ARTIFACT_BYTES: u64 = 50 * 1024 * 1024;

/// Wall-clock limit for a snippet preview.
const PREVIEW_TIMEOUT_SECS: i32 = 60;
/// Job names of the generated documents (next to the main document).
const DIFF_NAME: &str = "thotex-diff.tex";
const PREVIEW_NAME: &str = "thotex-preview.tex";
/// Limits for an export directory copied to the artifacts.
const MAX_EXPORT_FILES: usize = 5_000;
const MAX_EXPORT_BYTES: u64 = 200 * 1024 * 1024;

/// What a build produces (`builds.kind`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// An ordinary compile.
    Pdf,
    /// latexdiff against older sources (`build_old_files`), compiled.
    Diff,
    /// Compile, then make4ht to HTML (zipped by the API on download).
    Html,
    /// Compile, then make4ht to OpenDocument text.
    Odt,
    /// Compile, then a flattened source package for arXiv.
    Arxiv,
    /// A generated snippet document (`options.source`), PDF or SVG.
    Preview,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "pdf" => Kind::Pdf,
            "diff" => Kind::Diff,
            "html" => Kind::Html,
            "odt" => Kind::Odt,
            "arxiv" => Kind::Arxiv,
            "preview" => Kind::Preview,
            _ => return None,
        })
    }

    /// Compiles the main document itself (and so keeps the cache bookkeeping).
    fn compiles_root(self) -> bool {
        matches!(self, Kind::Pdf | Kind::Html | Kind::Odt | Kind::Arxiv)
    }
}

pub struct ClaimedJob {
    pub id: Uuid,
    pub project_id: Uuid,
    pub engine: String,
    pub root_file: String,
    /// "Recompile from scratch": drop the project's compile cache first.
    pub clean: bool,
    /// Draft mode: graphics drawn as boxes (faster), via graphicx's draft option.
    pub draft: bool,
    pub kind: Kind,
    /// Preview: the generated document.
    pub preview_source: Option<String>,
    /// Preview: SVG (via DVI and dvisvgm) instead of PDF.
    pub svg: bool,
}

/// Everything a tool run inside the job needs.
struct Run<'a> {
    pool: &'a PgPool,
    config: &'a WorkerConfig,
    job: &'a ClaimedJob,
    job_dir: PathBuf,
    /// The compiler user of this job (uid, gid), when privileges are dropped.
    drop: Option<(u32, u32)>,
    deadline: tokio::time::Instant,
}

impl Run<'_> {
    /// TeX Live's bin directory (tools sit next to xelatex).
    fn texbin(&self) -> PathBuf {
        Path::new(&self.config.xelatex).parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// Absolute path of a TeX Live tool, or a message naming the package.
    fn tool(&self, name: &str, package: &str) -> Result<String, String> {
        let p = self.texbin().join(name);
        if p.exists() {
            Ok(p.to_string_lossy().into_owned())
        } else {
            Err(format!("{name} is not installed on the server (tlmgr install {package})"))
        }
    }

    /// Run a tool in the sandbox (as the compiler user), with TeX Live on
    /// PATH; stdout goes to `stdout_to` when given. Returns the outcome and
    /// the captured output.
    async fn tool_run(
        &self,
        program: &str,
        args: Vec<OsString>,
        cwd: &Path,
        stdout_to: Option<&Path>,
    ) -> Result<(Outcome, String), String> {
        let path: OsString = format!("{}:/usr/bin:/bin", self.texbin().display()).into();
        let mut env: Vec<(&str, OsString)> = vec![("PATH", path)];
        let (prog, argv) = match stdout_to {
            // The program and its arguments are positional parameters of a
            // fixed script, never part of it.
            Some(file) => {
                env.push(("THOTEX_STDOUT", file.as_os_str().to_owned()));
                let mut a: Vec<OsString> = vec!["-c".into(), "exec \"$0\" \"$@\" > \"$THOTEX_STDOUT\"".into(), program.into()];
                a.extend(args);
                ("/bin/sh".to_string(), a)
            }
            None => (program.to_string(), args),
        };
        let mut child = spawn_tool(self.config, &prog, &argv, cwd, &self.job_dir, self.drop, &env)
            .map_err(|e| format!("spawn {program}: {e}"))?;
        let o = child.stdout.take();
        let e = child.stderr.take();
        let out_reader = tokio::spawn(async move { read_capped(o).await });
        let err_reader = tokio::spawn(async move { read_capped(e).await });
        let (outcome, out, err) = supervise(self.pool, self.job.id, &mut child, out_reader, err_reader, self.deadline).await?;
        let name = Path::new(program).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let status = match &outcome {
            Outcome::Exited(s) => s.to_string(),
            Outcome::TimedOut => "timed out".into(),
            Outcome::CancelRequested => "cancelled".into(),
        };
        let log = format!(
            "\n--- {name} ({status}) ---\n{}{}",
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err)
        );
        Ok((outcome, log))
    }

    /// Hand a directory created after the job dir was prepared to the
    /// compiler user too.
    async fn own(&self, dir: &Path) -> Result<(), String> {
        match self.drop {
            Some((uid, gid)) => prepare_unprivileged(dir, uid, gid).await,
            None => Ok(()),
        }
    }
}

/// Where a build runs. Projects compile in a persistent per-project directory
/// (`<work_root>/cache/<project_id>`) so .aux/.toc/.bbl files and font caches
/// carry over and a recompile usually needs a single pass. The worker runs
/// one job at a time, so a project's cache is never used by two builds.
struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn src(&self) -> PathBuf {
        self.root.join("src")
    }
    fn out(&self) -> PathBuf {
        self.root.join("out")
    }

    /// After the build: a failed, timed-out or cancelled run may leave a
    /// half-written .aux behind, which would break the next build, so the
    /// outputs are dropped (the sources stay for the next sync).
    async fn release(&self, ok: bool) {
        if !ok {
            remove_dir_contents(&self.out()).await;
        }
    }
}

/// Compile cache directory of a project.
pub fn cache_dir(config: &WorkerConfig, project_id: Uuid) -> PathBuf {
    PathBuf::from(&config.work_root).join("cache").join(project_id.to_string())
}

enum Outcome {
    Exited(std::process::ExitStatus),
    TimedOut,
    CancelRequested,
}

/// Run one claimed job to a terminal state in the project's compile
/// directory; artifacts are copied out to durable storage.
pub async fn run_job(pool: &PgPool, config: &WorkerConfig, job: ClaimedJob) -> Result<(), String> {
    if !ENGINES.contains(&job.engine.as_str()) {
        return finish_failed(
            pool,
            job.id,
            "UNSUPPORTED_ENGINE",
            format!("the worker runs only {}", ENGINES.join(", ")),
            String::new(),
        )
        .await;
    }
    let engine_bin = Path::new(&config.xelatex)
        .with_file_name(&job.engine)
        .to_string_lossy()
        .into_owned();
    // to_jsonb: works before migration 006 adds the column.
    let timeout_secs: i32 = sqlx::query_as::<_, (i32,)>(
        "SELECT COALESCE((to_jsonb(p) ->> 'compile_timeout_secs')::int, $2) FROM projects p WHERE p.id = $1",
    )
    .bind(job.project_id)
    .bind(DEFAULT_TIMEOUT_SECS)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .map_or(DEFAULT_TIMEOUT_SECS, |(t,)| t)
    .clamp(10, 600);
    let timeout_secs = if job.kind == Kind::Preview { timeout_secs.min(PREVIEW_TIMEOUT_SECS) } else { timeout_secs };

    let ws = Workspace { root: cache_dir(config, job.project_id) };
    let job_dir = ws.root.clone();
    let src_dir = ws.src();
    let out_dir = ws.out();
    let main_compile = job.kind.compiles_root();
    // Engine or main document changed, or a clean build was asked for: the
    // previous outputs do not apply. Diff and preview builds compile their
    // own job names in the same directory and leave the main outputs alone.
    let meta = format!("engine={}\nroot={}\ndraft={}\n", job.engine, job.root_file, job.draft);
    let meta_path = job_dir.join("cache.meta");
    let previous_meta = tokio::fs::read_to_string(&meta_path).await.ok();
    let cache_note = if !main_compile {
        "shared with the project's compiles"
    } else if job.clean {
        let _ = tokio::fs::remove_dir_all(&job_dir).await;
        "cleared (recompile from scratch)"
    } else if previous_meta.as_deref() != Some(meta.as_str()) {
        remove_dir_contents(&out_dir).await;
        if previous_meta.is_some() { "reset (engine or main document changed)" } else { "fresh" }
    } else {
        "reused"
    };
    for dir in [&src_dir, &out_dir, &job_dir.join("texmfvar"), &job_dir.join("fcache")] {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    }
    if main_compile {
        tokio::fs::write(&meta_path, &meta)
            .await
            .map_err(|e| format!("write cache meta: {e}"))?;
    }

    // --- Snapshot: sync the project's files from the database into src/. ---
    // Binary files (images, PDFs) carry their bytes in content_bytes. Only
    // changed files are rewritten; files no longer in the project are removed.
    let files: Vec<(String, String, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT path, content, content_bytes FROM files WHERE project_id = $1")
            .bind(job.project_id)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("load files: {e}"))?;

    let mut written = 0usize;
    let mut wanted: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for (path, content, bytes) in &files {
        let rel = match thotex_common::validate_relative_path(path) {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "build {}: skipping invalid stored path {path:?}: {e}",
                    job.id
                );
                continue;
            }
        };
        let dest = src_dir.join(&rel);
        // Defense in depth: the validator already forbids `..` and absolute
        // paths, but never trust a single check with filesystem writes.
        if !dest.starts_with(&src_dir) {
            eprintln!("build {}: path escapes srcdir, skipped: {rel}", job.id);
            continue;
        }
        let data: &[u8] = bytes.as_deref().unwrap_or(content.as_bytes());
        wanted.insert(dest.clone());
        written += 1;
        if tokio::fs::read(&dest).await.is_ok_and(|old| old == data) {
            continue;
        }
        if let Some(parent) = dest.parent() {
            // A stale file where a folder is now needed goes.
            for anc in parent.ancestors().take_while(|a| *a != src_dir.as_path()) {
                if tokio::fs::symlink_metadata(anc).await.is_ok_and(|m| !m.is_dir()) {
                    let _ = tokio::fs::remove_file(anc).await;
                }
            }
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("mkdir parent: {e}"))?;
        }
        if tokio::fs::metadata(&dest).await.is_ok_and(|m| m.is_dir()) {
            let _ = tokio::fs::remove_dir_all(&dest).await;
        }
        tokio::fs::write(&dest, data)
            .await
            .map_err(|e| format!("write {rel}: {e}"))?;
    }
    prune_stale(&src_dir, &wanted).await;
    if written == 0 {
        if main_compile { ws.release(false).await; }
        return finish_failed(
            pool,
            job.id,
            "NO_SOURCE_FILES",
            "project has no valid source files".to_string(),
            String::new(),
        )
        .await;
    }

    // Generated documents sit next to the main document, so relative paths
    // resolve the same way as in an ordinary compile.
    let beside_root = |name: &str| match Path::new(&job.root_file).parent() {
        Some(dir) if !dir.as_os_str().is_empty() => format!("{}/{name}", dir.display()),
        _ => name.to_string(),
    };
    let compile_root = match job.kind {
        Kind::Diff => beside_root(DIFF_NAME),
        Kind::Preview => beside_root(PREVIEW_NAME),
        _ => job.root_file.clone(),
    };
    let stem = Path::new(&compile_root)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main")
        .to_string();
    let old_dir = job_dir.join("old");
    if !main_compile {
        remove_stem_outputs(&out_dir, &stem).await;
    }
    match job.kind {
        Kind::Preview => {
            let Some(source) = job.preview_source.as_deref() else {
                return finish_failed(pool, job.id, "INVALID_PREVIEW", "the preview has no source".into(), String::new()).await;
            };
            tokio::fs::write(src_dir.join(&compile_root), source)
                .await
                .map_err(|e| format!("write preview: {e}"))?;
        }
        Kind::Diff => {
            let old: Vec<(String, Vec<u8>)> = sqlx::query_as("SELECT path, content FROM build_old_files WHERE build_id = $1")
                .bind(job.id)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("load old files: {e}"))?;
            let _ = tokio::fs::remove_dir_all(&old_dir).await;
            tokio::fs::create_dir_all(&old_dir).await.map_err(|e| format!("mkdir old: {e}"))?;
            let mut has_root = false;
            for (path, data) in &old {
                let Ok(rel) = thotex_common::validate_relative_path(path) else { continue };
                has_root |= rel == job.root_file;
                let dest = old_dir.join(&rel);
                if let Some(parent) = dest.parent() {
                    tokio::fs::create_dir_all(parent).await.map_err(|e| format!("mkdir old: {e}"))?;
                }
                tokio::fs::write(&dest, data).await.map_err(|e| format!("write old {rel}: {e}"))?;
            }
            if !has_root {
                let _ = tokio::fs::remove_dir_all(&old_dir).await;
                return finish_failed(
                    pool,
                    job.id,
                    "NO_OLD_VERSION",
                    format!("{} did not exist in the version compared with", job.root_file),
                    String::new(),
                )
                .await;
            }
        }
        _ => {}
    }

    // Content hash of the exact inputs compiled (sorted path + content).
    let mut hasher = Sha256::new();
    let mut sorted: Vec<(&String, &[u8])> = files
        .iter()
        .map(|(p, c, b)| (p, b.as_deref().unwrap_or(c.as_bytes())))
        .collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    for (path, data) in sorted {
        hasher.update(path.as_bytes());
        hasher.update(b"\x00");
        hasher.update(data);
        hasher.update(b"\x00");
    }
    let source_hash = hex::encode(hasher.finalize());
    // Whether the previous outputs are reused (recorded with the status, so
    // it is set by the time the build is terminal).
    let reused_aux = tokio::fs::metadata(out_dir.join(format!("{stem}.aux"))).await.is_ok();
    // One round trip: only PREPARING moves on — a cancel that arrived
    // meanwhile (CANCEL_REQUESTED) must not be overwritten — and the status
    // that comes back tells whether to stop before the compiler starts.
    let (status,): (String,) = sqlx::query_as(
        "UPDATE builds SET source_hash = $1, cached = $3,
             status = CASE WHEN status = 'PREPARING' THEN 'RUNNING' ELSE status END
         WHERE id = $2
         RETURNING status",
    )
    .bind(&source_hash)
    .bind(job.id)
    .bind(cache_note == "reused" && reused_aux)
    .fetch_one(pool)
    .await
    .map_err(|e| format!("mark RUNNING: {e}"))?;
    if status == "CANCEL_REQUESTED" {
        if main_compile {
            ws.release(false).await;
        }
        return finish_cancelled(pool, job.id, "cancelled before compilation started".to_string()).await;
    }

    // A new project cache starts from the worker's warm font caches.
    seed_font_caches(config, &job_dir).await;

    // --- Privilege drop: hand the job dir to the unprivileged compiler user. ---
    // Without bubblewrap every job would see the others' directories, so each
    // project then compiles as its own user (its cache is mode 700).
    let mut drop: Option<(u32, u32)> = None;
    if let Some(nobody) = config.priv_drop {
        let ids = if config.sandbox.is_none() { project_ids(job.project_id) } else { nobody };
        match prepare_unprivileged(&job_dir, ids.0, ids.1).await {
            Ok(()) => drop = Some(ids),
            Err(e) => eprintln!(
                "build {}: privilege-drop setup failed ({e}); compiling as current user (DEV ONLY)",
                job.id
            ),
        }
    }
    let drop_privs = drop;

    // --- Spawn the compiler: explicit argv, no shell, own process group. ---
    // Like latexmk, rerun (up to MAX_PASSES, within one overall time budget)
    // while TeX reports that cross-references or labels are not settled yet.
    // The .aux file persists in the output directory between passes.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs as u64);
    let run = Run { pool, config, job: &job, job_dir: job_dir.clone(), drop, deadline };
    let mut tool_log = String::new();

    // latexdiff: the change-marked document, both sides flattened.
    if job.kind == Kind::Diff {
        let result = async {
            let latexdiff = run.tool("latexdiff", "latexdiff")?;
            let args: Vec<OsString> = vec![
                "--flatten".into(),
                "--encoding=utf8".into(),
                "--type=UNDERLINE".into(),
                old_dir.join(&job.root_file).into_os_string(),
                src_dir.join(&job.root_file).into_os_string(),
            ];
            run.tool_run(&latexdiff, args, &src_dir, Some(&src_dir.join(&compile_root))).await
        }
        .await;
        let _ = sqlx::query("DELETE FROM build_old_files WHERE build_id = $1").bind(job.id).execute(pool).await;
        match result {
            Ok((Outcome::Exited(st), log)) if st.success() => tool_log.push_str(&log),
            Ok((Outcome::CancelRequested, log)) => return finish_cancelled(pool, job.id, log).await,
            Ok((Outcome::TimedOut, log)) => return finish_terminal(pool, job.id, "TIMED_OUT", None, log).await,
            Ok((_, log)) => return finish_failed(pool, job.id, "DIFF_FAILED", "latexdiff could not compare the versions".into(), log).await,
            Err(e) => return finish_failed(pool, job.id, "TOOL_MISSING", e, String::new()).await,
        }
    }

    // An SVG preview is typeset to DVI for dvisvgm.
    let dvi = job.kind == Kind::Preview && job.svg;
    for ext in ["pdf", "synctex.gz", "xdv", "dvi", "svg"] {
        let _ = tokio::fs::remove_file(out_dir.join(format!("{stem}.{ext}"))).await;
    }
    let mut pass = 1u32;
    let mut bib_ran = false;
    let mut bib_note = "none";
    let mut bib_log = String::new();
    let (outcome, stdout, stderr) = loop {
        let draft = job.draft && main_compile;
        let mut child = spawn_compiler(config, &engine_bin, &job.engine, &compile_root, draft, dvi, &src_dir, &out_dir, &job_dir, drop_privs)
            .map_err(|e| format!("spawn compiler: {e}"))?;
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let out_reader = tokio::spawn(async move { read_capped(stdout_pipe).await });
        let err_reader = tokio::spawn(async move { read_capped(stderr_pipe).await });

        let (outcome, stdout, stderr) =
            match supervise(pool, job.id, &mut child, out_reader, err_reader, deadline).await {
                Ok(t) => t,
                Err(e) => {
                    if main_compile { ws.release(false).await; }
                    return finish_failed(pool, job.id, "WORKER_ERROR", e, String::new()).await;
                }
            };
        let succeeded = matches!(outcome, Outcome::Exited(status) if status.success());
        // Bibliography (like latexmk): after the first pass wrote the .aux /
        // .bcf, run biber or bibtex once, then two more passes so citation
        // labels resolve.
        let quick = job.kind == Kind::Preview;
        if succeeded && pass == 1 && !bib_ran && !quick {
            let tool = bibliography_tool(&out_dir, &stem).await;
            let fingerprint = match &tool {
                Some(t) => Some(bib_fingerprint(t, &src_dir, &out_dir, &stem).await),
                None => None,
            };
            let stamp = job_dir.join(if main_compile { "bib.stamp".to_string() } else { format!("bib-{stem}.stamp") });
            let unchanged = match &fingerprint {
                Some(fp) => {
                    tokio::fs::read_to_string(&stamp).await.is_ok_and(|old| &old == fp)
                        && tokio::fs::metadata(out_dir.join(format!("{stem}.bbl"))).await.is_ok()
                }
                None => false,
            };
            if tool.is_some() && unchanged {
                bib_note = "unchanged, skipped";
            }
            if let (Some(tool), false) = (tool, unchanged) {
                bib_ran = true;
                bib_note = "ran";
                // Forget the last run until this one succeeds.
                let _ = tokio::fs::remove_file(&stamp).await;
                let (prog, args, env) = tool.command(config, &src_dir, &out_dir, &stem);
                let mut child =
                    spawn_tool(config, &prog, &args, &out_dir, &job_dir, drop_privs, &env)
                        .map_err(|e| format!("spawn {}: {e}", tool.name()))?;
                let o = child.stdout.take();
                let e = child.stderr.take();
                let out_reader = tokio::spawn(async move { read_capped(o).await });
                let err_reader = tokio::spawn(async move { read_capped(e).await });
                match supervise(pool, job.id, &mut child, out_reader, err_reader, deadline).await {
                    Ok((Outcome::Exited(st), bout, berr)) => {
                        if let (true, Some(fp)) = (st.success(), &fingerprint) {
                            let _ = tokio::fs::write(&stamp, fp).await;
                        }
                        bib_log = format!(
                            "\n--- {} (exit {st}) ---\n{}{}",
                            tool.name(),
                            String::from_utf8_lossy(&bout),
                            String::from_utf8_lossy(&berr)
                        );
                        pass += 1;
                        continue;
                    }
                    Ok((other, bout, berr)) => break (other, bout, berr),
                    Err(e) => {
                        if main_compile { ws.release(false).await; }
                        return finish_failed(pool, job.id, "WORKER_ERROR", e, String::new()).await;
                    }
                }
            }
        }
        let after_bib = bib_ran && pass == 2;
        if succeeded && !quick && pass < MAX_PASSES && (after_bib || needs_rerun(&stdout, pass)) {
            println!("build {}: pass {pass} asks for a rerun", job.id);
            pass += 1;
            continue;
        }
        break (outcome, stdout, stderr);
    };

    let cache_note = if cache_note == "reused" && !reused_aux { "fresh" } else { cache_note };
    let mut log = format!(
        "[thotex-worker] sandbox: {}\n[thotex-worker] cache: {cache_note}\n",
        config.sandbox_note
    );
    log.push_str(&tool_log);
    log.push_str(&String::from_utf8_lossy(&stdout));
    log.push_str(&bib_log);
    log.push_str(&format!("\n[thotex-worker] passes: {pass}; bibliography: {bib_note}\n"));
    if !stderr.is_empty() {
        log.push_str("\n--- stderr ---\n");
        log.push_str(&String::from_utf8_lossy(&stderr));
    }
    let log = tail_bytes(&log, LOG_TAIL_BYTES);

    let ok = matches!(outcome, Outcome::Exited(status) if status.success());
    let result = match outcome {
        Outcome::CancelRequested => {
            finish_cancelled(pool, job.id, append_note(log, "cancelled by user")).await
        }
        Outcome::TimedOut => {
            let log = append_note(
                log,
                &format!("thotex-worker: build timed out after {timeout_secs}s; process group killed"),
            );
            finish_terminal(pool, job.id, "TIMED_OUT", None, log).await
        }
        Outcome::Exited(status) => {
            if status.success() {
                finish_success(&run, &src_dir, &out_dir, &stem, log).await
            } else {
                let code =
                    missing_package(&log).map_or("COMPILATION_FAILED", |_| "MISSING_PACKAGE");
                finish_failed(
                    pool,
                    job.id,
                    code,
                    format!("{} exited with status {status}", job.engine),
                    log,
                )
                .await
            }
        }
    };

    if main_compile {
        ws.release(ok && result.is_ok()).await;
    } else {
        // The generated document and its outputs are not reused.
        remove_stem_outputs(&out_dir, &stem).await;
        let _ = tokio::fs::remove_file(src_dir.join(&compile_root)).await;
        let _ = tokio::fs::remove_dir_all(&old_dir).await;
    }
    result
}

/// Warm font caches (fontconfig for XeLaTeX, luaotfload for LuaLaTeX). A new
/// project would otherwise rebuild them on its first compile, about a minute
/// on the dev VM. Built by the worker itself from a fixed document (never
/// from a user's compile, whose caches a document could tamper with).
fn template_dir(config: &WorkerConfig) -> PathBuf {
    PathBuf::from(&config.work_root).join("font-template")
}

/// Build the warm caches once (kept across restarts); run in the background.
pub async fn warm_font_template(config: WorkerConfig) {
    let template = template_dir(&config);
    if tokio::fs::metadata(template.join("ready")).await.is_ok() {
        return;
    }
    let dir = PathBuf::from(&config.work_root).join("font-template-build");
    let _ = tokio::fs::remove_dir_all(&dir).await;
    for d in [dir.join("fcache"), dir.join("texmfvar")] {
        if let Err(e) = tokio::fs::create_dir_all(&d).await {
            eprintln!("font template: mkdir: {e}");
            return;
        }
    }
    let doc = "\\documentclass{article}\\usepackage{fontspec}\\setmainfont{Latin Modern Roman}\\begin{document}warm\\end{document}\n";
    if let Err(e) = tokio::fs::write(dir.join("warm.tex"), doc).await {
        eprintln!("font template: write: {e}");
        return;
    }
    let drop = match config.priv_drop {
        Some((uid, gid)) => prepare_unprivileged(&dir, uid, gid).await.ok().map(|_| (uid, gid)),
        None => None,
    };
    let started = std::time::Instant::now();
    for engine in ["xelatex", "lualatex"] {
        let bin = Path::new(&config.xelatex).with_file_name(engine);
        if !bin.exists() {
            continue;
        }
        let args: Vec<OsString> = vec!["-interaction=nonstopmode".into(), "-halt-on-error".into(), "warm.tex".into()];
        let Ok(mut child) = spawn_tool(&config, &bin.to_string_lossy(), &args, &dir, &dir, drop, &[]) else { continue };
        let (o, e) = (child.stdout.take(), child.stderr.take());
        let readers = (tokio::spawn(read_capped(o)), tokio::spawn(read_capped(e)));
        if tokio::time::timeout(Duration::from_secs(900), child.wait()).await.is_err() {
            kill_group(&child);
            let _ = child.wait().await;
        }
        let _ = (readers.0.await, readers.1.await);
    }
    let _ = tokio::fs::remove_dir_all(&template).await;
    for sub in ["fcache", "texmfvar"] {
        if let Err(e) = copy_tree(&dir.join(sub), &template.join(sub), &|_: &Path| true).await {
            eprintln!("font template: copy {sub}: {e}");
            let _ = tokio::fs::remove_dir_all(&template).await;
            return;
        }
    }
    let _ = tokio::fs::write(template.join("ready"), b"").await;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    println!("thotex-worker: font caches warmed in {:.0}s", started.elapsed().as_secs_f64());
}

/// Seed an empty project cache with the warm font caches.
async fn seed_font_caches(config: &WorkerConfig, job_dir: &Path) {
    let template = template_dir(config);
    if tokio::fs::metadata(template.join("ready")).await.is_err() {
        return;
    }
    for sub in ["fcache", "texmfvar"] {
        let dest = job_dir.join(sub);
        let empty = match tokio::fs::read_dir(&dest).await {
            Ok(mut rd) => rd.next_entry().await.ok().flatten().is_none(),
            Err(_) => true,
        };
        if empty {
            if let Err(e) = copy_tree(&template.join(sub), &dest, &|_: &Path| true).await {
                eprintln!("seed font caches: {e}");
            }
        }
    }
}

/// Remove `<stem>.*` from the output directory.
async fn remove_stem_outputs(out_dir: &Path, stem: &str) {
    let Ok(mut rd) = tokio::fs::read_dir(out_dir).await else { return };
    let prefix = format!("{stem}.");
    while let Ok(Some(entry)) = rd.next_entry().await {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = tokio::fs::remove_file(entry.path()).await;
        }
    }
}

/// Copy a regular file. Symlinks are refused: a compiler run (LuaTeX can
/// create them) must not get the worker to copy a host file into an artifact.
async fn copy_regular(from: &Path, to: &Path) -> Result<u64, String> {
    let meta = tokio::fs::symlink_metadata(from).await.map_err(|e| format!("{}: {e}", from.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!("{} is not a regular file", from.display()));
    }
    let n = tokio::fs::copy(from, to).await.map_err(|e| format!("copy {}: {e}", from.display()))?;
    // Compile outputs are private to the compiler user; the copy is readable
    // by the API, which may run as another (non-root) user.
    use std::os::unix::fs::PermissionsExt as _;
    tokio::fs::set_permissions(to, std::fs::Permissions::from_mode(0o644))
        .await
        .map_err(|e| format!("chmod {}: {e}", to.display()))?;
    Ok(n)
}

/// Copy a directory tree (regular files and folders only), within the export
/// limits. `filter` decides per relative path whether a file is copied.
async fn copy_tree(from: &Path, to: &Path, filter: &(dyn Fn(&Path) -> bool + Sync)) -> Result<(), String> {
    let mut stack = vec![PathBuf::new()];
    let (mut files, mut bytes) = (0usize, 0u64);
    while let Some(rel) = stack.pop() {
        let Ok(mut rd) = tokio::fs::read_dir(from.join(&rel)).await else { continue };
        tokio::fs::create_dir_all(to.join(&rel)).await.map_err(|e| format!("mkdir: {e}"))?;
        while let Ok(Some(entry)) = rd.next_entry().await {
            let child = rel.join(entry.file_name());
            let Ok(t) = entry.file_type().await else { continue };
            if t.is_dir() {
                stack.push(child);
            } else if t.is_file() && filter(&child) {
                files += 1;
                bytes += copy_regular(&from.join(&child), &to.join(&child)).await?;
                if files > MAX_EXPORT_FILES || bytes > MAX_EXPORT_BYTES {
                    return Err("the export is too large".into());
                }
            }
        }
    }
    Ok(())
}

/// Whether a PDF output exists, starts with `%PDF` and has a sane size.
async fn valid_pdf(pdf_path: &Path) -> bool {
    match tokio::fs::symlink_metadata(pdf_path).await {
        Ok(meta) if meta.file_type().is_file() && meta.len() > 0 && meta.len() <= MAX_ARTIFACT_BYTES => {
            tokio::fs::read(pdf_path).await.is_ok_and(|b| b.starts_with(b"%PDF"))
        }
        _ => false,
    }
}

/// A successful compile: store what the build kind produces and mark it
/// SUCCEEDED (or FAILED when a later step fails).
async fn finish_success(run: &Run<'_>, src_dir: &Path, out_dir: &Path, stem: &str, log: String) -> Result<(), String> {
    let (pool, config, job) = (run.pool, run.config, run.job);
    match job.kind {
        Kind::Pdf => validate_success(pool, config, job, out_dir, log).await,
        Kind::Preview if job.svg => {
            let dvi_ext = if job.engine == "xelatex" { "xdv" } else { "dvi" };
            let dvi = out_dir.join(format!("{stem}.{dvi_ext}"));
            let svg = out_dir.join(format!("{stem}.svg"));
            let dvisvgm = match run.tool("dvisvgm", "dvisvgm") {
                Ok(p) => p,
                Err(e) => return finish_failed(pool, job.id, "TOOL_MISSING", e, log).await,
            };
            let args: Vec<OsString> = vec![
                "--no-fonts".into(),
                "--exact-bbox".into(),
                format!("--output={}", svg.display()).into(),
                dvi.into_os_string(),
            ];
            let (outcome, tlog) = run.tool_run(&dvisvgm, args, out_dir, None).await?;
            let log = tail_bytes(&format!("{log}{tlog}"), LOG_TAIL_BYTES);
            if !matches!(outcome, Outcome::Exited(s) if s.success()) {
                return finish_failed(pool, job.id, "SVG_FAILED", "dvisvgm could not convert the preview".into(), log).await;
            }
            let dest_dir = PathBuf::from(&config.artifacts_root).join(job.id.to_string());
            tokio::fs::create_dir_all(&dest_dir).await.map_err(|e| format!("mkdir artifacts: {e}"))?;
            let dest = dest_dir.join("output.svg");
            if copy_regular(&svg, &dest).await.is_err() {
                return finish_failed(pool, job.id, "SVG_FAILED", "dvisvgm produced no SVG".into(), log).await;
            }
            mark_succeeded(config, pool, job.id, &dest, None, &log).await
        }
        Kind::Preview | Kind::Diff => {
            let pdf = out_dir.join(format!("{stem}.pdf"));
            if !valid_pdf(&pdf).await {
                return finish_failed(pool, job.id, "INVALID_ARTIFACT", format!("{} produced no valid PDF", job.engine), log).await;
            }
            let dest = store_pdf(config, job.id, &pdf).await?;
            mark_succeeded(config, pool, job.id, &dest, None, &log).await
        }
        Kind::Html | Kind::Odt | Kind::Arxiv => {
            let pdf = out_dir.join(format!("{stem}.pdf"));
            if !valid_pdf(&pdf).await {
                return finish_failed(pool, job.id, "INVALID_ARTIFACT", format!("{} produced no valid PDF", job.engine), log).await;
            }
            let export_dir = run.job_dir.join("export");
            let _ = tokio::fs::remove_dir_all(&export_dir).await;
            tokio::fs::create_dir_all(&export_dir).await.map_err(|e| format!("mkdir export: {e}"))?;
            run.own(&export_dir).await?;
            let result = match job.kind {
                Kind::Arxiv => export_arxiv(run, src_dir, out_dir, stem, &export_dir).await,
                _ => export_make4ht(run, src_dir, out_dir, stem, &export_dir).await,
            };
            let (outcome, tlog) = match result {
                Ok(r) => r,
                Err(e) => {
                    let _ = tokio::fs::remove_dir_all(&export_dir).await;
                    return finish_failed(pool, job.id, "EXPORT_FAILED", e, log).await;
                }
            };
            let log = tail_bytes(&format!("{log}{tlog}"), LOG_TAIL_BYTES);
            let ok = match outcome {
                Outcome::Exited(s) => s.success(),
                Outcome::CancelRequested => {
                    let _ = tokio::fs::remove_dir_all(&export_dir).await;
                    return finish_cancelled(pool, job.id, log).await;
                }
                Outcome::TimedOut => {
                    let _ = tokio::fs::remove_dir_all(&export_dir).await;
                    return finish_terminal(pool, job.id, "TIMED_OUT", None, log).await;
                }
            };
            let dest_dir = PathBuf::from(&config.artifacts_root).join(job.id.to_string());
            let stored = if ok {
                let _ = tokio::fs::remove_dir_all(dest_dir.join("export")).await;
                copy_tree(&export_dir, &dest_dir.join("export"), &|_: &Path| true).await
            } else {
                Err("the export tool failed".to_string())
            };
            let _ = tokio::fs::remove_dir_all(&export_dir).await;
            let expected = match job.kind {
                Kind::Arxiv => dest_dir.join("export").join(&job.root_file),
                Kind::Odt => dest_dir.join("export").join(format!("{stem}.odt")),
                _ => dest_dir.join("export").join(format!("{stem}.html")),
            };
            match stored {
                Ok(()) if tokio::fs::metadata(&expected).await.is_ok() => {
                    let dest = store_pdf(config, job.id, &pdf).await?;
                    mark_succeeded(config, pool, job.id, &dest, None, &log).await
                }
                Ok(()) => finish_failed(pool, job.id, "EXPORT_FAILED", "the export produced no output".into(), log).await,
                Err(e) => finish_failed(pool, job.id, "EXPORT_FAILED", e, log).await,
            }
        }
    }
}

/// Copy a validated PDF to `artifacts/<build_id>/output.pdf`.
async fn store_pdf(config: &WorkerConfig, build_id: Uuid, pdf: &Path) -> Result<PathBuf, String> {
    let dest_dir = PathBuf::from(&config.artifacts_root).join(build_id.to_string());
    tokio::fs::create_dir_all(&dest_dir).await.map_err(|e| format!("mkdir artifacts: {e}"))?;
    let dest = dest_dir.join("output.pdf");
    copy_regular(pdf, &dest).await.map_err(|e| format!("store artifact: {e}"))?;
    Ok(dest)
}

/// Restrict a build's artifacts to the API's group (see WorkerConfig).
async fn seal_artifacts(config: &WorkerConfig, build_id: Uuid) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let Some(gid) = config.artifacts_gid else { return Ok(()) };
    let mut stack = vec![PathBuf::from(&config.artifacts_root).join(build_id.to_string())];
    while let Some(path) = stack.pop() {
        let meta = tokio::fs::symlink_metadata(&path).await.map_err(|e| format!("{}: {e}", path.display()))?;
        let mode = if meta.is_dir() { 0o750 } else { 0o640 };
        std::os::unix::fs::lchown(&path, Some(0), Some(gid)).map_err(|e| format!("chown {}: {e}", path.display()))?;
        if !meta.file_type().is_symlink() {
            tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                .await
                .map_err(|e| format!("chmod {}: {e}", path.display()))?;
        }
        if meta.is_dir() {
            let mut rd = tokio::fs::read_dir(&path).await.map_err(|e| e.to_string())?;
            while let Ok(Some(entry)) = rd.next_entry().await {
                stack.push(entry.path());
            }
        }
    }
    Ok(())
}

async fn mark_succeeded(config: &WorkerConfig, pool: &PgPool, build_id: Uuid, artifact: &Path, url: Option<&str>, log: &str) -> Result<(), String> {
    seal_artifacts(config, build_id).await?;
    sqlx::query(
        "UPDATE builds SET status = 'SUCCEEDED', artifact_path = $1, artifact_url = $2, log = $3, completed_at = now()
         WHERE id = $4",
    )
    .bind(artifact.to_string_lossy().to_string())
    .bind(url)
    .bind(log)
    .bind(build_id)
    .execute(pool)
    .await
    .map_err(|e| format!("mark SUCCEEDED: {e}"))?;
    println!("build {build_id}: SUCCEEDED ({})", artifact.display());
    Ok(())
}

/// arXiv package: the main document flattened by latexpand (bibliography
/// inlined from the .bbl, comments removed) plus every project file the
/// compile read (from the -recorder list), in the same folders.
async fn export_arxiv(run: &Run<'_>, src_dir: &Path, out_dir: &Path, stem: &str, export_dir: &Path) -> Result<(Outcome, String), String> {
    let job = run.job;
    let latexpand = run.tool("latexpand", "latexpand")?;
    let target = export_dir.join(&job.root_file);
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| format!("mkdir: {e}"))?;
        run.own(export_dir).await?;
    }
    let mut args: Vec<OsString> = vec!["--empty-comments".into()];
    let bbl = out_dir.join(format!("{stem}.bbl"));
    if tokio::fs::symlink_metadata(&bbl).await.is_ok_and(|m| m.file_type().is_file()) {
        args.push("--expand-bbl".into());
        args.push(bbl.into_os_string());
    }
    args.push(job.root_file.clone().into());
    let (outcome, mut log) = run.tool_run(&latexpand, args, src_dir, Some(&target)).await?;
    if !matches!(outcome, Outcome::Exited(s) if s.success()) {
        return Ok((outcome, log));
    }
    // arXiv typesets with pdfLaTeX and looks for \pdfoutput=1 at the top.
    if job.engine == "pdflatex" {
        if let Ok(text) = tokio::fs::read_to_string(&target).await {
            if !text.contains("\\pdfoutput") {
                let _ = tokio::fs::write(&target, format!("\\pdfoutput=1\n{text}")).await;
            }
        }
    } else {
        log.push_str(&format!(
            "\n[thotex-worker] note: arXiv compiles with pdfLaTeX; this project uses {}.\n",
            job.engine
        ));
    }
    // Every project file the compile read, except the flattened sources.
    let fls = tokio::fs::read_to_string(out_dir.join(format!("{stem}.fls"))).await.unwrap_or_default();
    let mut copied = 0usize;
    let mut seen = std::collections::HashSet::new();
    for line in fls.lines() {
        let Some(p) = line.strip_prefix("INPUT ") else { continue };
        let abs = if Path::new(p).is_absolute() { PathBuf::from(p) } else { src_dir.join(p) };
        let Ok(rel) = abs.strip_prefix(src_dir) else { continue };
        let Ok(rel) = thotex_common::validate_relative_path(&rel.to_string_lossy()) else { continue };
        let ext = Path::new(&rel).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if rel == job.root_file || matches!(ext.as_str(), "tex" | "bib" | "aux" | "bbl") || !seen.insert(rel.clone()) {
            continue;
        }
        let dest = export_dir.join(&rel);
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|e| format!("mkdir: {e}"))?;
        }
        if copy_regular(&src_dir.join(&rel), &dest).await.is_ok() {
            copied += 1;
        }
        if copied > MAX_EXPORT_FILES {
            return Err("the export is too large".into());
        }
    }
    log.push_str(&format!("\n[thotex-worker] arXiv package: {} flattened, {copied} other file(s)\n", job.root_file));
    Ok((outcome, log))
}

/// HTML or ODT through make4ht, in a copy of the sources (make4ht writes its
/// intermediate files next to the document) with the compile's .bbl.
async fn export_make4ht(run: &Run<'_>, src_dir: &Path, out_dir: &Path, stem: &str, export_dir: &Path) -> Result<(Outcome, String), String> {
    let job = run.job;
    let make4ht = run.tool("make4ht", "make4ht tex4ht luaxml")?;
    let work = run.job_dir.join("export-src");
    let _ = tokio::fs::remove_dir_all(&work).await;
    copy_tree(src_dir, &work, &|_: &Path| true).await?;
    let bbl = out_dir.join(format!("{stem}.bbl"));
    let _ = copy_regular(&bbl, &work.join(format!("{stem}.bbl"))).await;
    run.own(&work).await?;
    let mut args: Vec<OsString> = vec!["-u".into()];
    match job.engine.as_str() {
        "xelatex" => args.push("-x".into()),
        "lualatex" => args.push("-l".into()),
        _ => {}
    }
    let odt = job.kind == Kind::Odt;
    if odt {
        args.push("-f".into());
        args.push("odt".into());
    } else {
        args.push("-d".into());
        args.push(export_dir.as_os_str().to_owned());
    }
    args.push(job.root_file.clone().into());
    if !odt {
        // Math stays LaTeX and is drawn by MathJax in the browser.
        args.push("mathjax".into());
    }
    let result = run.tool_run(&make4ht, args, &work, None).await;
    if let Ok((Outcome::Exited(s), _)) = &result {
        if s.success() {
            if odt {
                let _ = copy_regular(&work.join(format!("{stem}.odt")), &export_dir.join(format!("{stem}.odt"))).await;
            } else {
                // Images the pages reference by their project paths.
                let images = |p: &Path| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp"))
                };
                let _ = copy_tree(src_dir, export_dir, &images).await;
            }
        }
    }
    let _ = tokio::fs::remove_dir_all(&work).await;
    result
}

/// Mark a build FAILED (WORKER_ERROR) after `run_job` returned an internal
/// error, and remove its scratch directory. Terminal builds are left alone.
pub async fn fail_after_error(pool: &PgPool, config: &WorkerConfig, build_id: Uuid, error: &str) {
    let project: Option<(Uuid,)> = sqlx::query_as("SELECT project_id FROM builds WHERE id = $1")
        .bind(build_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    if let Some((project_id,)) = project {
        remove_dir_contents(&cache_dir(config, project_id).join("out")).await;
    }
    let note = format!("\nthotex-worker: internal error, build aborted: {error}\n");
    let res = sqlx::query(
        "UPDATE builds
         SET status = 'FAILED', error_code = 'WORKER_ERROR', log = log || $2, completed_at = now()
         WHERE id = $1 AND status IN ('PREPARING', 'RUNNING', 'CANCEL_REQUESTED')",
    )
    .bind(build_id)
    .bind(note)
    .execute(pool)
    .await;
    if let Err(e) = res {
        eprintln!("build {build_id}: could not mark WORKER_ERROR: {e}");
    }
}

/// Validate a zero-exit compilation: the expected PDF must exist, start with
/// `%PDF`, and have a sane size. On success the artifact is copied to durable
/// storage and the build is marked SUCCEEDED.
async fn validate_success(
    pool: &PgPool,
    config: &WorkerConfig,
    job: &ClaimedJob,
    out_dir: &Path,
    log: String,
) -> Result<(), String> {
    let stem = Path::new(&job.root_file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main");
    let pdf_path = out_dir.join(format!("{stem}.pdf"));

    if !valid_pdf(&pdf_path).await {
        return finish_failed(
            pool,
            job.id,
            "INVALID_ARTIFACT",
            format!("{} exited 0 but no valid PDF was produced", job.engine),
            log,
        )
        .await;
    }

    let dest = store_pdf(config, job.id, &pdf_path).await?;
    let dest_dir = PathBuf::from(&config.artifacts_root).join(job.id.to_string());
    // SyncTeX data plus the source directory its paths are relative to.
    let synctex = out_dir.join(format!("{stem}.synctex.gz"));
    if tokio::fs::symlink_metadata(&synctex).await.is_ok() {
        let src_dir = out_dir.with_file_name("src");
        let stored = copy_regular(&synctex, &dest_dir.join("output.synctex.gz")).await.is_ok()
            && tokio::fs::write(dest_dir.join("synctex.base"), src_dir.to_string_lossy().as_bytes())
                .await
                .is_ok();
        if !stored {
            eprintln!("build {}: could not store SyncTeX data", job.id);
        }
    }

    mark_succeeded(config, pool, job.id, &dest, None, &log).await?;

    // Best-effort CDN copy, after the build is already SUCCEEDED: the API
    // serves the local file first, so nobody waits for the upload. A failed
    // upload never fails the build.
    if let Some(cfg) = crate::cloudinary::CloudinaryConfig::from_env() {
        let (pool, build_id, dest) = (pool.clone(), job.id, dest.clone());
        tokio::spawn(async move {
            match crate::cloudinary::upload_pdf(&cfg, &dest, &format!("thotex/{build_id}")).await {
                Ok(reference) => {
                    let res = sqlx::query("UPDATE builds SET artifact_url = $1 WHERE id = $2 AND artifact_path IS NOT NULL")
                        .bind(&reference)
                        .bind(build_id)
                        .execute(&pool)
                        .await;
                    match res {
                        Ok(_) => println!("build {build_id}: uploaded to CDN (private)"),
                        Err(e) => eprintln!("build {build_id}: record CDN copy: {e}"),
                    }
                }
                Err(e) => eprintln!("build {build_id}: CDN upload failed (local copy kept): {e}"),
            }
        });
    }
    Ok(())
}

/// Build the compiler command. With `drop_privs`, the binary is executed via
/// setpriv as the unprivileged user; either way argv is explicit (no shell).
#[allow(clippy::too_many_arguments)]
fn spawn_compiler(
    config: &WorkerConfig,
    engine_bin: &str,
    engine: &str,
    root_file: &str,
    draft: bool,
    dvi: bool,
    src_dir: &Path,
    out_dir: &Path,
    job_dir: &Path,
    drop_privs: Option<(u32, u32)>,
) -> Result<tokio::process::Child, String> {
    let mut args: Vec<OsString> = vec![
        "-interaction=nonstopmode".into(),
        "-halt-on-error".into(),
        // PDF <-> source positions for the editor's SyncTeX jumps.
        "-synctex=1".into(),
        // The list of files read (the arXiv export packages them).
        "-recorder".into(),
        format!("-output-directory={}", out_dir.display()).into(),
    ];
    if dvi {
        args.push(if engine == "xelatex" { "-no-pdf" } else { "-output-format=dvi" }.into());
    }
    if draft {
        // Same output name as a normal build; graphicx draws boxes instead
        // of loading images.
        let stem = Path::new(root_file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("main");
        args.push(format!("-jobname={stem}").into());
        args.push(
            format!(
                "\\PassOptionsToPackage{{draft}}{{graphicx}}\\PassOptionsToPackage{{draft}}{{graphics}}\\input{{{}}}",
                root_file
            )
            .into(),
        );
    } else {
        args.push(root_file.into());
    }
    spawn_tool(
        config,
        engine_bin,
        &args,
        src_dir,
        job_dir,
        drop_privs,
        &[],
    )
}

/// Spawn a TeX tool: explicit argv (never a shell), optional privilege drop,
/// own process group, and a cleared, job-local environment.
fn spawn_tool(
    config: &WorkerConfig,
    program: &str,
    args: &[OsString],
    cwd: &Path,
    job_dir: &Path,
    drop: Option<(u32, u32)>,
    extra_env: &[(&str, OsString)],
) -> Result<tokio::process::Child, String> {
    let is_biber = Path::new(program).file_name().is_some_and(|n| n == "biber");
    let sandbox = config
        .sandbox
        .as_ref()
        .filter(|_| !is_biber || config.sandbox_biber);
    let argv = crate::command_line(&config.setpriv, drop, sandbox, job_dir, cwd, program);

    let mut std_cmd = std::process::Command::new(&argv[0]);
    std_cmd.args(&argv[1..]);
    std_cmd
        .args(args)
        .current_dir(cwd)
        // Minimal, job-local environment: no secrets, no proxy config, no
        // DATABASE_URL can leak into the compiler process.
        .env_clear()
        .env("HOME", job_dir)
        .env("TEXMFVAR", job_dir.join("texmfvar"))
        .env("TEXMFCONFIG", job_dir.join("texmfvar"))
        .env("XDG_CACHE_HOME", job_dir.join("fcache"))
        .env("PATH", "/usr/bin:/bin")
        .envs(extra_env.iter().map(|(k, v)| (*k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Own process group so timeout/cancel can SIGKILL the whole tree.
        .process_group(0);
    // After env_clear(): TeX Live's fonts by name for fontspec.
    if let Some(conf) = &config.fontconfig_file {
        std_cmd.env("FONTCONFIG_FILE", conf);
    }
    // Memory, file size and process limits, inherited by the sandbox, the
    // privilege drop and every TeX process (a runaway document fails alone
    // instead of starving the host).
    let limits = config.limits;
    // SAFETY: the closure runs in the forked child before exec and only
    // calls setrlimit, which is async-signal-safe.
    unsafe {
        std_cmd.pre_exec(move || {
            for (resource, value) in [
                (libc::RLIMIT_AS, limits.memory),
                (libc::RLIMIT_FSIZE, limits.file_size),
                (libc::RLIMIT_NPROC, limits.processes),
            ] {
                let lim = libc::rlimit { rlim_cur: value as libc::rlim_t, rlim_max: value as libc::rlim_t };
                if libc::setrlimit(resource, &lim) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }

    tokio::process::Command::from(std_cmd)
        .spawn()
        .map_err(|e| e.to_string())
}

/// Bibliography processor a document asks for after its first pass.
enum BibTool {
    Biber,
    Bibtex,
}

impl BibTool {
    fn name(&self) -> &'static str {
        match self {
            BibTool::Biber => "biber",
            BibTool::Bibtex => "bibtex",
        }
    }

    /// Program (next to xelatex when present), argv and extra environment.
    /// Both run in the output directory, where the .aux / .bcf live, and find
    /// .bib / .bst files in the project sources.
    fn command(
        &self,
        config: &WorkerConfig,
        src_dir: &Path,
        out_dir: &Path,
        stem: &str,
    ) -> (String, Vec<OsString>, Vec<(&'static str, OsString)>) {
        let sibling = Path::new(&config.xelatex).with_file_name(self.name());
        let prog = if sibling.exists() {
            sibling.to_string_lossy().into_owned()
        } else {
            self.name().to_string()
        };
        // Trailing ':' keeps TeX's default search path after the sources.
        let search: OsString = format!("{}:", src_dir.display()).into();
        match self {
            BibTool::Biber => (
                prog,
                vec![
                    "--input-directory".into(),
                    src_dir.as_os_str().to_owned(),
                    "--output-directory".into(),
                    out_dir.as_os_str().to_owned(),
                    stem.into(),
                ],
                vec![],
            ),
            BibTool::Bibtex => (
                prog,
                vec![stem.into()],
                vec![("BIBINPUTS", search.clone()), ("BSTINPUTS", search)],
            ),
        }
    }
}

/// biber when biblatex wrote a .bcf, bibtex when the .aux names a database.
async fn bibliography_tool(out_dir: &Path, stem: &str) -> Option<BibTool> {
    if tokio::fs::metadata(out_dir.join(format!("{stem}.bcf")))
        .await
        .is_ok()
    {
        return Some(BibTool::Biber);
    }
    let aux = tokio::fs::read(out_dir.join(format!("{stem}.aux")))
        .await
        .ok()?;
    let aux = String::from_utf8_lossy(&aux);
    aux.contains("\\bibdata{").then_some(BibTool::Bibtex)
}

/// The compiler user of a project when no bubblewrap separates jobs: a uid
/// (and gid) of its own in 100000..1100000, derived from the project id.
fn project_ids(project_id: Uuid) -> (u32, u32) {
    let h = Sha256::digest(project_id.as_bytes());
    let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 1_000_000;
    (100_000 + n, 100_000 + n)
}

/// Make the job directory exclusively owned by the unprivileged compiler user.
async fn prepare_unprivileged(job_dir: &Path, uid: u32, gid: u32) -> Result<(), String> {
    let dir = job_dir.to_string_lossy().to_string();
    let st = tokio::process::Command::new("/usr/bin/chown")
        .args(["-R", &format!("{uid}:{gid}"), &dir])
        .status()
        .await
        .map_err(|e| format!("chown spawn: {e}"))?;
    if !st.success() {
        return Err("chown -R failed".into());
    }
    let st = tokio::process::Command::new("/usr/bin/chmod")
        .args(["-R", "u=rwX,go=", &dir])
        .status()
        .await
        .map_err(|e| format!("chmod spawn: {e}"))?;
    if !st.success() {
        return Err("chmod -R failed".into());
    }
    Ok(())
}

/// Kill the child's entire process group (the child is its group leader).
fn kill_group(child: &tokio::process::Child) {
    if let Some(pid) = child.id() {
        // pgid == pid because the child was spawned with process_group(0).
        unsafe {
            libc::killpg(pid as i32, libc::SIGKILL);
        }
    }
}

/// Most compiler passes per build (first run + reruns for cross-references).
const MAX_PASSES: u32 = 3;

/// Whether a successful pass left unresolved cross-references behind.
/// Undefined references only justify one rerun: after the second pass they
/// are genuinely missing labels, not a missing .aux file.
fn needs_rerun(stdout: &[u8], pass: u32) -> bool {
    let log = String::from_utf8_lossy(stdout);
    log.contains("Rerun to get")
        || log.contains("Label(s) may have changed")
        || (pass == 1 && log.contains("There were undefined references"))
}

/// Supervise a running compiler: wait for exit, enforce the build deadline,
/// and poll for cancellation. Returns the outcome plus captured output.
async fn supervise(
    pool: &PgPool,
    build_id: Uuid,
    child: &mut tokio::process::Child,
    out_reader: tokio::task::JoinHandle<Vec<u8>>,
    err_reader: tokio::task::JoinHandle<Vec<u8>>,
    deadline: tokio::time::Instant,
) -> Result<(Outcome, Vec<u8>, Vec<u8>), String> {
    let mut tick = tokio::time::interval(Duration::from_millis(CANCEL_POLL_MS));

    let outcome = loop {
        tokio::select! {
            res = child.wait() => {
                match res {
                    Ok(status) => break Outcome::Exited(status),
                    Err(e) => return Err(format!("wait on compiler: {e}")),
                }
            }
            _ = tick.tick() => {
                match is_cancel_requested(pool, build_id).await {
                    Ok(true) => {
                        println!("build {build_id}: cancel requested; killing process group");
                        kill_group(child);
                        let _ = child.wait().await;
                        break Outcome::CancelRequested;
                    }
                    Ok(false) => {}
                    Err(e) => eprintln!("build {build_id}: cancel check failed: {e}"),
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                println!("build {build_id}: timed out; killing process group");
                kill_group(child);
                let _ = child.wait().await;
                break Outcome::TimedOut;
            }
        }
    };

    let stdout = out_reader.await.unwrap_or_default();
    let stderr = err_reader.await.unwrap_or_default();
    Ok((outcome, stdout, stderr))
}

async fn is_cancel_requested(pool: &PgPool, build_id: Uuid) -> Result<bool, String> {
    let row: Option<(String,)> = sqlx::query_as("SELECT status FROM builds WHERE id = $1")
        .bind(build_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("cancel check: {e}"))?;
    Ok(matches!(row, Some((s,)) if s == "CANCEL_REQUESTED"))
}

/// Read a piped stream to completion, keeping at most STREAM_CAP_BYTES.
/// Continues draining past the cap so the child never blocks on a full pipe.
async fn read_capped<R>(pipe: Option<R>) -> Vec<u8>
where
    R: AsyncReadExt + Unpin,
{
    let mut reader = match pipe {
        Some(r) => r,
        None => return Vec::new(),
    };
    // Keep the LAST STREAM_CAP_BYTES: TeX reports errors at the end.
    let mut buf: Vec<u8> = Vec::new();
    let mut dropped = false;
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 2 * STREAM_CAP_BYTES {
                    let cut = buf.len() - STREAM_CAP_BYTES;
                    buf.drain(..cut);
                    dropped = true;
                }
            }
        }
    }
    if buf.len() > STREAM_CAP_BYTES {
        let cut = buf.len() - STREAM_CAP_BYTES;
        buf.drain(..cut);
        dropped = true;
    }
    if dropped {
        let mut out = b"[thotex-worker: earlier output truncated]\n".to_vec();
        out.extend_from_slice(&buf);
        buf = out;
    }
    buf
}

/// Keep the trailing `max` bytes of a log (compiler errors surface at the end).
fn tail_bytes(log: &str, max: usize) -> String {
    if log.len() <= max {
        return log.to_string();
    }
    let cut = log.len() - max;
    // Avoid splitting a UTF-8 code point.
    let mut start = cut;
    while start < log.len() && !log.is_char_boundary(start) {
        start += 1;
    }
    format!(
        "[thotex-worker: log truncated, showing last {max} bytes]\n…{}",
        &log[start..]
    )
}

fn append_note(mut log: String, note: &str) -> String {
    if !log.is_empty() && !log.ends_with('\n') {
        log.push('\n');
    }
    log.push_str(note);
    log.push('\n');
    tail_bytes(&log, LOG_TAIL_BYTES)
}

/// Detect `! LaTeX Error: File `foo.sty' not found.` in the log and return the
/// missing package name. No regex dependency: a targeted line scan is enough.
fn missing_package(log: &str) -> Option<String> {
    for line in log.lines() {
        let line = line.trim();
        // NB: `let ... else continue`, NOT `?` — a non-matching line must not
        // abort the scan of the remaining lines.
        let Some(rest) = line.strip_prefix("! LaTeX Error: File `") else {
            continue;
        };
        let Some(name) = rest.strip_suffix("' not found.") else {
            continue;
        };
        if name.ends_with(".sty") || name.ends_with(".cls") {
            return Some(name.to_string());
        }
    }
    None
}

async fn finish_terminal(
    pool: &PgPool,
    build_id: Uuid,
    status: &str,
    error_code: Option<&str>,
    log: String,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE builds SET status = $1, error_code = $2, log = $3, completed_at = now() WHERE id = $4",
    )
    .bind(status)
    .bind(error_code)
    .bind(&log)
    .bind(build_id)
    .execute(pool)
    .await
    .map_err(|e| format!("mark {status}: {e}"))?;
    println!("build {build_id}: {status}");
    Ok(())
}

async fn finish_failed(
    pool: &PgPool,
    build_id: Uuid,
    error_code: &str,
    message: String,
    log: String,
) -> Result<(), String> {
    eprintln!("build {build_id}: FAILED ({error_code}): {message}");
    let log = append_note(log, &format!("thotex-worker: {message}"));
    finish_terminal(pool, build_id, "FAILED", Some(error_code), log).await
}

async fn finish_cancelled(pool: &PgPool, build_id: Uuid, log: String) -> Result<(), String> {
    finish_terminal(pool, build_id, "CANCELLED", None, log).await
}

/// Empty a directory, keeping the directory itself.
async fn remove_dir_contents(dir: &Path) {
    let Ok(mut rd) = tokio::fs::read_dir(dir).await else {
        return;
    };
    while let Ok(Some(entry)) = rd.next_entry().await {
        let path = entry.path();
        let res = match entry.file_type().await {
            Ok(t) if t.is_dir() => tokio::fs::remove_dir_all(&path).await,
            _ => tokio::fs::remove_file(&path).await,
        };
        if let Err(e) = res {
            eprintln!("clear {}: {e}", path.display());
        }
    }
}

/// Remove files under `src` that are no longer part of the project (and the
/// folders left empty), so a deleted \input file cannot linger in the cache.
async fn prune_stale(src: &Path, wanted: &std::collections::HashSet<PathBuf>) {
    let mut stack = vec![src.to_path_buf()];
    let mut dirs = Vec::new();
    while let Some(dir) = stack.pop() {
        let Ok(mut rd) = tokio::fs::read_dir(&dir).await else {
            continue;
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            let path = entry.path();
            match entry.file_type().await {
                Ok(t) if t.is_dir() => {
                    dirs.push(path.clone());
                    stack.push(path);
                }
                _ => {
                    if !wanted.contains(&path) {
                        let _ = tokio::fs::remove_file(&path).await;
                    }
                }
            }
        }
    }
    // Deepest first; remove_dir only succeeds on empty folders.
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = tokio::fs::remove_dir(&d).await;
    }
}

/// What the bibliography run depends on: the citations the document asks
/// for (.bcf, or the .aux citation lines) and every .bib/.bst source. The
/// processor reruns only when this changes or the .bbl is missing.
async fn bib_fingerprint(tool: &BibTool, src_dir: &Path, out_dir: &Path, stem: &str) -> String {
    let mut h = Sha256::new();
    match tool {
        BibTool::Biber => {
            h.update(tokio::fs::read(out_dir.join(format!("{stem}.bcf"))).await.unwrap_or_default());
        }
        BibTool::Bibtex => {
            let aux = tokio::fs::read(out_dir.join(format!("{stem}.aux"))).await.unwrap_or_default();
            for line in String::from_utf8_lossy(&aux).lines() {
                if line.starts_with("\\citation") || line.starts_with("\\bibdata") || line.starts_with("\\bibstyle") {
                    h.update(line.as_bytes());
                    h.update(b"\n");
                }
            }
        }
    }
    let mut sources = Vec::new();
    let mut stack = vec![src_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(mut rd) = tokio::fs::read_dir(&dir).await else {
            continue;
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            let path = entry.path();
            if entry.file_type().await.is_ok_and(|t| t.is_dir()) {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "bib" || e == "bst") {
                sources.push(path);
            }
        }
    }
    sources.sort();
    for path in sources {
        h.update(path.to_string_lossy().as_bytes());
        h.update(tokio::fs::read(&path).await.unwrap_or_default());
    }
    hex::encode(h.finalize())
}

//! Single build-job lifecycle: snapshot -> compile -> validate -> cleanup.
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

pub struct ClaimedJob {
    pub id: Uuid,
    pub project_id: Uuid,
    pub engine: String,
    pub root_file: String,
}

enum Outcome {
    Exited(std::process::ExitStatus),
    TimedOut,
    CancelRequested,
}

/// Run one claimed job to a terminal state. Always cleans the job's scratch
/// directory; artifacts are copied out before cleanup.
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

    let job_dir = PathBuf::from(&config.work_root).join(job.id.to_string());
    let src_dir = job_dir.join("src");
    let out_dir = job_dir.join("out");
    let texmf_dir = job_dir.join("texmfvar");
    let fcache_dir = job_dir.join("fcache");
    for dir in [&src_dir, &out_dir, &texmf_dir, &fcache_dir] {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    }

    // --- Snapshot: materialize the project's files from the database. ---
    // Binary files (images, PDFs) carry their bytes in content_bytes.
    let files: Vec<(String, String, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT path, content, content_bytes FROM files WHERE project_id = $1")
            .bind(job.project_id)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("load files: {e}"))?;

    let mut written = 0usize;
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
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("mkdir parent: {e}"))?;
        }
        let data: &[u8] = bytes.as_deref().unwrap_or(content.as_bytes());
        tokio::fs::write(&dest, data)
            .await
            .map_err(|e| format!("write {rel}: {e}"))?;
        written += 1;
    }
    if written == 0 {
        cleanup(&job_dir).await;
        return finish_failed(
            pool,
            job.id,
            "NO_SOURCE_FILES",
            "project has no valid source files".to_string(),
            String::new(),
        )
        .await;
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
    sqlx::query("UPDATE builds SET source_hash = $1, status = 'RUNNING' WHERE id = $2")
        .bind(&source_hash)
        .bind(job.id)
        .execute(pool)
        .await
        .map_err(|e| format!("mark RUNNING: {e}"))?;

    // --- Privilege drop: hand the job dir to the unprivileged compiler user. ---
    let mut drop_privs = false;
    if let Some((uid, gid)) = config.priv_drop {
        match prepare_unprivileged(&job_dir, uid, gid).await {
            Ok(()) => drop_privs = true,
            Err(e) => eprintln!(
                "build {}: privilege-drop setup failed ({e}); compiling as current user (DEV ONLY)",
                job.id
            ),
        }
    }

    // A cancel that arrived during PREPARING is honored before spawning.
    if is_cancel_requested(pool, job.id).await? {
        cleanup(&job_dir).await;
        return finish_cancelled(
            pool,
            job.id,
            "cancelled before compilation started".to_string(),
        )
        .await;
    }

    // --- Spawn the compiler: explicit argv, no shell, own process group. ---
    // Like latexmk, rerun (up to MAX_PASSES, within one overall time budget)
    // while TeX reports that cross-references or labels are not settled yet.
    // The .aux file persists in the output directory between passes.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs as u64);
    let stem = Path::new(&job.root_file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main")
        .to_string();
    let mut pass = 1u32;
    let mut bib_ran = false;
    let mut bib_log = String::new();
    let (outcome, stdout, stderr) = loop {
        let mut child = spawn_compiler(config, &engine_bin, &job, &src_dir, &out_dir, &job_dir, drop_privs)
            .map_err(|e| format!("spawn compiler: {e}"))?;
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let out_reader = tokio::spawn(async move { read_capped(stdout_pipe).await });
        let err_reader = tokio::spawn(async move { read_capped(stderr_pipe).await });

        let (outcome, stdout, stderr) =
            match supervise(pool, job.id, &mut child, out_reader, err_reader, deadline).await {
                Ok(t) => t,
                Err(e) => {
                    cleanup(&job_dir).await;
                    return finish_failed(pool, job.id, "WORKER_ERROR", e, String::new()).await;
                }
            };
        let succeeded = matches!(outcome, Outcome::Exited(status) if status.success());
        // Bibliography (like latexmk): after the first pass wrote the .aux /
        // .bcf, run biber or bibtex once, then two more passes so citation
        // labels resolve.
        if succeeded && pass == 1 && !bib_ran {
            if let Some(tool) = bibliography_tool(&out_dir, &stem).await {
                bib_ran = true;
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
                        cleanup(&job_dir).await;
                        return finish_failed(pool, job.id, "WORKER_ERROR", e, String::new()).await;
                    }
                }
            }
        }
        let after_bib = bib_ran && pass == 2;
        if succeeded && pass < MAX_PASSES && (after_bib || needs_rerun(&stdout, pass)) {
            println!("build {}: pass {pass} asks for a rerun", job.id);
            pass += 1;
            continue;
        }
        break (outcome, stdout, stderr);
    };

    let mut log = format!("[thotex-worker] sandbox: {}\n", config.sandbox_note);
    log.push_str(&String::from_utf8_lossy(&stdout));
    log.push_str(&bib_log);
    if !stderr.is_empty() {
        log.push_str("\n--- stderr ---\n");
        log.push_str(&String::from_utf8_lossy(&stderr));
    }
    let log = tail_bytes(&log, LOG_TAIL_BYTES);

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
                validate_success(pool, config, &job, &out_dir, log).await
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

    cleanup(&job_dir).await;
    result
}

/// Mark a build FAILED (WORKER_ERROR) after `run_job` returned an internal
/// error, and remove its scratch directory. Terminal builds are left alone.
pub async fn fail_after_error(pool: &PgPool, config: &WorkerConfig, build_id: Uuid, error: &str) {
    cleanup(&PathBuf::from(&config.work_root).join(build_id.to_string())).await;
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

    let valid = match tokio::fs::metadata(&pdf_path).await {
        Ok(meta) => {
            let size = meta.len();
            if size == 0 || size > MAX_ARTIFACT_BYTES {
                false
            } else {
                match tokio::fs::read(&pdf_path).await {
                    Ok(bytes) => bytes.starts_with(b"%PDF"),
                    Err(_) => false,
                }
            }
        }
        Err(_) => false,
    };

    if !valid {
        return finish_failed(
            pool,
            job.id,
            "INVALID_ARTIFACT",
            format!("{} exited 0 but no valid PDF was produced", job.engine),
            log,
        )
        .await;
    }

    let dest_dir = PathBuf::from(&config.artifacts_root).join(job.id.to_string());
    tokio::fs::create_dir_all(&dest_dir)
        .await
        .map_err(|e| format!("mkdir artifacts: {e}"))?;
    let dest = dest_dir.join("output.pdf");
    tokio::fs::copy(&pdf_path, &dest)
        .await
        .map_err(|e| format!("store artifact: {e}"))?;

    // Best-effort CDN upload: a failed upload never fails the build; the
    // local artifact remains the fallback served by the API.
    let artifact_url: Option<String> = match crate::cloudinary::CloudinaryConfig::from_env() {
        Some(cfg) => {
            let public_id = format!("thotex/{}", job.id);
            match crate::cloudinary::upload_pdf(&cfg, &dest, &public_id).await {
                Ok(reference) => {
                    println!("build {}: uploaded to CDN (private)", job.id);
                    Some(reference)
                }
                Err(e) => {
                    eprintln!(
                        "build {}: CDN upload failed (local fallback kept): {e}",
                        job.id
                    );
                    None
                }
            }
        }
        None => None,
    };

    sqlx::query(
        "UPDATE builds SET status = 'SUCCEEDED', artifact_path = $1, artifact_url = $2, log = $3, completed_at = now()
         WHERE id = $4",
    )
    .bind(dest.to_string_lossy().to_string())
    .bind(&artifact_url)
    .bind(&log)
    .bind(job.id)
    .execute(pool)
    .await
    .map_err(|e| format!("mark SUCCEEDED: {e}"))?;
    println!("build {}: SUCCEEDED ({})", job.id, dest.display());
    Ok(())
}

/// Build the compiler command. With `drop_privs`, the binary is executed via
/// setpriv as the unprivileged user; either way argv is explicit (no shell).
fn spawn_compiler(
    config: &WorkerConfig,
    engine_bin: &str,
    job: &ClaimedJob,
    src_dir: &Path,
    out_dir: &Path,
    job_dir: &Path,
    drop_privs: bool,
) -> Result<tokio::process::Child, String> {
    let args: Vec<OsString> = vec![
        "-interaction=nonstopmode".into(),
        "-halt-on-error".into(),
        format!("-output-directory={}", out_dir.display()).into(),
        job.root_file.clone().into(),
    ];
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
    drop_privs: bool,
    extra_env: &[(&str, OsString)],
) -> Result<tokio::process::Child, String> {
    // argv: [setpriv … ] [bwrap … --] program args
    let mut argv: Vec<OsString> = Vec::new();
    if drop_privs {
        let (uid, gid) = config
            .priv_drop
            .ok_or("privilege drop requested but not configured")?;
        argv.push(config.setpriv.clone().into());
        argv.push("--reuid".into());
        argv.push(uid.to_string().into());
        argv.push("--regid".into());
        argv.push(gid.to_string().into());
        argv.push("--clear-groups".into());
    }
    let is_biber = Path::new(program).file_name().is_some_and(|n| n == "biber");
    if let Some(sb) = &config.sandbox {
        if !is_biber || config.sandbox_biber {
            argv.extend(sb.prefix(job_dir, cwd));
        }
    }
    argv.push(program.into());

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

/// Remove the job's scratch directory. Artifacts were already copied out.
async fn cleanup(job_dir: &Path) {
    if let Err(e) = tokio::fs::remove_dir_all(job_dir).await {
        eprintln!("cleanup {}: {e}", job_dir.display());
    }
}

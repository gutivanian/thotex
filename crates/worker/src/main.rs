//! thotex-worker — ThoTeX compiler worker (separate process from the API).
//!
//! The worker polls the `builds` table for QUEUED jobs, syncs the project's
//! files into its persistent compile directory, runs XeLaTeX with an
//! explicit argv (no shell), enforces a timeout, honors cancellation, validates
//! the PDF artifact, and records the outcome back in the database.
//!
//! Execution is serial: one job at a time. The API process never spawns a
//! compiler.
//!
//! Sandboxing (dev VM, no Docker — accepted by the operator):
//! - The compiler runs as the unprivileged `nobody` user via `setpriv` when
//!   that user exists, with a job-local HOME/TEXMFVAR/XDG_CACHE_HOME so the
//!   TeX installation itself is never written to.
//! - The compiler environment is cleared and rebuilt minimally (no secrets,
//!   no proxy variables, no DATABASE_URL leak into the child).
//! - The child runs in its own process group; timeout/cancel kills the whole
//!   group (SIGKILL).
//! - DEV-ONLY LIMITATION: this VM has no user namespaces / containers, so
//!   isolation is OS-user-level only. The compiler can still read
//!   world-readable files and use CPU/RAM beyond the timeout kill. Production
//!   MUST run builds in containers as a non-root user per docs/SECURITY.md.

mod cloudinary;
mod gc;
mod job;
mod sandbox;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    PgPool,
};
use uuid::Uuid;

use crate::job::ClaimedJob;

/// Build root: `cache/<project_id>` holds each project's persistent compile
/// directory (see job::Workspace); idle caches are removed by gc.
const WORK_ROOT: &str = "/home/hatch/workspace/thotex/.build-work";
/// Durable artifact root. `artifacts/<build_id>/output.pdf` is kept.
const ARTIFACTS_ROOT: &str = "/home/hatch/workspace/thotex/artifacts";

/// Worker-wide configuration, resolved once at startup.
#[derive(Clone)]
pub struct WorkerConfig {
    /// Absolute path to the xelatex binary.
    pub xelatex: String,
    /// Absolute path to setpriv (only meaningful when `priv_drop` is Some).
    pub setpriv: String,
    /// (uid, gid) the compiler child is dropped to, or None to run as-is.
    pub priv_drop: Option<(u32, u32)>,
    pub work_root: String,
    pub artifacts_root: String,
    /// TeX Live's fontconfig file (fontspec finds distribution fonts by name).
    pub fontconfig_file: Option<PathBuf>,
    /// bubblewrap sandbox for TeX tools, when available and working.
    pub sandbox: Option<sandbox::Sandbox>,
    /// Whether biber also runs inside the sandbox (it is probed separately).
    pub sandbox_biber: bool,
    /// One-line description written into every build log.
    pub sandbox_note: String,
    /// Resource limits of every TeX tool process (setrlimit, inherited).
    pub limits: Limits,
    /// Group of the API (THOTEX_ARTIFACTS_GID): stored artifacts become
    /// root:<gid> 0750/0640, readable by the API and by no compiler user.
    pub artifacts_gid: Option<u32>,
}

/// Per-process limits for the TeX tools: they hold in every deployment
/// (bubblewrap on a host, or inside a container next to its own limits).
#[derive(Clone, Copy)]
pub struct Limits {
    /// Address space (RLIMIT_AS), bytes.
    pub memory: u64,
    /// Largest file a tool may write (RLIMIT_FSIZE), bytes.
    pub file_size: u64,
    /// Processes of the compiler user (RLIMIT_NPROC).
    pub processes: u64,
}

impl Limits {
    fn from_env() -> Self {
        let mib = |key: &str, default: u64| {
            std::env::var(key).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default) * 1024 * 1024
        };
        Limits {
            memory: mib("THOTEX_COMPILE_MEMORY_MB", 3072),
            file_size: mib("THOTEX_COMPILE_FILE_MB", 512),
            processes: std::env::var("THOTEX_COMPILE_PROCESSES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(512),
        }
    }
}

/// Running inside a container (Docker / Podman)?
fn in_container() -> bool {
    Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists()
}

#[tokio::main]
async fn main() {
    let pool = build_pool().await.unwrap_or_else(|e| {
        eprintln!("FATAL: invalid database configuration: {e}");
        std::process::exit(1);
    });
    let config = WorkerConfig::detect();

    for dir in [&config.work_root, &config.artifacts_root] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("FATAL: cannot create {dir}: {e}");
            std::process::exit(1);
        }
        ensure_traversal(dir);
    }

    match recover_stuck_jobs(&pool).await {
        Ok(n) => println!("thotex-worker: recovered {n} stuck job(s)"),
        Err(e) => eprintln!("thotex-worker: startup recovery failed: {e}"),
    }

    // Warm font caches for new projects, built once in the background.
    tokio::spawn(job::warm_font_template(config.clone()));

    // Woken by NOTIFY when a build is queued (migration 011); polling every
    // few seconds remains the fallback.
    let mut listener = match sqlx::postgres::PgListener::connect_with(&pool).await {
        Ok(mut l) => match l.listen("thotex_builds").await {
            Ok(()) => Some(l),
            Err(e) => {
                eprintln!("thotex-worker: LISTEN failed ({e}); polling only");
                None
            }
        },
        Err(e) => {
            eprintln!("thotex-worker: listener connection failed ({e}); polling only");
            None
        }
    };

    println!("thotex-worker: waiting for builds (serial execution)");
    let mut last_sweep: Option<std::time::Instant> = None;
    loop {
        match claim_job(&pool).await {
            Ok(Some(job)) => {
                let build_id = job.id;
                println!("thotex-worker: claimed build {build_id}");
                if let Err(e) = job::run_job(&pool, &config, job).await {
                    eprintln!("thotex-worker: job error: {e}");
                    // Never leave a build in PREPARING/RUNNING after an
                    // internal error: it would block the project's queue.
                    job::fail_after_error(&pool, &config, build_id, &e).await;
                }
            }
            Ok(None) => {
                // Idle: artifact retention, at most every gc::SWEEP_EVERY.
                if last_sweep.map_or(true, |t| t.elapsed() >= gc::SWEEP_EVERY) {
                    last_sweep = Some(std::time::Instant::now());
                    gc::sweep(&pool, &config).await;
                }
                match listener.as_mut() {
                    Some(l) => match tokio::time::timeout(Duration::from_secs(5), l.recv()).await {
                        // A notification or the fallback poll interval.
                        Ok(Ok(_)) | Err(_) => {}
                        // Connection lost: it reconnects on the next recv.
                        Ok(Err(e)) => {
                            eprintln!("thotex-worker: listener: {e}");
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                    },
                    None => tokio::time::sleep(Duration::from_secs(1)).await,
                }
            }
            Err(e) => {
                eprintln!("thotex-worker: claim error: {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

impl WorkerConfig {
    fn detect() -> Self {
        // Prefer the direct TeX Live path: on this VM the `nobody` user cannot
        // traverse group-permissioned symlink farms (e.g. ~/.local/bin), but
        // the TeX Live tree itself is world-readable by design.
        // THOTEX_XELATEX pins the binary (e.g. inside a container image).
        let pinned = std::env::var("THOTEX_XELATEX")
            .ok()
            .filter(|p| !p.is_empty());
        let xelatex = pinned
            .as_deref()
            .into_iter()
            .chain([
                "/home/hatch/texlive/2026/bin/x86_64-linux/xelatex",
                "/home/hatch/.local/bin/xelatex",
            ])
            .find(|p| Path::new(p).exists())
            .unwrap_or_else(|| {
                eprintln!("FATAL: no xelatex binary found");
                std::process::exit(1);
            })
            .to_string();

        let setpriv = "/usr/bin/setpriv".to_string();
        let priv_drop = match (Path::new(&setpriv).exists(), resolve_nobody()) {
            (true, Some((uid, gid))) => {
                println!("thotex-worker: compiler will run as uid={uid} gid={gid} via setpriv");
                Some((uid, gid))
            }
            _ => {
                // DEV-ONLY: this VM runs the compiler as the worker's uid
                // (root here). Production must use non-root per docs/SECURITY.md.
                eprintln!(
                    "thotex-worker: WARNING: privilege drop unavailable; compiler runs as current user (dev-only limitation)"
                );
                None
            }
        };

        let fontconfig_file = sandbox::fontconfig_file_for(&xelatex);
        let mut config = Self {
            xelatex,
            setpriv,
            priv_drop,
            work_root: std::env::var("THOTEX_WORK_ROOT").unwrap_or_else(|_| WORK_ROOT.to_string()),
            artifacts_root: std::env::var("THOTEX_ARTIFACTS_DIR")
                .unwrap_or_else(|_| ARTIFACTS_ROOT.to_string()),
            fontconfig_file,
            sandbox: None,
            sandbox_biber: false,
            sandbox_note: String::new(),
            limits: Limits::from_env(),
            artifacts_gid: std::env::var("THOTEX_ARTIFACTS_GID").ok().and_then(|v| v.trim().parse().ok()),
        };
        config.enable_sandbox();
        config.sandbox_note.push_str(&format!(
            "; limits: {} MiB memory, {} MiB files, {} processes",
            config.limits.memory / 1024 / 1024,
            config.limits.file_size / 1024 / 1024,
            config.limits.processes
        ));
        println!("thotex-worker: sandbox: {}", config.sandbox_note);
        config
    }

    /// THOTEX_SANDBOX picks how compiles are isolated:
    /// - `auto` (default): bubblewrap when it works; inside a container
    ///   without it, the container is the sandbox;
    /// - `bwrap`: bubblewrap or refuse to start;
    /// - `container`: the container runtime isolates (no bubblewrap);
    /// - `off`: none (development only).
    /// Every mode keeps the privilege drop and the resource limits.
    fn enable_sandbox(&mut self) {
        let mode = std::env::var("THOTEX_SANDBOX").unwrap_or_else(|_| "auto".into());
        match mode.as_str() {
            "off" => {
                self.sandbox_note = "none (disabled by THOTEX_SANDBOX=off)".to_string();
                return;
            }
            "container" => {
                self.sandbox_note = "container (isolated by the container runtime)".to_string();
                return;
            }
            "auto" | "bwrap" => {}
            other => {
                eprintln!("FATAL: THOTEX_SANDBOX must be auto, bwrap, container or off (got {other:?})");
                std::process::exit(1);
            }
        }
        let fallback = |this: &mut Self, why: String| {
            if mode == "bwrap" {
                eprintln!("FATAL: THOTEX_SANDBOX=bwrap but bubblewrap cannot run the compiler: {why}");
                std::process::exit(1);
            }
            this.sandbox_note = if in_container() {
                format!("container (bubblewrap unavailable: {why})")
            } else {
                format!("none ({why})")
            };
        };
        let tree = sandbox::tex_tree_for(&self.xelatex);
        let mut sb = match sandbox::Sandbox::locate(tree.as_deref()) {
            Ok(sb) => sb,
            Err(e) => return fallback(self, e),
        };
        // Full isolation first; if the host refuses a private network
        // namespace, keep the filesystem isolation and share the network.
        let mut net_note = "";
        if let Err(full) = self.probe(&sb, &self.xelatex, &["-interaction=nonstopmode", "-halt-on-error", "probe.tex"], "probe.pdf") {
            sb.share_net = true;
            if let Err(e) = self.probe(&sb, &self.xelatex, &["-interaction=nonstopmode", "-halt-on-error", "probe.tex"], "probe.pdf") {
                return fallback(self, format!("bwrap probe failed: {full}; with shared network: {e}"));
            }
            net_note = ", network not isolated";
        }
        let biber = Path::new(&self.xelatex).with_file_name("biber");
        self.sandbox_biber = biber.exists()
            && self
                .probe(&sb, &biber.to_string_lossy(), &["--version"], "biber")
                .is_ok();
        self.sandbox_note = format!(
            "bwrap {}{net_note}{}",
            sb.bwrap_path().display(),
            if self.sandbox_biber { "" } else { " (biber unsandboxed)" }
        );
        self.sandbox = Some(sb);
    }

    /// Run `<program> <args>` through the same privilege drop + sandbox
    /// chain a build uses; Ok when its output mentions `expect` or it
    /// produced a file named `expect` (a real compile, so a sandbox that
    /// hides the TeX tree from the compiler user is caught here).
    fn probe(&self, sb: &sandbox::Sandbox, program: &str, args: &[&str], expect: &str) -> Result<(), String> {
        let dir = Path::new(&self.work_root).join(".sandbox-probe");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir probe dir: {e}"))?;
        std::fs::write(
            dir.join("probe.tex"),
            "\\documentclass{article}\\begin{document}probe\\end{document}\n",
        )
        .map_err(|e| format!("write probe.tex: {e}"))?;
        if let Some((uid, gid)) = self.priv_drop {
            let _ = std::process::Command::new("/usr/bin/chown")
                .args(["-R".to_string(), format!("{uid}:{gid}"), dir.to_string_lossy().into_owned()])
                .status();
        }
        let mut argv = command_line(&self.setpriv, self.priv_drop, Some(sb), &dir, &dir, program);
        argv.extend(args.iter().map(OsString::from));
        let mut cmd = std::process::Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .env_clear()
            .env("HOME", &dir)
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null());
        if let Some(conf) = &self.fontconfig_file {
            cmd.env("FONTCONFIG_FILE", conf);
        }
        let out = cmd.output().map_err(|e| format!("spawn: {e}"));
        let produced = dir.join(expect).is_file();
        let _ = std::fs::remove_dir_all(&dir);
        let out = out?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if out.status.success() && (produced || stdout.contains(expect)) {
            Ok(())
        } else {
            // TeX reports errors on stdout: keep the tail of both streams.
            let both = format!("{}{}", String::from_utf8_lossy(&out.stderr).trim(), stdout.trim());
            let skip = both.chars().count().saturating_sub(300);
            let err: String = both.chars().skip(skip).collect();
            Err(format!("{}: {err}", out.status))
        }
    }
}

/// argv for one TeX tool run. Unprivileged bwrap needs a user namespace,
/// so the privilege drop wraps it: `setpriv … bwrap … -- program`. A root
/// worker runs bwrap first (no user namespace) and drops privileges inside
/// the sandbox: `bwrap … -- setpriv … program`.
pub fn command_line(
    setpriv: &str,
    drop: Option<(u32, u32)>,
    sandbox: Option<&sandbox::Sandbox>,
    job_dir: &Path,
    cwd: &Path,
    program: &str,
) -> Vec<OsString> {
    let setpriv_args = |uid: u32, gid: u32| -> Vec<OsString> {
        vec![
            setpriv.into(),
            "--reuid".into(),
            uid.to_string().into(),
            "--regid".into(),
            gid.to_string().into(),
            "--clear-groups".into(),
        ]
    };
    let mut argv: Vec<OsString> = Vec::new();
    match (sandbox, drop) {
        (Some(sb), Some((uid, gid))) if sb.rootful => {
            argv.extend(sb.prefix(job_dir, cwd));
            argv.extend(setpriv_args(uid, gid));
        }
        (sb, drop) => {
            if let Some((uid, gid)) = drop {
                argv.extend(setpriv_args(uid, gid));
            }
            if let Some(sb) = sb {
                argv.extend(sb.prefix(job_dir, cwd));
            }
        }
    }
    argv.push(program.into());
    argv
}

/// Resolve the `nobody` user to (uid, gid). Returns None when the user does
/// not exist or `id` cannot be executed.
fn resolve_nobody() -> Option<(u32, u32)> {
    let uid_out = std::process::Command::new("id")
        .args(["-u", "nobody"])
        .output()
        .ok()?;
    let gid_out = std::process::Command::new("id")
        .args(["-g", "nobody"])
        .output()
        .ok()?;
    if !uid_out.status.success() || !gid_out.status.success() {
        return None;
    }
    let uid: u32 = String::from_utf8_lossy(&uid_out.stdout)
        .trim()
        .parse()
        .ok()?;
    let gid: u32 = String::from_utf8_lossy(&gid_out.stdout)
        .trim()
        .parse()
        .ok()?;
    Some((uid, gid))
}

/// Ensure every ancestor of `dir` (up to /home/hatch) is traversable (`o+x`).
/// Needed so the unprivileged compiler child can reach its job directory by
/// absolute path. Only adds traverse — never read — permission. Idempotent.
fn ensure_traversal(dir: &str) {
    let mut current = Path::new(dir);
    loop {
        let _ = std::process::Command::new("/usr/bin/chmod")
            .args(["o+x", &current.to_string_lossy()])
            .status();
        match current.parent() {
            Some(parent)
                if parent.starts_with("/home/hatch") && parent != Path::new("/home/hatch") =>
            {
                current = parent;
            }
            _ => break,
        }
    }
}

/// Requeue jobs left in PREPARING/RUNNING by a dead worker. A job is retried
/// at most twice; afterwards it is marked FAILED with `WORKER_CRASH`.
async fn recover_stuck_jobs(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE builds
         SET status = CASE WHEN attempts >= 1 THEN 'FAILED' ELSE 'QUEUED' END,
             error_code = CASE WHEN attempts >= 1 THEN 'WORKER_CRASH' ELSE error_code END,
             started_at = CASE WHEN attempts >= 1 THEN started_at ELSE NULL END,
             completed_at = CASE WHEN attempts >= 1 THEN now() ELSE NULL END,
             attempts = attempts + 1,
             log = CASE WHEN attempts >= 1
                        THEN log || E'\n[thotex-worker] worker died mid-build; giving up after 2 attempts'
                        ELSE log END
         WHERE status IN ('PREPARING', 'RUNNING')",
    )
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

/// Claim the oldest QUEUED job, moving it to PREPARING atomically.
/// `FOR UPDATE SKIP LOCKED` keeps concurrent claimants from colliding
/// (relevant if a second worker is ever started).
async fn claim_job(pool: &PgPool) -> Result<Option<ClaimedJob>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // to_jsonb: `clean` arrives with migration 007.
    type Row = (Uuid, Uuid, String, String, bool, bool, String, Option<String>, Option<String>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, project_id, engine, root_file,
                COALESCE((to_jsonb(builds) ->> 'clean')::boolean, false),
                COALESCE((to_jsonb(builds) ->> 'draft')::boolean, false),
                COALESCE(to_jsonb(builds) ->> 'kind', 'pdf'),
                to_jsonb(builds) -> 'options' ->> 'source',
                to_jsonb(builds) -> 'options' ->> 'format'
         FROM builds
         WHERE status = 'QUEUED'
         ORDER BY created_at
         LIMIT 1
         FOR UPDATE SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?;

    match row {
        Some((id, project_id, engine, root_file, clean, draft, kind, source, format)) => {
            sqlx::query("UPDATE builds SET status = 'PREPARING', started_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            // An unknown kind (newer API than worker) compiles as a PDF.
            let kind = job::Kind::parse(&kind).unwrap_or(job::Kind::Pdf);
            Ok(Some(ClaimedJob {
                id,
                project_id,
                engine,
                root_file,
                clean,
                draft,
                kind,
                preview_source: source,
                svg: format.as_deref() == Some("svg"),
            }))
        }
        None => {
            tx.rollback().await?;
            Ok(None)
        }
    }
}

/// Build the pool from `DATABASE_URL`, falling back to the operator-managed
/// `/home/hatch/.config/thotex/pg.env` (mode 600, never committed).
/// (Same pattern as the API's `build_pool`.)
async fn build_pool() -> Result<PgPool, String> {
    let pool_options = PgPoolOptions::new()
        .max_connections(5)
        .min_connections(1)
        // No ping per acquire (a round trip each to a remote database); only
        // connections idle long enough to have been dropped are checked.
        .test_before_acquire(false)
        .before_acquire(|conn, meta| {
            Box::pin(async move {
                if meta.idle_for > Duration::from_secs(30) {
                    sqlx::Connection::ping(conn).await?;
                }
                Ok(true)
            })
        });

    if let Ok(url) = std::env::var("DATABASE_URL") {
        if !url.trim().is_empty() {
            return pool_options
                .connect(&url)
                .await
                .map_err(|e| format!("DATABASE_URL invalid: {e}"));
        }
    }

    let vars = read_env_file("/home/hatch/.config/thotex/pg.env")?;
    let get = |k: &str| {
        vars.get(k)
            .cloned()
            .ok_or_else(|| format!("pg.env missing {k}"))
    };
    let options = PgConnectOptions::new()
        .host(&get("PGHOST")?)
        .port(
            get("PGPORT")?
                .parse::<u16>()
                .map_err(|e| format!("bad PGPORT: {e}"))?,
        )
        .database(&get("PGDATABASE")?)
        .username(&get("PGUSER")?)
        .password(&get("PGPASSWORD")?);

    pool_options
        .connect_with(options)
        .await
        .map_err(|e| format!("database unreachable via pg.env: {e}"))
}

fn read_env_file(path: &str) -> Result<HashMap<String, String>, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut vars = HashMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            vars.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    Ok(vars)
}

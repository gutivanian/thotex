//! Artifact retention, run while the worker is idle (at most every
//! SWEEP_EVERY):
//!
//! 1. Per project, only the newest `projects.pdf_retention` PDFs are kept
//!    (owner setting; 0 = unlimited; DEFAULT_KEEP before migration 005);
//!    older builds lose their local file and CDN copy (the build row and its
//!    log stay, with `artifact_path`/`artifact_url` cleared).
//! 2. Builds uploaded before CDN copies became private still point at a
//!    public URL: that CDN copy is destroyed (the local file stays and the
//!    API keeps serving it after its access check).
//! 3. Local artifacts whose build no longer exists (project deleted) are
//!    removed together with their CDN copy.
//!
//! 4. Compile caches (`<work_root>/cache/<project_id>`) of deleted projects,
//!    and of projects not compiled for CACHE_IDLE, are removed.
//!
//! Each sweep handles at most SWEEP_BATCH items per step so it never holds
//! up queued compiles for long.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sqlx::PgPool;
use uuid::Uuid;

use crate::cloudinary::{self, CloudinaryConfig};
use crate::WorkerConfig;

pub const SWEEP_EVERY: Duration = Duration::from_secs(10 * 60);
const DEFAULT_KEEP: i32 = 20;
const SWEEP_BATCH: i64 = 50;
/// A project's compile cache is dropped after this long without a build.
const CACHE_IDLE: Duration = Duration::from_secs(3 * 24 * 3600);
/// How long diff and export builds (and their files) are kept.
const TOOL_KEEP: &str = "2 days";

pub async fn sweep(pool: &PgPool, config: &WorkerConfig) {
    let cdn = CloudinaryConfig::from_env();
    let mut pruned = 0usize;
    let mut privatized = 0usize;
    let mut orphans = 0usize;

    // 1. Builds beyond their project's retention (0 = keep everything).
    // to_jsonb: works before migration 005 adds the column.
    let old: Vec<(Uuid, Option<String>)> = match sqlx::query_as(
        "SELECT id, artifact_url FROM (
             SELECT b.id, b.artifact_url,
                    row_number() OVER (PARTITION BY b.project_id ORDER BY b.created_at DESC) AS n,
                    COALESCE((to_jsonb(p) ->> 'pdf_retention')::int, $1) AS keep
             FROM builds b JOIN projects p ON p.id = b.project_id
             WHERE b.status = 'SUCCEEDED'
               AND COALESCE(to_jsonb(b) ->> 'kind', 'pdf') = 'pdf'
               AND (b.artifact_path IS NOT NULL OR b.artifact_url IS NOT NULL)
         ) t WHERE keep > 0 AND n > keep LIMIT $2",
    )
    .bind(DEFAULT_KEEP)
    .bind(SWEEP_BATCH)
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!("gc: list old builds: {e}");
            return;
        }
    };
    for (id, url) in old {
        if !destroy_cdn_copy(cdn.as_ref(), id, url.as_deref()).await {
            continue;
        }
        remove_local(config, id).await;
        let res = sqlx::query(
            "UPDATE builds SET artifact_path = NULL, artifact_url = NULL WHERE id = $1",
        )
        .bind(id)
        .execute(pool)
        .await;
        match res {
            Ok(_) => pruned += 1,
            Err(e) => eprintln!("gc: clear artifact of {id}: {e}"),
        }
    }

    // 1b. Tool builds are short-lived: previews after an hour, diffs and
    // exports after TOOL_KEEP. Their rows go; step 3 removes the files.
    if let Err(e) = sqlx::query(
        "DELETE FROM builds WHERE id IN (
             SELECT id FROM builds
             WHERE COALESCE(to_jsonb(builds) ->> 'kind', 'pdf') <> 'pdf'
               AND status IN ('SUCCEEDED', 'FAILED', 'TIMED_OUT', 'CANCELLED')
               AND created_at < now() - CASE WHEN to_jsonb(builds) ->> 'kind' = 'preview'
                                             THEN interval '1 hour' ELSE $1::interval END
             LIMIT $2)",
    )
    .bind(TOOL_KEEP)
    .bind(SWEEP_BATCH * 4)
    .execute(pool)
    .await
    {
        eprintln!("gc: drop old tool builds: {e}");
    }

    // 2. Legacy public CDN copies (artifact_url is a URL, not a cdn: reference).
    let legacy: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, artifact_url FROM builds WHERE artifact_url LIKE 'https://%' LIMIT $1",
    )
    .bind(SWEEP_BATCH)
    .fetch_all(pool)
    .await
    .unwrap_or_else(|e| {
        eprintln!("gc: list legacy CDN copies: {e}");
        Vec::new()
    });
    for (id, url) in legacy {
        if !destroy_cdn_copy(cdn.as_ref(), id, Some(&url)).await {
            continue;
        }
        match sqlx::query("UPDATE builds SET artifact_url = NULL WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
        {
            Ok(_) => privatized += 1,
            Err(e) => eprintln!("gc: clear legacy url of {id}: {e}"),
        }
    }

    // 3. Local artifacts of builds that no longer exist.
    let mut dir_ids: Vec<Uuid> = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(&config.artifacts_root).await {
        while let Ok(Some(entry)) = rd.next_entry().await {
            if let Some(id) = entry.file_name().to_str().and_then(|n| Uuid::parse_str(n).ok()) {
                dir_ids.push(id);
            }
            if dir_ids.len() >= 1000 {
                break;
            }
        }
    }
    if !dir_ids.is_empty() {
        let missing: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT d.id FROM unnest($1::uuid[]) AS d(id)
             WHERE NOT EXISTS (SELECT 1 FROM builds b WHERE b.id = d.id)
             LIMIT $2",
        )
        .bind(&dir_ids)
        .bind(SWEEP_BATCH)
        .fetch_all(pool)
        .await
        .unwrap_or_else(|e| {
            eprintln!("gc: find orphaned artifacts: {e}");
            Vec::new()
        });
        for (id,) in missing {
            // The reference is gone with the row: try the possible copies.
            if let Some(cfg) = cdn.as_ref() {
                for kind in ["authenticated", "upload"] {
                    let _ = cloudinary::destroy(cfg, "image", kind, &public_id(id)).await;
                }
            }
            remove_local(config, id).await;
            orphans += 1;
        }
    }

    // 4. Compile caches: deleted projects, or idle for CACHE_IDLE.
    let caches = sweep_caches(pool, config).await;

    if pruned + privatized + orphans + caches > 0 {
        println!("gc: pruned {pruned} old PDFs, removed {privatized} public CDN copies, cleaned {orphans} orphaned artifacts, {caches} compile caches");
    }
}

fn public_id(build_id: Uuid) -> String {
    format!("thotex/{build_id}")
}

/// Destroy the CDN copy a build points at. True when there is nothing left
/// on the CDN (destroyed, never uploaded, or already gone).
async fn destroy_cdn_copy(cdn: Option<&CloudinaryConfig>, id: Uuid, stored: Option<&str>) -> bool {
    let Some(stored) = stored else {
        return true;
    };
    let Some(cfg) = cdn else {
        eprintln!("gc: build {id} has a CDN copy but CLOUDINARY_URL is not set; kept");
        return false;
    };
    // Private copies: cdn:<resource_type>:<public_id>. Legacy public copies
    // are delivery URLs: .../<resource_type>/upload/...
    let (resource_type, kind) = match stored.strip_prefix("cdn:") {
        Some(rest) => (rest.split(':').next().unwrap_or("image"), "authenticated"),
        None if stored.contains("/raw/upload/") => ("raw", "upload"),
        None => ("image", "upload"),
    };
    match cloudinary::destroy(cfg, resource_type, kind, &public_id(id)).await {
        Ok(()) => true,
        Err(e) => {
            eprintln!("gc: destroy CDN copy of {id}: {e}");
            false
        }
    }
}

async fn remove_local(config: &WorkerConfig, id: Uuid) {
    let dir: PathBuf = Path::new(&config.artifacts_root).join(id.to_string());
    if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            eprintln!("gc: remove {}: {e}", dir.display());
        }
    }
}

async fn sweep_caches(pool: &PgPool, config: &WorkerConfig) -> usize {
    let root = Path::new(&config.work_root).join("cache");
    let mut entries: Vec<(Uuid, PathBuf, bool)> = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(&root).await {
        while let Ok(Some(entry)) = rd.next_entry().await {
            let Some(id) = entry.file_name().to_str().and_then(|n| Uuid::parse_str(n).ok()) else {
                continue;
            };
            // The meta file is rewritten by every build of the project.
            let idle = tokio::fs::metadata(entry.path().join("cache.meta"))
                .await
                .and_then(|m| m.modified())
                .map_or(true, |t| t.elapsed().map_or(false, |age| age > CACHE_IDLE));
            entries.push((id, entry.path(), idle));
            if entries.len() >= 1000 {
                break;
            }
        }
    }
    if entries.is_empty() {
        return 0;
    }
    let ids: Vec<Uuid> = entries.iter().map(|(id, _, _)| *id).collect();
    let live: Vec<(Uuid,)> = match sqlx::query_as("SELECT id FROM projects WHERE id = ANY($1)")
        .bind(&ids)
        .fetch_all(pool)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!("gc: list projects for caches: {e}");
            return 0;
        }
    };
    let live: std::collections::HashSet<Uuid> = live.into_iter().map(|(id,)| id).collect();
    let mut removed = 0;
    for (id, path, idle) in entries {
        if idle || !live.contains(&id) {
            match tokio::fs::remove_dir_all(&path).await {
                Ok(()) => removed += 1,
                Err(e) => eprintln!("gc: remove cache {}: {e}", path.display()),
            }
        }
    }
    removed
}

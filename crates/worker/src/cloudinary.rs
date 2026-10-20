//! Cloudinary CDN upload for build artifacts (PDFs).
//!
//! After a successful compilation the worker uploads `output.pdf` to
//! Cloudinary and stores the returned `secure_url` in `builds.artifact_url`.
//! The local artifact copy is always kept as the fallback; a failed upload
//! never fails the build.
//!
//! Configuration: `CLOUDINARY_URL=cloudinary://<api_key>:<api_secret>@<cloud_name>`
//! (operator-managed file, mode 600 — never logged, never committed).
//! The upload goes through the standard `HTTPS_PROXY` env var when set.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sha1::{Digest, Sha1};

/// Parsed Cloudinary credentials. Secrets are never Debug-printed.
pub struct CloudinaryConfig {
    api_key: String,
    api_secret: String,
    cloud_name: String,
}

impl CloudinaryConfig {
    /// Parse `cloudinary://key:secret@cloud`. Returns None when unset/malformed.
    /// The secret is extracted without ever being logged.
    pub fn from_env() -> Option<Self> {
        let url = std::env::var("CLOUDINARY_URL").ok()?;
        let url = url.trim();
        let rest = url.strip_prefix("cloudinary://")?;
        let (creds, cloud_name) = rest.split_once('@')?;
        let (api_key, api_secret) = creds.split_once(':')?;
        if api_key.is_empty() || api_secret.is_empty() || cloud_name.is_empty() {
            return None;
        }
        Some(Self {
            api_key: api_key.to_string(),
            api_secret: api_secret.to_string(),
            cloud_name: cloud_name.to_string(),
        })
    }
}

/// Upload a PDF to Cloudinary as an `authenticated` (non-public) asset.
/// Returns the stored reference `cdn:<resource_type>:<public_id>`; the API
/// turns it into a short-lived signed download link after its access check.
///
/// Signature: SHA-1 hex of `public_id=<id>&timestamp=<ts>&type=authenticated<api_secret>`
/// (parameters sorted alphabetically, as Cloudinary requires).
pub async fn upload_pdf(
    config: &CloudinaryConfig,
    pdf_path: &Path,
    public_id: &str,
) -> Result<String, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("clock error: {e}"))?
        .as_secs()
        .to_string();

    // Signature over sorted params + secret. Secret stays in memory only.
    let to_sign = format!(
        "public_id={}&timestamp={}&type=authenticated{}",
        public_id, timestamp, config.api_secret
    );
    let mut hasher = Sha1::new();
    hasher.update(to_sign.as_bytes());
    let signature = hex::encode(hasher.finalize());

    let file_bytes = tokio::fs::read(pdf_path)
        .await
        .map_err(|e| format!("read pdf for upload: {e}"))?;
    let file_part = reqwest::multipart::Part::bytes(file_bytes)
        .file_name("output.pdf")
        .mime_str("application/pdf")
        .map_err(|e| format!("build multipart: {e}"))?;
    let form = reqwest::multipart::Form::new()
        .text("api_key", config.api_key.clone())
        .text("timestamp", timestamp)
        .text("signature", signature)
        .text("public_id", public_id.to_string())
        .text("type", "authenticated")
        .part("file", file_part);

    let endpoint = format!(
        "https://api.cloudinary.com/v1_1/{}/auto/upload",
        config.cloud_name
    );
    // 60s timeout: uploads must not hang the worker loop.
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let resp = client
        .post(&endpoint)
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("cloudinary upload request: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| format!("cloudinary read response: {e}"))?;
    if !status.is_success() {
        // Never include the body verbatim in errors at high log levels; it may
        // echo request details. Truncate defensively.
        let snippet: String = body.chars().take(200).collect();
        return Err(format!("cloudinary upload failed: {status} {snippet}"));
    }
    // The secure_url of an authenticated asset embeds a permanent signature,
    // so it is not stored; only the reference the API signs links for.
    extract_secure_url(&body).ok_or_else(|| "cloudinary response missing secure_url".to_string())?;
    let resource_type = extract_string(&body, "resource_type").unwrap_or_else(|| "image".to_string());
    Ok(format!("cdn:{resource_type}:{public_id}"))
}

/// Delete an asset. Ok when it was deleted or did not exist.
pub async fn destroy(
    config: &CloudinaryConfig,
    resource_type: &str,
    kind: &str,
    public_id: &str,
) -> Result<(), String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("clock error: {e}"))?
        .as_secs()
        .to_string();
    let to_sign = format!(
        "public_id={public_id}&timestamp={timestamp}&type={kind}{}",
        config.api_secret
    );
    let mut hasher = Sha1::new();
    hasher.update(to_sign.as_bytes());
    let signature = hex::encode(hasher.finalize());
    let form = reqwest::multipart::Form::new()
        .text("api_key", config.api_key.clone())
        .text("timestamp", timestamp)
        .text("signature", signature)
        .text("public_id", public_id.to_string())
        .text("type", kind.to_string());
    let endpoint = format!(
        "https://api.cloudinary.com/v1_1/{}/{resource_type}/destroy",
        config.cloud_name
    );
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let resp = client
        .post(&endpoint)
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("cloudinary destroy request: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    match extract_string(&body, "result").as_deref() {
        Some("ok") | Some("not found") if status.is_success() => Ok(()),
        _ => {
            let snippet: String = body.chars().take(200).collect();
            Err(format!("cloudinary destroy failed: {status} {snippet}"))
        }
    }
}

/// Extract a top-level `"key":"value"` string from the JSON response.
fn extract_string(body: &str, key: &str) -> Option<String> {
    let k = format!("\"{key}\"");
    let start = body.find(&k)?;
    let after_key = &body[start + k.len()..];
    let colon = after_key.find(':')?;
    let quoted = after_key[colon + 1..].trim_start().strip_prefix('"')?;
    let end = quoted.find('"')?;
    Some(quoted[..end].to_string())
}

/// Extract `"secure_url":"..."` from the JSON response without serde.
fn extract_secure_url(body: &str) -> Option<String> {
    let key = "\"secure_url\"";
    let start = body.find(key)?;
    let after_key = &body[start + key.len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    let quoted = after_colon.strip_prefix('"')?;
    let end = quoted.find('"')?;
    let url = &quoted[..end];
    if url.starts_with("https://") {
        Some(url.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_secure_url_ok() {
        let body = r#"{"public_id":"thotex/abc","secure_url":"https://res.cloudinary.com/cq2bmv02/auto/upload/v1/thotex/abc.pdf","bytes":123}"#;
        assert_eq!(
            extract_secure_url(body),
            Some("https://res.cloudinary.com/cq2bmv02/auto/upload/v1/thotex/abc.pdf".to_string())
        );
    }

    #[test]
    fn extract_secure_url_missing() {
        assert_eq!(extract_secure_url(r#"{"error":"bad"}"#), None);
    }

    #[test]
    fn extract_secure_url_rejects_non_https() {
        assert_eq!(
            extract_secure_url(r#"{"secure_url":"http://evil.example/x.pdf"}"#),
            None
        );
    }

    #[test]
    fn config_rejects_malformed() {
        // from_env reads the real env; test the parsing logic indirectly by
        // checking that garbage in the env var yields None.
        std::env::set_var("CLOUDINARY_URL", "not-a-cloudinary-url");
        assert!(CloudinaryConfig::from_env().is_none());
        std::env::set_var("CLOUDINARY_URL", "cloudinary://:@");
        assert!(CloudinaryConfig::from_env().is_none());
        std::env::remove_var("CLOUDINARY_URL");
    }
}

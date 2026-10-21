//! Short-lived, signed download links for private (authenticated) Cloudinary
//! assets. The worker stores `cdn:<resource_type>:<public_id>` in
//! `builds.artifact_url`; after the API's access check, `download_url` turns
//! it into Cloudinary's private download endpoint, valid for a few minutes.
//!
//! Configuration: `CLOUDINARY_URL=cloudinary://<api_key>:<api_secret>@<cloud_name>`.
//! The secret is never logged.

use std::time::{SystemTime, UNIX_EPOCH};

use sha1::{Digest, Sha1};

/// How long a download link stays valid.
const LINK_TTL_SECS: u64 = 300;

struct Credentials {
    api_key: String,
    api_secret: String,
    cloud_name: String,
}

fn credentials() -> Option<Credentials> {
    let url = std::env::var("CLOUDINARY_URL").ok()?;
    let rest = url.trim().strip_prefix("cloudinary://")?;
    let (creds, cloud_name) = rest.split_once('@')?;
    let (api_key, api_secret) = creds.split_once(':')?;
    if api_key.is_empty() || api_secret.is_empty() || cloud_name.is_empty() {
        return None;
    }
    Some(Credentials {
        api_key: api_key.to_string(),
        api_secret: api_secret.to_string(),
        cloud_name: cloud_name.to_string(),
    })
}

/// Parse a stored `cdn:<resource_type>:<public_id>` reference.
pub fn parse_reference(stored: &str) -> Option<(&str, &str)> {
    let rest = stored.strip_prefix("cdn:")?;
    let (resource_type, public_id) = rest.split_once(':')?;
    let safe = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/'))
    };
    (safe(resource_type) && safe(public_id)).then_some((resource_type, public_id))
}

/// Signed private-download URL for a stored reference, or None when the
/// reference is malformed or Cloudinary is not configured.
pub fn download_url(stored: &str) -> Option<String> {
    let (resource_type, public_id) = parse_reference(stored)?;
    let creds = credentials()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let expires_at = now + LINK_TTL_SECS;
    // Signed parameters, sorted alphabetically, then the secret.
    let to_sign = format!(
        "expires_at={expires_at}&format=pdf&public_id={public_id}&timestamp={now}&type=authenticated{}",
        creds.api_secret
    );
    let signature = hex::encode(Sha1::digest(to_sign.as_bytes()));
    Some(format!(
        "https://api.cloudinary.com/v1_1/{}/{resource_type}/download?api_key={}&expires_at={expires_at}&format=pdf&public_id={}&signature={signature}&timestamp={now}&type=authenticated",
        creds.cloud_name,
        creds.api_key,
        percent_encode(public_id)
    ))
}

/// Percent-encode everything except RFC 3986 unreserved characters.
pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_references() {
        assert_eq!(
            parse_reference("cdn:image:thotex/1b2c-3d"),
            Some(("image", "thotex/1b2c-3d"))
        );
        assert_eq!(parse_reference("https://res.cloudinary.com/x.pdf"), None);
        assert_eq!(parse_reference("cdn:image:../etc?x=1"), None);
    }

    #[test]
    fn encodes_public_id() {
        assert_eq!(percent_encode("thotex/ab-c"), "thotex%2Fab-c");
    }
}

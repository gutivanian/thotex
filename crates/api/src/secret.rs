//! Encryption of secrets kept for users (their Anthropic API key).
//!
//! AES-256-GCM with a server key that never sits in the database:
//! `THOTEX_SECRET_KEY` (64 hex characters), or else the file
//! `THOTEX_SECRET_FILE` (default `<THOTEX_GIT_ROOT>/.secret.key`), created
//! with a random key (mode 600) on first use. A database dump alone does not
//! reveal the secrets. Each ciphertext is bound to its owner (associated
//! data), so it cannot be moved to another user's row.

use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};

fn key_file() -> PathBuf {
    std::env::var("THOTEX_SECRET_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| crate::git::git_root().join(".secret.key"))
}

fn parse_hex_key(s: &str) -> Result<[u8; 32], String> {
    let bytes = hex::decode(s.trim()).map_err(|_| "secret key is not hex".to_string())?;
    bytes.try_into().map_err(|_| "secret key must be 32 bytes (64 hex characters)".to_string())
}

fn load_key() -> Result<[u8; 32], String> {
    if let Ok(k) = std::env::var("THOTEX_SECRET_KEY") {
        if !k.trim().is_empty() {
            return parse_hex_key(&k);
        }
    }
    let path = key_file();
    match std::fs::read_to_string(&path) {
        Ok(s) => parse_hex_key(&s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut key = [0u8; 32];
            SystemRandom::new().fill(&mut key).map_err(|_| "no randomness".to_string())?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            let mut f = {
                use std::os::unix::fs::OpenOptionsExt;
                std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)
            };
            match &mut f {
                Ok(f) => {
                    f.write_all(hex::encode(key).as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
                    Ok(key)
                }
                // Another process created it first: use theirs.
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => parse_hex_key(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?),
                Err(e) => Err(format!("{}: {e}", path.display())),
            }
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn key() -> Result<&'static LessSafeKey, String> {
    static KEY: OnceLock<Result<LessSafeKey, String>> = OnceLock::new();
    KEY.get_or_init(|| {
        let raw = load_key()?;
        UnboundKey::new(&AES_256_GCM, &raw).map(LessSafeKey::new).map_err(|_| "bad secret key".to_string())
    })
    .as_ref()
    .map_err(|e| e.clone())
}

/// nonce ‖ ciphertext ‖ tag.
pub fn seal(plain: &[u8], owner: &[u8]) -> Result<Vec<u8>, String> {
    let key = key()?;
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).map_err(|_| "no randomness".to_string())?;
    let mut data = plain.to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(owner), &mut data)
        .map_err(|_| "encryption failed".to_string())?;
    let mut out = nonce.to_vec();
    out.extend_from_slice(&data);
    Ok(out)
}

/// None when the data is damaged, belongs to someone else or the server key changed.
pub fn open(sealed: &[u8], owner: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < NONCE_LEN {
        return None;
    }
    let key = key().ok()?;
    let (nonce, data) = sealed.split_at(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let mut buf = data.to_vec();
    key.open_in_place(nonce, Aad::from(owner), &mut buf).ok().map(|p| p.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_binding() {
        std::env::set_var("THOTEX_SECRET_KEY", "11".repeat(32));
        let s = seal(b"sk-ant-test", b"alice").unwrap();
        assert_eq!(open(&s, b"alice").as_deref(), Some(&b"sk-ant-test"[..]));
        assert!(open(&s, b"bob").is_none());
        let mut bad = s.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open(&bad, b"alice").is_none());
    }
}

//! Shared, dependency-free helpers used by both the API and the worker.
//!
//! The path validator is security logic: it MUST stay identical everywhere a
//! client-supplied relative path touches the filesystem or the database, so it
//! lives here instead of being duplicated.

/// Maximum accepted length of a client-supplied path, in bytes.
pub const MAX_PATH_LEN: usize = 512;

/// A rejected client-supplied path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidPath {
    /// Short machine-readable reason, e.g. "absolute", "dot_segment".
    pub reason: &'static str,
}

impl std::fmt::Display for InvalidPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid path ({})", self.reason)
    }
}

impl std::error::Error for InvalidPath {}

/// Validate a client-supplied relative file path and return its normalized form.
///
/// Rules:
/// - relative only: no leading `/` (absolute paths rejected);
/// - `.` and `..` segments are rejected (not resolved — a `..` anywhere is an
///   attack, never a typo);
/// - backslashes are rejected outright (never treated as separators);
/// - NUL bytes and other ASCII control characters are rejected;
/// - redundant slashes are collapsed (`a//b` -> `a/b`);
/// - empty paths and paths longer than [`MAX_PATH_LEN`] bytes are rejected.
///
/// The normalized result is safe to join onto a per-project/per-job root
/// directory. Callers SHOULD still verify the joined path stays inside the
/// root (defense in depth).
pub fn validate_relative_path(raw: &str) -> Result<String, InvalidPath> {
    let reject = |reason: &'static str| InvalidPath { reason };

    if raw.is_empty() {
        return Err(reject("empty"));
    }
    if raw.len() > MAX_PATH_LEN {
        return Err(reject("too_long"));
    }
    if raw.contains('\0') {
        return Err(reject("null_byte"));
    }
    if raw.contains('\\') {
        return Err(reject("backslash"));
    }
    if raw.starts_with('/') {
        return Err(reject("absolute"));
    }

    let mut parts: Vec<&str> = Vec::new();
    for segment in raw.split('/') {
        if segment.is_empty() {
            continue; // collapse redundant slashes
        }
        if segment == "." || segment == ".." {
            return Err(reject("dot_segment"));
        }
        if segment.chars().any(|c| c.is_control()) {
            return Err(reject("control_char"));
        }
        parts.push(segment);
    }
    if parts.is_empty() {
        return Err(reject("empty"));
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_normal_paths() {
        assert_eq!(validate_relative_path("main.tex").unwrap(), "main.tex");
        assert_eq!(
            validate_relative_path("chapters/intro.tex").unwrap(),
            "chapters/intro.tex"
        );
    }

    #[test]
    fn normalizes_redundant_slashes() {
        assert_eq!(validate_relative_path("a//b///c.tex").unwrap(), "a/b/c.tex");
        assert_eq!(validate_relative_path("a/b/").unwrap(), "a/b");
    }

    #[test]
    fn rejects_traversal_and_absolute() {
        assert!(validate_relative_path("../evil.tex").is_err());
        assert!(validate_relative_path("a/../../evil.tex").is_err());
        assert!(validate_relative_path("..").is_err());
        assert!(validate_relative_path("/etc/passwd").is_err());
        assert!(validate_relative_path("/").is_err());
    }

    #[test]
    fn rejects_dot_segments() {
        // "." is rejected rather than resolved: callers never need it.
        assert!(validate_relative_path("./main.tex").is_err());
        assert!(validate_relative_path("a/./b.tex").is_err());
        assert!(validate_relative_path(".").is_err());
    }

    #[test]
    fn rejects_backslash_and_controls() {
        assert!(validate_relative_path("a\\b.tex").is_err());
        assert!(validate_relative_path("a\0b.tex").is_err());
        assert!(validate_relative_path("a\u{7}b.tex").is_err());
    }

    #[test]
    fn rejects_empty_and_too_long() {
        assert!(validate_relative_path("").is_err());
        assert!(validate_relative_path("///").is_err());
        let long = "a".repeat(MAX_PATH_LEN + 1);
        assert!(validate_relative_path(&long).is_err());
    }

    #[test]
    fn allows_unicode_filenames() {
        assert_eq!(
            validate_relative_path("bab/pendahuluan.tex").unwrap(),
            "bab/pendahuluan.tex"
        );
    }
}

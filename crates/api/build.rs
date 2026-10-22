//! Records the commit the API is built from, served by /health as `build`.

fn main() {
    // Container builds have no .git: the commit comes in as THOTEX_BUILD_SHA.
    println!("cargo:rerun-if-env-changed=THOTEX_BUILD_SHA");
    if let Some(sha) = std::env::var("THOTEX_BUILD_SHA").ok().filter(|s| !s.trim().is_empty()) {
        println!("cargo:rustc-env=THOTEX_BUILD={}", sha.trim());
        return;
    }
    let sha = std::process::Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=THOTEX_BUILD={sha}");
    // Rebuild when HEAD moves (a new commit or a checkout).
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs/heads");
}

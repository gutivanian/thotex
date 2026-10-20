//! Per-job filesystem sandbox for the TeX tools, using bubblewrap (`bwrap`).
//!
//! Inside the sandbox a tool sees only: the system directories needed to run
//! (`/usr`, `/bin`, `/lib*`, font and TeX config), the TeX Live tree
//! (read-only), a private `/tmp`, and its own job directory (read-write).
//! Host files, the application tree, other jobs and stored artifacts are not
//! visible; every namespace is unshared (the network one too, unless the host
//! refuses it — see `share_net`).
//! `/proc` is not mounted (the dev VM does not allow it, and TeX does not need it).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Sandbox {
    bwrap: PathBuf,
    /// Read-only paths made visible inside the sandbox (besides the job dir).
    ro_paths: Vec<PathBuf>,
    /// Keep the host network namespace: some hosts refuse to configure the
    /// loopback device of a new one (RTM_NEWADDR: Operation not permitted).
    pub share_net: bool,
    /// The worker runs as root: bwrap needs no user namespace (hosts may
    /// forbid those) and the privilege drop happens inside the sandbox.
    pub rootful: bool,
}

impl Sandbox {
    /// Find bwrap (`THOTEX_BWRAP` first) and collect the read-only mounts.
    /// `tex_tree` is a TeX Live root outside /usr (e.g. /home/hatch/texlive).
    pub fn locate(tex_tree: Option<&Path>) -> Result<Self, String> {
        let bwrap = std::env::var_os("THOTEX_BWRAP")
            .map(PathBuf::from)
            .into_iter()
            .chain(
                ["/home/hatch/bin/bwrap", "/usr/bin/bwrap", "/usr/local/bin/bwrap"]
                    .iter()
                    .map(PathBuf::from),
            )
            .find(|p| p.is_file())
            .ok_or_else(|| "bwrap not found".to_string())?;
        let mut ro_paths: Vec<PathBuf> = [
            "/usr",
            "/bin",
            "/sbin",
            "/lib",
            "/lib32",
            "/lib64",
            "/etc/fonts",
            "/etc/texmf",
            "/etc/ld.so.cache",
            "/var/lib/texmf",
        ]
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.symlink_metadata().is_ok())
        .collect();
        if let Some(tree) = tex_tree {
            ro_paths.push(tree.to_path_buf());
        }
        Ok(Self {
            bwrap,
            ro_paths,
            share_net: false,
            // SAFETY: geteuid has no preconditions and cannot fail.
            rootful: unsafe { libc::geteuid() } == 0,
        })
    }

    pub fn bwrap_path(&self) -> &Path {
        &self.bwrap
    }

    /// `bwrap <options> --`; the tool and its arguments follow.
    pub fn prefix(&self, job_dir: &Path, cwd: &Path) -> Vec<OsString> {
        let mut a: Vec<OsString> = vec![self.bwrap.clone().into_os_string()];
        let namespaces: &[&str] = match (self.rootful, self.share_net) {
            // As root: no user namespace (setpriv inside drops to the
            // compiler user, whose uid must stay the real one).
            (true, false) => &["--unshare-ipc", "--unshare-pid", "--unshare-net", "--unshare-uts", "--unshare-cgroup-try"],
            (true, true) => &["--unshare-ipc", "--unshare-pid", "--unshare-uts", "--unshare-cgroup-try"],
            (false, false) => &["--unshare-all"],
            (false, true) => &["--unshare-all", "--share-net"],
        };
        for opt in namespaces.iter().chain(["--die-with-parent", "--new-session"].iter()) {
            a.push(OsString::from(*opt));
        }
        for p in &self.ro_paths {
            match std::fs::read_link(p) {
                // Merged-/usr systems: /bin -> usr/bin etc. stay symlinks.
                Ok(target) => {
                    a.push("--symlink".into());
                    a.push(target.into_os_string());
                    a.push(p.clone().into_os_string());
                }
                Err(_) => {
                    a.push("--ro-bind".into());
                    a.push(p.clone().into_os_string());
                    a.push(p.clone().into_os_string());
                }
            }
        }
        for dev in ["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"] {
            a.push("--dev-bind-try".into());
            a.push(dev.into());
            a.push(dev.into());
        }
        a.push("--tmpfs".into());
        a.push("/tmp".into());
        a.push("--bind".into());
        a.push(job_dir.as_os_str().to_owned());
        a.push(job_dir.as_os_str().to_owned());
        a.push("--chdir".into());
        a.push(cwd.as_os_str().to_owned());
        a.push("--".into());
        a
    }
}

/// TeX Live root outside /usr that holds the distribution and texmf-local:
/// `<root>/<year>/bin/<arch>/xelatex` -> `<root>`. None for system TeX (/usr).
pub fn tex_tree_for(xelatex: &str) -> Option<PathBuf> {
    let p = Path::new(xelatex);
    if p.starts_with("/usr") {
        return None;
    }
    p.ancestors().nth(4).map(Path::to_path_buf)
}

/// TeX Live's fontconfig file, so fontspec finds the distribution's fonts by
/// name (`THOTEX_FONTCONFIG_FILE` overrides).
pub fn fontconfig_file_for(xelatex: &str) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("THOTEX_FONTCONFIG_FILE") {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    let year_dir = Path::new(xelatex).ancestors().nth(3)?;
    let conf = year_dir.join("texmf-var/fonts/conf/texlive-fontconfig.conf");
    conf.is_file().then_some(conf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tex_tree_of_user_install() {
        assert_eq!(
            tex_tree_for("/home/hatch/texlive/2026/bin/x86_64-linux/xelatex"),
            Some(PathBuf::from("/home/hatch/texlive"))
        );
        assert_eq!(tex_tree_for("/usr/bin/xelatex"), None);
    }
}

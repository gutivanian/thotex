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
        // Parent directories of the mounts: created explicitly world-
        // traversable, or bwrap makes them with the worker's umask and the
        // dropped compiler user cannot reach the TeX tree or its job dir.
        for dir in self.parent_dirs(job_dir) {
            a.push("--perms".into());
            a.push("0755".into());
            a.push("--dir".into());
            a.push(dir.into_os_string());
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
        // /dev too: made with the worker's umask, the compiler user could not
        // reach /dev/null (tools such as make4ht redirect to it).
        a.push("--perms".into());
        a.push("0755".into());
        a.push("--dir".into());
        a.push("/dev".into());
        for dev in ["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"] {
            a.push("--dev-bind-try".into());
            a.push(dev.into());
            a.push(dev.into());
        }
        a.push("--perms".into());
        a.push("1777".into());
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

    /// Ancestors of the bind targets (not `/`, not mounts themselves),
    /// parents before children.
    fn parent_dirs(&self, job_dir: &Path) -> Vec<PathBuf> {
        let targets: Vec<&Path> = self
            .ro_paths
            .iter()
            .map(PathBuf::as_path)
            .chain(std::iter::once(job_dir))
            .collect();
        let mut dirs = std::collections::BTreeSet::new();
        for t in &targets {
            for anc in t.ancestors().skip(1) {
                if anc.parent().is_some() && !targets.contains(&anc) {
                    dirs.insert(anc.to_path_buf());
                }
            }
        }
        dirs.into_iter().collect()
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

    #[test]
    fn parent_dirs_before_children() {
        let sb = Sandbox {
            bwrap: PathBuf::from("/usr/bin/bwrap"),
            ro_paths: vec![PathBuf::from("/usr"), PathBuf::from("/home/hatch/texlive")],
            share_net: false,
            rootful: true,
        };
        assert_eq!(
            sb.parent_dirs(Path::new("/home/hatch/workspace/jobs/1")),
            ["/home", "/home/hatch", "/home/hatch/workspace", "/home/hatch/workspace/jobs"]
                .map(PathBuf::from)
                .to_vec()
        );
    }
}

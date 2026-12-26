//! Reads the few facts needed to recognise a repository, without running git.

use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repo {
    /// Normalised as `host/owner/name`; credentials are never kept.
    pub remote: Option<String>,
    pub head: Option<String>,
}

fn small(path: &Path) -> Option<String> {
    let mut s = String::new();
    fs::File::open(path).ok()?.take(4 << 20).read_to_string(&mut s).ok()?;
    Some(s)
}

pub fn is_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn normalize_remote(url: &str) -> Option<String> {
    let url = url.trim();
    let (host, path) = if let Some((_, rest)) = url.split_once("://") {
        rest.split_once('/')?
    } else {
        // scp-like syntax; a one-letter host is a Windows drive.
        let (h, p) = url.split_once(':')?;
        if h.len() < 2 || h.contains(['/', '\\']) {
            return None;
        }
        (h, p)
    };
    let host = host.rsplit('@').next()?.split(':').next()?;
    let path = path.trim_matches('/').trim_end_matches(".git");
    (!host.is_empty() && !path.is_empty()).then(|| format!("{host}/{path}").to_lowercase())
}

pub fn read(dir: &Path) -> Option<Repo> {
    let git = dir.join(".git");
    let head = small(&git.join("HEAD"))?;
    let head = head.trim();
    let head = match head.strip_prefix("ref: ") {
        None => Some(head.to_string()),
        Some(r) => small(&git.join(r)).map(|s| s.trim().to_string()).or_else(|| {
            let packed = small(&git.join("packed-refs"))?;
            packed.lines().find_map(|l| l.strip_suffix(r)?.strip_suffix(' ').map(str::to_string))
        }),
    }
    .filter(|h| is_sha(h));
    let mut remotes = vec![];
    let mut section = "";
    let config = small(&git.join("config")).unwrap_or_default();
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if section.starts_with("[remote ") {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "url" {
                    remotes.push((section == "[remote \"origin\"]", v));
                }
            }
        }
    }
    remotes.sort_by_key(|(origin, _)| !origin);
    let remote = remotes.first().and_then(|(_, u)| normalize_remote(u));
    Some(Repo { remote, head })
}

/// Whether the repository is known to contain a commit. `false` only means "not proven".
pub fn has_commit(dir: &Path, sha: &str) -> bool {
    if !is_sha(sha) {
        return false;
    }
    let git = dir.join(".git");
    read(dir).is_some_and(|r| r.head.as_deref() == Some(sha))
        || git.join("objects").join(&sha[..2]).join(&sha[2..]).is_file()
        || small(&git.join("logs/HEAD")).is_some_and(|l| l.contains(sha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remotes_are_normalised_without_credentials() {
        let want = Some("github.com/a/b".to_string());
        for u in [
            "https://github.com/A/b.git",
            "https://user:tok@github.com/a/b",
            "git@github.com:a/b.git",
            "ssh://git@github.com:22/a/b.git",
        ] {
            assert_eq!(normalize_remote(u), want, "{u}");
        }
        assert_eq!(normalize_remote(r"C:\repos\b"), None);
        assert_eq!(normalize_remote("../b"), None);
    }

    #[test]
    fn reads_head_through_packed_refs() {
        let t = tempfile::tempdir().unwrap();
        let g = t.path().join(".git");
        fs::create_dir(&g).unwrap();
        let sha = "a".repeat(40);
        fs::write(g.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(g.join("packed-refs"), format!("# x\n{sha} refs/heads/main\n")).unwrap();
        fs::write(
            g.join("config"),
            "[remote \"up\"]\n url = x@h.com:u/r\n[remote \"origin\"]\n\turl = https://h.com/o/r\n",
        )
        .unwrap();
        let r = read(t.path()).unwrap();
        assert_eq!((r.remote.as_deref(), r.head.as_deref()), (Some("h.com/o/r"), Some(sha.as_str())));
        assert!(has_commit(t.path(), &sha));
        assert!(!has_commit(t.path(), &"b".repeat(40)));
    }
}

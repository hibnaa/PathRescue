//! A report that can be pasted into a public issue. It is assembled from counts and codes; every
//! free-text field is scrubbed as a second line of defence.

use crate::analysis::{Analysis, Rescue, Status};
use crate::error::Result;
use crate::platform;
use crate::settings::Settings;
use crate::store::Store;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Replaces everything that looks like a path, address or long identifier.
pub fn mask(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((i, skip)) = find_sensitive(rest) {
        out.push_str(&rest[..i]);
        out.push_str("<hidden>");
        rest = &rest[i + skip..];
    }
    out + rest
}

fn find_sensitive(s: &str) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    // Paths may contain spaces, so hide up to a delimiter that cannot be part of a path.
    let to_delimiter = |i: usize| {
        let body = &s[i..];
        let skip = if b.get(i + 1) == Some(&b':') { 2 } else { 0 };
        body[skip..].find(['"', '\n', '|', '<', '>', ';', ':']).map_or(body.len(), |e| e + skip)
    };
    for (i, c) in s.char_indices() {
        let drive = c.is_ascii_alphabetic()
            && b.get(i + 1) == Some(&b':')
            && matches!(b.get(i + 2), Some(b'\\' | b'/'))
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric());
        if drive || s[i..].starts_with(r"\\") {
            return Some((i, to_delimiter(i)));
        }
        if s[i..].starts_with("file://") {
            return Some((i, s[i..].find(['"', ' ', '\n']).unwrap_or(s.len() - i)));
        }
        if c == '@' && i > 0 {
            let start = s[..i].rfind([' ', '"', '<', '(', '\n']).map_or(0, |p| p + 1);
            let len = s[start..].find([' ', '"', '>', ')', '\n']).unwrap_or(s.len() - start);
            return Some((start, len));
        }
    }
    None
}

pub fn report(rescue: &Rescue, store: &Store, settings: &Settings, last: Option<&Analysis>) -> Result<Value> {
    let (adapters, manifest_problems) = rescue.adapter_status(settings);
    let stats = store.index_stats()?;
    let mut states: BTreeMap<String, usize> = BTreeMap::new();
    for r in rescue.engine().history()? {
        *states.entry(format!("{:?}", r.state)).or_default() += 1;
    }
    let volumes: Vec<Value> = platform::volumes()
        .iter()
        .map(|v| {
            json!({"file_system": v.file_system, "persistent_ids": v.persistent_ids,
                   "journal_readable": platform::journal_position(&v.root).is_ok()})
        })
        .collect();
    let analysis = last.map(|a| {
        let mut levels: BTreeMap<String, usize> = BTreeMap::new();
        for i in a.issues.iter().filter(|i| i.status == Status::Broken) {
            let l = i.matches.candidates.first().map_or("None".into(), |c| format!("{:?}", c.level));
            *levels.entry(l).or_default() += 1;
        }
        json!({
            "best_match_levels": levels,
            "adapters": a.adapters.iter().map(|x| json!({
                "id": x.id, "references": x.references, "broken": x.broken,
                "problems": x.problems.iter().map(|p| json!({"code": p.code, "message": mask(&p.message)})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    });
    Ok(json!({
        "pathrescue": env!("CARGO_PKG_VERSION"),
        "os": os_version(),
        "volumes": volumes,
        "index": {"roots": stats.roots.len(), "entries": stats.entries, "moves": stats.moves, "database_bytes": stats.db_bytes},
        "settings": {"watch": settings.watch, "check_network": settings.check_network, "edit_config_files": settings.edit_config_files},
        // Names of user-supplied manifests could be personal; only count them.
        "adapters": adapters.iter().filter(|a| a.info.builtin).map(|a| json!({
            "id": a.info.id, "enabled": a.enabled, "detected": a.detection.installed, "version": a.detection.version,
        })).collect::<Vec<_>>(),
        "custom_adapters": adapters.iter().filter(|a| !a.info.builtin).count(),
        "manifest_errors": manifest_problems.iter().map(|p| mask(&p.message)).collect::<Vec<_>>(),
        "repairs": states,
        "last_check": analysis,
    }))
}

fn os_version() -> String {
    // `ver` prints e.g. "Microsoft Windows [Version 10.0.26300.1]".
    if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let out = c.args(["/d", "/c", "ver"]).output().map(|o| o.stdout).unwrap_or_default();
        let s = String::from_utf8_lossy(&out);
        let v: String = s.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| *c != ']').collect();
        return format!("Windows {v}");
    }
    std::env::consts::OS.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn hides_paths_and_addresses() {
        for (s, want) in [
            (r"C:\Users\Ayşe Yılmaz\x.json: access denied", "<hidden>: access denied"),
            (r#"bad "D:/a b/c" here"#, r#"bad "<hidden>" here"#),
            (r"\\nas\share\x is offline", "<hidden>"),
            ("see file:///c%3A/Users/a now", "see <hidden> now"),
            ("from a.b@example.com ok", "from <hidden> ok"),
            ("invalid JSON at byte 12: x", "invalid JSON at byte 12: x"),
        ] {
            assert_eq!(mask(s), want);
        }
    }

    proptest! {
        #[test]
        fn user_name_never_survives(tail in "[a-z ğ.]{0,12}", pre in "[a-z ]{0,8}") {
            let m = mask(&format!("{pre} C:\\Users\\SECRETNAME\\{tail}: error"));
            prop_assert!(!m.contains("SECRETNAME"));
        }
    }
}

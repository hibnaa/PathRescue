//! Lexical path handling. Nothing in this module touches the file system.

use std::path::{Path, PathBuf};

/// How an application wrote a path, so that a replacement can be written the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub uri: bool,
    /// `file:///c%3A/` as written by VS Code, as opposed to `file:///c:/`.
    uri_encoded_colon: bool,
    verbatim: bool,
    forward: bool,
    lower_drive: bool,
    trailing: bool,
    /// `C:\\\\a\\\\b`: an escaped form that some programs keep in INI files. Written with single
    /// backslashes, `C:\\new` would be read back with a line break in it.
    doubled: bool,
}

/// An absolute path recognised in application data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub path: PathBuf,
    pub shape: Shape,
}

fn is_drive(b: &[u8]) -> bool {
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

/// Recognises values that are, in their entirety, an absolute Windows path or a local `file:` URI.
/// Anything else (command lines, prose, globs, URLs) is rejected on purpose.
pub fn parse(value: &str) -> Option<Parsed> {
    if value.len() > 32_000 || value.chars().any(|c| c.is_control()) {
        return None;
    }
    let mut shape = Shape {
        uri: false,
        uri_encoded_colon: false,
        verbatim: false,
        forward: false,
        lower_drive: false,
        trailing: false,
        doubled: false,
    };
    let mut s = value.to_string();
    if let Some(rest) = value.strip_prefix("file://") {
        shape.uri = true;
        let decoded = percent_decode(rest)?;
        if let Some(local) = decoded.strip_prefix('/') {
            if !is_drive(local.as_bytes()) {
                return None;
            }
            shape.uri_encoded_colon = rest.get(2..5).is_some_and(|c| c.eq_ignore_ascii_case("%3a"));
            s = local.to_string();
        } else {
            s = format!("//{decoded}");
        }
    } else if let Some(rest) = value.strip_prefix(r"\\?\") {
        shape.verbatim = true;
        s = match rest.strip_prefix(r"UNC\") {
            Some(unc) => format!(r"\\{unc}"),
            None => rest.to_string(),
        };
    }
    let b = s.as_bytes();
    let unc = (s.starts_with(r"\\") || (shape.uri && s.starts_with("//")))
        && s[2..].split(['\\', '/']).filter(|p| !p.is_empty()).count() >= 2
        && !s[2..].starts_with(['.', '?', '\\', '/']);
    if !unc && !is_drive(b) {
        return None;
    }
    if s[2..].contains(['<', '>', '"', '|', '?', '*', ':']) {
        return None;
    }
    shape.lower_drive = !unc && b[0].is_ascii_lowercase();
    shape.forward = !shape.uri && s.contains('/') && !s.contains('\\');
    shape.doubled = !unc && s.contains('\\') && !s.contains('/') && !s.replace(r"\\", "").contains('\\');
    shape.trailing = s.len() > 3 + shape.doubled as usize && s.ends_with(['\\', '/']);
    Some(Parsed { path: normalize(&s), shape })
}

/// Canonical spelling used internally: backslashes, upper-case drive, no `.`/`..`, no trailing slash.
pub fn normalize(s: &str) -> PathBuf {
    let s = s.replace('/', "\\");
    let (root, rest) = if let Some(unc) = s.strip_prefix(r"\\") {
        let mut it = unc.splitn(3, '\\');
        let (host, share) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
        (format!(r"\\{host}\{share}\"), it.next().unwrap_or("").to_string())
    } else if s.as_bytes().get(1) == Some(&b':') {
        (format!("{}:\\", s[..1].to_ascii_uppercase()), s[2..].to_string())
    } else {
        (String::new(), s.clone())
    };
    let mut parts: Vec<&str> = vec![];
    for p in rest.split('\\') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    PathBuf::from(root + &parts.join("\\"))
}

/// Writes `path` in the spelling described by `shape`.
pub fn format(path: &Path, shape: &Shape) -> String {
    let mut s = path.to_string_lossy().into_owned();
    if shape.lower_drive && s.as_bytes().get(1) == Some(&b':') {
        s = s[..1].to_ascii_lowercase() + &s[1..];
    }
    if shape.trailing && !s.ends_with('\\') {
        s.push('\\');
    }
    if shape.uri {
        let fwd = s.replace('\\', "/");
        let (lead, body) = match fwd.strip_prefix("//") {
            Some(unc) => ("file://", unc),
            None => ("file:///", fwd.as_str()),
        };
        return format!("{lead}{}", percent_encode(body, shape.uri_encoded_colon));
    }
    if shape.verbatim {
        return match s.strip_prefix(r"\\") {
            Some(unc) => format!(r"\\?\UNC\{unc}"),
            None => format!(r"\\?\{s}"),
        };
    }
    if shape.forward {
        s = s.replace('\\', "/");
    }
    if shape.doubled {
        s = s.replace('\\', r"\\");
    }
    s
}

/// Case-insensitive comparison key, close to what NTFS does for common scripts.
pub fn key(path: &Path) -> String {
    fold(&path.to_string_lossy())
}

/// Per-character simple case folding. `İ`/`ı` stay distinct from `i`, as on NTFS.
pub fn fold(s: &str) -> String {
    s.chars()
        .map(|c| {
            let mut u = c.to_uppercase();
            match (u.next(), u.next()) {
                // NTFS only maps characters with a one-to-one upper-case form; dotless ı is not
                // mapped to I by its upcase table.
                (Some(x), None) if c != 'ı' && c != 'ſ' => x,
                _ => c,
            }
        })
        .collect()
}

/// Returns the remainder if `path` equals or lies below `base`.
pub fn strip<'a>(path: &'a Path, base: &Path) -> Option<&'a str> {
    let p = path.to_str()?;
    let b = base.to_str()?.trim_end_matches('\\');
    let (kp, kb) = (fold(p), fold(b));
    let rest = kp.strip_prefix(&kb)?;
    if rest.is_empty() {
        return Some("");
    }
    if !rest.starts_with('\\') {
        return None;
    }
    // Folding is one char to one char, so character counts line up even when byte lengths differ.
    let skip = b.chars().count() + 1;
    Some(p.char_indices().nth(skip).map_or("", |(i, _)| &p[i..]))
}

pub fn join(base: &Path, rest: &str) -> PathBuf {
    if rest.is_empty() {
        base.to_path_buf()
    } else {
        base.join(rest)
    }
}

pub fn is_unc(path: &Path) -> bool {
    path.to_string_lossy().starts_with(r"\\")
}

/// `C:\` or `\\host\share\`.
pub fn root(path: &Path) -> PathBuf {
    path.ancestors().last().unwrap_or(path).to_path_buf()
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Same reserved set as VS Code's `URI.toString()`: everything except unreserved and `/`.
fn percent_encode(s: &str, colon: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(b as char),
            b':' if !colon => out.push(':'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Replaces `old` by `new` if `value` is a path equal to or below `old`, keeping its spelling.
pub fn rebase(value: &str, old: &Path, new: &Path) -> Option<String> {
    let p = parse(value)?;
    let rest = strip(&p.path, old)?;
    Some(format(&join(new, rest), &p.shape))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn rejects_things_that_are_not_paths() {
        for s in [
            "",
            "c",
            "C:",
            "hello C:\\x",
            "https://a/b",
            "C:\\a|b",
            "C:\\*.txt",
            "vscode-remote://ssh/x",
            "C:\\a\nb",
            "/usr/bin",
            "\\\\server",
            "\\\\.\\pipe\\x",
            "file:///home/x",
            "node C:\\a.js",
        ] {
            assert!(parse(s).is_none(), "{s}");
        }
    }

    #[test]
    fn keeps_spelling_when_rebasing() {
        let (o, n) = (Path::new(r"C:\Eski Proje"), Path::new(r"D:\Yeni\Çalışma"));
        let r = |s| rebase(s, o, n).unwrap();
        assert_eq!(r(r"C:\Eski Proje\a.txt"), r"D:\Yeni\Çalışma\a.txt");
        assert_eq!(r("c:/eski proje/a/"), "d:/Yeni/Çalışma/a/");
        assert_eq!(r(r"\\?\C:\Eski Proje"), r"\\?\D:\Yeni\Çalışma");
        assert_eq!(r("file:///c%3A/Eski%20Proje"), "file:///d%3A/Yeni/%C3%87al%C4%B1%C5%9Fma");
        assert_eq!(r("file:///C:/Eski%20Proje/x"), "file:///D:/Yeni/%C3%87al%C4%B1%C5%9Fma/x");
        assert_eq!(r(r"C:\\Eski Proje\\a"), r"D:\\Yeni\\Çalışma\\a");
        assert_eq!(r(r"C:\\Eski Proje\\"), r"D:\\Yeni\\Çalışma\\");
        assert_eq!(rebase(r"C:\Eski Proje2", o, n), None);
        let u = Path::new(r"\\nas\share\p");
        assert_eq!(rebase("file://nas/share/p/q", u, n).unwrap(), "file:///D:/Yeni/%C3%87al%C4%B1%C5%9Fma/q");
    }

    #[test]
    fn turkish_dotted_i_is_not_folded() {
        assert_ne!(fold("İ"), fold("i"));
        assert_ne!(fold("ı"), fold("i"));
        assert_eq!(fold("çöğüş"), fold("ÇÖĞÜŞ"));
    }

    proptest! {
        #[test]
        fn spelling_round_trips(parts in prop::collection::vec("[\\p{L}0-9 _.%#&+-]{0,11}[\\p{L}0-9]", 1..6),
                                uri: bool, verbatim: bool, forward: bool, lower: bool, enc: bool, doubled: bool) {
            let path = PathBuf::from(format!("C:\\{}", parts.join("\\")));
            let shape = Shape { uri, uri_encoded_colon: uri && enc, verbatim: verbatim && !uri,
                forward: forward && !uri && !verbatim, lower_drive: lower, trailing: false,
                doubled: doubled && !uri && !verbatim && !forward };
            let text = format(&path, &shape);
            let back = parse(&text).unwrap();
            prop_assert_eq!(&back.path, &path);
            prop_assert_eq!(format(&back.path, &back.shape), text);
        }

        #[test]
        fn parse_never_panics(s in "\\PC{0,40}") { let _ = parse(&s); }

        #[test]
        fn parse_never_panics_near_paths(s in "(file://|\\\\\\\\|C:|\\\\\\\\\\?\\\\)[\\PC/\\\\%]{0,20}") {
            if let Some(p) = parse(&s) { let _ = format(&p.path, &p.shape); let _ = strip(&p.path, Path::new("C:\\a")); }
        }
    }
}

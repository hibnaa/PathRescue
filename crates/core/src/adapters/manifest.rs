//! Declarative adapters contributed by the community.
//!
//! A manifest is data, not code: it names files below a few well-known folders and selects the
//! values that hold paths. It cannot run anything, reach outside those folders or bypass the repair
//! engine, and it stays inactive until the user enables it.

use super::*;
use crate::error::Error;
use crate::formats::segments;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    schema: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub verified_with: String,
    /// Executables that must be closed before a repair.
    #[serde(default)]
    pub processes: Vec<String>,
    /// What the application writes instead of the profile folder, such as `$USER_HOME$`.
    #[serde(default)]
    home: Option<String>,
    files: Vec<FileRule>,
    #[serde(skip)]
    builtin: bool,
}

/// Definitions that ship with PathRescue. Their layouts were checked, see docs/RESEARCH.md.
const BUILTIN: &[&str] = &[
    include_str!("../../adapters/jetbrains.toml"),
    include_str!("../../adapters/unity-hub.toml"),
    include_str!("../../adapters/blender.toml"),
    include_str!("../../adapters/obs-studio.toml"),
];

pub fn builtin() -> impl Iterator<Item = Manifest> {
    BUILTIN.iter().map(|s| Manifest { builtin: true, ..parse(s).expect("checked by a test") })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRule {
    /// `${APPDATA}`, `${LOCALAPPDATA}` or `${USERPROFILE}` followed by a path; `*` matches within
    /// one folder level.
    path: String,
    format: Format,
    #[serde(default)]
    repair: bool,
    values: Vec<ValueRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ValueRule {
    /// Address such as `/profiles/list/*/startingDirectory`; `**` spans levels, a trailing `#key`
    /// selects the key instead of the value.
    select: String,
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    category: Group,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Group {
    #[default]
    Config,
    Project,
    Recent,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Any,
    File,
    Dir,
}

/// Never opened on behalf of a manifest, whatever it says.
const SENSITIVE: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    "credentials",
    "cookies",
    "login data",
    "auth.json",
    ".credentials.json",
    "microsoft/crypto",
    "microsoft/protect",
    "microsoft/vault",
    ".env",
    "pathrescue",
];

fn is_sensitive(path: &str) -> bool {
    let low = path.replace('\\', "/").to_lowercase();
    SENSITIVE.iter().any(|s| low.contains(s))
}

pub fn parse(source: &str) -> Result<Manifest> {
    let m: Manifest =
        toml_edit::de::from_str(source).map_err(|e| Error::Refused(format!("invalid manifest: {}", e.message())))?;
    let bad = |s: String| Err(Error::Refused(s));
    if m.schema != 1 {
        return bad(format!("manifest schema {} is not supported", m.schema));
    }
    if m.id.is_empty() || !m.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return bad("id may only contain a-z, 0-9 and '-'".into());
    }
    if m.files.is_empty() {
        return bad("at least one [[files]] entry is required".into());
    }
    for f in &m.files {
        let Some((_, rest)) = split_base(&f.path) else {
            return bad(format!("{} must start with ${{APPDATA}}, ${{LOCALAPPDATA}} or ${{USERPROFILE}}", f.path));
        };
        if rest
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == ".." || p.contains("**") || p.contains([':', '$', '%']))
        {
            return bad(format!("{} is not a plain path", f.path));
        }
        if is_sensitive(&rest) {
            return bad(format!("{} may contain secrets", f.path));
        }
        if f.values.is_empty() || f.values.iter().any(|v| !v.select.starts_with('/')) {
            return bad("every file needs selectors that start with '/'".into());
        }
    }
    Ok(m)
}

fn split_base(path: &str) -> Option<(&str, String)> {
    let (var, rest) = path.strip_prefix("${")?.split_once('}')?;
    let rest = rest.replace('\\', "/");
    matches!(var, "APPDATA" | "LOCALAPPDATA" | "USERPROFILE").then_some(())?;
    Some((var, rest.strip_prefix('/')?.to_string()))
}

fn wildcard(pattern: &str, s: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == s,
        Some((head, rest)) => s
            .strip_prefix(head)
            .is_some_and(|s| s.char_indices().map(|(i, _)| i).chain([s.len()]).any(|i| wildcard(rest, &s[i..]))),
    }
}

fn selects(select: &str, n: &Node) -> bool {
    fn go(p: &[String], s: &[String]) -> bool {
        match (p.first().map(String::as_str), s.first()) {
            (None, None) => true,
            (Some("**"), _) => go(&p[1..], s) || !s.is_empty() && go(p, &s[1..]),
            (Some("*"), Some(_)) => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) => a == b && go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    select.ends_with("#key") == n.is_key && go(&segments(select), &segments(&n.locator))
}

impl Manifest {
    fn home_prefix(env: &Env) -> String {
        env.home.to_string_lossy().replace('\\', "/")
    }

    /// Writes the profile folder out, so that such values are recognised as paths.
    fn expand(&self, env: &Env, mut nodes: Vec<Node>) -> Vec<Node> {
        if let Some(token) = &self.home {
            for n in &mut nodes {
                if let Some(rest) = n.value.strip_prefix(token.as_str()).filter(|r| r.is_empty() || r.starts_with('/'))
                {
                    n.value = Self::home_prefix(env) + rest;
                }
            }
        }
        nodes
    }

    /// The opposite of [`Self::expand`], for new values.
    fn collapse(&self, env: &Env, value: String) -> String {
        let home = Self::home_prefix(env);
        match (&self.home, value.get(..home.len()), value.get(home.len()..)) {
            (Some(token), Some(start), Some(rest))
                if paths::fold(start) == paths::fold(&home) && (rest.is_empty() || rest.starts_with('/')) =>
            {
                format!("{token}{rest}")
            }
            _ => value,
        }
    }

    fn matching_files(&self, env: &Env, rule: &FileRule) -> Vec<PathBuf> {
        let Some((var, rest)) = split_base(&rule.path) else { return vec![] };
        let base = match var {
            "APPDATA" => &env.app_data,
            "LOCALAPPDATA" => &env.local_app_data,
            _ => &env.home,
        };
        let mut found = vec![base.clone()];
        for part in rest.split('/') {
            let mut next = vec![];
            for d in found {
                if !part.contains('*') {
                    next.push(d.join(part));
                    continue;
                }
                let pattern = part.to_lowercase();
                let _ = platform::list_dir(&d, &mut |e| {
                    // Links could lead out of the permitted folders.
                    if !e.meta.is_link && next.len() < 5000 && wildcard(&pattern, &e.name.to_lowercase()) {
                        next.push(d.join(e.name));
                    }
                });
            }
            next.retain(|p| platform::meta(p).is_ok_and(|m| !m.is_link));
            found = next;
        }
        // Wildcards can expand to a sensitive folder that the pattern itself does not mention.
        found.retain(|p| p.is_file() && p.strip_prefix(base).is_ok_and(|rest| !is_sensitive(&rest.to_string_lossy())));
        found.sort();
        found
    }
}

pub fn load_dir(dir: &Path) -> (Vec<Manifest>, Vec<Problem>) {
    let (mut ok, mut bad) = (vec![], vec![]);
    let mut files = vec![];
    let _ = platform::list_dir(dir, &mut |e| {
        if !e.meta.is_dir && e.name.ends_with(".toml") {
            files.push(dir.join(e.name));
        }
    });
    files.sort();
    for f in files {
        match read_text(&f).and_then(|t| parse(&t)) {
            Ok(m) if ok.iter().all(|o: &Manifest| o.id != m.id) => ok.push(m),
            Ok(m) => bad.push(Problem { path: f, code: "refused".into(), message: format!("duplicate id {}", m.id) }),
            Err(e) => bad.push(Problem { path: f, code: e.code().into(), message: e.to_string() }),
        }
    }
    (ok, bad)
}

impl Adapter for Manifest {
    fn info(&self) -> Info {
        Info {
            id: self.id.clone(),
            name: self.name.clone(),
            capability: if self.files.iter().any(|f| f.repair) { Capability::Repair } else { Capability::ScanOnly },
            verified_with: self.verified_with.clone(),
            processes: self.processes.clone(),
            builtin: self.builtin,
        }
    }

    fn detect(&self, cx: &Ctx) -> Detection {
        let locations: Vec<PathBuf> = self.files.iter().flat_map(|r| self.matching_files(cx.env, r)).collect();
        Detection { installed: !locations.is_empty(), version: None, locations }
    }

    fn collect(&self, cx: &Ctx, out: &mut Collected) -> Result<()> {
        for rule in &self.files {
            for f in self.matching_files(cx.env, rule) {
                cx.control.checkpoint()?;
                let nodes = match read_nodes(&f, rule.format).map(|n| self.expand(cx.env, n)) {
                    Ok(n) => n,
                    Err(e) => {
                        out.problem(&f, e);
                        continue;
                    }
                };
                for v in &rule.values {
                    let from = out.refs.len();
                    let category = match v.category {
                        Group::Config => Category::Config,
                        Group::Project => Category::Project,
                        Group::Recent => Category::Recent,
                    };
                    collect_nodes(&f, &nodes, out, |n| selects(&v.select, n).then_some((category, rule.repair)));
                    for r in &mut out.refs[from..] {
                        r.hints.is_dir = match v.kind {
                            Kind::Any => None,
                            k => Some(k == Kind::Dir),
                        };
                    }
                }
            }
        }
        Ok(())
    }

    fn propose(&self, cx: &Ctx, fixes: &[Fix], out: &mut Proposal) -> Result<()> {
        for rule in self.files.iter().filter(|r| r.repair) {
            for f in self.matching_files(cx.env, rule) {
                let Ok(raw) = read_nodes(&f, rule.format) else { continue };
                let nodes = self.expand(cx.env, raw.clone());
                let mut edits = edits_for(&nodes, fixes, &mut out.notes, true, |n| {
                    rule.values.iter().any(|v| selects(&v.select, n))
                });
                if self.home.is_some() {
                    for e in &mut edits {
                        let Some(n) = raw.iter().find(|n| n.locator == e.locator) else { continue };
                        e.old = n.value.clone();
                        e.new = self.collapse(cx.env, std::mem::take(&mut e.new));
                    }
                }
                push_text_op(out, &f, rule.format, edits, false);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(path: &str) -> Result<Manifest> {
        parse(&format!(
            "schema=1\nid='x'\nname='X'\n[[files]]\npath='{path}'\nformat='json'\nvalues=[{{select='/a'}}]\n"
        ))
    }

    #[test]
    fn manifests_are_confined() {
        assert!(with("${APPDATA}/App/*.json").is_ok());
        for p in [
            "C:/x.json",
            "${APPDATA}/../x",
            "${WINDIR}/x",
            "${USERPROFILE}/.ssh/config",
            "${APPDATA}/a//b",
            "${APPDATA}",
            "${USERPROFILE}/.claude/.credentials.json",
            "${LOCALAPPDATA}/PathRescue/x.json",
            "${APPDATA}/**/x.json",
        ] {
            assert!(with(p).is_err(), "{p}");
        }
        assert!(parse("schema=1\nid='x'\nname='X'\nrun='calc.exe'\nfiles=[]").is_err());
        assert!(parse("schema=2\nid='x'\nname='X'\nfiles=[]").is_err());
    }

    #[test]
    fn built_in_definitions_are_valid() {
        assert_eq!(builtin().filter(|m| !m.verified_with.is_empty()).count(), BUILTIN.len());
    }

    #[test]
    fn selectors() {
        let nodes =
            formats::scan(Format::Json, r#"{"a":[{"p":"1"},{"p":"2","q":{"p":"3"}}],"k":{"C:/x":"4"}}"#).unwrap();
        let get = |s: &str| nodes.iter().filter(|n| selects(s, n)).map(|n| n.value.as_str()).collect::<Vec<_>>();
        assert_eq!(get("/a/*/p"), ["1", "2"]);
        assert_eq!(get("/**/p"), ["1", "2", "3"]);
        assert_eq!(get("/k/*#key"), ["C:/x"]);
        assert!(wildcard("sc*ne.json", "scene.json") && !wildcard("*.json", "a.jsonx"));
    }
}

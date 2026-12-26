//! Claude Code.
//!
//! Verified on 2.1.358: sessions live in `projects/<encoded cwd>/<uuid>.jsonl`, where every
//! character outside `[A-Za-z0-9]` of the working directory is replaced by `-`. An
//! explicit session id is found anywhere, but `--continue` and the session list only look in the
//! folder that belongs to the current directory: in a moved project they silently start over. The
//! folder therefore has to follow the project. Message contents are never rewritten; they are a record of what happened.

use super::*;
use crate::error::{Error, IoExt};
use crate::formats::segments;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};

pub struct Claude;

/// Longer names are shortened by Claude Code with a hash whose construction is not documented.
const MAX_ENCODED: usize = 200;

pub fn encode(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .flat_map(|c| {
            // The original works on UTF-16 units, so characters outside the BMP become two dashes.
            let n = if c.is_ascii_alphanumeric() { 0 } else { c.len_utf16() };
            std::iter::repeat_n('-', n).chain((n == 0).then_some(c))
        })
        .collect()
}

struct Project {
    dir: PathBuf,
    /// Distinct working directories that map to this folder name.
    cwds: Vec<PathBuf>,
    sessions: usize,
    children: Vec<String>,
}

/// Reads the first records of a session until its working directory is known.
fn session_cwds(file: &Path, encoded: &str, cwds: &mut BTreeMap<String, PathBuf>, children: Option<&mut Vec<String>>) {
    let Ok(f) = File::open(file) else { return };
    let mut r = BufReader::new(f);
    let mut line = vec![];
    let mut found = None;
    let mut children = children;
    let budget = if children.is_some() { 4 << 20 } else { 1 << 20 };
    let mut read = 0;
    while read < budget {
        line.clear();
        match r.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(n) => read += n,
        }
        let has = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
        if found.is_none() && !has(b"\"cwd\"") || found.is_some() && !has(b"\"file_path\"") {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&line) else { continue };
        if found.is_none() {
            if let Some(p) = v["cwd"].as_str().and_then(paths::parse) {
                if encode(&p.path).eq_ignore_ascii_case(encoded) {
                    cwds.entry(paths::key(&p.path)).or_insert(p.path.clone());
                    found = Some(p.path);
                    if children.is_none() {
                        break;
                    }
                }
            }
        }
        // Files the session worked on tell what the folder used to contain.
        if let (Some(base), Some(list)) = (&found, children.as_deref_mut()) {
            for c in v["message"]["content"].as_array().into_iter().flatten() {
                if let Some(p) = c["input"]["file_path"].as_str().and_then(paths::parse) {
                    if let Some(rest) = paths::strip(&p.path, base).filter(|r| !r.is_empty()) {
                        if list.len() < 40 && !list.iter().any(|x| x == rest) {
                            list.push(rest.to_string());
                        }
                    }
                }
            }
            if list.len() >= 40 {
                break;
            }
        }
    }
}

fn session_files(dir: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    let _ = platform::list_dir(dir, &mut |e| {
        if !e.meta.is_dir && e.name.ends_with(".jsonl") {
            v.push((std::cmp::Reverse(e.meta.mtime), dir.join(e.name)));
        }
    });
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

/// Working directories mentioned in the global files, for folders without readable sessions.
fn known_cwds(cx: &Ctx) -> HashMap<String, PathBuf> {
    let mut m = HashMap::new();
    if let Ok(nodes) = read_nodes(&cx.env.claude_json, Format::Json) {
        for n in nodes.iter().filter(|n| is_project_key(n)) {
            if let Some(p) = paths::parse(&n.value) {
                m.insert(encode(&p.path).to_ascii_lowercase(), p.path);
            }
        }
    }
    m
}

fn projects(cx: &Ctx, deep: bool) -> Result<Vec<Project>> {
    let root = cx.env.claude_dir.join("projects");
    let known = known_cwds(cx);
    let mut dirs = vec![];
    if root.is_dir() {
        platform::list_dir(&root, &mut |e| {
            if e.meta.is_dir && !e.meta.is_link {
                dirs.push(e.name);
            }
        })?;
    }
    dirs.sort();
    let found = parallel(&dirs, |name| {
        cx.control.checkpoint()?;
        let dir = root.join(name);
        let files = session_files(&dir);
        let mut cwds = BTreeMap::new();
        let mut children = vec![];
        for (i, f) in files.iter().enumerate() {
            // One session is enough to identify the project; planning looks at all of them.
            if !deep && !cwds.is_empty() {
                break;
            }
            session_cwds(f, name, &mut cwds, (i < 3 && !deep).then_some(&mut children));
        }
        if cwds.is_empty() {
            if let Some(p) = known.get(&name.to_ascii_lowercase()) {
                cwds.insert(paths::key(p), p.clone());
            }
        }
        Ok(Project { dir, cwds: cwds.into_values().collect(), sessions: files.len(), children })
    });
    found.into_iter().collect()
}

fn is_project_key(n: &Node) -> bool {
    n.is_key && n.locator.starts_with("/projects/") && segments(&n.locator).len() == 2
}

fn is_repo_path(n: &Node) -> bool {
    !n.is_key && n.locator.starts_with("/githubRepoPaths/") && segments(&n.locator).len() == 3
}

fn is_extra_dir(n: &Node) -> bool {
    !n.is_key && n.locator.starts_with("/permissions/additionalDirectories/")
}

/// `L<n>/cwd` – the working directory of a record, not a mention inside a message.
fn is_record_cwd(n: &Node) -> bool {
    !n.is_key && n.locator.split_once('/').is_some_and(|(_, k)| k == "cwd")
}

fn is_index_path(n: &Node) -> bool {
    !n.is_key
        && n.locator.starts_with("/entries/")
        && (n.locator.ends_with("/projectPath") || n.locator.ends_with("/fullPath"))
}

/// Text that a JSON Lines record must contain (ignoring case) to possibly hold a moved path.
fn needles(fixes: &[Fix]) -> Vec<String> {
    fixes
        .iter()
        .filter_map(|f| f.old.file_name())
        .map(|n| {
            let s = serde_json::to_string(&n.to_string_lossy()).unwrap_or_default();
            paths::fold(s.trim_matches('"'))
        })
        .collect()
}

pub(super) fn jsonl_edits(
    file: &Path,
    fixes: &[Fix],
    marker: &str,
    pick: impl Fn(&Node) -> bool,
) -> Result<Vec<TextEdit>> {
    // Session logs may be far larger than configuration files.
    let t = text::decode(&std::fs::read(file).at(file)?)?.1;
    let needles = needles(fixes);
    let nodes = formats::scan_jsonl_filtered(&t, &|line| {
        line.contains(marker) && {
            let l = paths::fold(line);
            // Escaped non-ASCII text cannot be prefiltered by name.
            line.contains("\\u") || needles.iter().any(|n| l.contains(n))
        }
    })?;
    Ok(edits_for(&nodes, fixes, &mut vec![], false, pick))
}

impl Adapter for Claude {
    fn info(&self) -> Info {
        Info {
            id: "claude-code".into(),
            name: "Claude Code".into(),
            capability: Capability::Repair,
            verified_with: "2.1.358".into(),
            processes: vec!["claude.exe".into()],
            builtin: true,
        }
    }

    fn detect(&self, cx: &Ctx) -> Detection {
        let locations: Vec<PathBuf> =
            [&cx.env.claude_dir, &cx.env.claude_json].into_iter().filter(|p| p.exists()).cloned().collect();
        let version = read_text(&cx.env.claude_json)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| Some(v["lastOnboardingVersion"].as_str()?.to_string()));
        Detection { installed: !locations.is_empty(), version, locations }
    }

    fn collect(&self, cx: &Ctx, out: &mut Collected) -> Result<()> {
        let mut seen = HashSet::new();
        for p in projects(cx, false)? {
            let [cwd] = &p.cwds[..] else { continue };
            seen.insert(paths::key(cwd));
            out.refs.push(Reference {
                path: cwd.clone(),
                source: p.dir,
                locator: "sessions".into(),
                category: Category::Session,
                count: p.sessions,
                repairable: true,
                hints: Hints { is_dir: Some(true), children: p.children, ..Default::default() },
            });
        }
        for (file, picks) in [(&cx.env.claude_json, true), (&cx.env.claude_dir.join("settings.json"), false)] {
            if !file.exists() {
                continue;
            }
            match read_nodes(file, Format::Json) {
                Ok(nodes) => collect_nodes(file, &nodes, out, |n| {
                    if picks {
                        (is_project_key(n) || is_repo_path(n)).then_some((Category::Project, true))
                    } else {
                        is_extra_dir(n).then_some((Category::Config, true))
                    }
                }),
                Err(e) => out.problem(file, e),
            }
        }
        for r in &mut out.refs {
            r.hints.is_dir = Some(true);
        }
        Ok(())
    }

    fn propose(&self, cx: &Ctx, fixes: &[Fix], out: &mut Proposal) -> Result<()> {
        let root = cx.env.claude_dir.join("projects");
        let mut moves: Vec<(PathBuf, PathBuf)> = vec![];
        for p in projects(cx, true)? {
            let targets: Vec<Option<PathBuf>> = p
                .cwds
                .iter()
                .map(|c| Some(paths::parse(&rebase_history(&c.to_string_lossy(), fixes)?)?.path))
                .collect();
            if targets.iter().all(Option::is_none) {
                continue;
            }
            // Different folders such as `a b` and `a-b` share one name; moving it would mix them up.
            let [Some(new)] = &targets[..] else {
                out.notes.push(Note::new("shared_session_folder", p.dir.display()));
                continue;
            };
            let name = encode(new);
            if name.len() > MAX_ENCODED {
                out.notes.push(Note::new("name_too_long", new.display()));
                continue;
            }
            let mut files = vec![];
            walk(&p.dir, usize::MAX, cx.control, &mut |f| {
                if f.extension().is_some_and(|e| e == "jsonl") {
                    files.push(f);
                }
            })?;
            for f in files {
                let edits = jsonl_edits(&f, fixes, "\"cwd\"", is_record_cwd)?;
                push_text_op(out, &f, Format::Jsonl, edits, true);
            }
            let index = p.dir.join("sessions-index.json");
            if index.is_file() {
                let nodes = read_nodes(&index, Format::Json)?;
                let mut edits = edits_for(&nodes, fixes, &mut out.notes, false, is_index_path);
                // `fullPath` points into the session folder itself, which is about to move as well.
                let own = [Fix { old: p.dir.clone(), new: root.join(&name) }];
                for n in nodes.iter().filter(|n| is_index_path(n)) {
                    if let Some(new) = paths::rebase(&n.value, &own[0].old, &own[0].new).filter(|v| *v != n.value) {
                        edits.push(TextEdit { locator: n.locator.clone(), old: n.value.clone(), new });
                    }
                }
                push_text_op(out, &index, Format::Json, edits, true);
            }
            moves.push((p.dir, root.join(name)));
        }
        for (from, to) in moves {
            crate::repair::move_contents(&from, &to, &mut out.ops, &mut out.notes)?;
        }
        let history = cx.env.claude_dir.join("history.jsonl");
        if history.is_file() {
            let edits = jsonl_edits(&history, fixes, "\"project\"", |n| {
                !n.is_key && n.locator.split_once('/').is_some_and(|(_, k)| k == "project")
            })?;
            push_text_op(out, &history, Format::Jsonl, edits, true);
        }
        let settings = cx.env.claude_dir.join("settings.json");
        for (file, pick) in [
            (&settings, is_extra_dir as fn(&Node) -> bool),
            (&cx.env.claude_json, |n: &Node| is_project_key(n) || is_repo_path(n)),
        ] {
            if file.is_file() {
                let nodes = read_nodes(file, Format::Json)?;
                let edits = edits_for(&nodes, fixes, &mut out.notes, true, pick);
                push_text_op(out, file, Format::Json, edits, false);
            }
        }
        if out.ops.is_empty() && out.notes.is_empty() {
            return Err(Error::Refused("nothing to repair".into()));
        }
        Ok(())
    }
}

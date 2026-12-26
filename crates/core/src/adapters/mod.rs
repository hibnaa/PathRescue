//! Adapters translate between an application's own data and PathRescue's model.
//!
//! An adapter reports references and proposes operations. It never writes: all changes go through
//! [`crate::repair::Engine`], which owns backups, verification and rollback.

mod claude;
mod codex;
mod generic;
pub mod manifest;
mod shortcuts;
mod vscode;

use crate::env::Env;
use crate::error::Result;
use crate::formats::{self, text, Format, Node, TextEdit};
use crate::identity::Hints;
use crate::index::Control;
use crate::paths;
use crate::platform::{self, Presence};
use crate::repair::{Fix, Note, Op};
use crate::settings::Settings;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Repair,
    /// Reports and suggests only.
    ScanOnly,
}

#[derive(Debug, Clone, Serialize)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub capability: Capability,
    /// Versions whose data layout was checked against a real installation.
    pub verified_with: String,
    pub processes: Vec<String>,
    /// Built into PathRescue, as opposed to a declarative manifest supplied by the user.
    pub builtin: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Detection {
    pub installed: bool,
    pub version: Option<String>,
    pub locations: Vec<PathBuf>,
}

/// What a reference means to the user; drives sorting and filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Session,
    Project,
    Shortcut,
    Workspace,
    Config,
    Recent,
}

#[derive(Debug, Clone)]
pub struct Reference {
    pub path: PathBuf,
    pub source: PathBuf,
    pub locator: String,
    pub category: Category,
    /// Number of underlying items, e.g. sessions of one project.
    pub count: usize,
    pub repairable: bool,
    pub hints: Hints,
}

pub struct Ctx<'a> {
    pub env: &'a Env,
    pub settings: &'a Settings,
    pub control: &'a Control,
}

#[derive(Default)]
pub struct Collected {
    pub refs: Vec<Reference>,
    /// Files that could not be read or understood. They are reported and never modified.
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    pub path: PathBuf,
    pub code: String,
    pub message: String,
}

impl Collected {
    fn problem(&mut self, path: &Path, e: crate::Error) {
        self.problems.push(Problem { path: path.into(), code: e.code().into(), message: e.to_string() });
    }
}

#[derive(Default)]
pub struct Proposal {
    pub ops: Vec<Op>,
    pub notes: Vec<Note>,
}

pub trait Adapter: Send + Sync {
    fn info(&self) -> Info;
    fn detect(&self, cx: &Ctx) -> Detection;
    fn collect(&self, cx: &Ctx, out: &mut Collected) -> Result<()>;
    /// Turns approved relocations into operations. Must not modify anything.
    fn propose(&self, cx: &Ctx, fixes: &[Fix], out: &mut Proposal) -> Result<()>;
}

/// All adapters, including user supplied manifests that load without errors.
pub fn all(manifest_dir: &Path) -> (Vec<Box<dyn Adapter>>, Vec<Problem>) {
    let mut v: Vec<Box<dyn Adapter>> = vec![
        Box::new(claude::Claude),
        Box::new(codex::Codex),
        Box::new(vscode::VsCode),
        Box::new(shortcuts::Shortcuts),
    ];
    v.extend(manifest::builtin().map(|m| Box::new(m) as Box<dyn Adapter>));
    for f in generic::FORMATS {
        v.push(Box::new(generic::Generic(*f)));
    }
    let (custom, problems) = manifest::load_dir(manifest_dir);
    let taken: Vec<String> = v.iter().map(|a| a.info().id).collect();
    v.extend(custom.into_iter().filter(|m| !taken.contains(&m.id)).map(|m| Box::new(m) as Box<dyn Adapter>));
    (v, problems)
}

const MAX_CONFIG: u64 = 64 << 20;

pub(crate) fn read_text(path: &Path) -> Result<String> {
    use crate::error::IoExt;
    let len = std::fs::metadata(path).at(path)?.len();
    if len > MAX_CONFIG {
        return Err(crate::Error::Unsupported("file is larger than 64 MiB".into()));
    }
    Ok(text::decode(&std::fs::read(path).at(path)?)?.1)
}

pub(crate) fn read_nodes(path: &Path, format: Format) -> Result<Vec<Node>> {
    formats::scan(format, &read_text(path)?)
}

/// Whether a path found in application data may be opened. Merely touching a network path can send
/// credentials to its server, so that needs the user's permission.
pub(crate) fn may_open(cx: &Ctx, path: &Path) -> bool {
    cx.settings.check_network
        || crate::paths::parse(&path.to_string_lossy()).is_some_and(|p| !crate::paths::is_unc(&p.path))
}

pub(crate) fn missing(path: &Path) -> bool {
    platform::presence(path) == Presence::Missing
}

/// Not at its old place. The user may also re-point references from a drive that is gone for good.
fn gone(path: &Path) -> bool {
    matches!(platform::presence(path), Presence::Missing | Presence::Offline)
}

/// Applies the most specific relocation. A path below a moved folder is only rewritten if its new
/// location exists and the old one does not, so partially moved folders stay correct.
pub(crate) fn rebase_live(value: &str, fixes: &[Fix]) -> Option<String> {
    let (fix, rest) = best_fix(value, fixes)?;
    if !rest.is_empty() {
        let new = paths::join(&fix.new, &rest);
        let old = paths::join(&fix.old, &rest);
        if !gone(&old) || gone(&new) {
            return None;
        }
    }
    paths::rebase(value, &fix.old, &fix.new).filter(|n| n != value)
}

/// Like [`rebase_live`] for historical records such as session logs, where a sub-folder may have
/// been deleted long ago but still belongs to the moved project.
pub(crate) fn rebase_history(value: &str, fixes: &[Fix]) -> Option<String> {
    let (fix, rest) = best_fix(value, fixes)?;
    if !rest.is_empty() && !gone(&paths::join(&fix.old, &rest)) {
        return None;
    }
    paths::rebase(value, &fix.old, &fix.new).filter(|n| n != value)
}

fn best_fix<'a>(value: &str, fixes: &'a [Fix]) -> Option<(&'a Fix, String)> {
    let p = paths::parse(value)?;
    fixes
        .iter()
        .filter_map(|f| paths::strip(&p.path, &f.old).map(|r| (f, r.to_string())))
        .max_by_key(|(f, _)| f.old.as_os_str().len())
}

/// Collects references from document nodes chosen by `pick`.
pub(crate) fn collect_nodes(
    file: &Path,
    nodes: &[Node],
    out: &mut Collected,
    mut pick: impl FnMut(&Node) -> Option<(Category, bool)>,
) {
    for n in nodes {
        let Some(p) = paths::parse(&n.value) else { continue };
        if let Some((category, repairable)) = pick(n) {
            out.refs.push(Reference {
                path: p.path,
                source: file.into(),
                locator: n.locator.clone(),
                category,
                count: 1,
                repairable: repairable && n.editable(),
                hints: Hints::default(),
            });
        }
    }
}

/// Builds edits for nodes accepted by `pick`, avoiding keys that would collide with a sibling.
pub(crate) fn edits_for(
    nodes: &[Node],
    fixes: &[Fix],
    notes: &mut Vec<Note>,
    live: bool,
    pick: impl Fn(&Node) -> bool,
) -> Vec<TextEdit> {
    use std::collections::HashSet;
    let parent = |l: &str| l.rsplit_once('/').map_or("", |x| x.0).to_string();
    let mut keys: HashSet<(String, String)> = HashSet::new();
    for n in nodes.iter().filter(|n| n.is_key) {
        if let Some(p) = paths::parse(&n.value) {
            keys.insert((parent(&n.locator), paths::key(&p.path)));
        }
    }
    let mut edits = vec![];
    for n in nodes.iter().filter(|n| n.editable() && pick(n)) {
        let new = if live { rebase_live(&n.value, fixes) } else { rebase_history(&n.value, fixes) };
        let Some(new) = new else { continue };
        if n.is_key {
            let k = paths::parse(&new).map(|p| paths::key(&p.path)).unwrap_or_default();
            if !keys.insert((parent(&n.locator), k)) {
                notes.push(Note::new("kept_existing", &new));
                continue;
            }
        }
        edits.push(TextEdit { locator: n.locator.clone(), old: n.value.clone(), new });
    }
    edits
}

pub(crate) fn push_text_op(out: &mut Proposal, path: &Path, format: Format, edits: Vec<TextEdit>, keep_mtime: bool) {
    if !edits.is_empty() {
        out.ops.push(Op::EditText { path: path.into(), format, edits, keep_mtime });
    }
}

/// Runs `f` on a few threads and returns the results in input order.
pub(crate) fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 6)).min(items.len().max(1));
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|s| {
        let work = || {
            let mut v = vec![];
            while let Some((i, x)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, items.get(i)?))) {
                v.push((i, f(x)));
            }
            v
        };
        let handles: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        handles.into_iter().flat_map(|h| h.join().expect("worker")).collect()
    });
    done.sort_by_key(|x| x.0);
    done.into_iter().map(|x| x.1).collect()
}

/// Plain files below a directory with one of the given extensions; links are not followed.
pub(crate) fn walk(dir: &Path, limit: usize, control: &Control, each: &mut dyn FnMut(PathBuf)) -> Result<()> {
    let mut stack = vec![dir.to_path_buf()];
    let mut n = 0;
    while let Some(d) = stack.pop() {
        control.checkpoint()?;
        let mut files = vec![];
        let _ = platform::list_dir(&d, &mut |e| {
            if e.meta.is_link {
            } else if !e.meta.is_dir {
                files.push(d.join(e.name));
            } else if ![".git", "node_modules", "$RECYCLE.BIN"].contains(&e.name.as_str()) {
                stack.push(d.join(e.name));
            }
        });
        files.sort();
        for f in files {
            n += 1;
            if n > limit {
                return Ok(());
            }
            each(f);
        }
    }
    Ok(())
}

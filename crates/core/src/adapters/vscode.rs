//! Visual Studio Code (stable and Insiders).
//!
//! Verified on 1.151.1: the list of recently opened items moved from the per-user `state.vscdb` to
//! `~/.vscode-shared/sharedStorage/state.vscdb`; both places are supported. Per-folder state lives
//! in `workspaceStorage/<id>` where the id is md5(lower-case-drive path + creation time in ms).

use super::*;
use crate::error::Error;
use crate::formats::segments;
use crate::repair::{Cell, CellEdit};
use md5::{Digest, Md5};
use rusqlite::{Connection, OpenFlags, OptionalExtension};

pub struct VsCode;

const RECENT: &str = "history.recentlyOpenedPathsList";

struct Install {
    user: PathBuf,
    shared: PathBuf,
}

fn installs(env: &Env) -> Vec<Install> {
    [("Code", ".vscode-shared"), ("Code - Insiders", ".vscode-shared-insiders")]
        .into_iter()
        .map(|(n, s)| Install {
            user: env.app_data.join(n).join("User"),
            shared: env.home.join(s).join("sharedStorage"),
        })
        .filter(|i| i.user.is_dir())
        .collect()
}

impl Install {
    fn databases(&self) -> Vec<PathBuf> {
        [self.user.join("globalStorage").join("state.vscdb"), self.shared.join("state.vscdb")]
            .into_iter()
            .filter(|p| p.is_file())
            .collect()
    }
    fn storage(&self) -> PathBuf {
        self.user.join("globalStorage").join("storage.json")
    }
    fn workspaces(&self) -> Vec<PathBuf> {
        let dir = self.user.join("workspaceStorage");
        let mut v = vec![];
        let _ = platform::list_dir(&dir, &mut |e| {
            if e.meta.is_dir && !e.meta.is_link {
                v.push(dir.join(e.name));
            }
        });
        v.sort();
        v
    }
}

fn recent(db: &Path) -> Result<Option<String>> {
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(std::time::Duration::from_millis(1500))?;
    let has: bool =
        c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='ItemTable')", [], |r| r.get(0))?;
    if !has {
        return Err(Error::Unsupported("unknown VS Code database layout".into()));
    }
    Ok(c.query_row("SELECT CAST(value AS TEXT) FROM ItemTable WHERE key=?", [RECENT], |r| r.get(0)).optional()?)
}

fn is_recent(n: &Node) -> bool {
    let s = segments(&n.locator);
    let s: Vec<&str> = s.iter().map(String::as_str).collect();
    !n.is_key && matches!(s[..], ["entries", _, "folderUri" | "fileUri"] | ["entries", _, "workspace", "configPath"])
}

fn is_profile_key(n: &Node) -> bool {
    n.is_key && n.locator.starts_with("/profileAssociations/workspaces/") && segments(&n.locator).len() == 3
}

fn is_workspace_uri(n: &Node) -> bool {
    !n.is_key && matches!(n.locator.as_str(), "/folder" | "/workspace")
}

fn is_folder_path(n: &Node) -> bool {
    let s = segments(&n.locator);
    !n.is_key && s.len() == 3 && s[0] == "folders" && (s[2] == "path" || s[2] == "uri")
}

/// Folder state id as computed by VS Code on Windows.
pub fn workspace_id(folder: &Path) -> Option<String> {
    let m = platform::meta(folder).ok()?;
    let ms = (m.ctime - 116_444_736_000_000_000) / 10_000;
    let mut p = folder.to_string_lossy().into_owned();
    if p.as_bytes().get(1) == Some(&b':') {
        p = p[..1].to_ascii_lowercase() + &p[1..];
    }
    let mut h = Md5::new();
    h.update(p.as_bytes());
    h.update(ms.to_string().as_bytes());
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// `.code-workspace` files VS Code knows about.
fn workspace_files(cx: &Ctx, i: &Install) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    let mut add = |value: &str| {
        if let Some(p) = paths::parse(value).map(|p| p.path) {
            if p.extension().is_some_and(|e| e == "code-workspace")
                && may_open(cx, &p)
                && p.is_file()
                && !v.contains(&p)
            {
                v.push(p);
            }
        }
    };
    for d in i.workspaces() {
        for n in read_nodes(&d.join("workspace.json"), Format::Json).unwrap_or_default() {
            add(&n.value);
        }
    }
    for db in i.databases() {
        if let Ok(Some(t)) = recent(&db) {
            for n in formats::scan(Format::Json, &t).unwrap_or_default() {
                add(&n.value);
            }
        }
    }
    v
}

impl Adapter for VsCode {
    fn info(&self) -> Info {
        Info {
            id: "vscode".into(),
            name: "Visual Studio Code".into(),
            capability: Capability::Repair,
            verified_with: "1.151.1".into(),
            processes: vec!["Code.exe".into(), "Code - Insiders.exe".into()],
            builtin: true,
        }
    }

    fn detect(&self, cx: &Ctx) -> Detection {
        let locations: Vec<PathBuf> = installs(cx.env).into_iter().map(|i| i.user).collect();
        Detection { installed: !locations.is_empty(), version: None, locations }
    }

    fn collect(&self, cx: &Ctx, out: &mut Collected) -> Result<()> {
        for i in installs(cx.env) {
            for db in i.databases() {
                match recent(&db).and_then(|t| t.map(|t| formats::scan(Format::Json, &t)).transpose()) {
                    Ok(Some(nodes)) => {
                        let from = out.refs.len();
                        collect_nodes(&db, &nodes, out, |n| is_recent(n).then_some((Category::Recent, true)));
                        for r in &mut out.refs[from..] {
                            r.hints.is_dir = Some(r.locator.ends_with("/folderUri"));
                        }
                    }
                    Ok(None) => {}
                    Err(e) => out.problem(&db, e),
                }
            }
            let storage = i.storage();
            if storage.is_file() {
                match read_nodes(&storage, Format::Json) {
                    Ok(nodes) => {
                        collect_nodes(&storage, &nodes, out, |n| is_profile_key(n).then_some((Category::Recent, true)))
                    }
                    Err(e) => out.problem(&storage, e),
                }
            }
            for d in i.workspaces() {
                cx.control.checkpoint()?;
                let f = d.join("workspace.json");
                if !f.is_file() {
                    continue;
                }
                match read_nodes(&f, Format::Json) {
                    Ok(nodes) => {
                        let from = out.refs.len();
                        collect_nodes(&f, &nodes, out, |n| is_workspace_uri(n).then_some((Category::Workspace, true)));
                        for r in &mut out.refs[from..] {
                            r.hints.is_dir = Some(r.locator == "/folder");
                        }
                    }
                    Err(e) => out.problem(&f, e),
                }
            }
            for f in workspace_files(cx, &i) {
                match read_nodes(&f, Format::Json) {
                    Ok(nodes) => {
                        let from = out.refs.len();
                        collect_nodes(&f, &nodes, out, |n| is_folder_path(n).then_some((Category::Workspace, true)));
                        for r in &mut out.refs[from..] {
                            r.hints.is_dir = Some(true);
                        }
                        // Relative folders are resolved but only reported: which side moved is unclear.
                        for n in nodes.iter().filter(|n| is_folder_path(n) && paths::parse(&n.value).is_none()) {
                            if n.value.contains("://") || n.value.starts_with(['/', '\\']) {
                                continue;
                            }
                            let Some(base) = f.parent() else { continue };
                            out.refs.push(Reference {
                                path: paths::normalize(&base.join(&n.value).to_string_lossy()),
                                source: f.clone(),
                                locator: n.locator.clone(),
                                category: Category::Workspace,
                                count: 1,
                                repairable: false,
                                hints: Hints { is_dir: Some(true), ..Default::default() },
                            });
                        }
                    }
                    Err(e) => out.problem(&f, e),
                }
            }
        }
        Ok(())
    }

    fn propose(&self, cx: &Ctx, fixes: &[Fix], out: &mut Proposal) -> Result<()> {
        for i in installs(cx.env) {
            for f in workspace_files(cx, &i) {
                let nodes = read_nodes(&f, Format::Json)?;
                let edits = edits_for(&nodes, fixes, &mut out.notes, true, is_folder_path);
                push_text_op(out, &f, Format::Json, edits, false);
            }
            for d in i.workspaces() {
                let f = d.join("workspace.json");
                let Ok(nodes) = read_nodes(&f, Format::Json) else { continue };
                let edits = edits_for(&nodes, fixes, &mut out.notes, true, is_workspace_uri);
                let Some(edit) = edits.first().cloned() else { continue };
                // Open editors, breakpoints and extension state follow only if the id matches.
                let target = (edit.locator == "/folder")
                    .then(|| paths::parse(&edit.new).and_then(|p| workspace_id(&p.path)))
                    .flatten()
                    .map(|id| d.with_file_name(id));
                match target {
                    Some(t) if t.exists() => {
                        out.notes.push(Note::new("kept_existing", t.display()));
                        continue;
                    }
                    Some(t) => {
                        push_text_op(out, &f, Format::Json, edits, false);
                        out.ops.push(Op::Rename { from: d, to: t });
                    }
                    None => push_text_op(out, &f, Format::Json, edits, false),
                }
            }
            let storage = i.storage();
            if storage.is_file() {
                let nodes = read_nodes(&storage, Format::Json)?;
                let edits = edits_for(&nodes, fixes, &mut out.notes, true, is_profile_key);
                push_text_op(out, &storage, Format::Json, edits, false);
            }
            for db in i.databases() {
                let Some(t) = recent(&db)? else { continue };
                let nodes = formats::scan(Format::Json, &t)?;
                let edits = edits_for(&nodes, fixes, &mut out.notes, true, is_recent);
                if !edits.is_empty() {
                    out.ops.push(Op::EditSqlite {
                        path: db,
                        cells: vec![Cell {
                            table: "ItemTable".into(),
                            key_column: "key".into(),
                            key: RECENT.into(),
                            and: vec![],
                            column: "value".into(),
                            edit: CellEdit::Json(edits),
                        }],
                    });
                }
            }
        }
        Ok(())
    }
}

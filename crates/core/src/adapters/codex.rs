//! Codex CLI.
//!
//! Verified on 0.180.0: a thread's working directory is stored twice. `state_<n>.sqlite` is used to
//! list threads, the rollout log decides where a resumed thread runs. Changing only the database
//! has no lasting effect, so both are always updated together.

use super::claude::jsonl_edits;
use super::*;
use crate::error::{Error, IoExt};
use crate::formats::segments;
use crate::git;
use crate::repair::{Cell, CellEdit, Change};
use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};

pub struct Codex;

struct Thread {
    id: String,
    cwd: String,
    rollout: PathBuf,
    sha: Option<String>,
    remote: Option<String>,
}

/// The highest numbered state database is the one in use.
fn state_db(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(u32, PathBuf)> = None;
    platform::list_dir(dir, &mut |e| {
        let n = e.name.strip_prefix("state_").and_then(|r| r.strip_suffix(".sqlite")).and_then(|n| n.parse().ok());
        if let Some(n) = n.filter(|n| best.as_ref().is_none_or(|b| b.0 < *n)) {
            best = Some((n, dir.join(e.name)));
        }
    })
    .ok()?;
    best.map(|b| b.1)
}

fn columns(c: &Connection, table: &str) -> Result<Vec<String>> {
    Ok(c.prepare("SELECT name FROM pragma_table_info(?)")?
        .query_map([table], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn open(db: &Path) -> Result<Connection> {
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(std::time::Duration::from_millis(1500))?;
    let have = columns(&c, "threads")?;
    for need in ["id", "cwd", "rollout_path", "git_sha", "git_origin_url"] {
        if !have.iter().any(|h| h == need) {
            return Err(Error::Unsupported(format!("unknown Codex database layout: threads.{need} is missing")));
        }
    }
    Ok(c)
}

fn threads(c: &Connection) -> Result<Vec<Thread>> {
    Ok(c.prepare("SELECT id,cwd,rollout_path,git_sha,git_origin_url FROM threads")?
        .query_map([], |r| {
            Ok(Thread {
                id: r.get(0)?,
                cwd: r.get(1)?,
                rollout: PathBuf::from(r.get::<_, String>(2)?),
                sha: r.get(3)?,
                remote: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

fn project_roots(c: &Connection) -> Result<Vec<(String, i64, String)>> {
    let have = columns(c, "project_roots")?;
    if !["project_id", "position", "path"].iter().all(|n| have.iter().any(|h| h == n)) {
        return Ok(vec![]);
    }
    Ok(c.prepare("SELECT project_id,position,path FROM project_roots")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn rollouts(cx: &Ctx) -> Result<Vec<PathBuf>> {
    let mut v = vec![];
    for d in ["sessions", "archived_sessions"] {
        let d = cx.env.codex_dir.join(d);
        if d.is_dir() {
            walk(&d, usize::MAX, cx.control, &mut |f| {
                if f.extension().is_some_and(|e| e == "jsonl") {
                    v.push(f);
                }
            })?;
        }
    }
    Ok(v)
}

/// Threads without a database, taken from the first line of each log.
fn threads_from_logs(cx: &Ctx) -> Result<Vec<Thread>> {
    let mut v = vec![];
    for f in rollouts(cx)? {
        let mut line = String::new();
        let mut r = BufReader::new(std::fs::File::open(&f).at(&f)?);
        if std::io::Read::take(&mut r, 8 << 20).read_line(&mut line).is_err() {
            continue;
        }
        let Ok(j) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        let p = &j["payload"];
        if let (Some("session_meta"), Some(id), Some(cwd)) = (j["type"].as_str(), p["id"].as_str(), p["cwd"].as_str()) {
            let git = |k: &str| p["git"][k].as_str().map(str::to_string);
            v.push(Thread {
                id: id.into(),
                cwd: cwd.into(),
                rollout: f,
                sha: git("commit_hash"),
                remote: git("repository_url"),
            });
        }
    }
    Ok(v)
}

fn load_threads(cx: &Ctx, out: Option<&mut Collected>) -> Result<Vec<Thread>> {
    if let Some(db) = state_db(&cx.env.codex_dir) {
        match open(&db).and_then(|c| threads(&c)) {
            Ok(t) => return Ok(t),
            Err(e) => match out {
                Some(out) => out.problem(&db, e),
                None => return Err(e),
            },
        }
    }
    threads_from_logs(cx)
}

/// Structured working-directory fields of rollout records. Conversation text is left alone.
fn is_rollout_dir(n: &Node) -> bool {
    if n.is_key {
        return false;
    }
    let s = segments(&n.locator);
    let s: Vec<&str> = s.iter().map(String::as_str).collect();
    let rest = match &s[..] {
        ["payload", "thread_settings", rest @ ..] | ["payload", rest @ ..] => rest,
        _ => return false,
    };
    matches!(
        rest,
        ["cwd"]
            | ["runtime_workspace_roots", _]
            | ["file_system_sandbox_policy", "entries", _, "path", "path"]
            | ["permission_profile", "file_system", "entries", _, "path", "path"]
    )
}

fn is_trust_key(n: &Node) -> bool {
    n.is_key && n.locator.starts_with("/projects/") && segments(&n.locator).len() == 2
}

/// Path values whose meaning in `config.toml` is known.
fn is_config_path(n: &Node) -> bool {
    if n.is_key {
        return is_trust_key(n);
    }
    let s = segments(&n.locator);
    let s: Vec<&str> = s.iter().map(String::as_str).collect();
    matches!(
        s[..],
        ["mcp_servers", _, "command" | "cwd"]
            | ["mcp_servers", _, "args", _]
            | ["skills", "config", _, "path"]
            | ["notify", _]
    )
}

impl Adapter for Codex {
    fn info(&self) -> Info {
        Info {
            id: "codex-cli".into(),
            name: "Codex CLI".into(),
            capability: Capability::Repair,
            verified_with: "0.180.0".into(),
            processes: vec!["codex.exe".into()],
            builtin: true,
        }
    }

    fn detect(&self, cx: &Ctx) -> Detection {
        let dir = &cx.env.codex_dir;
        let version = read_text(&dir.join("version.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| Some(v["latest_version"].as_str()?.to_string()));
        let _ = version; // records the newest release, not the installed one
        let installed = dir.join("config.toml").exists() || dir.join("sessions").exists() || state_db(dir).is_some();
        Detection { installed, version: None, locations: installed.then(|| dir.clone()).into_iter().collect() }
    }

    fn collect(&self, cx: &Ctx, out: &mut Collected) -> Result<()> {
        let db = state_db(&cx.env.codex_dir);
        let mut groups: HashMap<String, Reference> = HashMap::new();
        for t in load_threads(cx, Some(out))? {
            let Some(p) = paths::parse(&t.cwd) else { continue };
            let r = groups.entry(paths::key(&p.path)).or_insert_with(|| Reference {
                path: p.path,
                source: db.clone().unwrap_or_else(|| cx.env.codex_dir.join("sessions")),
                locator: "threads".into(),
                category: Category::Session,
                count: 0,
                repairable: true,
                hints: Hints { is_dir: Some(true), ..Default::default() },
            });
            r.count += 1;
            r.hints.merge(Hints {
                git_remote: t.remote.as_deref().and_then(git::normalize_remote),
                git_commit: t.sha.filter(|s| git::is_sha(s)),
                ..Default::default()
            });
        }
        out.refs.extend(groups.into_values());
        if let Some(db) = &db {
            if let Ok(c) = open(db) {
                for (id, _, path) in project_roots(&c)? {
                    if let Some(p) = paths::parse(&path) {
                        out.refs.push(Reference {
                            path: p.path,
                            source: db.clone(),
                            locator: format!("project_roots/{id}"),
                            category: Category::Project,
                            count: 1,
                            repairable: true,
                            hints: Hints { is_dir: Some(true), ..Default::default() },
                        });
                    }
                }
            }
        }
        let config = cx.env.codex_dir.join("config.toml");
        if config.is_file() {
            match read_nodes(&config, Format::Toml) {
                Ok(nodes) => {
                    let from = out.refs.len();
                    collect_nodes(&config, &nodes, out, |n| {
                        is_config_path(n).then_some((if n.is_key { Category::Project } else { Category::Config }, true))
                    });
                    for r in out.refs[from..].iter_mut().filter(|r| r.locator.ends_with("#key")) {
                        r.hints.is_dir = Some(true);
                    }
                }
                Err(e) => out.problem(&config, e),
            }
        }
        Ok(())
    }

    fn propose(&self, cx: &Ctx, fixes: &[Fix], out: &mut Proposal) -> Result<()> {
        let mut cells = vec![];
        let value = |old: &str, new: String| CellEdit::Value(Change { old: old.into(), new });
        for t in load_threads(cx, None)? {
            let Some(new) = rebase_history(&t.cwd, fixes) else { continue };
            // A thread whose log cannot be updated would snap back, so leave it out entirely.
            if t.rollout.extension().is_none_or(|e| e != "jsonl") || !may_open(cx, &t.rollout) || !t.rollout.is_file() {
                out.notes.push(Note::new("log_missing", t.rollout.display()));
                continue;
            }
            let edits = jsonl_edits(&t.rollout, fixes, "\"payload\"", is_rollout_dir)?;
            push_text_op(out, &t.rollout, Format::Jsonl, edits, true);
            cells.push(Cell {
                table: "threads".into(),
                key_column: "id".into(),
                key: t.id,
                and: vec![],
                column: "cwd".into(),
                edit: value(&t.cwd, new),
            });
        }
        if let Some(db) = state_db(&cx.env.codex_dir) {
            for (id, position, path) in project_roots(&open(&db)?)? {
                if let Some(new) = rebase_live(&path, fixes) {
                    cells.push(Cell {
                        table: "project_roots".into(),
                        key_column: "project_id".into(),
                        key: id,
                        and: vec![("position".into(), position)],
                        column: "path".into(),
                        edit: value(&path, new),
                    });
                }
            }
            if !cells.is_empty() {
                out.ops.push(Op::EditSqlite { path: db, cells });
            }
        }
        let config = cx.env.codex_dir.join("config.toml");
        if config.is_file() {
            let nodes = read_nodes(&config, Format::Toml)?;
            let edits = edits_for(&nodes, fixes, &mut out.notes, true, is_config_path);
            if edits.iter().any(|e| e.locator.ends_with("#key")) {
                out.notes.push(Note::new("trust_transferred", config.display()));
            }
            push_text_op(out, &config, Format::Toml, edits, false);
        }
        Ok(())
    }
}

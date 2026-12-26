//! Compact, display-oriented forms of core types.

use pathrescue_core::repair::{Cell, CellEdit, Change, Fix, Note, Op, Plan};
use serde::Serialize;
use std::path::PathBuf;

/// Long lists (thousands of log records) are shortened for display; the total is always shown.
const SHOWN: usize = 40;

#[derive(Serialize)]
pub struct Row {
    place: String,
    old: String,
    new: String,
    /// How many times exactly this replacement happens in this file.
    times: usize,
}

#[derive(Serialize)]
pub struct Step {
    kind: &'static str,
    path: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<PathBuf>,
    total: usize,
    rows: Vec<Row>,
    hidden: usize,
}

#[derive(Serialize)]
pub struct Preview {
    pub id: String,
    pub adapter: String,
    pub fixes: Vec<Fix>,
    pub notes: Vec<Note>,
    pub steps: Vec<Step>,
    pub files: usize,
    pub values: usize,
    /// Programs that must be closed first.
    pub blocked_by: Vec<String>,
    pub error: Option<super::commands::Failure>,
}

fn step(kind: &'static str, path: &std::path::Path, changes: Vec<(String, &str, &str)>) -> Step {
    let total = changes.len();
    let mut rows: Vec<Row> = vec![];
    let mut hidden = 0;
    for (place, old, new) in changes {
        if let Some(r) = rows.iter_mut().find(|r| r.old == old && r.new == new) {
            r.times += 1;
        } else if rows.len() < SHOWN {
            rows.push(Row { place, old: old.into(), new: new.into(), times: 1 });
        } else {
            hidden += 1;
        }
    }
    Step { kind, path: path.into(), to: None, total, rows, hidden }
}

fn cell_rows(c: &Cell) -> Vec<(String, &str, &str)> {
    let place = format!("{}.{}", c.table, c.column);
    match &c.edit {
        CellEdit::Value(v) => vec![(place, v.old.as_str(), v.new.as_str())],
        CellEdit::Json(e) => {
            e.iter().map(|e| (format!("{place} {}", e.locator), e.old.as_str(), e.new.as_str())).collect()
        }
    }
}

pub fn preview(p: &Plan) -> Preview {
    let steps: Vec<Step> = p
        .ops
        .iter()
        .map(|op| match op {
            Op::EditText { path, edits, .. } => {
                step("edit", path, edits.iter().map(|e| (e.locator.clone(), e.old.as_str(), e.new.as_str())).collect())
            }
            Op::EditShortcut { path, target, working_dir, icon } => {
                let rows = [("target", target), ("working_dir", working_dir), ("icon", icon)];
                let rows = rows.into_iter().filter_map(|(n, c)| {
                    let Change { old, new } = c.as_ref()?;
                    Some((n.to_string(), old.as_str(), new.as_str()))
                });
                step("shortcut", path, rows.collect())
            }
            Op::EditSqlite { path, cells } => step("database", path, cells.iter().flat_map(cell_rows).collect()),
            Op::CreateDir { path } => step("create_folder", path, vec![]),
            Op::RemoveDir { path } => step("remove_folder", path, vec![]),
            Op::Rename { from, to } => Step { to: Some(to.clone()), ..step("move", from, vec![]) },
        })
        .collect();
    Preview {
        id: p.id.clone(),
        adapter: p.adapter.clone(),
        fixes: p.fixes.clone(),
        notes: p.notes.clone(),
        files: steps.iter().filter(|s| s.total > 0).count(),
        values: steps.iter().map(|s| s.total).sum(),
        steps,
        blocked_by: vec![],
        error: None,
    }
}

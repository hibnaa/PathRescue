//! Move history. Combines the NTFS change journal (cheap, precise, covers time while PathRescue was
//! not running) with file ids found during incremental scans.

use crate::error::{Error, Result};
use crate::index::Control;
use crate::platform::{self, JournalPos, Presence};
use crate::store::{now, Store};
use crate::paths;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct Move {
    pub id: i64,
    pub old_path: PathBuf,
    pub new_path: PathBuf,
    pub is_dir: bool,
    /// `file_id`, `journal` or `inferred`. Only the first two prove identity.
    pub method: String,
    pub cross_volume: bool,
    pub detected_at: i64,
}

impl Move {
    pub fn proven(&self) -> bool {
        self.method != "inferred"
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PollReport {
    pub moves: Vec<Move>,
    /// The journal had a gap or is unavailable; an incremental scan is needed to catch up.
    pub needs_rescan: Vec<PathBuf>,
}

impl Store {
    /// Returns false if the same move is already the latest one recorded for this path.
    pub(crate) fn record_move(&self, old: &Path, new: &Path, is_dir: bool, method: &str) -> Result<bool> {
        let key = paths::key(old);
        if key == paths::key(new) {
            return Ok(false);
        }
        let last: Option<String> = self
            .conn
            .query_row("SELECT new_path FROM moves WHERE old_key=? ORDER BY id DESC LIMIT 1", [&key], |r| r.get(0))
            .optional()?;
        if last.is_some_and(|l| paths::key(Path::new(&l)) == paths::key(new)) {
            return Ok(false);
        }
        let cross = paths::fold(&paths::root(old).to_string_lossy()) != paths::fold(&paths::root(new).to_string_lossy());
        self.conn.execute(
            "INSERT INTO moves(old_path,new_path,old_key,is_dir,method,cross_volume,detected_at) VALUES(?,?,?,?,?,?,?)",
            params![old.to_string_lossy(), new.to_string_lossy(), key, is_dir, method, cross, now()],
        )?;
        Ok(true)
    }

    pub fn moves(&self, limit: usize) -> Result<Vec<Move>> {
        self.moves_after(0, limit)
    }

    fn moves_after(&self, id: i64, limit: usize) -> Result<Vec<Move>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT id,old_path,new_path,is_dir,method,cross_volume,detected_at FROM moves WHERE id>? ORDER BY id DESC LIMIT ?",
            )?
            .query_map(params![id, limit as i64], |r| {
                Ok(Move {
                    id: r.get(0)?,
                    old_path: r.get::<_, String>(1)?.into(),
                    new_path: r.get::<_, String>(2)?.into(),
                    is_dir: r.get(3)?,
                    method: r.get(4)?,
                    cross_volume: r.get(5)?,
                    detected_at: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn clear_moves(&self) -> Result<()> {
        self.conn.execute("DELETE FROM moves", [])?;
        Ok(())
    }

    /// Follows recorded moves of the path itself or any ancestor, including chains such as A→B→C.
    /// Returns existing destinations, most plausible first, and whether every step was proven.
    pub fn follow_moves(&self, path: &Path) -> Result<Vec<(PathBuf, bool)>> {
        let mut starts: Vec<Move> = vec![];
        for a in path.ancestors() {
            starts.extend(self.moves_from(a, 0)?);
        }
        // A path may have been reused: prefer the most recent departure from it.
        starts.sort_by_key(|m| std::cmp::Reverse(m.id));
        let mut out: Vec<(PathBuf, bool)> = vec![];
        for s in starts.into_iter().take(16) {
            let (mut at, mut last, mut proven) = (path.to_path_buf(), s.id - 1, true);
            for _ in 0..64 {
                let mut next: Option<Move> = None;
                for a in at.ancestors() {
                    for m in self.moves_from(a, last)? {
                        if next.as_ref().is_none_or(|n| m.id < n.id) {
                            next = Some(m);
                        }
                    }
                }
                let Some(m) = next else { break };
                if let Some(rest) = paths::strip(&at, &m.old_path) {
                    at = paths::join(&m.new_path, rest);
                }
                proven &= m.proven();
                last = m.id;
                if matches!(platform::presence(&at), Presence::File | Presence::Dir) {
                    break;
                }
            }
            if matches!(platform::presence(&at), Presence::File | Presence::Dir)
                && !out.iter().any(|(p, _)| paths::key(p) == paths::key(&at))
            {
                out.push((at, proven));
            }
        }
        Ok(out)
    }

    fn moves_from(&self, old: &Path, after: i64) -> Result<Vec<Move>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT id,old_path,new_path,is_dir,method,cross_volume,detected_at FROM moves WHERE old_key=? AND id>? ORDER BY id LIMIT 32",
            )?
            .query_map(params![paths::key(old), after], |r| {
                Ok(Move {
                    id: r.get(0)?,
                    old_path: r.get::<_, String>(1)?.into(),
                    new_path: r.get::<_, String>(2)?.into(),
                    is_dir: r.get(3)?,
                    method: r.get(4)?,
                    cross_volume: r.get(5)?,
                    detected_at: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Replays the change journal of every indexed volume since the last call.
    pub fn poll_moves(&self, control: &Control) -> Result<PollReport> {
        let mut report = PollReport::default();
        let before: i64 = self.conn.query_row("SELECT COALESCE(MAX(id),0) FROM moves", [], |r| r.get(0))?;
        type RootRow = (String, i64, Option<i64>, Option<i64>);
        let roots: Vec<RootRow> = self
            .conn
            .prepare("SELECT path,volume,journal,usn FROM roots WHERE scanned_at IS NOT NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut volumes_done = HashSet::new();
        for (path, volume, journal, usn) in &roots {
            control.checkpoint()?;
            let root = PathBuf::from(path);
            let (Some(journal), Some(usn)) = (journal, usn) else {
                report.needs_rescan.push(root);
                continue;
            };
            let Some(vol) = platform::volume(&root).filter(|v| v.serial as i64 == *volume) else { continue };
            // Roots on one volume may have been scanned at different times; replay from the oldest.
            let start = roots
                .iter()
                .filter(|r| r.1 == *volume && r.2 == Some(*journal))
                .filter_map(|r| r.3)
                .min()
                .unwrap_or(*usn);
            if !volumes_done.insert((*volume, *journal)) {
                continue;
            }
            let (mut order, mut seen) = (vec![], HashSet::new());
            let from = JournalPos { journal: *journal as u64, usn: start };
            let next = platform::read_journal(&vol.root, from, &mut |r| {
                if seen.insert(r.file) {
                    order.push(r.file as i64);
                }
            });
            let next = match next {
                Ok(n) => n,
                Err(Error::Refused(_) | Error::Unsupported(_) | Error::Io { .. }) => {
                    report.needs_rescan.push(root);
                    continue;
                }
                Err(e) => return Err(e),
            };
            for id in order {
                control.checkpoint()?;
                self.apply_rename(&vol.root, *volume, id)?;
            }
            self.conn.execute(
                "UPDATE roots SET usn=? WHERE volume=? AND journal=?",
                params![next.usn, volume, journal],
            )?;
        }
        report.moves = self.moves_after(before, 1000)?;
        Ok(report)
    }

    fn apply_rename(&self, vol_root: &Path, volume: i64, fid: i64) -> Result<()> {
        let row: Option<(i64, i64)> = self
            .conn
            .prepare_cached("SELECT id,kind FROM entries WHERE fid=? AND volume=? ORDER BY gone LIMIT 1")?
            .query_row(params![fid, volume], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let known: Option<(String, bool)> = self
            .conn
            .prepare_cached("SELECT path,is_dir FROM known WHERE fid=? AND volume=? ORDER BY seen_at DESC LIMIT 1")?
            .query_row(params![fid, volume], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if row.is_none() && known.is_none() {
            return Ok(());
        }
        // `None` means deleted since, or not accessible to this user.
        let Some(new) = platform::path_by_id(vol_root, fid as u64) else { return Ok(()) };
        if paths::fold(&new.to_string_lossy()).contains("\\$RECYCLE.BIN\\") {
            return Ok(());
        }
        if let Some((old, is_dir)) = known {
            let old = PathBuf::from(old);
            if platform::presence(&old) == Presence::Missing {
                self.record_move(&old, &new, is_dir, "journal")?;
            }
        }
        let Some((id, kind)) = row else { return Ok(()) };
        let Some(old) = self.entry_path(id)? else { return Ok(()) };
        if old == new || platform::presence(&old) != Presence::Missing && paths::key(&old) != paths::key(&new) {
            return Ok(());
        }
        let parent = match new.parent() {
            Some(p) => self.entry_at(p)?,
            None => None,
        };
        let name = new.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match parent {
            Some(p) if p != id => {
                self.conn
                    .prepare_cached("UPDATE entries SET parent=?,name=?,key=?,gone=0 WHERE id=?")?
                    .execute(params![p, name, paths::fold(&name), id])?;
            }
            // Moved out of the indexed area; the history still knows where it went.
            _ => {
                self.conn.execute("UPDATE entries SET gone=? WHERE id=?", params![now(), id])?;
            }
        }
        self.record_move(&old, &new, kind == 1, "journal")?;
        Ok(())
    }
}

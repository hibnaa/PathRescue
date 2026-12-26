//! Finds and ranks possible new locations of a missing file or folder.
//!
//! A candidate's level follows from named pieces of evidence with fixed weights. The number is a
//! sum of points for ordering, not a probability, and is never presented as one.

use crate::error::Result;
use crate::identity::{self, Hints};
use crate::platform;
use crate::store::Store;
use crate::{git, paths};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Little more than a similar name.
    Weak,
    /// Some agreement, or agreement with a contradiction.
    Possible,
    /// Several independent facts agree and none disagrees.
    Strong,
    /// Identity is proven: same file id, a recorded move, or identical content.
    Verified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fact {
    MoveRecorded,
    MoveInferred,
    SameFileId,
    SameContent,
    SameName,
    SameParents,
    SameSize,
    SameModified,
    SameCreated,
    SameChildren,
    /// Files inside a folder have the content they had at the old place.
    SameFiles,
    SameRemote,
    HasCommit,
    MovedTogether,
    OnlyMatch,
    DifferentSize,
    DifferentContent,
    DifferentChildren,
    DifferentRemote,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub fact: Fact,
    pub points: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub path: PathBuf,
    pub level: Level,
    pub points: i32,
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Matches {
    pub candidates: Vec<Candidate>,
    /// The two best candidates are too close to call.
    pub ambiguous: bool,
}

impl Matches {
    /// The only case in which a choice may be made on the user's behalf (still subject to review).
    pub fn preselected(&self) -> Option<&Candidate> {
        self.candidates.first().filter(|c| c.level == Level::Verified && !self.ambiguous)
    }
}

/// Same-named entries compared in the index, and how many of the best are then checked on disk.
const MAX_BY_NAME: usize = 20_000;
const MAX_ON_DISK: usize = 40;
const MAX_RESULTS: usize = 12;
const AMBIGUITY_MARGIN: i32 = 15;

struct Scorer {
    evidence: Vec<Evidence>,
    proven: bool,
    contradiction: bool,
}

impl Scorer {
    fn add(&mut self, fact: Fact, points: i32) {
        self.note(fact, points, None);
    }
    fn note(&mut self, fact: Fact, points: i32, detail: Option<String>) {
        self.evidence.push(Evidence { fact, points, detail });
    }
    fn against(&mut self, fact: Fact, points: i32) {
        self.contradiction = true;
        self.add(fact, -points);
    }
}

/// A prefix relocation already established for another reference.
#[derive(Debug, Clone)]
pub struct Relocation {
    pub old: PathBuf,
    pub new: PathBuf,
}

/// Derives the outermost folder pair that explains `old` → `new`, e.g. `C:\A\x\y` → `D:\B\x\y`
/// becomes `C:\A` → `D:\B`.
pub fn common_relocation(old: &Path, new: &Path) -> Option<Relocation> {
    let (mut a, mut b) = (old, new);
    while let (Some(x), Some(y)) = (a.file_name(), b.file_name()) {
        if paths::fold(&x.to_string_lossy()) != paths::fold(&y.to_string_lossy()) {
            break;
        }
        a = a.parent()?;
        b = b.parent()?;
    }
    (paths::key(a) != paths::key(b)).then(|| Relocation { old: a.into(), new: b.into() })
}

impl Store {
    pub fn find_matches(&self, missing: &Path, hints: &Hints, moved: &[Relocation]) -> Result<Matches> {
        let mut h = hints.clone();
        h.merge(self.recall(missing)?);
        // Path key -> proven / inferred move. `None` for ordinary candidates.
        let mut pool: HashMap<String, (PathBuf, Option<bool>)> = HashMap::new();
        for (p, proven) in self.follow_moves(missing)? {
            pool.insert(paths::key(&p), (p, Some(proven)));
        }
        // A recorded move settles where the item went; looking for namesakes would only add noise.
        let settled = pool.values().any(|(p, mv)| *mv == Some(true) && identity::exists_as(p, h.is_dir));
        let mut offer = |p: PathBuf| {
            pool.entry(paths::key(&p)).or_insert((p, None));
        };
        if let Some(id) = h.id {
            // Usually the file is still on the drive its old path names.
            let old = platform::volume(missing).filter(|v| v.serial == id.volume);
            let volumes = old.map_or_else(platform::volumes, |v| vec![v]);
            for v in volumes.into_iter().filter(|v| v.serial == id.volume && v.persistent_ids) {
                if let Some(p) = platform::path_by_id(&v.root, id.id) {
                    offer(p);
                }
            }
        }
        for r in moved {
            if let Some(rest) = paths::strip(missing, &r.old) {
                offer(paths::join(&r.new, rest));
            }
        }
        // The item itself by name, then folders named like its missing ancestors.
        let mut only_name_match = None;
        for (depth, ancestor) in missing.ancestors().take(if settled { 0 } else { 5 }).enumerate() {
            let Some(name) = ancestor.file_name() else { break };
            if depth > 0 && platform::presence(ancestor) != platform::Presence::Missing {
                break;
            }
            let parent = ancestor.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
            let found = if depth == 0 {
                self.entries_named(&name.to_string_lossy(), &parent, &h)?
            } else {
                self.entries_named(&name.to_string_lossy(), &parent, &Hints { is_dir: Some(true), ..Hints::default() })?
            };
            if depth == 0 && found.len() == 1 {
                only_name_match = self.entry_path(found[0])?.map(|p| paths::key(&p));
            }
            let rest = paths::strip(missing, ancestor).unwrap_or("");
            let mut kept = 0;
            for id in found {
                if kept < MAX_ON_DISK && self.may_contain(id, rest)? {
                    if let Some(p) = self.entry_path(id)? {
                        offer(paths::join(&p, rest));
                        kept += 1;
                    }
                }
            }
        }
        if let Some(remote) = &h.git_remote {
            for p in self.repos_with_remote(remote)? {
                offer(p);
            }
        }
        // Same creation time and size: a renamed file on the same volume keeps both.
        if let (Some(size), Some(mtime), false) = (h.size, h.mtime, h.is_dir == Some(true)) {
            if size > 0 && h.id.is_none() {
                for p in self.entries_with_stat(missing, size, mtime)? {
                    offer(p);
                }
            }
        }

        let gone = paths::key(missing);
        let mut out: Vec<Candidate> = pool
            .into_iter()
            .filter(|(k, (p, _))| *k != gone && !k.contains("\\$RECYCLE.BIN\\") && identity::exists_as(p, h.is_dir))
            .map(|(k, (p, mv))| score(missing, &h, p, mv, moved, only_name_match.as_ref() == Some(&k)))
            .collect();
        out.sort_by(|a, b| {
            (b.level, b.points, a.path.as_os_str().len())
                .cmp(&(a.level, a.points, b.path.as_os_str().len()))
                .then_with(|| a.path.cmp(&b.path))
        });
        out.truncate(MAX_RESULTS);
        let ambiguous = matches!(&out[..], [a, b, ..] if a.level == b.level && a.points - b.points < AMBIGUITY_MARGIN);
        Ok(Matches { candidates: out, ambiguous })
    }

    /// Entries with this name, the most similar first: names like `README.md` exist thousands of times.
    fn entries_named(&self, name: &str, parent: &str, h: &Hints) -> Result<Vec<i64>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT e.id FROM (SELECT id,parent,size,mtime FROM entries
                     WHERE key=?1 AND gone=0 AND kind<>2 AND (?2 IS NULL OR kind=?2) LIMIT ?3) e
                 LEFT JOIN entries p ON p.id=e.parent
                 ORDER BY ifnull(e.mtime=?4,0)*3 + ifnull(e.size=?5,0)*2 + ifnull(p.key=?6,0)*2 DESC, e.id LIMIT 400",
            )?
            .query_map(
                params![
                    paths::fold(name),
                    h.is_dir.map(|d| d as i64),
                    MAX_BY_NAME as i64,
                    h.mtime,
                    h.size.map(|s| s as i64),
                    paths::fold(parent)
                ],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Whether `rest` can exist below a folder, as far as the index knows.
    fn may_contain(&self, folder: i64, rest: &str) -> Result<bool> {
        let mut at = folder;
        for part in rest.split('\\').filter(|p| !p.is_empty()) {
            let next: Option<i64> = self
                .conn
                .prepare_cached("SELECT id FROM entries WHERE parent=? AND key=? AND gone=0 LIMIT 1")?
                .query_row(params![at, paths::fold(part)], |r| r.get(0))
                .optional()?;
            let Some(next) = next else {
                // Skipped folders such as `node_modules` are known by name only.
                let listed: i64 =
                    self.conn.prepare_cached("SELECT listed FROM entries WHERE id=?")?.query_row([at], |r| r.get(0))?;
                return Ok(listed == 0);
            };
            at = next;
        }
        Ok(true)
    }

    fn entries_with_stat(&self, missing: &Path, size: u64, mtime: i64) -> Result<Vec<PathBuf>> {
        // Without an index on size this would be a full table scan, so restrict it to siblings.
        let Some(parent) = missing.parent() else { return Ok(vec![]) };
        let Some(pid) = self.entry_at(parent)? else { return Ok(vec![]) };
        let ids = self
            .conn
            .prepare_cached(
                "SELECT id FROM entries WHERE parent=? AND gone=0 AND kind=0 AND size=? AND mtime=? LIMIT 20",
            )?
            .query_map(params![pid, size as i64, mtime], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        self.paths_of(ids)
    }

    fn repos_with_remote(&self, remote: &str) -> Result<Vec<PathBuf>> {
        let ids = self
            .conn
            .prepare_cached(
                "SELECT r.entry FROM repos r JOIN entries e ON e.id=r.entry WHERE r.remote=? AND e.gone=0 LIMIT 50",
            )?
            .query_map([remote], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        self.paths_of(ids)
    }

    fn paths_of(&self, ids: Vec<i64>) -> Result<Vec<PathBuf>> {
        let mut v = Vec::with_capacity(ids.len());
        for id in ids {
            v.extend(self.entry_path(id)?);
        }
        Ok(v)
    }
}

fn same_file(path: &Path, hash: &str) -> bool {
    platform::meta(path).is_ok_and(|m| !m.is_dir && !m.is_link && !m.is_remote)
        && identity::partial_hash(path).is_ok_and(|h| h == hash)
}

fn score(missing: &Path, h: &Hints, path: PathBuf, mv: Option<bool>, moved: &[Relocation], only: bool) -> Candidate {
    let mut s = Scorer { evidence: vec![], proven: false, contradiction: false };
    match mv {
        Some(true) => {
            s.proven = true;
            s.add(Fact::MoveRecorded, 100);
        }
        Some(false) => s.add(Fact::MoveInferred, 45),
        None => {}
    }
    let meta = platform::meta(&path).ok();
    if let (Some(a), Some(b)) = (h.id, meta.as_ref().and_then(|m| m.id)) {
        // FAT volumes reuse ids; there the creation time has to agree as well.
        if a == b && (h.ctime.is_none() || h.ctime == meta.as_ref().map(|m| m.ctime)) {
            s.proven = true;
            s.add(Fact::SameFileId, 100);
        }
    }

    let tail = missing
        .components()
        .rev()
        .zip(path.components().rev())
        .take_while(|(a, b)| {
            paths::fold(&a.as_os_str().to_string_lossy()) == paths::fold(&b.as_os_str().to_string_lossy())
        })
        .count() as i32;
    if tail > 0 {
        s.add(Fact::SameName, 20);
    }
    if tail > 1 {
        s.note(Fact::SameParents, (8 * (tail - 1)).min(24), Some((tail - 1).to_string()));
    }
    if only && tail > 0 {
        s.add(Fact::OnlyMatch, 10);
    }

    if let Some(m) = meta.as_ref().filter(|m| !m.is_dir) {
        match h.size {
            // Shortcuts record only the low 32 bits of the size.
            Some(size) if size == m.size || size == m.size & 0xFFFF_FFFF && m.size > 0xFFFF_FFFF => {
                if size > 0 {
                    s.add(Fact::SameSize, 20);
                }
            }
            Some(_) => s.against(Fact::DifferentSize, 30),
            None => {}
        }
        // Two seconds of tolerance for copies through FAT volumes. A file whose size changed was written
        // to, so an equal time is then a coincidence.
        let resized = s.evidence.iter().any(|e| e.fact == Fact::DifferentSize);
        if !resized && h.mtime.is_some_and(|t| (t - m.mtime).abs() <= 20_000_000) {
            s.add(Fact::SameModified, 20);
        }
        if let (Some(want), true, false) = (&h.hash, h.size == Some(m.size), m.is_remote) {
            match identity::partial_hash(&path) {
                Ok(got) if got == *want && m.size >= 256 => {
                    s.proven = true;
                    s.add(Fact::SameContent, 90);
                }
                Ok(got) if got == *want => s.add(Fact::SameContent, 20),
                Ok(_) => s.against(Fact::DifferentContent, 40),
                Err(_) => {}
            }
        }
    }
    if h.ctime.is_some_and(|t| t != 0 && meta.as_ref().is_some_and(|m| m.ctime == t)) {
        s.add(Fact::SameCreated, 15);
    }

    if meta.as_ref().is_some_and(|m| m.is_dir) {
        let n = h.children.len();
        if n > 0 {
            let hit = h.children.iter().filter(|c| path.join(c).symlink_metadata().is_ok()).count();
            let detail = Some(format!("{hit}/{n}"));
            if hit * 5 < n && n >= 3 {
                s.contradiction = true;
                s.note(Fact::DifferentChildren, -30, detail);
            } else if hit > 0 {
                let weight = 40.0 * (hit as f64 / n as f64) * (n as f64 / 3.0).min(1.0);
                s.note(Fact::SameChildren, weight.round() as i32, detail);
            }
        }
        // Not a proof: the folder may be an old copy next to a deleted original.
        let equal = h.samples.iter().filter(|(n, x)| same_file(&path.join(n), x)).count();
        if equal >= 3 && equal * 2 >= h.samples.len() {
            s.note(Fact::SameFiles, 35, Some(format!("{equal}/{}", h.samples.len())));
        }
        if let Some(want) = &h.git_remote {
            match git::read(&path).and_then(|r| r.remote) {
                Some(got) if got == *want => s.note(Fact::SameRemote, 30, Some(got)),
                Some(got) => {
                    s.contradiction = true;
                    s.note(Fact::DifferentRemote, -40, Some(got));
                }
                None => {}
            }
        }
        if h.git_commit.as_ref().is_some_and(|c| git::has_commit(&path, c)) {
            s.add(Fact::HasCommit, 35);
        }
    }
    let together = moved.iter().any(|r| {
        paths::strip(missing, &r.old).is_some_and(|rest| paths::key(&paths::join(&r.new, rest)) == paths::key(&path))
    });
    if together && !s.proven {
        s.add(Fact::MovedTogether, 30);
    }

    let points = s.evidence.iter().map(|e| e.points).sum();
    let level = match (s.proven, s.contradiction) {
        (true, false) => Level::Verified,
        // The same file may legitimately have been edited since; identity still holds.
        (true, true) if s.evidence.iter().any(|e| matches!(e.fact, Fact::SameFileId | Fact::MoveRecorded)) => {
            Level::Strong
        }
        (_, true) => {
            if points >= 35 {
                Level::Possible
            } else {
                Level::Weak
            }
        }
        _ if points >= 60 => Level::Strong,
        _ if points >= 35 => Level::Possible,
        _ => Level::Weak,
    };
    Candidate { path, level, points, evidence: s.evidence }
}

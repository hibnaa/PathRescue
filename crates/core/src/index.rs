//! File system index: a parallel, incremental, cancellable directory walk.
//!
//! Worker threads only talk to the file system; the calling thread owns the database. A directory
//! whose modification time has not changed is not enumerated again, only its known sub-directories
//! are visited. Links are recorded but never followed, so cycles cannot occur.

use crate::error::{Error, Result};
use crate::platform::{self, Entry, Meta};
use crate::store::{now, Store};
use crate::{git, paths};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_EXCLUDES: &[&str] =
    &["$Recycle.Bin", "System Volume Information", "Windows", "WinSxS", "node_modules", ".git", "$WinREAgent"];

const KIND_FILE: i64 = 0;
const KIND_DIR: i64 = 1;
const KIND_LINK: i64 = 2;
const GONE_RETENTION_SECS: i64 = 180 * 24 * 3600;

/// Shared pause/cancel switch.
#[derive(Default)]
pub struct Control {
    state: Mutex<(bool, bool)>,
    wake: Condvar,
}

impl Control {
    pub fn cancel(&self) {
        self.state.lock().unwrap().1 = true;
        self.wake.notify_all();
    }
    pub fn set_paused(&self, paused: bool) {
        self.state.lock().unwrap().0 = paused;
        self.wake.notify_all();
    }
    pub fn is_paused(&self) -> bool {
        self.state.lock().unwrap().0
    }
    pub fn is_cancelled(&self) -> bool {
        self.state.lock().unwrap().1
    }
    /// Blocks while paused; returns an error once cancelled.
    pub fn checkpoint(&self) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        while s.0 && !s.1 {
            s = self.wake.wait(s).unwrap();
        }
        if s.1 {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub dirs: u64,
    pub unchanged_dirs: u64,
    pub entries: u64,
    pub denied: u64,
    pub current: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScanReport {
    pub progress: Progress,
    pub added: u64,
    pub removed: u64,
    pub moved: u64,
    pub millis: u64,
    pub cancelled: bool,
    pub offline_roots: Vec<PathBuf>,
}

pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    pub excludes: Vec<String>,
    /// Enumerate every directory even if it looks unchanged.
    pub full: bool,
    pub threads: usize,
    pub background: bool,
}

impl ScanOptions {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        ScanOptions {
            roots,
            excludes: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
            full: false,
            threads: std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4)),
            background: false,
        }
    }
}

struct Job {
    id: i64,
    path: PathBuf,
    listed: i64,
}

enum Outcome {
    Unchanged,
    Listed { mtime: i64, entries: Vec<Entry>, repo: Option<git::Repo> },
    Failed,
}

/// Work stack. Last-in first-out keeps the frontier, and therefore memory, small.
#[derive(Default)]
struct Queue {
    state: Mutex<(Vec<Job>, bool)>,
    wake: Condvar,
}

impl Queue {
    fn push(&self, jobs: impl IntoIterator<Item = Job>) {
        self.state.lock().unwrap().0.extend(jobs);
        self.wake.notify_all();
    }
    fn close(&self) {
        self.state.lock().unwrap().1 = true;
        self.wake.notify_all();
    }
    fn pop(&self) -> Option<Job> {
        let mut s = self.state.lock().unwrap();
        loop {
            if s.1 {
                return None;
            }
            if let Some(j) = s.0.pop() {
                return Some(j);
            }
            s = self.wake.wait(s).unwrap();
        }
    }
}

fn visit(job: &Job, full: bool) -> Outcome {
    // Read the time before listing: a change in between makes the next scan look again.
    let Ok(m) = platform::meta(&job.path) else { return Outcome::Failed };
    if !full && job.listed != 0 && job.listed == m.mtime {
        return Outcome::Unchanged;
    }
    let mut entries = vec![];
    if platform::list_dir(&job.path, &mut |e| entries.push(e)).is_err() {
        return Outcome::Failed;
    }
    let repo = entries.iter().any(|e| e.meta.is_dir && e.name == ".git").then(|| git::read(&job.path)).flatten();
    Outcome::Listed { mtime: m.mtime, entries, repo }
}

fn kind_of(m: &Meta) -> i64 {
    match (m.is_link, m.is_dir) {
        (true, _) => KIND_LINK,
        (_, true) => KIND_DIR,
        _ => KIND_FILE,
    }
}

struct Row {
    id: i64,
    name: String,
    kind: i64,
    size: i64,
    mtime: i64,
    ctime: i64,
    fid: i64,
    listed: i64,
    gone: i64,
}

/// Removes roots that are nested inside other roots.
pub fn distinct_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = roots.iter().map(|r| paths::normalize(&r.to_string_lossy())).collect();
    v.sort_by_key(|p| p.as_os_str().len());
    let mut out: Vec<PathBuf> = vec![];
    for p in v {
        if !out.iter().any(|o| paths::strip(&p, o).is_some()) {
            out.push(p);
        }
    }
    out
}

impl Store {
    pub fn scan(
        &self,
        opt: &ScanOptions,
        control: &Control,
        on_progress: &mut dyn FnMut(&Progress),
    ) -> Result<ScanReport> {
        let started = Instant::now();
        let mut report = ScanReport::default();
        let mut fresh = self.conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM entries)", [], |r| r.get(0))?;
        if fresh {
            // Building the indexes once at the end is much cheaper than maintaining them.
            self.drop_indexes()?;
        }
        let first_new = self.next_id()?;
        let mut rescanned = false;
        let result = (|| {
            for root in distinct_roots(&opt.roots) {
                if !matches!(platform::presence(&root), platform::Presence::Dir) {
                    report.offline_roots.push(root);
                    continue;
                }
                let seen: bool = self
                    .conn
                    .query_row(
                        "SELECT 1 FROM roots WHERE path=? AND scanned_at IS NOT NULL",
                        [root.to_string_lossy()],
                        |_| Ok(true),
                    )
                    .optional()?
                    .unwrap_or(false);
                rescanned |= seen;
                if seen && fresh {
                    self.create_indexes()?;
                    fresh = false;
                }
                self.scan_root(&root, opt, control, on_progress, &mut report, fresh)?;
            }
            Ok(())
        })();
        self.create_indexes()?;
        match result {
            Ok(()) => {}
            Err(Error::Cancelled) => report.cancelled = true,
            Err(e) => return Err(e),
        }
        if rescanned && !report.cancelled {
            report.moved += self.infer_moves(first_new)?;
            self.purge_gone()?;
        }
        self.conn.execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(PASSIVE);")?;
        on_progress(&report.progress);
        report.millis = started.elapsed().as_millis() as u64;
        Ok(report)
    }

    fn next_id(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COALESCE(MAX(id),0)+1 FROM entries", [], |r| r.get(0))?)
    }

    fn scan_root(
        &self,
        root: &Path,
        opt: &ScanOptions,
        control: &Control,
        on_progress: &mut dyn FnMut(&Progress),
        report: &mut ScanReport,
        fresh: bool,
    ) -> Result<()> {
        let m = platform::meta(root)?;
        let fid = m.id.map_or((0, 0), |i| (i.volume, i.id as i64));
        let volume = fid.0 as i64;
        let name = root.to_string_lossy().into_owned();
        // Remember the journal position first, so changes made during the scan are replayed later.
        let lasting = platform::volume(root).filter(|v| v.persistent_ids);
        // FAT and exFAT do not update a folder's time when its contents change.
        let full = opt.full || lasting.is_none();
        let journal = lasting.and_then(|v| platform::journal_position(&v.root).ok());
        let mut next_id = self.next_id()?;
        let root_row: Option<(i64, i64)> = self
            .conn
            .query_row(
                "SELECT e.id, e.listed FROM roots r JOIN entries e ON e.id=r.entry WHERE r.path=? AND r.volume=?",
                params![name, volume],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (root_id, listed) = match root_row {
            Some(r) => r,
            None => {
                self.conn.execute(
                    "INSERT INTO entries VALUES(?,0,?,?,?,0,?,?,?,?,0,0)",
                    params![next_id, name, paths::fold(&name), KIND_DIR, m.mtime, m.ctime, volume, fid.1],
                )?;
                self.conn.execute(
                    "INSERT INTO roots(path,entry,volume) VALUES(?,?,?)
                     ON CONFLICT(path) DO UPDATE SET entry=excluded.entry, volume=excluded.volume, scanned_at=NULL",
                    params![name, next_id, volume],
                )?;
                next_id += 1;
                (next_id - 1, 0)
            }
        };

        let excludes: HashSet<String> = opt.excludes.iter().map(|e| paths::fold(e)).collect();
        let own_dir = paths::key(self.dir());
        let queue = Queue::default();
        queue.push([Job { id: root_id, path: root.to_path_buf(), listed }]);
        let (tx, rx) = sync_channel::<(Job, Outcome)>(64);

        std::thread::scope(|scope| -> Result<()> {
            for _ in 0..opt.threads.max(1) {
                let (tx, queue) = (tx.clone(), &queue);
                scope.spawn(move || {
                    if opt.background {
                        platform::lower_thread_priority();
                    }
                    while let Some(job) = queue.pop() {
                        if control.checkpoint().is_err() {
                            break;
                        }
                        let out = visit(&job, full);
                        if tx.send((job, out)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            let mut run = || -> Result<()> {
                let mut pending = 1usize;
                let mut in_tx = false;
                let (mut last_commit, mut last_report) = (Instant::now(), Instant::now());
                let res = (|| -> Result<()> {
                    while pending > 0 {
                        control.checkpoint()?;
                        let Ok((job, outcome)) = rx.recv() else { return Err(Error::Cancelled) };
                        pending -= 1;
                        if !in_tx {
                            self.conn.execute_batch("BEGIN IMMEDIATE")?;
                            in_tx = true;
                            last_commit = Instant::now();
                        }
                        report.progress.dirs += 1;
                        let mut jobs = vec![];
                        match outcome {
                            Outcome::Failed => report.progress.denied += 1,
                            Outcome::Unchanged => {
                                report.progress.unchanged_dirs += 1;
                                let mut st = self.conn.prepare_cached(
                                    "SELECT id,name,key,listed FROM entries WHERE parent=? AND kind=1 AND gone=0",
                                )?;
                                let mut rows = st.query([job.id])?;
                                while let Some(r) = rows.next()? {
                                    if !excludes.contains(&r.get::<_, String>(2)?) {
                                        let path = job.path.join(r.get::<_, String>(1)?);
                                        jobs.push(Job { id: r.get(0)?, path, listed: r.get(3)? });
                                    }
                                }
                            }
                            Outcome::Listed { mtime, entries, repo } => {
                                report.progress.entries += entries.len() as u64;
                                self.reconcile(&job, entries, volume, fresh, &mut next_id, report, &mut jobs)?;
                                self.conn
                                    .prepare_cached("UPDATE entries SET listed=?, mtime=? WHERE id=?")?
                                    .execute(params![mtime, mtime, job.id])?;
                                if let Some(r) = repo {
                                    self.conn
                                        .prepare_cached("INSERT OR REPLACE INTO repos VALUES(?,?,?)")?
                                        .execute(params![job.id, r.remote, r.head])?;
                                }
                                jobs.retain(|j: &Job| {
                                    let n = j.path.file_name().map(|n| paths::fold(&n.to_string_lossy()));
                                    n.is_some_and(|n| !excludes.contains(&n)) && paths::key(&j.path) != own_dir
                                });
                            }
                        }
                        pending += jobs.len();
                        queue.push(jobs);
                        if last_report.elapsed() > Duration::from_millis(100) {
                            report.progress.current = job.path.to_string_lossy().into_owned();
                            on_progress(&report.progress);
                            last_report = Instant::now();
                        }
                        if last_commit.elapsed() > Duration::from_millis(750) {
                            self.conn.execute_batch("COMMIT")?;
                            in_tx = false;
                        }
                    }
                    Ok(())
                })();
                if in_tx {
                    // Partial results are valid: unfinished directories keep `listed = 0`.
                    self.conn.execute_batch(if matches!(res, Ok(()) | Err(Error::Cancelled)) {
                        "COMMIT"
                    } else {
                        "ROLLBACK"
                    })?;
                }
                res
            };
            let r = run();
            queue.close();
            drop(rx);
            r
        })?;
        self.conn.execute(
            "UPDATE roots SET scanned_at=?, journal=?, usn=? WHERE path=?",
            params![now(), journal.map(|j| j.0.journal as i64), journal.map(|j| j.0.usn), name],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn reconcile(
        &self,
        job: &Job,
        entries: Vec<Entry>,
        volume: i64,
        fresh: bool,
        next_id: &mut i64,
        report: &mut ScanReport,
        jobs: &mut Vec<Job>,
    ) -> Result<()> {
        let mut known: HashMap<String, Row> = HashMap::new();
        if !fresh && job.listed != 0 || !fresh && self.has_children(job.id)? {
            let mut st = self
                .conn
                .prepare_cached("SELECT id,name,kind,size,mtime,ctime,fid,listed,gone FROM entries WHERE parent=?")?;
            let mut rows = st.query([job.id])?;
            while let Some(r) = rows.next()? {
                let row = Row {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: r.get(2)?,
                    size: r.get(3)?,
                    mtime: r.get(4)?,
                    ctime: r.get(5)?,
                    fid: r.get(6)?,
                    listed: r.get(7)?,
                    gone: r.get(8)?,
                };
                known.insert(row.name.clone(), row);
            }
        }
        let mut insert = self.conn.prepare_cached("INSERT INTO entries VALUES(?,?,?,?,?,?,?,?,?,?,0,0)")?;
        for e in entries {
            let m = &e.meta;
            let (kind, size) = (kind_of(m), m.size as i64);
            let fid = m.id.map_or(0, |i| i.id as i64);
            let old = known.remove(&e.name);
            let (id, listed) = match old {
                Some(r) if r.fid == fid || r.kind == KIND_FILE && kind == KIND_FILE => {
                    if (r.kind, r.size, r.mtime, r.ctime, r.fid, r.gone) != (kind, size, m.mtime, m.ctime, fid, 0) {
                        self.conn
                            .prepare_cached("UPDATE entries SET kind=?,size=?,mtime=?,ctime=?,fid=?,gone=0 WHERE id=?")?
                            .execute(params![kind, size, m.mtime, m.ctime, fid, r.id])?;
                    }
                    (r.id, r.listed)
                }
                other => {
                    // A different directory now has this name: keep the old row as history.
                    if let Some(r) = other {
                        self.mark_gone(r.id)?;
                    }
                    let path = job.path.join(&e.name);
                    let moved = if fresh || fid == 0 { None } else { self.adopt(volume, fid, job.id, &e.name, &path)? };
                    match moved {
                        Some(x) => {
                            report.moved += 1;
                            x
                        }
                        None => {
                            let id = *next_id;
                            *next_id += 1;
                            insert.execute(params![
                                id,
                                job.id,
                                e.name,
                                paths::fold(&e.name),
                                kind,
                                size,
                                m.mtime,
                                m.ctime,
                                volume,
                                fid
                            ])?;
                            report.added += 1;
                            (id, 0)
                        }
                    }
                }
            };
            if kind == KIND_DIR {
                jobs.push(Job { id, path: job.path.join(&e.name), listed });
            }
        }
        for r in known.into_values().filter(|r| r.gone == 0) {
            self.mark_gone(r.id)?;
            report.removed += 1;
        }
        Ok(())
    }

    fn has_children(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM entries WHERE parent=?)")?
            .query_row([id], |r| r.get(0))?)
    }

    fn mark_gone(&self, id: i64) -> Result<()> {
        self.conn.prepare_cached("UPDATE entries SET gone=? WHERE id=?")?.execute(params![now(), id])?;
        Ok(())
    }

    /// If a known entry with this identity disappeared from its old place, re-attach its row (and
    /// with it the whole known subtree) at the new place and record the move.
    pub(crate) fn adopt(
        &self,
        volume: i64,
        fid: i64,
        parent: i64,
        name: &str,
        path: &Path,
    ) -> Result<Option<(i64, i64)>> {
        let rows: Vec<(i64, i64, i64)> = self
            .conn
            .prepare_cached("SELECT id,kind,listed FROM entries WHERE fid=? AND volume=?")?
            .query_map(params![fid, volume], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, kind, listed) in rows {
            let Some(old) = self.entry_path(id)? else { continue };
            // Hard links share an id; only an entry that left its old place has moved.
            if paths::key(&old) != paths::key(path) && platform::presence(&old) != platform::Presence::Missing {
                continue;
            }
            if self.is_below(parent, id)? {
                continue;
            }
            self.conn
                .prepare_cached("UPDATE entries SET parent=?,name=?,key=?,gone=0 WHERE id=?")?
                .execute(params![parent, name, paths::fold(name), id])?;
            self.record_move(&old, path, kind == KIND_DIR, "file_id")?;
            return Ok(Some((id, listed)));
        }
        Ok(None)
    }

    fn is_below(&self, mut id: i64, ancestor: i64) -> Result<bool> {
        for _ in 0..4096 {
            if id == ancestor {
                return Ok(true);
            }
            match self.parent_of(id)? {
                Some((p, _)) if p != 0 => id = p,
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    fn parent_of(&self, id: i64) -> Result<Option<(i64, String)>> {
        Ok(self
            .conn
            .prepare_cached("SELECT parent,name FROM entries WHERE id=?")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    pub fn entry_path(&self, id: i64) -> Result<Option<PathBuf>> {
        let mut names = vec![];
        let mut at = id;
        for _ in 0..4096 {
            let Some((parent, name)) = self.parent_of(at)? else { return Ok(None) };
            names.push(name);
            if parent == 0 {
                return Ok(Some(names.iter().rev().collect()));
            }
            at = parent;
        }
        Ok(None)
    }

    /// Finds the row for a path, including rows of entries that no longer exist.
    pub fn entry_at(&self, path: &Path) -> Result<Option<i64>> {
        let roots: Vec<(String, i64)> = self
            .conn
            .prepare_cached("SELECT path,entry FROM roots")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (root, entry) in roots {
            let Some(rest) = paths::strip(path, Path::new(&root)) else { continue };
            let mut at = entry;
            let mut ok = true;
            for part in rest.split('\\').filter(|p| !p.is_empty()) {
                let next: Option<i64> = self
                    .conn
                    .prepare_cached(
                        "SELECT id FROM entries WHERE parent=? AND key=? ORDER BY gone=0 DESC, gone DESC LIMIT 1",
                    )?
                    .query_row(params![at, paths::fold(part)], |r| r.get(0))
                    .optional()?;
                match next {
                    Some(n) => at = n,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                return Ok(Some(at));
            }
        }
        Ok(None)
    }

    pub(crate) fn child_names(&self, id: i64, limit: usize) -> Result<Vec<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT name FROM entries WHERE parent=? AND gone=0 ORDER BY key LIMIT ?")?
            .query_map(params![id, limit as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Cross-volume moves are a copy plus a delete, so identities change. Something that vanished
    /// while an equal, uniquely matching entry appeared on another volume is recorded as inferred.
    fn infer_moves(&self, first_new: i64) -> Result<u64> {
        let gone: Vec<(i64, String, i64, i64, i64, i64)> = self
            .conn
            .prepare(
                "SELECT g.id,g.key,g.kind,g.size,g.mtime,g.volume FROM entries g LEFT JOIN entries p ON p.id=g.parent
                 WHERE g.gone>=? AND g.kind<2 AND COALESCE(p.gone,0)=0 LIMIT 5000",
            )?
            .query_map([now() - 24 * 3600], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut n = 0;
        for (id, key, kind, size, mtime, volume) in gone {
            let found: Vec<i64> = self
                .conn
                .prepare_cached(
                    "SELECT id FROM entries WHERE key=? AND id>=? AND kind=? AND volume<>? AND gone=0 LIMIT 20",
                )?
                .query_map(params![key, first_new, kind, volume], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut hits = vec![];
            for c in found {
                let same = if kind == KIND_FILE {
                    let (s, m): (i64, i64) =
                        self.conn.query_row("SELECT size,mtime FROM entries WHERE id=?", [c], |r| {
                            Ok((r.get(0)?, r.get(1)?))
                        })?;
                    // FAT stores times in two-second steps.
                    s == size && size > 0 && (m - mtime).abs() <= 20_000_000
                } else {
                    let (a, b) = (self.child_names(id, 200)?, self.child_names(c, 200)?);
                    let b: HashSet<_> = b.iter().map(|s| paths::fold(s)).collect();
                    let common = a.iter().filter(|x| b.contains(&paths::fold(x))).count();
                    a.len() >= 2 && common * 10 >= a.len() * 8
                };
                if same {
                    hits.push(c);
                }
            }
            if let [one] = hits[..] {
                if let (Some(a), Some(b)) = (self.entry_path(id)?, self.entry_path(one)?) {
                    n += self.record_move(&a, &b, kind == KIND_DIR, "inferred")? as u64;
                }
            }
        }
        Ok(n)
    }

    fn purge_gone(&self) -> Result<()> {
        self.conn.execute(
            "WITH RECURSIVE dead(id) AS (
                SELECT id FROM entries WHERE gone<>0 AND gone<?1
                UNION SELECT e.id FROM entries e JOIN dead d ON e.parent=d.id)
             DELETE FROM entries WHERE id IN dead",
            [now() - GONE_RETENTION_SECS],
        )?;
        self.conn.execute("DELETE FROM repos WHERE entry NOT IN (SELECT id FROM entries)", [])?;
        Ok(())
    }

    /// Forgets roots that are no longer configured, together with everything below them.
    pub fn retain_roots(&self, keep: &[PathBuf]) -> Result<()> {
        let keep: HashSet<String> = distinct_roots(keep).iter().map(|p| paths::key(p)).collect();
        let roots: Vec<(String, i64)> = self
            .conn
            .prepare("SELECT path,entry FROM roots")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let drop: Vec<_> = roots.iter().filter(|(p, _)| !keep.contains(&paths::key(Path::new(p)))).collect();
        if drop.len() == roots.len() && !drop.is_empty() {
            self.conn.execute_batch("DELETE FROM entries; DELETE FROM repos; DELETE FROM roots;")?;
            return Ok(());
        }
        for (path, entry) in drop {
            self.conn.execute(
                "WITH RECURSIVE t(id) AS (SELECT ?1 UNION SELECT e.id FROM entries e JOIN t ON e.parent=t.id)
                 DELETE FROM entries WHERE id IN t",
                [entry],
            )?;
            self.conn.execute("DELETE FROM roots WHERE path=?", [path])?;
        }
        Ok(())
    }

    pub fn index_stats(&self) -> Result<IndexStats> {
        let roots = self
            .conn
            .prepare("SELECT path,scanned_at FROM roots ORDER BY path")?
            .query_map([], |r| Ok(RootInfo { path: r.get(0)?, scanned_at: r.get(1)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(IndexStats {
            roots,
            entries: self.conn.query_row("SELECT COUNT(*) FROM entries", [], |r| r.get::<_, i64>(0))? as u64,
            moves: self.conn.query_row("SELECT COUNT(*) FROM moves", [], |r| r.get::<_, i64>(0))? as u64,
            db_bytes: std::fs::metadata(self.dir().join("pathrescue.db")).map_or(0, |m| m.len()),
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RootInfo {
    pub path: String,
    pub scanned_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexStats {
    pub roots: Vec<RootInfo>,
    pub entries: u64,
    pub moves: u64,
    pub db_bytes: u64,
}

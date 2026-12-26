//! Transactional repairs with a write-ahead journal, verified backups and rollback.
//!
//! Layout of `<data>/backups/<id>/`:
//! * `plan.json`   – immutable description of every operation, including old and new values
//! * `<n>.bak`     – byte-exact copy of the file touched by operation `n`
//! * `journal.log` – append-only, flushed before and after every change
//!
//! There is no system-wide atomicity across several files on Windows. The journal makes an
//! interrupted repair detectable and reversible instead.

use crate::error::{Error, IoExt, Result};
use crate::formats::{self, text, Format, TextEdit};
use crate::identity::full_hash;
use crate::paths;
use crate::platform::{self, Presence};
use crate::store::now;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub old: String,
    pub new: String,
}

/// One value inside a SQLite database, addressed by a unique key column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub table: String,
    pub key_column: String,
    pub key: String,
    /// Further `column = value` conditions for tables with composite keys.
    #[serde(default)]
    pub and: Vec<(String, i64)>,
    pub column: String,
    pub edit: CellEdit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellEdit {
    Value(Change),
    /// The cell holds a JSON document of which only some values change.
    Json(Vec<TextEdit>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    EditText {
        path: PathBuf,
        format: Format,
        edits: Vec<TextEdit>,
        /// Session logs are ordered by modification time, so it must survive.
        keep_mtime: bool,
    },
    EditShortcut {
        path: PathBuf,
        target: Option<Change>,
        working_dir: Option<Change>,
        icon: Option<Change>,
    },
    EditSqlite {
        path: PathBuf,
        cells: Vec<Cell>,
    },
    CreateDir {
        path: PathBuf,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    /// Removes a directory only if it is empty.
    RemoveDir {
        path: PathBuf,
    },
}

impl Op {
    pub fn path(&self) -> &Path {
        match self {
            Op::EditText { path, .. }
            | Op::EditShortcut { path, .. }
            | Op::EditSqlite { path, .. }
            | Op::CreateDir { path }
            | Op::RemoveDir { path }
            | Op::Rename { from: path, .. } => path,
        }
    }

    fn is_file_edit(&self) -> bool {
        matches!(self, Op::EditText { .. } | Op::EditShortcut { .. })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub created_at: i64,
    pub adapter: String,
    pub fixes: Vec<Fix>,
    pub ops: Vec<Op>,
    /// Hash of every edited file when the preview was made.
    pub hashes: HashMap<PathBuf, String>,
    /// Programs that must not be running while this plan is applied.
    #[serde(default)]
    pub processes: Vec<String>,
    /// Things the plan deliberately leaves alone, as message codes with arguments.
    #[serde(default)]
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub old: PathBuf,
    pub new: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub code: String,
    pub arg: String,
}

impl Note {
    pub fn new(code: &str, arg: impl ToString) -> Note {
        Note { code: code.into(), arg: arg.to_string() }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "snake_case")]
enum Event {
    Prepared,
    Begin {
        op: usize,
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        locators: Vec<Vec<String>>,
    },
    Committed,
    Undone {
        op: usize,
    },
    Conflict {
        op: usize,
        message: String,
    },
    RolledBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Backups were being made; no user file was touched.
    Prepared,
    Committed,
    /// Interrupted while applying or rolling back.
    Incomplete,
    RolledBack,
    /// Some operations could not be undone because the files changed since.
    Conflicted,
    /// The records of this repair fail their checksum, so nothing is restored from them.
    Damaged,
}

#[derive(Debug, Clone, Serialize)]
pub struct Record {
    pub id: String,
    pub created_at: i64,
    pub adapter: String,
    pub state: State,
    pub fixes: Vec<Fix>,
    pub ops: usize,
    pub files: Vec<PathBuf>,
    pub conflicts: Vec<String>,
    pub backup_bytes: u64,
}

#[derive(Default)]
struct Log {
    prepared: bool,
    committed: bool,
    rolled_back: bool,
    begun: HashMap<usize, (Option<String>, Vec<Vec<String>>)>,
    undone: Vec<usize>,
    conflicts: Vec<(usize, String)>,
}

/// Crash injection for tests. Compiled out of release builds.
fn crash_point(name: &str) {
    if cfg!(debug_assertions) && std::env::var("PATHRESCUE_TEST_CRASH").is_ok_and(|v| v == name) {
        std::process::abort();
    }
}

/// Debug builds let the UI tests pretend that certain programs are (or are not) running.
fn running_processes() -> Vec<String> {
    match std::env::var("PATHRESCUE_TEST_PROCESSES") {
        Ok(v) if cfg!(debug_assertions) => v.split(',').map(|s| s.to_lowercase()).collect(),
        _ => platform::running_processes(),
    }
}

pub struct Engine {
    dir: PathBuf,
    processes: Box<dyn Fn() -> Vec<String> + Send + Sync>,
}

const MAX_DB_COPY: u64 = 512 << 20;

impl Engine {
    pub fn new(data_dir: &Path) -> Engine {
        Engine { dir: data_dir.join("backups"), processes: Box::new(running_processes) }
    }

    pub fn with_processes(mut self, f: impl Fn() -> Vec<String> + Send + Sync + 'static) -> Engine {
        self.processes = Box::new(f);
        self
    }

    /// Completes a plan by recording the current content of every file it edits.
    pub fn seal(
        &self,
        adapter: &str,
        fixes: Vec<Fix>,
        ops: Vec<Op>,
        processes: Vec<String>,
        notes: Vec<Note>,
    ) -> Result<Plan> {
        let mut hashes = HashMap::new();
        for op in ops.iter().filter(|o| o.is_file_edit()) {
            hashes.insert(op.path().to_path_buf(), full_hash(op.path())?);
        }
        let mut h = blake3::Hasher::new();
        h.update(
            &std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_le_bytes(),
        );
        h.update(&std::process::id().to_le_bytes());
        h.update(serde_json::to_string(&ops).expect("plan").as_bytes());
        let id = format!("{}-{}", now(), &h.finalize().to_hex()[..10]);
        Ok(Plan { id, created_at: now(), adapter: adapter.into(), fixes, ops, hashes, processes, notes })
    }

    pub fn blocking_processes(&self, plan: &Plan) -> Vec<String> {
        let running = (self.processes)();
        plan.processes.iter().filter(|p| running.contains(&p.to_lowercase())).cloned().collect()
    }

    /// Everything that can be checked without changing anything.
    pub fn preflight(&self, plan: &Plan) -> Result<()> {
        if let Some(p) = self.blocking_processes(plan).first() {
            return Err(Error::InUse(PathBuf::from(p)));
        }
        for f in &plan.fixes {
            if !matches!(platform::presence(&f.new), Presence::File | Presence::Dir) {
                return Err(Error::Refused(format!("{} does not exist", f.new.display())));
            }
        }
        for op in &plan.ops {
            match op {
                Op::EditText { path, .. } | Op::EditShortcut { path, .. } => {
                    if platform::meta(path)?.is_link {
                        return Err(Error::Refused(format!("{} is a link", path.display())));
                    }
                    if platform::link_count(path)? > 1 {
                        return Err(Error::Refused(format!("{} has several hard links", path.display())));
                    }
                    if plan.hashes.get(path) != Some(&full_hash(path)?) {
                        return Err(Error::Changed(path.clone()));
                    }
                    if let Op::EditText { format, edits, .. } = op {
                        let (_, t) = text::decode(&fs::read(path).at(path)?)?;
                        formats::apply(*format, &t, edits)?;
                    }
                }
                Op::EditSqlite { path, cells } => {
                    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                    c.busy_timeout(Duration::from_millis(500))?;
                    for cell in cells {
                        next_cell_value(&read_cell(&c, cell)?, &cell.edit).map_err(|_| Error::Changed(path.clone()))?;
                    }
                }
                Op::CreateDir { .. } | Op::RemoveDir { .. } => {}
                Op::Rename { from, to } => {
                    if from.symlink_metadata().is_err() {
                        return Err(Error::Changed(from.clone()));
                    }
                    if to.symlink_metadata().is_ok() {
                        return Err(Error::Refused(format!("{} already exists", to.display())));
                    }
                }
            }
        }
        Ok(())
    }

    /// Applies a plan. On failure everything done so far is rolled back before returning.
    pub fn apply(&self, plan: &Plan) -> Result<Record> {
        let _lock = self.lock()?;
        if let Some(r) = self.history()?.iter().find(|r| r.state == State::Incomplete) {
            return Err(Error::Refused(format!("repair {} was interrupted; restore it first", r.id)));
        }
        if self.txn(&plan.id)?.exists() {
            return Err(Error::Refused("this plan was already applied".into()));
        }
        self.preflight(plan)?;
        self.prepare(plan)?;
        crash_point("prepared");
        let mut journal = self.journal(&plan.id)?;
        for (i, op) in plan.ops.iter().enumerate() {
            if let Err(e) = self.execute(plan, i, op, &mut journal) {
                drop(journal);
                let undo = self.undo(&plan.id);
                return Err(match undo {
                    Ok(_) => e,
                    Err(u) => Error::Refused(format!("{e}; restoring the original files also failed: {u}")),
                });
            }
            crash_point(&format!("done:{i}"));
        }
        log(&mut journal, &Event::Committed)?;
        self.record(&plan.id)
    }

    /// Restores the state before a repair. Also used for interrupted repairs.
    pub fn rollback(&self, id: &str) -> Result<Record> {
        let _lock = self.lock()?;
        let plan = self.load(id)?;
        if let Some(p) = self.blocking_processes(&plan).first() {
            return Err(Error::InUse(PathBuf::from(p)));
        }
        if self.read_log(id)?.rolled_back {
            return Err(Error::Refused("already restored".into()));
        }
        self.undo(id)
    }

    pub fn history(&self) -> Result<Vec<Record>> {
        let mut v = vec![];
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for e in rd.flatten().filter(|e| e.path().join("plan.json").is_file()) {
                let id = e.file_name().to_string_lossy().into_owned();
                v.push(self.record(&id).unwrap_or_else(|_| Record {
                    created_at: id.split('-').next().and_then(|t| t.parse().ok()).unwrap_or_default(),
                    id,
                    adapter: String::new(),
                    state: State::Damaged,
                    fixes: vec![],
                    ops: 0,
                    files: vec![],
                    conflicts: vec![],
                    backup_bytes: 0,
                }));
            }
        }
        v.sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
        Ok(v)
    }

    pub fn load(&self, id: &str) -> Result<Plan> {
        let p = self.txn(id)?.join("plan.json");
        let bytes = fs::read(&p).at(&p)?;
        // A plan names the files to restore, so even one flipped bit must not get through.
        unseal_line(&bytes).and_then(|b| serde_json::from_slice(b).ok()).ok_or_else(|| damaged(&p))
    }

    /// Deletes the backup of a finished repair; it can no longer be rolled back afterwards.
    pub fn forget(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        if self.record(id).is_ok_and(|r| r.state == State::Incomplete) {
            return Err(Error::Refused("an interrupted repair must be restored first".into()));
        }
        let d = self.txn(id)?;
        fs::remove_dir_all(&d).at(&d)
    }

    pub fn record(&self, id: &str) -> Result<Record> {
        let plan = self.load(id)?;
        let log = self.read_log(id)?;
        let state = if log.rolled_back && !log.conflicts.is_empty() {
            State::Conflicted
        } else if log.rolled_back {
            State::RolledBack
        } else if log.committed && log.undone.is_empty() && log.conflicts.is_empty() {
            State::Committed
        } else if log.begun.is_empty() {
            State::Prepared
        } else {
            State::Incomplete
        };
        let mut files: Vec<PathBuf> = plan.ops.iter().map(|o| o.path().to_path_buf()).collect();
        files.sort();
        files.dedup();
        let dir = self.txn(id)?;
        let backup_bytes =
            fs::read_dir(&dir).at(&dir)?.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum();
        Ok(Record {
            id: plan.id,
            created_at: plan.created_at,
            adapter: plan.adapter,
            state,
            fixes: plan.fixes,
            ops: plan.ops.len(),
            files,
            conflicts: log.conflicts.into_iter().map(|c| c.1).collect(),
            backup_bytes,
        })
    }

    fn txn(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Error::Refused("invalid repair id".into()));
        }
        Ok(self.dir.join(id))
    }

    /// Only one repair or rollback at a time, across all PathRescue processes.
    fn lock(&self) -> Result<File> {
        fs::create_dir_all(&self.dir).at(&self.dir)?;
        let p = self.dir.join("engine.lock");
        let f = OpenOptions::new().create(true).truncate(false).write(true).open(&p).at(&p)?;
        match f.try_lock() {
            Ok(()) => Ok(f),
            Err(_) => Err(Error::InUse(p)),
        }
    }

    fn journal(&self, id: &str) -> Result<File> {
        let p = self.txn(id)?.join("journal.log");
        let f = OpenOptions::new().create(true).append(true).open(&p).at(&p)?;
        // Marks a line torn by a crash, which is harmless, apart from one that was damaged later.
        if !matches!(fs::read(&p).at(&p)?.last(), None | Some(b'\n')) {
            (&f).write_all(TORN).at(&p)?;
        }
        Ok(f)
    }

    fn read_log(&self, id: &str) -> Result<Log> {
        let mut l = Log::default();
        let p = self.txn(id)?.join("journal.log");
        let Ok(bytes) = fs::read(&p) else { return Ok(l) };
        // Whatever follows the last line break was cut off before its action could begin.
        for line in bytes.split_inclusive(|b| *b == b'\n').filter(|l| l.ends_with(b"\n") && !l.ends_with(TORN)) {
            let event = unseal_line(&line[..line.len() - 1]).and_then(|b| serde_json::from_slice::<Event>(b).ok());
            match event.ok_or_else(|| damaged(&p))? {
                Event::Prepared => l.prepared = true,
                Event::Begin { op, after, locators } => {
                    l.begun.insert(op, (after, locators));
                }
                Event::Committed => l.committed = true,
                Event::Undone { op } => l.undone.push(op),
                Event::Conflict { op, message } => l.conflicts.push((op, message)),
                Event::RolledBack => l.rolled_back = true,
            }
        }
        Ok(l)
    }

    fn prepare(&self, plan: &Plan) -> Result<()> {
        let dir = self.txn(&plan.id)?;
        let mut need = 0;
        for op in &plan.ops {
            if op.is_file_edit() || matches!(op, Op::EditSqlite { .. }) {
                need += fs::metadata(op.path()).at(op.path())?.len();
            }
        }
        if platform::free_space(&self.dir).is_some_and(|f| f < need + (64 << 20)) {
            return Err(Error::Refused("not enough free disk space for the backup".into()));
        }
        fs::create_dir_all(&dir).at(&dir)?;
        let r = (|| {
            for (i, op) in plan.ops.iter().enumerate() {
                let bak = dir.join(format!("{i}.bak"));
                if op.is_file_edit() {
                    let bytes = fs::read(op.path()).at(op.path())?;
                    write_synced(&bak, &bytes)?;
                    if plan.hashes.get(op.path()) != Some(&full_hash(&bak)?) {
                        return Err(Error::Changed(op.path().into()));
                    }
                } else if let Op::EditSqlite { path, .. } = op {
                    // The plan already holds old values of every row; the copy is a second safety net.
                    if fs::metadata(path).at(path)?.len() <= MAX_DB_COPY {
                        let src = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                        src.busy_timeout(Duration::from_secs(2))?;
                        src.backup("main", &bak, None::<fn(rusqlite::backup::Progress)>)?;
                    }
                }
            }
            write_synced(&dir.join("plan.json"), &seal_line(&serde_json::to_vec(plan).expect("plan")))?;
            log(&mut self.journal(&plan.id)?, &Event::Prepared)
        })();
        if r.is_err() {
            let _ = fs::remove_dir_all(&dir);
        }
        r
    }

    fn execute(&self, plan: &Plan, i: usize, op: &Op, journal: &mut File) -> Result<()> {
        let begin = |journal: &mut File, after: Option<String>, locators: Vec<Vec<String>>| {
            log(journal, &Event::Begin { op: i, after, locators })
        };
        match op {
            Op::EditText { path, format, edits, keep_mtime } => {
                let expect = original_hash(plan, path)?;
                swap(path, &plan.id, *keep_mtime, |bytes| {
                    if hash(bytes) != *expect {
                        return Err(Error::Changed(path.clone()));
                    }
                    let (enc, t) = text::decode(bytes)?;
                    let (new, locators) = formats::apply(*format, &t, edits)?;
                    let new = text::encode(enc, &new);
                    begin(journal, Some(hash(&new)), vec![locators])?;
                    crash_point(&format!("begun:{i}"));
                    Ok(new)
                })
            }
            Op::EditShortcut { path, target, working_dir, icon } => {
                let expect = original_hash(plan, path)?;
                swap(path, &plan.id, false, |bytes| {
                    if hash(bytes) != *expect {
                        return Err(Error::Changed(path.clone()));
                    }
                    let work = self.txn(&plan.id)?.join(format!("{i}.new.lnk"));
                    let src = self.txn(&plan.id)?.join(format!("{i}.src.lnk"));
                    fs::write(&src, bytes).at(&src)?;
                    let new = |c: &Option<Change>| c.as_ref().map(|c| c.new.clone());
                    let (t, w, ic) = (new(target), new(working_dir), new(icon));
                    platform::write_shortcut(&src, &work, t.as_deref(), w.as_deref(), ic.as_deref())?;
                    let (before, after) = (platform::read_shortcut(&src)?, platform::read_shortcut(&work)?);
                    let ok = |c: &Option<Change>, old: &str, now: &str| match c {
                        Some(c) => c.old == old && c.new == now,
                        None => old == now,
                    };
                    if !ok(target, &before.target, &after.target)
                        || !ok(working_dir, &before.working_dir, &after.working_dir)
                        || !ok(icon, &before.icon, &after.icon)
                        || before.arguments != after.arguments
                        || before.description != after.description
                    {
                        return Err(Error::Refused(format!("{} could not be rewritten faithfully", path.display())));
                    }
                    let out = fs::read(&work).at(&work)?;
                    let _ = (fs::remove_file(&work), fs::remove_file(&src));
                    begin(journal, Some(hash(&out)), vec![])?;
                    crash_point(&format!("begun:{i}"));
                    Ok(out)
                })
            }
            Op::EditSqlite { path, cells } => {
                let edits: Vec<CellEdit> = cells.iter().map(|c| c.edit.clone()).collect();
                let mut locators = vec![];
                let mut c = open_db(path)?;
                let tx =
                    c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| busy(path, e))?;
                write_cells(&tx, path, cells, &edits, &mut locators)?;
                begin(journal, None, locators)?;
                crash_point(&format!("begun:{i}"));
                tx.commit().map_err(|e| busy(path, e))
            }
            Op::CreateDir { path } => {
                begin(journal, Some(if path.is_dir() { "existed" } else { "created" }.into()), vec![])?;
                fs::create_dir_all(path).at(path)
            }
            Op::RemoveDir { path } => {
                begin(journal, None, vec![])?;
                // Not empty is fine: something PathRescue did not move is still in there.
                let _ = fs::remove_dir(path);
                Ok(())
            }
            Op::Rename { from, to } => {
                begin(journal, None, vec![])?;
                crash_point(&format!("begun:{i}"));
                platform::rename_new(from, to)
            }
        }
    }

    /// Undoes all started operations in reverse order. A conflict on one file does not prevent the
    /// others from being restored; conflicting files are left exactly as they are.
    fn undo(&self, id: &str) -> Result<Record> {
        let plan = self.load(id)?;
        let state = self.read_log(id)?;
        let mut journal = self.journal(id)?;
        let mut started: Vec<usize> = state.begun.keys().copied().collect();
        started.sort_unstable_by(|a, b| b.cmp(a));
        for i in started {
            if state.undone.contains(&i) {
                continue;
            }
            let Some(op) = plan.ops.get(i) else { continue };
            let (after, locators) = &state.begun[&i];
            match self.undo_op(&plan, i, op, after.as_deref(), locators) {
                Ok(()) => log(&mut journal, &Event::Undone { op: i })?,
                // Locked right now: stay incomplete so that the user can simply try again.
                Err(e @ Error::InUse(_)) => return Err(e),
                Err(e) => log(&mut journal, &Event::Conflict { op: i, message: e.to_string() })?,
            }
            crash_point(&format!("undone:{i}"));
        }
        log(&mut journal, &Event::RolledBack)?;
        self.record(id)
    }

    fn undo_op(&self, plan: &Plan, i: usize, op: &Op, after: Option<&str>, locators: &[Vec<String>]) -> Result<()> {
        let bak = self.txn(&plan.id)?.join(format!("{i}.bak"));
        match op {
            Op::EditText { path, format, edits, keep_mtime } => {
                remove_temp(path, &plan.id);
                let current = hash(&fs::read(path).at(path)?);
                let before = original_hash(plan, path)?;
                if current == *before {
                    return Ok(());
                }
                let backup = fs::read(&bak).at(&bak)?;
                if hash(&backup) != *before {
                    return Err(Error::Refused(format!("backup of {} is damaged", path.display())));
                }
                swap(path, &plan.id, *keep_mtime, |bytes| {
                    if Some(hash(bytes).as_str()) == after {
                        return Ok(backup.clone());
                    }
                    // The file was used since. Revert only our values and keep everything else.
                    let (enc, t) = text::decode(bytes)?;
                    let inverse = invert(edits, locators.first().map_or(&[], Vec::as_slice));
                    let (old, _) = formats::apply(*format, &t, &inverse).map_err(|_| Error::Changed(path.clone()))?;
                    Ok(text::encode(enc, &old))
                })
            }
            Op::EditShortcut { path, .. } => {
                remove_temp(path, &plan.id);
                let current = hash(&fs::read(path).at(path)?);
                if current == *original_hash(plan, path)? {
                    return Ok(());
                }
                let backup = fs::read(&bak).at(&bak)?;
                if hash(&backup) != *original_hash(plan, path)? {
                    return Err(Error::Refused(format!("backup of {} is damaged", path.display())));
                }
                swap(path, &plan.id, false, |bytes| {
                    if Some(hash(bytes).as_str()) != after {
                        return Err(Error::Changed(path.clone()));
                    }
                    Ok(backup.clone())
                })
            }
            Op::EditSqlite { path, cells } => {
                let mut c = open_db(path)?;
                let tx =
                    c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| busy(path, e))?;
                // The crash may have happened before the commit: then the old values are in place.
                let untouched = cells
                    .iter()
                    .all(|cell| read_cell(&tx, cell).is_ok_and(|v| next_cell_value(&v, &cell.edit).is_ok()));
                if untouched {
                    return Ok(());
                }
                let inverse: Vec<CellEdit> = cells
                    .iter()
                    .enumerate()
                    .map(|(n, c)| match &c.edit {
                        CellEdit::Value(v) => CellEdit::Value(Change { old: v.new.clone(), new: v.old.clone() }),
                        CellEdit::Json(e) => CellEdit::Json(invert(e, locators.get(n).map_or(&[], Vec::as_slice))),
                    })
                    .collect();
                write_cells(&tx, path, cells, &inverse, &mut vec![])?;
                tx.commit().map_err(|e| busy(path, e))
            }
            Op::CreateDir { path } => {
                if after == Some("created") {
                    let _ = fs::remove_dir(path);
                }
                Ok(())
            }
            Op::RemoveDir { path } => fs::create_dir_all(path).at(path),
            Op::Rename { from, to } => match (from.symlink_metadata().is_ok(), to.symlink_metadata().is_ok()) {
                (true, false) => Ok(()),
                (false, true) => platform::rename_new(to, from),
                _ => Err(Error::Changed(to.clone())),
            },
        }
    }
}

fn original_hash<'a>(plan: &'a Plan, path: &Path) -> Result<&'a String> {
    plan.hashes.get(path).ok_or_else(|| Error::Refused("plan is not sealed".into()))
}

fn hash(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

const TORN: &[u8] = b"~\n";
const CHECK: usize = 16;

/// Prefixes a record with a checksum.
fn seal_line(json: &[u8]) -> Vec<u8> {
    [&hash(json).as_bytes()[..CHECK], b" ", json].concat()
}

fn unseal_line(line: &[u8]) -> Option<&[u8]> {
    let json = line.get(CHECK + 1..)?;
    (line[..CHECK] == hash(json).as_bytes()[..CHECK] && line[CHECK] == b' ').then_some(json)
}

fn damaged(p: &Path) -> Error {
    Error::Refused(format!("{} is damaged; nothing was restored from it", p.display()))
}

fn log(f: &mut File, e: &Event) -> Result<()> {
    let mut line = seal_line(&serde_json::to_vec(e).expect("event"));
    line.push(b'\n');
    f.write_all(&line).and_then(|_| f.sync_data()).at("journal.log")
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create(path).at(path)?;
    f.write_all(bytes).and_then(|_| f.sync_all()).at(path)
}

fn invert(edits: &[TextEdit], locators: &[String]) -> Vec<TextEdit> {
    edits
        .iter()
        .enumerate()
        .map(|(i, e)| TextEdit {
            locator: locators.get(i).unwrap_or(&e.locator).clone(),
            old: e.new.clone(),
            new: e.old.clone(),
        })
        .collect()
}

fn temp_name(path: &Path, id: &str) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{id}.tmp"))
}

fn remove_temp(path: &Path, id: &str) {
    let _ = fs::remove_file(temp_name(path, id));
}

/// Atomically replaces a file with content derived from its current bytes. While the handle is
/// held, no other program can write to the file, so nothing can slip in between check and swap.
fn swap(path: &Path, id: &str, keep_mtime: bool, make: impl FnOnce(&[u8]) -> Result<Vec<u8>>) -> Result<()> {
    let mut guard = platform::open_guarded(path)?;
    let meta = guard.metadata().at(path)?;
    if meta.permissions().readonly() {
        return Err(Error::Refused(format!("{} is read-only", path.display())));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    guard.read_to_end(&mut bytes).at(path)?;
    let new = make(&bytes)?;
    let tmp = temp_name(path, id);
    let r = (|| {
        write_synced(&tmp, &new)?;
        if keep_mtime {
            if let Ok(t) = meta.modified() {
                let f = OpenOptions::new().write(true).open(&tmp).at(&tmp)?;
                f.set_modified(t).at(&tmp)?;
            }
        }
        crash_point("before_replace");
        platform::replace_file(path, &tmp)?;
        crash_point("after_replace");
        Ok(())
    })();
    drop(guard);
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
        return r;
    }
    if full_hash(path)? != hash(&new) {
        return Err(Error::Refused(format!("{} could not be verified after writing", path.display())));
    }
    Ok(())
}

fn open_db(path: &Path) -> Result<Connection> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    c.busy_timeout(Duration::from_millis(1500))?;
    Ok(c)
}

fn busy(path: &Path, e: rusqlite::Error) -> Error {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => Error::InUse(path.into()),
        _ => e.into(),
    }
}

fn ident(s: &str) -> Result<&str> {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Ok(s)
    } else {
        Err(Error::Refused("invalid column name".into()))
    }
}

fn condition(cell: &Cell) -> Result<String> {
    let mut w = format!("\"{}\"=?1", ident(&cell.key_column)?);
    for (c, v) in &cell.and {
        w += &format!(" AND \"{}\"={v}", ident(c)?);
    }
    Ok(w)
}

fn read_cell(c: &Connection, cell: &Cell) -> Result<String> {
    let sql = format!(
        "SELECT CAST(\"{}\" AS TEXT), COUNT(*) FROM \"{}\" WHERE {}",
        ident(&cell.column)?,
        ident(&cell.table)?,
        condition(cell)?
    );
    let row: Option<(Option<String>, i64)> =
        c.query_row(&sql, [&cell.key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    match row {
        Some((Some(v), 1)) => Ok(v),
        _ => Err(Error::Refused(format!("row {} was not found exactly once", cell.key))),
    }
}

fn next_cell_value(current: &str, edit: &CellEdit) -> Result<(String, Vec<String>)> {
    match edit {
        CellEdit::Value(c) if c.old == current => Ok((c.new.clone(), vec![])),
        CellEdit::Value(_) => Err(Error::Refused("value changed".into())),
        CellEdit::Json(e) => formats::apply(Format::Json, current, e),
    }
}

fn write_cells(
    c: &Connection,
    path: &Path,
    cells: &[Cell],
    edits: &[CellEdit],
    locators: &mut Vec<Vec<String>>,
) -> Result<()> {
    for (cell, edit) in cells.iter().zip(edits) {
        let current = read_cell(c, cell).map_err(|e| match e {
            Error::Db(e) => busy(path, e),
            e => e,
        })?;
        let (new, loc) = next_cell_value(&current, edit).map_err(|_| Error::Changed(path.into()))?;
        // typeof() keeps BLOB columns that hold text as BLOBs.
        let n = c.execute(
            &format!(
                "UPDATE \"{t}\" SET \"{col}\"=CASE typeof(\"{col}\") WHEN 'blob' THEN CAST(?2 AS BLOB) ELSE ?2 END WHERE {w}",
                t = ident(&cell.table)?,
                col = ident(&cell.column)?,
                w = condition(cell)?
            ),
            [&cell.key, &new],
        )
        .map_err(|e| busy(path, e))?;
        if n != 1 || read_cell(c, cell)? != new {
            return Err(Error::Refused(format!("row {} could not be updated", cell.key)));
        }
        locators.push(loc);
    }
    Ok(())
}

/// Operations that move the contents of one application folder into another, merging only where
/// nothing would be overwritten. Existing items at the destination always win.
pub fn move_contents(from: &Path, to: &Path, ops: &mut Vec<Op>, notes: &mut Vec<Note>) -> Result<()> {
    if paths::key(from) == paths::key(to) {
        return Ok(());
    }
    let mut items = vec![];
    platform::list_dir(from, &mut |e| items.push(e))?;
    items.sort_by(|a, b| a.name.cmp(&b.name));
    ops.push(Op::CreateDir { path: to.into() });
    for e in items {
        let (a, b) = (from.join(&e.name), to.join(&e.name));
        if b.symlink_metadata().is_err() {
            ops.push(Op::Rename { from: a, to: b });
        } else if e.meta.is_dir && !e.meta.is_link && b.is_dir() {
            move_contents(&a, &b, ops, notes)?;
        } else {
            notes.push(Note::new("kept_existing", b.display()));
        }
    }
    ops.push(Op::RemoveDir { path: from.into() });
    Ok(())
}

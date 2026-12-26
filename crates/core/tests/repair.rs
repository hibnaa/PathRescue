#![cfg(windows)]
use pathrescue_core::formats::{Format, TextEdit};
use pathrescue_core::platform;
use pathrescue_core::repair::*;
use pathrescue_core::Error;
use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};

struct Lab {
    t: tempfile::TempDir,
    e: Engine,
}

fn lab() -> Lab {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir_all(t.path().join("new")).unwrap();
    let e = Engine::new(&t.path().join("data")).with_processes(|| vec!["busy.exe".into()]);
    Lab { t, e }
}

const OLD: &str = r"C:\Eski\Yer";

impl Lab {
    fn p(&self, s: &str) -> PathBuf {
        self.t.path().join(s)
    }
    fn json(&self, name: &str) -> PathBuf {
        let p = self.p(name);
        fs::write(&p, "{\n  \"path\": \"C:\\\\Eski\\\\Yer\", // yorum\n  \"n\": 1\n}\n").unwrap();
        p
    }
    fn edit(&self, p: &Path) -> Op {
        Op::EditText {
            path: p.into(),
            format: Format::Json,
            keep_mtime: true,
            edits: vec![TextEdit { locator: "/path".into(), old: OLD.into(), new: self.new_path() }],
        }
    }
    fn new_path(&self) -> String {
        self.p("new").to_string_lossy().into_owned()
    }
    fn seal(&self, ops: Vec<Op>) -> Plan {
        let fix = Fix { old: OLD.into(), new: self.p("new") };
        self.e.seal("test", vec![fix], ops, vec![], vec![]).unwrap()
    }
}

fn tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut v = vec![];
    for e in fs::read_dir(root).unwrap().flatten() {
        if e.path().is_dir() {
            v.push((e.path(), vec![]));
            v.extend(tree(&e.path()));
        } else {
            v.push((e.path(), fs::read(e.path()).unwrap()));
        }
    }
    v.sort();
    v
}

#[test]
fn apply_then_rollback_is_byte_exact_and_keeps_metadata() {
    let l = lab();
    let f = l.json("a.json");
    let before = fs::read(&f).unwrap();
    let old_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    fs::OpenOptions::new().write(true).open(&f).unwrap().set_modified(old_time).unwrap();
    let ctime = platform::meta(&f).unwrap().ctime;
    let r = l.e.apply(&l.seal(vec![l.edit(&f)])).unwrap();
    assert_eq!(r.state, State::Committed);
    let now = fs::read_to_string(&f).unwrap();
    assert!(now.contains("// yorum") && now.contains(&l.new_path().replace('\\', "\\\\")));
    let m = platform::meta(&f).unwrap();
    assert_eq!((fs::metadata(&f).unwrap().modified().unwrap(), m.ctime), (old_time, ctime));
    assert_eq!(l.e.rollback(&r.id).unwrap().state, State::RolledBack);
    assert_eq!(fs::read(&f).unwrap(), before);
    assert!(l.e.rollback(&r.id).is_err());
}

#[test]
fn acl_and_attributes_survive() {
    let l = lab();
    let f = l.json("a.json");
    let user = std::env::var("USERNAME").unwrap();
    let run = |c: &str, a: &[&str]| {
        let o = std::process::Command::new(c).args(a).output().unwrap();
        assert!(o.status.success());
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let path = f.to_str().unwrap();
    run("icacls", &[path, "/inheritance:r", "/grant", &format!("{user}:F")]);
    run("attrib", &["+H", path]);
    let state = || (run("icacls", &[path]), run("attrib", &[path]));
    let before = state();
    l.e.apply(&l.seal(vec![l.edit(&f)])).unwrap();
    assert_eq!(state(), before);
}

#[test]
fn stale_locked_running_and_readonly_are_refused_untouched() {
    let l = lab();
    let f = l.json("a.json");
    let plan = l.seal(vec![l.edit(&f)]);
    fs::write(&f, fs::read_to_string(&f).unwrap() + " ").unwrap();
    assert!(matches!(l.e.apply(&plan), Err(Error::Changed(_))));

    let plan = l.seal(vec![l.edit(&f)]);
    let content = fs::read(&f).unwrap();
    let w = fs::OpenOptions::new().append(true).open(&f).unwrap();
    assert!(matches!(l.e.apply(&plan), Err(Error::InUse(_))));
    drop(w);

    let mut plan = l.seal(vec![l.edit(&f)]);
    plan.processes = vec!["Busy.exe".into()];
    assert!(matches!(l.e.apply(&plan), Err(Error::InUse(_))));

    let mut perm = fs::metadata(&f).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&f, perm.clone()).unwrap();
    assert!(l.e.apply(&l.seal(vec![l.edit(&f)])).is_err());
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    fs::set_permissions(&f, perm).unwrap();
    assert_eq!(fs::read(&f).unwrap(), content);
    assert!(l.e.history().unwrap().iter().all(|r| r.state != State::Incomplete));

    let mut plan = l.seal(vec![l.edit(&f)]);
    plan.fixes[0].new = l.p("does-not-exist");
    assert!(matches!(l.e.apply(&plan), Err(Error::Refused(_))));
}

#[test]
fn failure_in_the_middle_restores_everything() {
    let l = lab();
    let (a, b) = (l.json("a.json"), l.json("b.json"));
    fs::create_dir(l.p("dir")).unwrap();
    fs::write(l.p("dir/x"), "x").unwrap();
    let ops = vec![l.edit(&a), Op::Rename { from: l.p("dir"), to: l.p("moved") }, l.edit(&b)];
    let plan = l.seal(ops);
    let before = (fs::read(&a).unwrap(), fs::read(&b).unwrap());
    // Readers do not block preflight, but a handle without delete sharing blocks the swap of b.
    use std::os::windows::fs::OpenOptionsExt;
    let hold = fs::OpenOptions::new().read(true).share_mode(1).open(&b).unwrap();
    assert!(matches!(l.e.apply(&plan), Err(Error::InUse(_))));
    drop(hold);
    assert_eq!((fs::read(&a).unwrap(), fs::read(&b).unwrap()), before);
    assert!(l.p("dir/x").exists() && !l.p("moved").exists());
    assert_eq!(l.e.history().unwrap()[0].state, State::RolledBack);
    assert!(!fs::read_dir(l.t.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
}

#[test]
fn rollback_after_further_use_reverts_only_our_values() {
    let l = lab();
    let f = l.json("a.json");
    let r = l.e.apply(&l.seal(vec![l.edit(&f)])).unwrap();
    // The application changed something else afterwards.
    fs::write(&f, fs::read_to_string(&f).unwrap().replace("\"n\": 1", "\"n\": 42")).unwrap();
    assert_eq!(l.e.rollback(&r.id).unwrap().state, State::RolledBack);
    assert_eq!(fs::read_to_string(&f).unwrap(), "{\n  \"path\": \"C:\\\\Eski\\\\Yer\", // yorum\n  \"n\": 42\n}\n");

    // The application changed our value: leave it alone and say so.
    let r = l.e.apply(&l.seal(vec![l.edit(&f)])).unwrap();
    fs::write(&f, "{\"path\": \"E:\\\\user\\\\choice\"}").unwrap();
    let r = l.e.rollback(&r.id).unwrap();
    assert_eq!((r.state, r.conflicts.len()), (State::Conflicted, 1));
    assert_eq!(fs::read_to_string(&f).unwrap(), "{\"path\": \"E:\\\\user\\\\choice\"}");
}

#[test]
fn sqlite_cells_and_embedded_json() {
    let l = lab();
    let db = l.p("s.db");
    let c = Connection::open(&db).unwrap();
    c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(id TEXT PRIMARY KEY, cwd TEXT, v BLOB); INSERT INTO t VALUES('1','C:\\Eski\\Yer',CAST('{\"a\":[\"C:\\\\Eski\\\\Yer\"]}' AS BLOB)),('2','C:\\x',NULL);").unwrap();
    let cell = |column: &str, edit| Cell {
        table: "t".into(),
        key_column: "id".into(),
        key: "1".into(),
        and: vec![],
        column: column.into(),
        edit,
    };
    let ops = vec![Op::EditSqlite {
        path: db.clone(),
        cells: vec![
            cell("cwd", CellEdit::Value(Change { old: OLD.into(), new: l.new_path() })),
            cell("v", CellEdit::Json(vec![TextEdit { locator: "/a/0".into(), old: OLD.into(), new: l.new_path() }])),
        ],
    }];
    let plan = l.seal(ops.clone());
    let get = || {
        c.query_row("SELECT cwd, CAST(v AS TEXT), typeof(v) FROM t WHERE id='1'", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })
        .unwrap()
    };
    let before = get();
    c.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(matches!(l.e.apply(&plan), Err(Error::InUse(_))));
    c.execute_batch("ROLLBACK").unwrap();
    let r = l.e.apply(&l.seal(ops)).unwrap();
    assert_eq!((get().0, get().2), (l.new_path(), "blob".into()));
    l.e.rollback(&r.id).unwrap();
    assert_eq!(get(), before);
}

#[test]
fn merging_folders_never_overwrites_and_undo_keeps_new_files() {
    let l = lab();
    for (f, c) in [
        ("src/1.jsonl", "a"),
        ("src/memory/M.md", "old"),
        ("src/memory/only.md", "o"),
        ("dst/2.jsonl", "b"),
        ("dst/memory/M.md", "new"),
    ] {
        fs::create_dir_all(l.p(f).parent().unwrap()).unwrap();
        fs::write(l.p(f), c).unwrap();
    }
    let before = tree(&l.p("src"));
    let (mut ops, mut notes) = (vec![], vec![]);
    move_contents(&l.p("src"), &l.p("dst"), &mut ops, &mut notes).unwrap();
    assert_eq!(notes.len(), 1);
    let r = l.e.apply(&l.seal(ops)).unwrap();
    assert_eq!(fs::read_to_string(l.p("dst/memory/M.md")).unwrap(), "new");
    assert_eq!(fs::read_to_string(l.p("src/memory/M.md")).unwrap(), "old");
    assert!(l.p("dst/1.jsonl").exists() && l.p("dst/memory/only.md").exists());
    fs::write(l.p("dst/later.jsonl"), "z").unwrap();
    l.e.rollback(&r.id).unwrap();
    assert_eq!(tree(&l.p("src")), before);
    assert!(l.p("dst/later.jsonl").exists());
}

#[test]
fn shortcuts_are_repaired_and_restored() {
    let l = lab();
    let lnk = l.p("k.lnk");
    // Windows stores long names in shortcuts, and the temporary folder can be a short one (RUNNER~1).
    let dir = fs::canonicalize(l.t.path()).unwrap();
    let long = |p: &str| Path::new(dir.to_str().unwrap().trim_start_matches(r"\\?\")).join(p);
    fs::write(l.p("old.exe"), "x").unwrap();
    fs::write(l.p("new/old.exe"), "x").unwrap();
    platform::create_shortcut(&lnk, &l.p("old.exe"), l.t.path(), "-v").unwrap();
    let s = platform::read_shortcut(&lnk).unwrap();
    let before = fs::read(&lnk).unwrap();
    let new = long(r"new\old.exe").to_string_lossy().into_owned();
    let op = Op::EditShortcut {
        path: lnk.clone(),
        target: Some(Change { old: s.target, new: new.clone() }),
        working_dir: None,
        icon: None,
    };
    let r = l.e.apply(&l.seal(vec![op])).unwrap();
    assert_eq!(platform::read_shortcut(&lnk).unwrap().target, new);
    l.e.rollback(&r.id).unwrap();
    assert_eq!(fs::read(&lnk).unwrap(), before);
}

#[test]
fn damaged_backup_is_reported_not_restored() {
    let l = lab();
    let f = l.json("a.json");
    let r = l.e.apply(&l.seal(vec![l.edit(&f)])).unwrap();
    let after = fs::read(&f).unwrap();
    fs::write(l.p("data/backups").join(&r.id).join("0.bak"), "garbage").unwrap();
    assert_eq!(l.e.rollback(&r.id).unwrap().state, State::Conflicted);
    assert_eq!(fs::read(&f).unwrap(), after);
    assert!(l.e.rollback("../evil").is_err());
}

/// Re-executes this test binary as a child that aborts at a given point, then recovers.
#[test]
fn crash_at_every_point_is_recoverable() {
    if let Ok(dir) = std::env::var("PATHRESCUE_CRASH_CHILD") {
        let e = Engine::new(&Path::new(&dir).join("data")).with_processes(Vec::new);
        let plan: Plan = serde_json::from_slice(&fs::read(Path::new(&dir).join("p.json")).unwrap()).unwrap();
        let _ = e.apply(&plan);
        return;
    }
    let points = [
        "prepared",
        "begun:0",
        "before_replace",
        "after_replace",
        "done:0",
        "begun:1",
        "done:1",
        "begun:2",
        "done:2",
        "done:3",
    ];
    let run = |point: &str| {
        let l = lab();
        let (a, b) = (l.json("a.json"), l.json("b.json"));
        fs::create_dir(l.p("dir")).unwrap();
        fs::write(l.p("dir/x"), "x").unwrap();
        let db = l.p("s.db");
        let c = Connection::open(&db).unwrap();
        c.execute_batch("CREATE TABLE t(id TEXT, cwd TEXT); INSERT INTO t VALUES('1','C:\\Eski\\Yer');").unwrap();
        drop(c);
        let cell = Cell {
            table: "t".into(),
            key_column: "id".into(),
            key: "1".into(),
            and: vec![],
            column: "cwd".into(),
            edit: CellEdit::Value(Change { old: OLD.into(), new: l.new_path() }),
        };
        let plan = l.seal(vec![
            l.edit(&a),
            Op::EditSqlite { path: db.clone(), cells: vec![cell] },
            Op::Rename { from: l.p("dir"), to: l.p("moved") },
            l.edit(&b),
        ]);
        fs::write(l.p("p.json"), serde_json::to_vec(&plan).unwrap()).unwrap();
        let before = (fs::read(&a).unwrap(), fs::read(&b).unwrap());
        let st = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_at_every_point_is_recoverable"])
            .env("PATHRESCUE_CRASH_CHILD", l.t.path())
            .env("PATHRESCUE_TEST_CRASH", point)
            .output()
            .unwrap()
            .status;
        assert!(!st.success(), "{point} did not crash");

        // "Reboot": a new engine sees the interrupted repair, blocks new ones and restores it.
        let r = l.e.history().unwrap().remove(0);
        if point == "prepared" {
            assert_eq!(r.state, State::Prepared);
        } else {
            assert_eq!(r.state, State::Incomplete, "{point}");
            assert!(l.e.apply(&l.seal(vec![])).is_err());
            assert!(l.e.forget(&r.id).is_err());
            // Simulate a torn journal line as well.
            use std::io::Write;
            fs::OpenOptions::new()
                .append(true)
                .open(l.p("data/backups").join(&r.id).join("journal.log"))
                .unwrap()
                .write_all(b"{\"e\":\"do")
                .unwrap();
            assert_eq!(l.e.rollback(&r.id).unwrap().state, State::RolledBack, "{point}");
        }
        assert_eq!((fs::read(&a).unwrap(), fs::read(&b).unwrap()), before, "{point}");
        assert!(l.p("dir/x").exists() && !l.p("moved").exists());
        let v: String = Connection::open(&db).unwrap().query_row("SELECT cwd FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(v, OLD, "{point}");
        assert!(
            !fs::read_dir(l.t.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")),
            "{point}"
        );
    };
    std::thread::scope(|s| {
        for p in points {
            s.spawn(move || run(p));
        }
    });
}

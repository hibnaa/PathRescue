#![cfg(windows)]
//! Moves between drives. Needs real volumes, so it only runs where they are named, e.g. in CI:
//! `PATHRESCUE_TEST_NTFS=V:\` and `PATHRESCUE_TEST_EXFAT=W:\` (both empty, throw-away volumes).

use pathrescue_core::analysis::Rescue;
use pathrescue_core::env::Env;
use pathrescue_core::formats::{Format, TextEdit};
use pathrescue_core::identity::Hints;
use pathrescue_core::index::{Control, ScanOptions};
use pathrescue_core::matcher::Level;
use pathrescue_core::repair::{Engine, Fix, Op, State};
use pathrescue_core::{paths, platform, Store};
use std::fs;
use std::path::{Path, PathBuf};

fn volume(var: &str) -> Option<PathBuf> {
    let v = std::env::var_os(var).map(PathBuf::from);
    if v.is_none() {
        eprintln!("skipped: {var} is not set");
    }
    v
}

/// What Explorer does for a move to another drive: copy with times, then delete.
fn move_across(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let (a, b) = (e.path(), to.join(e.file_name()));
        if a.is_dir() {
            move_across(&a, &b);
        } else {
            fs::copy(&a, &b).unwrap();
        }
    }
    fs::remove_dir_all(from).unwrap();
}

fn scan(s: &Store, roots: &[PathBuf]) {
    s.scan(&ScanOptions::new(roots.to_vec()), &Control::default(), &mut |_| {}).unwrap();
}

fn found_after_moving_to(other: &Path, ids: bool) {
    let t = tempfile::tempdir().unwrap();
    let base = paths::parse(t.path().canonicalize().unwrap().to_str().unwrap()).unwrap().path;
    let (home, other) = (base.join("files"), other.join("moved"));
    fs::create_dir_all(home.join("proj\\src")).unwrap();
    fs::create_dir_all(&other).unwrap();
    for f in ["src\\main.rs", "src\\lib.rs", "notes.md", "data.bin"] {
        fs::write(home.join("proj").join(f), format!("{f} {}", "content ".repeat(100))).unwrap();
    }
    assert_eq!(platform::volume(&other).unwrap().persistent_ids, ids);
    let r = Rescue::new(Env::at(&base.join("home")));
    let s = r.store().unwrap();
    let roots = [home.clone(), other.clone()];
    scan(&s, &roots);
    let (old, new) = (home.join("proj"), other.join("proj"));
    s.remember(&old).unwrap();
    s.remember(&old.join("data.bin")).unwrap();
    move_across(&old, &new);
    s.poll_moves(&Control::default()).unwrap();
    scan(&s, &roots);

    // A copy has a new identity. The folder can only be inferred and must not be called proven.
    let m = s.find_matches(&old, &Hints::default(), &[]).unwrap();
    assert_eq!(m.candidates[0].path, new, "{m:?}");
    assert!(m.candidates[0].level >= Level::Possible && m.candidates[0].level < Level::Verified, "{m:?}");
    // A remembered file is proven by its content.
    let m = s.find_matches(&old.join("data.bin"), &Hints::default(), &[]).unwrap();
    assert_eq!((m.candidates[0].path.clone(), m.candidates[0].level), (new.join("data.bin"), Level::Verified), "{m:?}");
    fs::remove_dir_all(&other).unwrap();
}

#[test]
fn move_to_another_ntfs_drive() {
    if let Some(v) = volume("PATHRESCUE_TEST_NTFS") {
        found_after_moving_to(&v, true);
    }
}

#[test]
fn move_to_a_drive_without_file_ids() {
    if let Some(v) = volume("PATHRESCUE_TEST_EXFAT") {
        found_after_moving_to(&v, false);
    }
}

/// exFAT keeps a folder's time when something is added, so an unchanged time proves nothing there.
#[test]
fn new_files_are_noticed_on_every_file_system() {
    for v in ["PATHRESCUE_TEST_NTFS", "PATHRESCUE_TEST_EXFAT"].into_iter().filter_map(volume) {
        let t = tempfile::tempdir().unwrap();
        let s = Rescue::new(Env::at(t.path())).store().unwrap();
        let d = v.join("noticed");
        fs::create_dir(&d).unwrap();
        scan(&s, std::slice::from_ref(&d));
        fs::write(d.join("later.txt"), "x").unwrap();
        let r = s.scan(&ScanOptions::new(vec![d.clone()]), &Control::default(), &mut |_| {}).unwrap();
        assert_eq!(r.added, 1, "{}", d.display());
        fs::remove_dir_all(&d).unwrap();
    }
}

/// Backups live on the system drive while the repaired file is elsewhere, even without ACL support.
#[test]
fn repair_on_other_drives() {
    for v in ["PATHRESCUE_TEST_NTFS", "PATHRESCUE_TEST_EXFAT"].into_iter().filter_map(volume) {
        let t = tempfile::tempdir().unwrap();
        let f = v.join("settings.json");
        fs::write(&f, r#"{"path":"C:\\Old"}"#).unwrap();
        let e = Engine::new(t.path()).with_processes(Vec::new);
        let edits = vec![TextEdit { locator: "/path".into(), old: r"C:\Old".into(), new: r"C:\Windows".into() }];
        let op = Op::EditText { path: f.clone(), format: Format::Json, edits, keep_mtime: true };
        let fix = Fix { old: r"C:\Old".into(), new: r"C:\Windows".into() };
        let r = e.apply(&e.seal("t", vec![fix], vec![op], vec![], vec![]).unwrap()).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), r#"{"path":"C:\\Windows"}"#);
        assert_eq!(e.rollback(&r.id).unwrap().state, State::RolledBack);
        assert_eq!(fs::read_to_string(&f).unwrap(), r#"{"path":"C:\\Old"}"#);
        fs::remove_file(&f).unwrap();
    }
}

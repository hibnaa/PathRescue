#![cfg(windows)]
use pathrescue_core::index::{Control, Progress, ScanOptions, ScanReport};
use pathrescue_core::{paths, Store};
use std::fs;
use std::path::{Path, PathBuf};

struct Lab {
    _t: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
}

fn lab() -> Lab {
    let t = tempfile::tempdir().unwrap();
    let base = paths::parse(t.path().canonicalize().unwrap().to_str().unwrap()).unwrap().path;
    let (root, data) = (base.join("files"), base.join("data"));
    fs::create_dir_all(root.join("a/proj/src")).unwrap();
    fs::create_dir_all(root.join("b")).unwrap();
    for f in ["a/proj/src/main.rs", "a/proj/readme.md", "a/x.txt", "b/x.txt"] {
        fs::write(root.join(f), f).unwrap();
    }
    Lab { _t: t, root, data }
}

fn scan(s: &Store, root: &Path) -> ScanReport {
    s.scan(&ScanOptions::new(vec![root.into()]), &Control::default(), &mut |_: &Progress| {}).unwrap()
}

fn on_disk(root: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in fs::read_dir(root).unwrap().flatten() {
        v.push(e.path());
        if e.file_type().unwrap().is_dir() {
            v.extend(on_disk(&e.path()));
        }
    }
    v
}

fn assert_in_sync(s: &Store, root: &Path) {
    for p in on_disk(root) {
        let id = s.entry_at(&p).unwrap().unwrap_or_else(|| panic!("{p:?} missing"));
        assert_eq!(s.entry_path(id).unwrap().unwrap(), p);
    }
}

#[test]
fn second_scan_is_incremental_and_detects_moves_by_id() {
    let l = lab();
    let s = Store::open(&l.data).unwrap();
    let r = scan(&s, &l.root);
    assert_eq!((r.added, r.removed, r.moved), (8, 0, 0));
    let r = scan(&s, &l.root);
    assert_eq!((r.progress.unchanged_dirs, r.progress.entries, r.added), (5, 0, 0));

    fs::rename(l.root.join("a/proj"), l.root.join("b/Çalışma")).unwrap();
    fs::write(l.root.join("b/new.txt"), "n").unwrap();
    fs::remove_file(l.root.join("a/x.txt")).unwrap();
    let r = scan(&s, &l.root);
    assert_eq!((r.added, r.moved), (1, 1));
    assert_in_sync(&s, &l.root);
    let m = &s.moves(10).unwrap()[0];
    assert_eq!(
        (m.old_path.clone(), m.new_path.clone(), m.is_dir),
        (l.root.join("a/proj".replace('/', "\\")), l.root.join("b\\Çalışma"), true)
    );
    let f = s.follow_moves(&l.root.join("a\\proj\\src\\main.rs")).unwrap();
    assert_eq!(f, [(l.root.join("b\\Çalışma\\src\\main.rs"), true)]);
}

#[test]
fn journal_replays_moves_made_while_not_running() {
    let l = lab();
    {
        let s = Store::open(&l.data).unwrap();
        scan(&s, &l.root);
    }
    // Two renames in a row, a move, then a "restart".
    fs::rename(l.root.join("a/proj"), l.root.join("a/tmp")).unwrap();
    fs::rename(l.root.join("a/tmp"), l.root.join("b/final")).unwrap();
    fs::rename(l.root.join("a/x.txt"), l.root.join("a/y.txt")).unwrap();
    let s = Store::open(&l.data).unwrap();
    let r = s.poll_moves(&Control::default()).unwrap();
    assert!(r.needs_rescan.is_empty());
    assert_eq!(r.moves.len(), 2, "{:?}", r.moves);
    assert_eq!(s.follow_moves(&l.root.join("a\\proj\\readme.md")).unwrap()[0].0, l.root.join("b\\final\\readme.md"));
    assert_in_sync(&s, &l.root);
    assert!(s.poll_moves(&Control::default()).unwrap().moves.is_empty());

    // Chain across two polls: a -> b -> c.
    fs::rename(l.root.join("b/final"), l.root.join("a/last")).unwrap();
    s.poll_moves(&Control::default()).unwrap();
    assert_eq!(s.follow_moves(&l.root.join("a\\proj")).unwrap(), [(l.root.join("a\\last"), true)]);
}

#[test]
fn hard_links_and_replaced_files_are_not_moves() {
    let l = lab();
    let s = Store::open(&l.data).unwrap();
    scan(&s, &l.root);
    fs::hard_link(l.root.join("a/x.txt"), l.root.join("b/link.txt")).unwrap();
    // Editors save by writing a new file and renaming it over the old one.
    fs::write(l.root.join("b/t"), "new").unwrap();
    fs::rename(l.root.join("b/t"), l.root.join("b/x.txt")).unwrap();
    let r = scan(&s, &l.root);
    assert_eq!(r.moved, 0);
    assert!(s.moves(10).unwrap().is_empty());
    assert_in_sync(&s, &l.root);
}

#[test]
fn junction_cycles_terminate_and_long_paths_work() {
    let l = lab();
    let ok = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(l.root.join("a\\cycle"))
        .arg(&l.root)
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok);
    let mut deep = PathBuf::from(format!(r"\\?\{}", l.root.display()));
    for i in 0..12 {
        deep.push(format!("{i}-{}", "ü".repeat(40)));
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("leaf.txt"), "x").unwrap();
    let s = Store::open(&l.data).unwrap();
    let r = scan(&s, &l.root);
    assert_eq!((r.progress.dirs, r.progress.denied), (5 + 12, 0));
    let leaf = paths::parse(deep.join("leaf.txt").to_str().unwrap()).unwrap().path;
    assert!(leaf.as_os_str().len() > 400);
    assert!(s.entry_at(&leaf).unwrap().is_some());
}

#[test]
fn cancelled_scan_resumes_without_losing_entries() {
    let l = lab();
    for i in 0..300 {
        let d = l.root.join(format!("many/{i}"));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("f"), "1").unwrap();
    }
    let s = Store::open(&l.data).unwrap();
    let c = Control::default();
    c.cancel();
    let r = s.scan(&ScanOptions::new(vec![l.root.clone()]), &c, &mut |_| {}).unwrap();
    assert!(r.cancelled);
    let r = scan(&s, &l.root);
    assert!(!r.cancelled);
    assert_in_sync(&s, &l.root);
}

#[test]
fn pause_blocks_progress_until_resumed() {
    let l = lab();
    let s = Store::open(&l.data).unwrap();
    let c = std::sync::Arc::new(Control::default());
    c.set_paused(true);
    let c2 = c.clone();
    let t = std::time::Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        c2.set_paused(false);
    });
    s.scan(&ScanOptions::new(vec![l.root.clone()]), &c, &mut |_| {}).unwrap();
    assert!(t.elapsed().as_millis() >= 200);
    assert_in_sync(&s, &l.root);
}

#[test]
fn denied_directories_are_counted_and_skipped() {
    let l = lab();
    let secret = l.root.join("a\\proj");
    let user = std::env::var("USERNAME").unwrap();
    let acl =
        |args: &[&str]| std::process::Command::new("icacls").arg(&secret).args(args).output().unwrap().status.success();
    assert!(acl(&["/deny", &format!("{user}:(RD)")]));
    let s = Store::open(&l.data).unwrap();
    let r = scan(&s, &l.root);
    assert!(acl(&["/remove:d", &user]));
    assert_eq!(r.progress.denied, 1);
    assert!(s.entry_at(&l.root.join("b\\x.txt")).unwrap().is_some());
}

#[test]
fn removing_a_root_forgets_its_entries() {
    let l = lab();
    let s = Store::open(&l.data).unwrap();
    s.scan(&ScanOptions::new(vec![l.root.join("a"), l.root.join("b")]), &Control::default(), &mut |_| {}).unwrap();
    s.retain_roots(&[l.root.join("b")]).unwrap();
    assert!(s.entry_at(&l.root.join("a\\x.txt")).unwrap().is_none());
    assert!(s.entry_at(&l.root.join("b\\x.txt")).unwrap().is_some());
}

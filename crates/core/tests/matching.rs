#![cfg(windows)]
use pathrescue_core::identity::Hints;
use pathrescue_core::index::{Control, ScanOptions};
use pathrescue_core::matcher::{common_relocation, Fact, Level, Matches};
use pathrescue_core::{paths, Store};
use std::fs;
use std::path::{Path, PathBuf};

struct Lab {
    _t: tempfile::TempDir,
    root: PathBuf,
    s: Store,
}

fn lab() -> Lab {
    let t = tempfile::tempdir().unwrap();
    let base = paths::parse(t.path().canonicalize().unwrap().to_str().unwrap()).unwrap().path;
    fs::create_dir(base.join("r")).unwrap();
    Lab { root: base.join("r"), s: Store::open(&base.join("d")).unwrap(), _t: t }
}

impl Lab {
    fn put(&self, p: &str, data: &[u8]) -> PathBuf {
        let p = self.root.join(p.replace('/', "\\"));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }
    fn scan(&self) {
        self.s.scan(&ScanOptions::new(vec![self.root.clone()]), &Control::default(), &mut |_| {}).unwrap();
    }
    fn find(&self, p: &Path, h: Hints) -> Matches {
        self.s.find_matches(p, &h, &[]).unwrap()
    }
}

fn has(m: &Matches, i: usize, f: Fact) -> bool {
    m.candidates[i].evidence.iter().any(|e| e.fact == f)
}

#[test]
fn name_alone_is_never_convincing() {
    let l = lab();
    l.put("x/config.json", b"1");
    l.put("y/config.json", b"2");
    l.scan();
    let m = l.find(&l.root.join("old\\config.json"), Hints::default());
    assert_eq!(m.candidates.len(), 2);
    assert!(m.ambiguous && m.candidates[0].level == Level::Weak && m.preselected().is_none());
}

#[test]
fn remembered_file_is_verified_by_id_and_by_content_after_a_copy() {
    let l = lab();
    let f = l.put("a/video.bin", &[7; 5000]);
    l.s.remember(&f).unwrap();
    l.put("z/video.bin", &[8; 5000]);
    fs::rename(&f, l.root.join("a\\renamed.bin")).unwrap();
    // No scan happened at all: the id is enough.
    let m = l.find(&f, Hints::default());
    assert_eq!(m.preselected().unwrap().path, l.root.join("a\\renamed.bin"));
    assert!(has(&m, 0, Fact::SameFileId));

    // Copy + delete is what a move to another disk looks like.
    let g = l.put("b/film.bin", &[9; 300_000]);
    l.s.remember(&g).unwrap();
    let copy = l.put("c/film.bin", &[9; 300_000]);
    let decoy = l.put("e/film.bin", &[1; 300_000]);
    fs::remove_file(&g).unwrap();
    l.scan();
    let m = l.find(&g, Hints::default());
    assert_eq!(m.preselected().unwrap().path, copy);
    let d = m.candidates.iter().find(|c| c.path == decoy).unwrap();
    assert!(d.level <= Level::Possible, "{d:?}");
}

#[test]
fn deleted_file_yields_no_verified_match() {
    let l = lab();
    let f = l.put("a/only.txt", &[5; 1000]);
    l.s.remember(&f).unwrap();
    l.put("b/only.txt", &[6; 400]);
    fs::remove_file(&f).unwrap();
    l.scan();
    let m = l.find(&f, Hints::default());
    assert!(m.preselected().is_none());
    assert!(m.candidates.iter().all(|c| c.level == Level::Weak), "{m:?}");
}

/// Files unpacked or created together share their times. That says nothing if the size differs.
#[test]
fn equal_times_do_not_support_a_file_of_another_size() {
    use std::os::windows::fs::FileTimesExt;
    let l = lab();
    let f = l.put("a/only.txt", &[5; 1000]);
    let other = l.put("b/only.txt", &[6; 400]);
    let m = fs::metadata(&f).unwrap();
    let times = fs::FileTimes::new().set_modified(m.modified().unwrap()).set_created(m.created().unwrap());
    fs::File::options().write(true).open(&other).unwrap().set_times(times).unwrap();
    l.s.remember(&f).unwrap();
    fs::remove_file(&f).unwrap();
    l.scan();
    let m = l.find(&f, Hints::default());
    assert!(has(&m, 0, Fact::SameCreated) && has(&m, 0, Fact::DifferentSize), "{m:?}");
    assert_eq!(m.candidates[0].level, Level::Weak, "{m:?}");
}

/// A folder copied to another drive has a new identity, but its files still have the same content.
#[test]
fn copied_folder_is_recognised_by_the_content_of_its_files() {
    let l = lab();
    for n in 0..5u8 {
        l.put(&format!("a/Site/f{n}.txt"), &[n + 1; 900]);
        l.put(&format!("right/Site/f{n}.txt"), &[n + 1; 900]);
        l.put(&format!("wrong/Site/f{n}.txt"), &[n + 101; 900]);
    }
    let old = l.root.join(r"a\Site");
    l.s.remember(&old).unwrap();
    fs::remove_dir_all(&old).unwrap();
    l.scan();
    let m = l.find(&old, Hints::default());
    assert_eq!((m.candidates[0].path.clone(), m.candidates[0].level), (l.root.join(r"right\Site"), Level::Strong));
    assert!(has(&m, 0, Fact::SameFiles) && !has(&m, 1, Fact::SameFiles), "{m:?}");
    // It could be an old copy, so it is suggested but never selected without the user.
    assert!(!m.ambiguous && m.candidates[0].level < Level::Verified);
}

#[test]
fn databases_of_the_first_version_are_upgraded() {
    let t = tempfile::tempdir().unwrap();
    drop(Store::open(t.path()).unwrap());
    let c = rusqlite::Connection::open(t.path().join("pathrescue.db")).unwrap();
    c.execute_batch("DROP TABLE samples; INSERT INTO settings VALUES('x','7'); PRAGMA user_version=1;").unwrap();
    drop(c);
    let s = Store::open(t.path()).unwrap();
    assert_eq!(s.get::<i64>("x").unwrap(), Some(7));
    s.remember(t.path()).unwrap();
}

#[test]
fn repositories_match_by_remote_even_when_renamed() {
    let l = lab();
    let sha = "c".repeat(40);
    let repo = |d: &str, remote: &str| {
        l.put(&format!("{d}/.git/HEAD"), format!("{sha}\n").as_bytes());
        l.put(&format!("{d}/.git/config"), format!("[remote \"origin\"]\nurl = {remote}\n").as_bytes());
        l.put(&format!("{d}/src/main.rs"), b"x");
    };
    repo("new/other-name", "git@github.com:me/tool.git");
    repo("else/tool", "https://github.com/other/tool");
    l.scan();
    let m = l.find(
        &l.root.join("old\\tool"),
        Hints {
            is_dir: Some(true),
            git_remote: Some("github.com/me/tool".into()),
            git_commit: Some(sha.clone()),
            children: vec!["src/main.rs".into()],
            ..Default::default()
        },
    );
    assert_eq!(m.candidates[0].path, l.root.join("new\\other-name"));
    assert_eq!(m.candidates[0].level, Level::Strong);
    let wrong = m.candidates.iter().find(|c| c.path.ends_with("else\\tool")).unwrap();
    assert!(wrong.level < Level::Strong && wrong.evidence.iter().any(|e| e.fact == Fact::DifferentRemote));
}

#[test]
fn siblings_support_each_other_and_ancestors_are_tried() {
    let l = lab();
    l.put("new/Projects/beta/notes/a.md", b"hello");
    l.put("new/Projects/alpha/b.md", b"hello");
    l.scan();
    let (old_a, new_a) = (l.root.join("old\\Projects\\alpha"), l.root.join("new\\Projects\\alpha"));
    let r = common_relocation(&old_a, &new_a).unwrap();
    assert_eq!((r.old.clone(), r.new.clone()), (l.root.join("old"), l.root.join("new")));
    let m = l.s.find_matches(&l.root.join("old\\Projects\\beta\\notes\\a.md"), &Hints::default(), &[r]).unwrap();
    assert_eq!(m.candidates[0].path, l.root.join("new\\Projects\\beta\\notes\\a.md"));
    assert_eq!(m.candidates[0].level, Level::Strong);
    assert!(has(&m, 0, Fact::MovedTogether));
}

#[test]
fn kind_mismatch_is_excluded() {
    let l = lab();
    l.put("x/thing/inner", b"1");
    l.scan();
    let m = l.find(&l.root.join("old\\thing"), Hints { is_dir: Some(false), ..Default::default() });
    assert!(m.candidates.is_empty());
}

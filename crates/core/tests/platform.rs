#![cfg(windows)]
use pathrescue_core::platform::*;
use pathrescue_core::Error;
use std::fs;
use std::io::Write;

#[test]
fn ids_survive_rename_and_resolve_to_the_new_path() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let (a, b) = (root.join("eski ğ"), root.join("yeni İ"));
    fs::create_dir(&a).unwrap();
    let id = meta(&a).unwrap().id.unwrap();
    let vol = volume(&pathrescue_core::paths::parse(a.to_str().unwrap()).unwrap().path).unwrap();
    assert!(vol.persistent_ids);
    let (pos, _) = journal_position(&vol.root).unwrap();
    fs::rename(&a, &b).unwrap();
    let got = path_by_id(&vol.root, id.id).unwrap();
    assert_eq!(pathrescue_core::paths::parse(b.to_str().unwrap()).unwrap().path, got);
    let mut seen = false;
    let next = read_journal(&vol.root, pos, &mut |r| seen |= r.file == id.id).unwrap();
    assert!(seen, "rename must appear in the unprivileged journal");
    assert!(next.usn > pos.usn);
    let bad = JournalPos { journal: pos.journal ^ 1, usn: pos.usn };
    assert!(matches!(read_journal(&vol.root, bad, &mut |_| {}), Err(Error::Refused(_))));
}

#[test]
fn listing_reports_links_without_following_them() {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir(t.path().join("real")).unwrap();
    fs::write(t.path().join("f.bin"), [0; 1234]).unwrap();
    let st = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(t.path().join("loop"))
        .arg(t.path())
        .output()
        .unwrap();
    assert!(st.status.success());
    let mut v = vec![];
    list_dir(t.path(), &mut |e| v.push(e)).unwrap();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    let got: Vec<_> = v.iter().map(|e| (e.name.as_str(), e.meta.is_dir, e.meta.is_link, e.meta.size)).collect();
    assert_eq!(got, [("f.bin", false, false, 1234), ("loop", true, true, 0), ("real", true, false, 0)]);
    assert_eq!(v[0].meta.id.unwrap().id, meta(&t.path().join("f.bin")).unwrap().id.unwrap().id);
}

#[test]
fn guarded_handle_blocks_writers_but_allows_replacement() {
    let t = tempfile::tempdir().unwrap();
    let (f, r) = (t.path().join("a"), t.path().join("b"));
    fs::write(&f, "old").unwrap();
    fs::write(&r, "new").unwrap();
    let writer = fs::OpenOptions::new().append(true).open(&f).unwrap();
    assert!(matches!(open_guarded(&f), Err(Error::InUse(_))));
    drop(writer);
    let g = open_guarded(&f).unwrap();
    assert!(fs::OpenOptions::new().append(true).open(&f).is_err());
    replace_file(&f, &r).unwrap();
    drop(g);
    assert_eq!(fs::read_to_string(&f).unwrap(), "new");
    assert!(!r.exists());
}

#[test]
fn shortcut_properties_survive_retargeting() {
    let t = tempfile::tempdir().unwrap();
    // Windows stores long names in shortcuts, and the temporary folder can be a short one (RUNNER~1).
    let dir = fs::canonicalize(t.path()).unwrap();
    let dir = std::path::Path::new(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    let (a, b) = (dir.join("a.txt"), dir.join("çb.txt"));
    fs::File::create(&a).unwrap().write_all(b"hello").unwrap();
    fs::copy(&a, &b).unwrap();
    let (l, l2) = (t.path().join("x.lnk"), t.path().join("y.lnk"));
    create_shortcut(&l, &a, t.path(), "--flag \"1 2\"").unwrap();
    let s = read_shortcut(&l).unwrap();
    assert_eq!((s.size, s.is_dir), (Some(5), Some(false)));
    fs::remove_file(&a).unwrap();
    assert_eq!(read_shortcut(&l).unwrap().target, s.target, "must not resolve");
    write_shortcut(&l, &l2, Some(b.to_str().unwrap()), None, None).unwrap();
    let n = read_shortcut(&l2).unwrap();
    assert_eq!(n.target, b.to_str().unwrap());
    assert_eq!((n.arguments, n.working_dir, n.description), (s.arguments, s.working_dir, s.description));
}

#[test]
fn presence_distinguishes_missing_from_offline() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(presence(t.path()), Presence::Dir);
    assert_eq!(presence(&t.path().join("no/deep")), Presence::Missing);
    let free = ('D'..='Z').rev().find(|c| !std::path::Path::new(&format!("{c}:\\")).exists()).unwrap();
    assert_eq!(presence(std::path::Path::new(&format!("{free}:\\x"))), Presence::Offline);
}

#![cfg(windows)]
//! Randomised tests. `PROPTEST_CASES` raises the number of cases (CI uses far more than the default).

use pathrescue_core::adapters::manifest;
use pathrescue_core::formats::{apply, scan, Format, TextEdit};
use pathrescue_core::paths;
use pathrescue_core::repair::{Engine, Fix, Op, State};
use proptest::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};

const DOCS: [(Format, &str); 7] = [
    (
        Format::Json,
        "\u{feff}{ // c\r\n \"a\": [\"C:\\\\x\\\\y\", 1, null], \"ş\\u0131\": {\"p\": \"file:///c%3A/x%20y\"}, }",
    ),
    (Format::Jsonl, "{\"cwd\":\"C:\\\\x\"}\n\n{\"cwd\":\"C:\\\\y\",\"m\":[{\"t\":\"\\ud83d\\ude00\"}]}\n"),
    (Format::Toml, "# c\n[projects.'C:\\x\\y']\ntrust = \"a\"\nl = [\"C:\\\\z\", '''raw''']\nd = 2020-01-01\n"),
    (Format::Yaml, "a: &x \"C:\\\\x\"\nb:\n  - C:\\y z\n  - 'C:\\q'\nc: *x\nd: |\n  block\n---\ne: 1\n"),
    (Format::Ini, "; c\r\n[s]\r\nPath = C:\\x y\r\nq=\"C:\\z\"\r\nempty=\r\n"),
    (Format::Xml, "<?xml version=\"1.0\"?><r a='C:\\x' b=\"&amp;\"><p>C:\\y&#x20;z</p><!-- c --><![CDATA[C:\\d]]></r>"),
    (Format::Lines, "#EXTM3U\r\nC:\\x\\a b.mp3\n\nrelative.mp3\r\nC:\\y"),
];

proptest! {
    /// Damaged documents are either rejected or edited exactly: re-reading shows the new value at the
    /// same place and every other value unchanged.
    #[test]
    fn mutated_documents_are_rejected_or_edited_exactly(
        doc in 0..DOCS.len(),
        cuts in prop::collection::vec((any::<prop::sample::Index>(), any::<prop::sample::Index>(), "[\\PC\\n\\r\\t]{0,3}"), 0..4),
        new in "C:\\\\[\\PC]{1,12}",
    ) {
        let (f, src) = DOCS[doc];
        let mut c: Vec<char> = src.chars().collect();
        for (a, b, s) in cuts {
            let (a, b) = (a.index(c.len() + 1), b.index(4));
            let end = (a + b).min(c.len());
            c.splice(a..end, s.chars());
        }
        let text: String = c.into_iter().collect();
        let Ok(nodes) = scan(f, &text) else { return Ok(()) };
        for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.editable() && !n.is_key) {
            // Two values with the same locator cannot be told apart, so they must not be edited.
            let edit = TextEdit { locator: n.locator.clone(), old: n.value.clone(), new: new.clone() };
            let Ok((out, _)) = apply(f, &text, &[edit]) else { continue };
            let after = scan(f, &out).unwrap();
            prop_assert_eq!(after.len(), nodes.len());
            for (j, (x, y)) in nodes.iter().zip(&after).enumerate() {
                prop_assert_eq!(&x.locator, &y.locator);
                prop_assert_eq!(&y.value, if i == j { &new } else { &x.value });
            }
        }
    }

    #[test]
    fn path_parsing_never_panics_and_round_trips(s in prop_oneof!["\\PC{0,40}", "(file:///|\\\\\\\\\\?\\\\|//|)[a-zA-Z](:|%3A)[\\\\/][\\PC]{0,30}"]) {
        if let Some(p) = paths::parse(&s) {
            let written = paths::format(&p.path, &p.shape);
            let again = paths::parse(&written).expect("what we write must be readable");
            prop_assert_eq!(&again.path, &p.path);
            // Moving there and back must be the identity.
            let (o, n) = (paths::root(&p.path), Path::new(r"Q:\new place"));
            if let Some(m) = paths::rebase(&written, &o, n) {
                prop_assert_eq!(paths::rebase(&m, n, &o), Some(written));
            }
        }
    }

    #[test]
    fn adapter_manifests_never_panic(cut in any::<prop::sample::Index>(), s in "[\\PC\\n]{0,6}") {
        let mut m = include_str!("../../../examples/adapters/windows-terminal.toml").replace('\r', "");
        let mut i = cut.index(m.len());
        while !m.is_char_boundary(i) { i -= 1; }
        m.insert_str(i, &s);
        let _ = manifest::parse(&m);
    }
}

fn tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut v = vec![];
    for e in fs::read_dir(root).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            v.push((p.clone(), vec![]));
            v.extend(tree(&p));
        } else {
            v.push((p.clone(), fs::read(&p).unwrap()));
        }
    }
    v.sort();
    v
}

const OLD: &str = r"C:\Eski\Yer";
/// The engine insists that the new location exists.
const NEW: &str = r"C:\Windows";

/// Builds three files and a valid random plan over them.
fn scenario(root: &Path, picks: &[u8]) -> Vec<Op> {
    let mut at: Vec<PathBuf> = vec![];
    for i in 0..3 {
        let p = root.join(format!("d{i}")).join("f.json");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, format!("{{\"path\":\"C:\\\\Eski\\\\Yer\",\"i\":{i}}}")).unwrap();
        at.push(p);
    }
    let mut edited = [false; 3];
    let mut ops = vec![];
    for (n, k) in picks.iter().enumerate() {
        let i = (*k % 3) as usize;
        match k / 3 % 3 {
            // Edits come first: plans are sealed against the files as they are now.
            0 if !edited[i] && at[i].exists() => {
                edited[i] = true;
                let edits = vec![TextEdit { locator: "/path".into(), old: OLD.into(), new: NEW.into() }];
                ops.push(Op::EditText { path: at[i].clone(), format: Format::Json, keep_mtime: k % 2 == 0, edits });
            }
            1 => ops.push(Op::CreateDir { path: root.join(format!("n{n}")) }),
            _ if at[i].starts_with(root.join(format!("d{i}"))) => {
                let to = root.join(format!("m{n}.json"));
                ops.push(Op::Rename { from: at[i].clone(), to: to.clone() });
                at[i] = to;
            }
            _ => {}
        }
    }
    ops
}

proptest! {
    // Every case waits for the disk many times, so there are fewer of them.
    #![proptest_config(ProptestConfig { cases: (ProptestConfig::default().cases / 20).min(100), ..Default::default() })]

    /// Any repair followed by a restore leaves the disk exactly as it was.
    #[test]
    fn repair_then_restore_is_identity(picks in prop::collection::vec(0u8..9, 1..8)) {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("user");
        let ops = scenario(&root, &picks);
        prop_assume!(!ops.is_empty());
        let before = tree(&root);
        let e = Engine::new(&t.path().join("data")).with_processes(Vec::new);
        let fix = Fix { old: OLD.into(), new: NEW.into() };
        let plan = e.seal("fuzz", vec![fix], ops, vec![], vec![]).unwrap();
        let r = e.apply(&plan).unwrap();
        prop_assert_ne!(tree(&root), before.clone());
        prop_assert_eq!(e.rollback(&r.id).unwrap().state, State::RolledBack);
        prop_assert_eq!(tree(&root), before);
    }

    /// Damaged backup data may make a restore impossible, but never corrupts the user's files.
    #[test]
    fn damaged_backups_never_corrupt_user_files(
        which in any::<prop::sample::Index>(), at in any::<prop::sample::Index>(), byte: u8, truncate: bool,
    ) {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("user");
        let ops = scenario(&root, &[0, 1, 2]);
        let before = tree(&root);
        let e = Engine::new(&t.path().join("data")).with_processes(Vec::new);
        let fix = Fix { old: OLD.into(), new: NEW.into() };
        let r = e.apply(&e.seal("fuzz", vec![fix], ops, vec![], vec![]).unwrap()).unwrap();
        let after = tree(&root);
        let mut files: Vec<_> = tree(&t.path().join("data")).into_iter().filter(|f| !f.1.is_empty()).collect();
        let (p, mut data) = files.swap_remove(which.index(files.len()));
        let i = at.index(data.len());
        if truncate { data.truncate(i) } else { data[i] = byte }
        fs::write(&p, data).unwrap();
        let history = e.history().unwrap();
        prop_assert!(history.len() == 1, "a damaged repair must stay visible");
        let restored = e.rollback(&r.id);
        if history[0].state == State::Damaged {
            prop_assert!(restored.is_err());
            prop_assert_eq!(tree(&root), after.clone());
        }
        for ((p, now), ((_, a), (_, b))) in tree(&root).iter().zip(before.iter().zip(&after)) {
            prop_assert!(now == a || now == b, "{} is neither original nor repaired", p.display());
        }
        prop_assert_eq!(tree(&root).len(), before.len());
    }
}

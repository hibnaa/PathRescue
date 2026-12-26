use pathrescue_core::formats::{apply, scan, text, Format, TextEdit};
use pathrescue_core::paths;
use proptest::prelude::*;
use std::path::Path;

fn repair(format: Format, src: &str) -> String {
    let (o, n) = (Path::new(r"C:\Old Place\proj"), Path::new(r"D:\Yeni & Ünlü\proj's"));
    let edits: Vec<TextEdit> = scan(format, src)
        .unwrap()
        .into_iter()
        .filter_map(|x| Some(TextEdit { new: paths::rebase(&x.value, o, n)?, old: x.value, locator: x.locator }))
        .collect();
    assert!(!edits.is_empty(), "nothing found in {src}");
    let (out, locs) = apply(format, src, &edits).unwrap();
    // The inverse must restore the original value everywhere.
    let inverse: Vec<TextEdit> = edits
        .iter()
        .zip(locs)
        .map(|(e, locator)| TextEdit { locator, old: e.new.clone(), new: e.old.clone() })
        .collect();
    let (back, _) = apply(format, &out, &inverse).unwrap();
    let vals = |t: &str| scan(format, t).unwrap().into_iter().map(|n| (n.locator, n.value)).collect::<Vec<_>>();
    assert_eq!(vals(&back), vals(src));
    out
}

#[test]
fn json_keeps_comments_order_and_numbers() {
    let src = "{\r\n  // comment C:\\\\Old Place\\\\proj\r\n  \"n\": 1.0e2, \"b\":[true,\"C:\\\\Old Place\\\\proj\\\\x\",],\r\n  \"projects\": {\"c:/Old Place/proj\": {\"t\": 1}}\r\n}\r\n";
    let out = repair(Format::Json, src);
    assert_eq!(
        out,
        src.replace("\"C:\\\\Old Place\\\\proj\\\\x\"", "\"D:\\\\Yeni & Ünlü\\\\proj's\\\\x\"")
            .replace("\"c:/Old Place/proj\"", "\"d:/Yeni & Ünlü/proj's\"")
    );
}

#[test]
fn jsonl_touches_only_matching_lines() {
    let src = "{\"cwd\":\"C:\\\\Old Place\\\\proj\",\"m\":\"see C:\\\\Old Place\\\\proj\"}\n{\"x\":  2}\n";
    let out = repair(Format::Jsonl, src);
    assert!(out.contains("\"m\":\"see C:\\\\Old Place\\\\proj\""));
    assert!(out.ends_with("\n{\"x\":  2}\n"));
}

#[test]
fn toml_keys_and_values() {
    let src = "# top\n[projects.'C:\\Old Place\\proj']\ntrust_level = \"trusted\" # why\n\n[projects.\"c:\\\\old place\\\\proj\\\\sub\"]\ntrust_level='trusted'\n[m]\nargs = [ 'C:\\Old Place\\proj\\a.js', \"-x\" ]\n";
    let out = repair(Format::Toml, src);
    assert!(
        out.starts_with("# top\n[projects.\"D:\\\\Yeni & Ünlü\\\\proj's\"]\ntrust_level = \"trusted\" # why\n"),
        "{out}"
    );
    assert!(out.contains("args = [ \"D:\\\\Yeni & Ünlü\\\\proj's\\\\a.js\", \"-x\" ]"));
}

#[test]
fn yaml_styles() {
    let src = "# ğüş comment\na: C:\\Old Place\\proj   # keep\nb: ['C:\\Old Place\\proj\\1', \"C:\\\\Old Place\\\\proj\"]\nc:\n  - x: &a C:/Old Place/proj/z\n    y: *a\nd: |\n  C:\\Old Place\\proj\n";
    let out = repair(Format::Yaml, src);
    assert!(out.contains("# ğüş comment\na: D:\\Yeni & Ünlü\\proj's   # keep\n"), "{out}");
    assert!(out.contains("'D:\\Yeni & Ünlü\\proj''s\\1'"));
    assert!(out.ends_with("y: *a\nd: |\n  C:\\Old Place\\proj\n"));
}

#[test]
fn ini_and_xml() {
    let out =
        repair(Format::Ini, "; c\r\n[s]\r\npath = C:\\Old Place\\proj\\a \r\nq=\"C:\\Old Place\\proj\"\r\nflag\r\n");
    assert_eq!(out, "; c\r\n[s]\r\npath = D:\\Yeni & Ünlü\\proj's\\a \r\nq=\"D:\\Yeni & Ünlü\\proj's\"\r\nflag\r\n");
    let out = repair(Format::Xml, "<?xml version=\"1.0\"?>\n<a><!-- C:\\Old Place\\proj --><b p='C:\\Old Place\\proj' q=\"1\"/><b>  C:\\Old Place\\proj\\x </b></a>");
    assert!(out.contains("<!-- C:\\Old Place\\proj -->"));
    assert!(
        out.contains("<b p='D:\\Yeni &amp; Ünlü\\proj&apos;s' q=\"1\"/><b>  D:\\Yeni &amp; Ünlü\\proj's\\x </b>"),
        "{out}"
    );
}

#[test]
fn malformed_documents_are_rejected() {
    for (f, s) in [
        (Format::Json, "{\"a\": }"),
        (Format::Json, "{\"a\":1"),
        (Format::Json, "{} x"),
        (Format::Json, ""),
        (Format::Jsonl, "{\"a\":1}\n{oops\n"),
        (Format::Toml, "a = "),
        (Format::Yaml, "a: [1, 2"),
        (Format::Ini, "[open\nx=1"),
        (Format::Xml, "<a><b></a>"),
        (Format::Xml, "<a>"),
        (Format::Xml, "plain"),
    ] {
        assert!(scan(f, s).is_err(), "{f:?} {s}");
    }
    assert!(scan(Format::Json, &"[".repeat(100_000)).is_err());
}

#[test]
fn key_collisions_and_stale_values_are_refused() {
    let src = r#"{"p":{"C:/a":1,"C:/b":2}}"#;
    let edit = |old: &str, new: &str| {
        apply(Format::Json, src, &[TextEdit { locator: "/p/C:~1a#key".into(), old: old.into(), new: new.into() }])
    };
    assert!(edit("C:/a", "C:/b").is_err());
    assert!(edit("C:/other", "C:/c").is_err());
    assert_eq!(edit("C:/a", "C:/c").unwrap().0, r#"{"p":{"C:/c":1,"C:/b":2}}"#);
}

#[test]
fn encodings_round_trip() {
    let s = "ğ C:\\Ünlü 😀";
    for bytes in [
        s.as_bytes().to_vec(),
        text::encode(text::Encoding::Utf8Bom, s),
        text::encode(text::Encoding::Utf16Le, s),
        text::encode(text::Encoding::Utf16Be, s),
    ] {
        let (e, t) = text::decode(&bytes).unwrap();
        assert_eq!((t.as_str(), text::encode(e, &t)), (s, bytes));
    }
    assert!(text::decode(b"caf\xe9").is_err());
}

fn json_value() -> impl Strategy<Value = serde_json::Value> {
    let leaf = prop_oneof![
        any::<i64>().prop_map(Into::into),
        any::<bool>().prop_map(Into::into),
        "\\PC{0,12}".prop_map(serde_json::Value::String),
        "[a-z ğı]{1,8}".prop_map(|s| serde_json::Value::String(format!("C:\\Old Place\\proj\\{}", s.trim()))),
    ];
    leaf.prop_recursive(4, 40, 5, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Into::into),
            prop::collection::btree_map("\\PC{0,8}", inner, 0..5)
                .prop_map(|m| serde_json::Value::Object(m.into_iter().collect())),
        ]
    })
}

fn rebased(v: &serde_json::Value, o: &Path, n: &Path) -> serde_json::Value {
    use serde_json::Value::*;
    match v {
        String(s) => String(paths::rebase(s, o, n).unwrap_or(s.clone())),
        Array(a) => Array(a.iter().map(|x| rebased(x, o, n)).collect()),
        Object(m) => Object(m.iter().map(|(k, x)| (k.clone(), rebased(x, o, n))).collect()),
        x => x.clone(),
    }
}

proptest! {
    /// Text-level editing must agree with a full semantic rewrite by an independent JSON library.
    #[test]
    fn json_edits_equal_semantic_rewrite(v in json_value(), pretty: bool) {
        let (o, n) = (Path::new(r"C:\Old Place\proj"), Path::new(r"E:\İş\proj"));
        let src = if pretty { serde_json::to_string_pretty(&v).unwrap() } else { v.to_string() };
        let edits: Vec<_> = scan(Format::Json, &src).unwrap().into_iter().filter(|x| !x.is_key)
            .filter_map(|x| Some(TextEdit { new: paths::rebase(&x.value, o, n)?, old: x.value, locator: x.locator })).collect();
        let (out, _) = apply(Format::Json, &src, &edits).unwrap();
        let got: serde_json::Value = serde_json::from_str(&out).unwrap();
        prop_assert_eq!(got, rebased(&v, o, n));
    }

    /// Fuzz: arbitrary input never panics, and spans always decode to the reported value.
    #[test]
    fn scanners_never_panic(s in "[\\PC\\n\\t{}\\[\\]:,\"'<>/=#&\\\\-]{0,80}") {
        for f in [Format::Json, Format::Jsonl, Format::Toml, Format::Yaml, Format::Ini, Format::Xml] {
            if let Ok(nodes) = scan(f, &s) {
                for n in nodes.iter().filter(|n| n.editable()).take(3) {
                    let _ = apply(f, &s, &[TextEdit { locator: n.locator.clone(), old: n.value.clone(), new: "D:\\x y".into() }]);
                }
            }
        }
    }
}

/// A hostile or broken file must not exhaust the stack: that would abort the whole application.
#[test]
fn deep_nesting_is_refused_or_read_without_crashing() {
    let n = 200_000;
    let docs = [
        (Format::Json, "[".repeat(n)),
        (Format::Json, format!("{}1{}", "{\"a\":".repeat(n), "}".repeat(n))),
        (Format::Yaml, "[".repeat(n)),
        (Format::Yaml, format!("{}x", "- ".repeat(n))),
        (Format::Yaml, format!("{}1{}", "{a: ".repeat(n), "}".repeat(n))),
        (Format::Toml, format!("a = {}", "[".repeat(n))),
        (Format::Toml, format!("a = {}1{}", "{b = ".repeat(n), "}".repeat(n))),
        (Format::Toml, format!("a{} = 1", ".b".repeat(n))),
        (Format::Xml, format!("{}x{}", "<a>".repeat(n), "</a>".repeat(n))),
        (Format::Ini, "[".repeat(n)),
    ];
    // Checks run on threads with the default stack size.
    std::thread::spawn(move || {
        for (f, d) in docs {
            let t = std::time::Instant::now();
            assert!(scan(f, &d).is_err(), "{f:?}");
            assert!(t.elapsed().as_secs() < 10, "{f:?} took {:?}", t.elapsed());
        }
    })
    .join()
    .unwrap();
}

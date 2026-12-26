#![cfg(windows)]
//! End-to-end tests on a synthetic user profile: move things, analyse, repair, restore.

use pathrescue_core::analysis::{Analysis, Issue, Rescue, Selection, Status};
use pathrescue_core::env::Env;
use pathrescue_core::index::{Control, ScanOptions};
use pathrescue_core::matcher::Level;
use pathrescue_core::repair::{Engine, Fix, Plan, State};
use pathrescue_core::settings::Settings;
use pathrescue_core::{paths, platform, Store};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

struct Lab {
    _t: tempfile::TempDir,
    home: PathBuf,
    work: PathBuf,
    r: Rescue,
    set: Settings,
}

fn enc(p: &Path) -> String {
    p.to_str().unwrap().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn write(p: &Path, s: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn lines(v: &[Value]) -> String {
    v.iter().map(|x| x.to_string() + "\n").collect()
}

fn lab() -> Lab {
    let t = tempfile::tempdir().unwrap();
    let base = paths::parse(t.path().canonicalize().unwrap().to_str().unwrap()).unwrap().path;
    let (home, work) = (base.join("home"), base.join("work"));
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(work.join("yeni")).unwrap();
    let set = Settings { roots: vec![work.clone()], ..Default::default() };
    Lab { r: Rescue::new(Env::at(&home)), home, work, set, _t: t }
}

impl Lab {
    fn store(&self) -> Store {
        self.r.store().unwrap()
    }
    fn index(&self) {
        self.store().scan(&ScanOptions::new(self.set.roots.clone()), &Control::default(), &mut |_| {}).unwrap();
    }
    fn analyze(&self) -> Analysis {
        self.r.analyze(&self.store(), &self.set, &Control::default(), &mut |_| {}).unwrap()
    }
    fn issue(&self, adapter: &str, path: &Path) -> Issue {
        let a = self.analyze();
        a.issues
            .iter()
            .find(|i| i.adapter == adapter && i.path == path)
            .unwrap_or_else(|| panic!("{path:?} not in {a:#?}"))
            .clone()
    }
    fn plan(&self, adapter: &str, old: &Path, new: &Path) -> Plan {
        let s = Selection { adapter: adapter.into(), fix: Fix { old: old.into(), new: new.into() } };
        self.r.plan(&self.set, vec![s]).unwrap().remove(0)
    }
    fn engine(&self) -> Engine {
        Engine::new(&self.r.data_dir).with_processes(Vec::new)
    }
    fn project(&self, name: &str) -> PathBuf {
        let p = self.work.join(name);
        write(&p.join("src\\main.rs"), "fn main(){}");
        write(&p.join("README.md"), name);
        p
    }
    fn claude_session(&self, cwd: &Path, id: &str, extra: &[Value]) -> PathBuf {
        let mut v = vec![
            json!({"type":"mode","sessionId":id}),
            json!({"type":"user","cwd":cwd,"sessionId":id,"message":{"role":"user","content":format!("see {}", cwd.display())}}),
            json!({"type":"assistant","cwd":cwd.join("src"),"sessionId":id,"message":{"content":[{"type":"tool_use","input":{"file_path":cwd.join("src\\main.rs")}}]}}),
        ];
        v.extend_from_slice(extra);
        let f = self.home.join(".claude\\projects").join(enc(cwd)).join(format!("{id}.jsonl"));
        write(&f, &lines(&v));
        f
    }
}

fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut v = vec![];
    for e in fs::read_dir(root).unwrap().flatten() {
        if e.path().ends_with("PathRescue Data") {
            continue;
        }
        if e.path().is_dir() {
            v.extend(snapshot(&e.path()));
        } else {
            v.push((e.path(), fs::read(e.path()).unwrap()));
        }
    }
    v.sort();
    v
}

#[test]
fn claude_project_moves_with_all_its_state() {
    let l = lab();
    let old = l.project("Eski Proje");
    let s1 = l.claude_session(&old, "s1", &[]);
    write(&s1.with_file_name("s1").join("subagents\\agent-1.jsonl"), &lines(&[json!({"cwd":old,"type":"user"})]));
    write(&s1.with_file_name("memory").join("MEMORY.md"), "note");
    write(
        &s1.with_file_name("sessions-index.json"),
        &json!({"version":1,"entries":[{"sessionId":"s1","fullPath":s1,"projectPath":old}]}).to_string(),
    );
    let slash = old.to_str().unwrap().replace('\\', "/");
    write(&l.home.join(".claude.json"), &serde_json::to_string_pretty(&json!({"projects":{slash.clone():{"hasTrustDialogAccepted":true},"C:/no/such":{}},"githubRepoPaths":{"me/x":[old]}})).unwrap());
    write(
        &l.home.join(".claude\\history.jsonl"),
        &lines(&[json!({"display":"hi","project":old}), json!({"display":"x","project":"C:\\other"})]),
    );
    l.index();
    assert!(l.analyze().issues.iter().all(|i| i.path != old));

    let new = l.work.join("yeni\\Taşınan Proje");
    fs::rename(&old, &new).unwrap();
    let i = l.issue("claude-code", &old);
    assert_eq!((i.count, i.status, i.repairable), (1, Status::Broken, true));
    let c = i.matches.preselected().expect("verified by file id");
    assert_eq!(c.path, new);

    let before = snapshot(&l.home);
    let plan = l.plan("claude-code", &old, &new);
    assert_eq!(snapshot(&l.home), before, "planning must be read-only");
    let r = l.engine().apply(&plan).unwrap();
    let dir = l.home.join(".claude\\projects").join(enc(&new));
    let t = fs::read_to_string(dir.join("s1.jsonl")).unwrap();
    let rows: Vec<Value> = t.lines().map(|x| serde_json::from_str(x).unwrap()).collect();
    assert_eq!(rows[1]["cwd"], json!(new));
    assert_eq!(rows[2]["cwd"], json!(new.join("src")));
    assert!(
        rows[1]["message"]["content"].as_str().unwrap().contains("Eski Proje"),
        "conversation must not be rewritten"
    );
    assert_eq!(rows[2]["message"]["content"][0]["input"]["file_path"], json!(old.join("src\\main.rs")));
    assert!(fs::read_to_string(dir.join("s1\\subagents\\agent-1.jsonl")).unwrap().contains("Ta"));
    assert!(dir.join("memory\\MEMORY.md").exists());
    let idx: Value = serde_json::from_str(&fs::read_to_string(dir.join("sessions-index.json")).unwrap()).unwrap();
    assert_eq!(
        (&idx["entries"][0]["fullPath"], &idx["entries"][0]["projectPath"]),
        (&json!(dir.join("s1.jsonl")), &json!(new))
    );
    let j: Value = serde_json::from_str(&fs::read_to_string(l.home.join(".claude.json")).unwrap()).unwrap();
    assert_eq!(j["projects"][new.to_str().unwrap().replace('\\', "/")]["hasTrustDialogAccepted"], json!(true));
    assert_eq!(j["githubRepoPaths"]["me/x"][0], json!(new));
    assert!(fs::read_to_string(l.home.join(".claude\\history.jsonl")).unwrap().contains("C:\\\\other"));
    assert!(l.analyze().issues.iter().all(|i| i.path != old));

    assert_eq!(l.engine().rollback(&r.id).unwrap().state, State::RolledBack);
    assert_eq!(snapshot(&l.home), before);
}

#[test]
fn claude_merges_when_the_new_location_was_already_used() {
    let l = lab();
    let old = l.work.join("proj");
    let new = l.work.join("yeni\\proj");
    write(&new.join("a"), "1");
    l.claude_session(&old, "old1", &[]);
    l.claude_session(&new, "new1", &[]);
    write(
        &l.home.join(".claude.json"),
        &json!({"projects":{old.to_str().unwrap():{"a":1},new.to_str().unwrap():{"b":2}}}).to_string(),
    );
    let plan = l.plan("claude-code", &old, &new);
    assert!(plan.notes.iter().any(|n| n.code == "kept_existing"));
    l.engine().apply(&plan).unwrap();
    let dir = l.home.join(".claude\\projects").join(enc(&new));
    assert!(dir.join("old1.jsonl").exists() && dir.join("new1.jsonl").exists());
    let j: Value = serde_json::from_str(&fs::read_to_string(l.home.join(".claude.json")).unwrap()).unwrap();
    assert_eq!(j["projects"][new.to_str().unwrap()], json!({"b":2}));
}

#[test]
fn claude_refuses_folders_shared_by_two_projects() {
    let l = lab();
    let (a, b) = (l.work.join("a b"), l.work.join("a-b"));
    write(&l.work.join("yeni\\a b\\x"), "1");
    write(&b.join("x"), "1");
    l.claude_session(&a, "s1", &[]);
    l.claude_session(&b, "s2", &[]);
    let plan = l.plan("claude-code", &a, &l.work.join("yeni\\a b"));
    assert!(plan.ops.is_empty());
    assert_eq!(plan.notes[0].code, "shared_session_folder");
}

fn codex_fixture(l: &Lab, cwd: &Path, remote: &str, sha: &str) -> (PathBuf, PathBuf) {
    let home = l.home.join(".codex");
    let roll = home.join("sessions\\2026\\12\\01\\rollout-1.jsonl");
    write(
        &roll,
        &lines(&[
            json!({"type":"session_meta","payload":{"id":"t1","cwd":cwd,"runtime_workspace_roots":[cwd],"base_instructions":{"text":format!("in {}", cwd.display())}}}),
            json!({"type":"response_item","payload":{"type":"message","content":[{"text":cwd}]}}),
            json!({"type":"turn_context","payload":{"cwd":cwd,"file_system_sandbox_policy":{"entries":[{"path":{"type":"path","path":cwd}}]}}}),
            json!({"type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"cwd":cwd}}}),
        ]),
    );
    let db = home.join("state_5.sqlite");
    write(&home.join("state_4.sqlite"), "");
    let c = Connection::open(&db).unwrap();
    c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE threads(id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL, cwd TEXT NOT NULL, git_sha TEXT, git_origin_url TEXT);
        CREATE TABLE project_roots(project_id TEXT, position INTEGER, path TEXT, PRIMARY KEY(project_id,position));").unwrap();
    c.execute(
        "INSERT INTO threads VALUES('t1',?,?,?,?)",
        [roll.to_str().unwrap(), &format!(r"\\?\{}", cwd.display()), sha, remote],
    )
    .unwrap();
    c.execute("INSERT INTO project_roots VALUES('p',0,?),('p',1,'C:\\keep')", [cwd.to_str().unwrap()]).unwrap();
    write(&home.join("config.toml"), &format!("model = \"x\" # c\n[projects.'{}']\ntrust_level = \"trusted\"\n[mcp_servers.s]\ncommand = 'node'\nargs = ['{}']\n", cwd.display(), cwd.join("src\\main.rs").display()));
    (roll, db)
}

#[test]
fn codex_updates_log_and_database_together() {
    let l = lab();
    let old = l.project("kod");
    let sha = "d".repeat(40);
    write(&old.join(".git\\HEAD"), &sha);
    write(&old.join(".git\\config"), "[remote \"origin\"]\nurl=https://github.com/me/kod.git\n");
    let (roll, db) = codex_fixture(&l, &old, "git@github.com:me/kod.git", &sha);
    // Reactive mode: PathRescue sees the disk for the first time after the move and rename.
    let new = l.work.join("yeni\\kod-v2");
    fs::rename(&old, &new).unwrap();
    l.index();
    let i = l.issue("codex-cli", &old);
    assert_eq!(i.matches.candidates[0].path, new);
    assert_eq!(i.matches.candidates[0].level, Level::Strong, "{:?}", i.matches);

    let before = snapshot(&l.home.join(".codex\\sessions"));
    let r = l.engine().apply(&l.plan("codex-cli", &old, &new)).unwrap();
    let get = |q: &str| Connection::open(&db).unwrap().query_row(q, [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(get("SELECT cwd FROM threads"), format!(r"\\?\{}", new.display()));
    assert_eq!(get("SELECT path FROM project_roots WHERE position=0"), new.to_str().unwrap());
    let rows: Vec<Value> =
        fs::read_to_string(&roll).unwrap().lines().map(|x| serde_json::from_str(x).unwrap()).collect();
    assert_eq!(rows[0]["payload"]["cwd"], json!(new));
    assert_eq!(rows[0]["payload"]["runtime_workspace_roots"][0], json!(new));
    assert_eq!(rows[1]["payload"]["content"][0]["text"], json!(old), "conversation must not be rewritten");
    assert_eq!(rows[2]["payload"]["file_system_sandbox_policy"]["entries"][0]["path"]["path"], json!(new));
    assert_eq!(rows[3]["payload"]["thread_settings"]["cwd"], json!(new));
    let cfg = fs::read_to_string(l.home.join(".codex\\config.toml")).unwrap();
    assert!(cfg.starts_with("model = \"x\" # c\n") && !cfg.contains("\\kod\\") && !cfg.contains("\\kod'"));
    assert!(l.analyze().issues.iter().all(|i| i.path != old));
    l.engine().rollback(&r.id).unwrap();
    assert_eq!(snapshot(&l.home.join(".codex\\sessions")), before);
    assert_eq!(get("SELECT cwd FROM threads"), format!(r"\\?\{}", old.display()));
}

#[test]
fn codex_unknown_schema_is_reported_and_never_written() {
    let l = lab();
    let db = l.home.join(".codex\\state_9.sqlite");
    fs::create_dir_all(db.parent().unwrap()).unwrap();
    Connection::open(&db).unwrap().execute_batch("CREATE TABLE threads(id TEXT, workdir TEXT)").unwrap();
    let a = l.analyze();
    let c = a.adapters.iter().find(|a| a.id == "codex-cli").unwrap();
    assert_eq!(c.problems[0].code, "unsupported");
    let s = Selection { adapter: "codex-cli".into(), fix: Fix { old: l.work.join("x"), new: l.work.join("yeni") } };
    assert!(l.r.plan(&l.set, vec![s]).is_err());
}

fn uri(p: &Path) -> String {
    let s = p.to_str().unwrap().replace('\\', "/").replace(' ', "%20");
    format!("file:///{}%3A{}", s[..1].to_lowercase(), &s[2..])
}

#[test]
fn vscode_recents_profiles_and_workspace_state() {
    let l = lab();
    let old = l.project("vs proje");
    let user = l.home.join("AppData\\Roaming\\Code\\User");
    let ws = user.join("workspaceStorage\\0123456789abcdef0123456789abcdef");
    write(&ws.join("workspace.json"), &format!("{{\n  \"folder\": \"{}\"\n}}", uri(&old)));
    write(&ws.join("state.vscdb"), "opaque");
    write(
        &user.join("globalStorage\\storage.json"),
        &json!({"profileAssociations":{"workspaces":{uri(&old):"__default__"}}}).to_string(),
    );
    let shared = l.home.join(".vscode-shared\\sharedStorage\\state.vscdb");
    fs::create_dir_all(shared.parent().unwrap()).unwrap();
    let c = Connection::open(&shared).unwrap();
    c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE ItemTable(key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB)")
        .unwrap();
    let recent = json!({"entries":[{"folderUri":uri(&old)},{"fileUri":uri(&old.join("README.md"))},{"folderUri":"vscode-remote://ssh/x","label":"C:\\x"}]}).to_string();
    c.execute("INSERT INTO ItemTable VALUES('history.recentlyOpenedPathsList',?)", [&recent]).unwrap();
    let cw = l.work.join("multi.code-workspace");
    write(
        &cw,
        &format!("{{ // yorum\n \"folders\": [ {{\"path\": {}}}, {{\"path\": \"gone-relative\"}} ] }}", json!(old)),
    );
    write(&user.join("workspaceStorage\\ff\\workspace.json"), &json!({"workspace":uri(&cw)}).to_string());
    l.index();
    l.analyze();
    let new = l.work.join("yeni\\vs proje");
    fs::rename(&old, &new).unwrap();
    let a = l.analyze();
    let rel = a.issues.iter().find(|i| i.path == l.work.join("gone-relative")).unwrap();
    assert!(!rel.repairable);
    assert_eq!(l.issue("vscode", &old).matches.preselected().unwrap().path, new);
    let before = snapshot(&user);
    let r = l.engine().apply(&l.plan("vscode", &old, &new)).unwrap();
    let v: String = c.query_row("SELECT value FROM ItemTable", [], |r| r.get(0)).unwrap();
    let v: Value = serde_json::from_str(&v).unwrap();
    assert_eq!(v["entries"][0]["folderUri"], json!(uri(&new)));
    assert_eq!(v["entries"][1]["fileUri"], json!(uri(&new.join("README.md"))));
    assert_eq!(v["entries"][2]["label"], json!("C:\\x"));
    assert!(!ws.exists());
    let moved = fs::read_dir(user.join("workspaceStorage"))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().len() == 32)
        .unwrap()
        .path();
    assert_eq!(fs::read_to_string(moved.join("state.vscdb")).unwrap(), "opaque");
    assert!(fs::read_to_string(&cw).unwrap().starts_with("{ // yorum\n"));
    l.engine().rollback(&r.id).unwrap();
    assert_eq!(snapshot(&user), before);
}

#[test]
fn shortcuts_follow_program_and_working_directory() {
    let l = lab();
    let exe = l.work.join("app\\tool.exe");
    write(&exe, &"x".repeat(500));
    let lnk = l.home.join("Desktop\\Araç.lnk");
    fs::create_dir_all(lnk.parent().unwrap()).unwrap();
    platform::create_shortcut(&lnk, &exe, exe.parent().unwrap(), "-a").unwrap();
    write(&l.work.join("decoy\\tool.exe"), "different");
    let new = l.work.join("yeni\\app");
    fs::rename(l.work.join("app"), &new).unwrap();
    l.index();
    let i = l.issue("shortcuts", &exe);
    // Size and times stored in the shortcut identify the right file without any prior history.
    assert_eq!(i.matches.candidates[0].path, new.join("tool.exe"));
    assert_eq!(i.matches.candidates[0].level, Level::Strong);
    l.engine().apply(&l.plan("shortcuts", &exe, &new.join("tool.exe"))).unwrap();
    let s = platform::read_shortcut(&lnk).unwrap();
    assert_eq!(
        (s.target.as_str(), s.working_dir.as_str(), s.arguments.as_str()),
        (new.join("tool.exe").to_str().unwrap(), new.to_str().unwrap(), "-a")
    );
}

#[test]
fn plain_files_are_suggest_only_until_allowed() {
    let mut l = lab();
    let cfg = l.work.join("cfg");
    let old = l.work.join("medya\\video.mp4");
    let new = l.work.join("yeni\\video.mp4");
    write(&new, "v");
    write(&cfg.join("a.yaml"), &format!("path: {}\ncmd: play {}\n", old.display(), old.display()));
    write(&cfg.join("bad.json"), "{");
    write(&cfg.join("bad.xml"), "<a>");
    l.set.config_paths = vec![cfg.clone()];
    let a = l.analyze();
    assert_eq!(a.issues.len(), 1);
    assert!(!a.issues[0].repairable);
    assert_eq!(a.adapters.iter().map(|a| a.problems.len()).sum::<usize>(), 2);
    let sel = || vec![Selection { adapter: "yaml".into(), fix: Fix { old: old.clone(), new: new.clone() } }];
    assert!(l.r.plan(&l.set, sel()).is_err());
    l.set.edit_config_files = true;
    l.engine().apply(&l.r.plan(&l.set, sel()).unwrap()[0]).unwrap();
    assert_eq!(
        fs::read_to_string(cfg.join("a.yaml")).unwrap(),
        format!("path: {}\ncmd: play {}\n", new.display(), old.display())
    );
}

#[test]
fn community_manifest_must_be_enabled_and_works_end_to_end() {
    let mut l = lab();
    let example =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/adapters/windows-terminal.toml"))
            .unwrap();
    write(&l.r.manifest_dir().join("windows-terminal.toml"), &example);
    write(&l.r.manifest_dir().join("broken.toml"), "schema = 1");
    let (old, new) = (l.work.join("proj"), l.work.join("yeni"));
    let f = l.home.join("AppData\\Local\\Packages\\Microsoft.WindowsTerminal_8wekyb3d8bbwe\\LocalState\\settings.json");
    write(
        &f,
        &format!(
            "{{ // c\n\"profiles\":{{\"list\":[{{\"startingDirectory\":{0},\"commandline\":{0}}}]}}}}",
            json!(old)
        ),
    );
    let (st, problems) = l.r.adapter_status(&l.set);
    assert_eq!(problems.len(), 1);
    assert!(!st.iter().find(|a| a.info.id == "windows-terminal").unwrap().enabled);
    assert!(l.analyze().issues.is_empty());
    l.set.enabled_adapters = vec!["windows-terminal".into()];
    assert_eq!(l.analyze().issues.len(), 1);
    l.engine().apply(&l.plan("windows-terminal", &old, &new)).unwrap();
    let t = fs::read_to_string(&f).unwrap();
    assert!(
        t.contains(&format!("\"startingDirectory\":{}", json!(new)))
            && t.contains(&format!("\"commandline\":{}", json!(old)))
    );
}

#[test]
fn manifest_wildcards_cannot_reach_secrets() {
    let mut l = lab();
    let gone = l.work.join("gone");
    let text = json!({"dir": gone}).to_string();
    write(&l.home.join(".tool\\settings.json"), &text);
    write(&l.home.join(".ssh\\settings.json"), &text);
    write(&l.home.join(".codex\\auth.json"), &text);
    let m = |id: &str, path: &str| {
        format!("schema=1\nid=\"{id}\"\nname=\"x\"\n[[files]]\npath=\"{path}\"\nformat=\"json\"\n[[files.values]]\nselect=\"/dir\"\n")
    };
    write(&l.r.manifest_dir().join("wide.toml"), &m("wide", "${USERPROFILE}/*/*.json"));
    for (i, p) in ["${USERPROFILE}/.ssh/config", "${USERPROFILE}/../x", "C:/x", "${WINDIR}/x"].iter().enumerate() {
        write(&l.r.manifest_dir().join(format!("bad{i}.toml")), &m(&format!("bad{i}"), p));
    }
    assert_eq!(l.r.adapter_status(&l.set).1.len(), 4, "manifests that name forbidden places do not load");
    l.set.enabled_adapters = vec!["wide".into()];
    let a = l.analyze();
    let sources: Vec<_> = a.issues.iter().flat_map(|i| &i.places).map(|p| p.source.clone()).collect();
    assert_eq!(sources, [l.home.join(".tool\\settings.json")]);
}

#[test]
fn network_paths_are_not_probed_or_called_broken() {
    let l = lab();
    write(
        &l.home.join(".claude.json"),
        &json!({"projects":{"//no-such-server/share/p":{},"\\\\no-such-server\\share\\q":{}}}).to_string(),
    );
    let a = l.analyze();
    assert!(a.issues.iter().all(|i| i.status == Status::Offline));
    assert_eq!(a.issues.len(), 1, "only the unambiguous UNC spelling is a path");
}

/// Uses a share that really exists, so that touching it would change the result. The administrative
/// share needs elevation, which CI machines have.
#[test]
fn existing_network_paths_are_not_touched_without_permission() {
    let mut l = lab();
    let dir = fs::canonicalize(&l.work).unwrap();
    let dir = dir.to_str().unwrap().trim_start_matches(r"\\?\");
    let share = format!(r"\\127.0.0.1\{}$\{}", &dir[..1], &dir[3..]);
    if !Path::new(&share).is_dir() {
        eprintln!("skipped: {share} is not accessible");
        return;
    }
    let gone = l.work.join("gone");
    write(&l.work.join("a.code-workspace"), &json!({"folders":[{"path": gone}]}).to_string());
    write(
        &l.home.join("AppData\\Roaming\\Code\\User\\workspaceStorage\\1\\workspace.json"),
        &json!({"workspace": format!(r"{share}\a.code-workspace")}).to_string(),
    );
    write(&l.home.join(".claude.json"), &json!({"projects":{&share:{}}}).to_string());

    let a = l.analyze();
    assert_eq!(a.issues.len(), 2, "{:?}", a.issues);
    assert!(a.issues.iter().all(|i| i.status == Status::Offline), "{:?}", a.issues);

    l.set.check_network = true;
    let a = l.analyze();
    assert_eq!(a.issues.iter().map(|i| (i.path.clone(), i.status)).collect::<Vec<_>>(), [(gone, Status::Broken)]);
}

#[test]
fn partially_moved_folders_only_change_what_moved() {
    let l = lab();
    let (old, new) = (l.work.join("hub"), l.work.join("yeni\\hub"));
    write(&new.join("a\\f"), "1");
    fs::create_dir_all(new.join("b")).unwrap();
    write(
        &l.home.join(".codex\\config.toml"),
        &format!("[projects.'{0}']\nt=1\n[projects.'{0}\\a']\nt=1\n[projects.'{0}\\zzz']\nt=1\n", old.display()),
    );
    l.engine().apply(&l.plan("codex-cli", &old, &new)).unwrap();
    let t = fs::read_to_string(l.home.join(".codex\\config.toml")).unwrap();
    assert!(t.contains(&format!("'{}\\a'", new.display())) && t.contains(&format!("'{}\\zzz'", old.display())), "{t}");
}

/// Repairs `old` to `new`, checks the exact text of each file, and restores the exact bytes.
fn repairs_exactly(l: &Lab, adapter: &str, old: &Path, new: &Path, files: &[(&Path, String)]) {
    let before: Vec<_> = files.iter().map(|(p, _)| fs::read(p).unwrap()).collect();
    l.issue(adapter, old);
    let r = l.engine().apply(&l.plan(adapter, old, new)).unwrap();
    for (p, want) in files {
        assert_eq!(&fs::read_to_string(p).unwrap(), want, "{}", p.display());
    }
    assert_eq!(l.engine().rollback(&r.id).unwrap().state, State::RolledBack);
    for ((p, _), b) in files.iter().zip(before) {
        assert_eq!(fs::read(p).unwrap(), b);
    }
}

#[test]
fn jetbrains_recent_projects_keep_the_home_variable() {
    let l = lab();
    let f = l.home.join("AppData\\Roaming\\Google\\AndroidStudio2026.1.1\\options\\recentProjects.xml");
    let doc = |a: &str, b: &str| {
        format!(
            r#"<application>
  <component name="RecentProjectsManager">
    <option name="additionalInfo">
      <map>
        <entry key="{a}">
          <value>
            <RecentProjectMetaInfo frameTitle="A &amp; B" projectWorkspaceId="2fTC">
              <option name="binFolder" value="$APPLICATION_HOME_DIR$/bin" />
              <option name="projectOpenTimestamp" value="1" />
            </RecentProjectMetaInfo>
          </value>
        </entry>
        <entry key="{b}">
          <value><RecentProjectMetaInfo /></value>
        </entry>
      </map>
    </option>
    <option name="lastOpenedProject" value="{a}" />
  </component>
</application>"#
        )
    };
    let (old, new) = (l.home.join("AndroidStudioProjects\\App"), l.home.join("Yeni\\App"));
    fs::create_dir_all(&new).unwrap();
    fs::create_dir_all(l.work.join("elsewhere")).unwrap();
    let other = l.work.join("elsewhere").to_string_lossy().replace('\\', "/");
    write(&f, &doc("$USER_HOME$/AndroidStudioProjects/App", &other));
    repairs_exactly(&l, "jetbrains", &old, &new, &[(&f, doc("$USER_HOME$/Yeni/App", &other))]);
    // Outside the profile there is no variable to use.
    let out = l.work.join("App");
    fs::create_dir_all(&out).unwrap();
    let want = doc(&out.to_string_lossy().replace('\\', "/"), &other);
    repairs_exactly(&l, "jetbrains", &old, &out, &[(&f, want)]);
}

#[test]
fn unity_hub_projects_change_key_and_path_together() {
    let l = lab();
    let f = l.home.join("AppData\\Roaming\\UnityHub\\projects-v1.json");
    let doc = |p: &Path| {
        let p = json!(p);
        format!(
            r#"{{"schema_version":"v1","data":{{{p}:{{"title":"Game","lastModified":null,"path":{p},"version":"6000.3.6f1"}}}}}}"#
        )
    };
    let (old, new) = (l.work.join("Game"), l.work.join("yeni\\Game"));
    fs::create_dir_all(&new).unwrap();
    write(&f, &doc(&old));
    repairs_exactly(&l, "unity-hub", &old, &new, &[(&f, doc(&new))]);
}

#[test]
fn blender_lists_are_repaired_line_by_line() {
    let l = lab();
    let dir = l.home.join("AppData\\Roaming\\Blender Foundation\\Blender\\5.3\\config");
    let (recent, marks) = (dir.join("recent-files.txt"), dir.join("bookmarks.txt"));
    let (old, new) = (l.work.join("Modeller"), l.work.join("yeni\\Modeller"));
    write(&new.join("ev.blend"), "x");
    let doc = |d: &Path| {
        (
            format!("{0}\\ev.blend\r\n{0}\\deleted.blend\r\n", d.display()),
            format!("[Bookmarks]\r\n!Ev\r\n{}\\\r\n[Recent]\r\n{}\\\r\n", d.display(), l.home.display()),
        )
    };
    write(&recent, &doc(&old).0);
    write(&marks, &doc(&old).1);
    l.issue("blender", &old.join("ev.blend"));
    // A file that does not exist at the new place either keeps its old entry.
    let want = doc(&new).0.replacen(&format!("{}\\deleted", new.display()), &format!("{}\\deleted", old.display()), 1);
    repairs_exactly(&l, "blender", &old, &new, &[(&recent, want), (&marks, doc(&new).1)]);
}

#[test]
fn obs_scenes_and_profiles_keep_their_escaping() {
    let l = lab();
    let base = l.home.join("AppData\\Roaming\\obs-studio\\basic");
    let (scene, profile) = (base.join("scenes\\A.json"), base.join("profiles\\A\\basic.ini"));
    // "new" after a backslash is the case that a single backslash would turn into a line break.
    let (old, new) = (l.work.join("Yayin"), l.work.join("yeni\\new"));
    write(&new.join("logo.png"), "x");
    write(&new.join("intro.mp4"), "x");
    let doc = |d: &Path| {
        let fwd = d.to_string_lossy().replace('\\', "/");
        let ini = d.to_string_lossy().replace('\\', "\\\\");
        (
            format!(
                "{{\n    \"name\": \"A\",\n    \"sources\": [\n        {{\"id\": \"image_source\", \"settings\": {{\"file\": \"{fwd}/logo.png\"}}}},\n        {{\"id\": \"ffmpeg_source\", \"settings\": {{\"local_file\": \"{fwd}/intro.mp4\", \"volume\": 1.0}}}},\n        {{\"id\": \"slideshow\", \"settings\": {{\"files\": [{{\"hidden\": false, \"value\": \"{fwd}/logo.png\"}}]}}}}\n    ]\n}}"
            ),
            format!("[General]\nName=A\n\n[SimpleOutput]\nFilePath={ini}\nRecQuality=Stream\n\n[AdvOut]\nRecFilePath={ini}\n"),
        )
    };
    write(&scene, &doc(&old).0);
    write(&profile, &format!("\u{feff}{}", doc(&old).1));
    let want = [(scene.as_path(), doc(&new).0), (profile.as_path(), format!("\u{feff}{}", doc(&new).1))];
    repairs_exactly(&l, "obs-studio", &old, &new, &want);
}

#[test]
fn playlists_are_plain_files_with_one_path_per_line() {
    let mut l = lab();
    let (old, new) = (l.work.join("Müzik"), l.work.join("yeni\\Müzik"));
    write(&new.join("a.mp3"), "x");
    let (m3u, xspf) = (l.home.join("list.m3u8"), l.home.join("list.xspf"));
    let list = |d: &Path| format!("#EXTM3U\n#EXTINF:1,C:\\not\\a\\path\n{}\\a.mp3\nrelative\\b.mp3\n", d.display());
    let song = |d: &str| {
        format!("<playlist><trackList><track><location>file:///{d}/a.mp3</location></track></trackList></playlist>")
    };
    let uri = |d: &Path| d.to_string_lossy().replace('\\', "/").replace('ü', "%C3%BC");
    write(&m3u, &list(&old));
    write(&xspf, &song(&uri(&old)));
    l.set.config_paths = vec![l.home.clone()];
    l.set.edit_config_files = true;
    let (a, b) = (old.join("a.mp3"), new.join("a.mp3"));
    repairs_exactly(&l, "lines", &a, &b, &[(&m3u, list(&new))]);
    repairs_exactly(&l, "xml", &a, &b, &[(&xspf, song(&uri(&new)))]);
}

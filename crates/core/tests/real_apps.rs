#![cfg(windows)]
//! Verifies repairs against the real Claude Code and Codex CLIs, using throw-away home folders and
//! synthetic sessions. No account, network access or user data is involved.
//!
//! Run with: cargo test -p pathrescue-core --test real_apps -- --ignored

use pathrescue_core::analysis::{Rescue, Selection};
use pathrescue_core::env::Env;
use pathrescue_core::repair::{Engine, Fix, State};
use pathrescue_core::{paths, settings::Settings};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn lab() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let base = paths::parse(t.path().canonicalize().unwrap().to_str().unwrap()).unwrap().path;
    let (home, old, new) = (base.join("home"), base.join("eski proje"), base.join("yeni proje"));
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&new).unwrap();
    (t, home, old, new)
}

fn encode(p: &Path) -> String {
    p.to_str().unwrap().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn repair(home: &Path, adapter: &str, old: &Path, new: &Path) -> (Engine, String) {
    let r = Rescue::new(Env::at(home));
    let sel = Selection { adapter: adapter.into(), fix: Fix { old: old.into(), new: new.into() } };
    let plan = r.plan(&Settings::default(), vec![sel]).unwrap().remove(0);
    let e = Engine::new(&r.data_dir).with_processes(Vec::new);
    // The CLI may take a moment to release its files after it was closed.
    let mut rec = e.apply(&plan);
    for _ in 0..50 {
        if !matches!(rec, Err(pathrescue_core::Error::InUse(_))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        rec = e.apply(&plan);
    }
    let rec = rec.unwrap();
    assert_eq!(rec.state, State::Committed);
    (e, rec.id)
}

#[test]
#[ignore = "needs the Claude Code CLI"]
fn claude_code_continues_a_repaired_session() {
    let (_t, home, old, new) = lab();
    let id = "11111111-2222-4333-8444-555555555555";
    let dir = home.join(".claude\\projects").join(encode(&old));
    fs::create_dir_all(&dir).unwrap();
    let rec = |uuid: &str, parent: Value, kind: &str, message: Value, ts: &str| {
        json!({"isSidechain":false,"userType":"external","entrypoint":"cli","cwd":old,"sessionId":id,"version":"2.1.358","gitBranch":"",
               "parentUuid":parent,"type":kind,"message":message,"uuid":uuid,"timestamp":ts}).to_string()
    };
    let (u, a) = ("a1111111-1111-4111-8111-111111111111", "a2222222-1111-4111-8111-111111111111");
    let text = [
        rec(u, Value::Null, "user", json!({"role":"user","content":"hello"}), "2026-12-01T00:00:00.000Z"),
        rec(a, json!(u), "assistant", json!({"id":"m","type":"message","role":"assistant","model":"x","content":[{"type":"text","text":"hi"}],"usage":{"input_tokens":1,"output_tokens":1}}), "2026-12-01T00:00:01.000Z"),
    ].join("\n") + "\n";
    fs::write(dir.join(format!("{id}.jsonl")), text).unwrap();
    // `--continue` picks the latest session of the current folder. The API address is unreachable on
    // purpose; the prompt is stored before the request, which shows which session was continued.
    let ask = |prompt: &str| {
        let o = Command::new("cmd")
            .args(["/c", "claude", "-p", "--max-turns", "1", "--continue", prompt])
            .current_dir(&new)
            .env_remove("CLAUDECODE")
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .env_remove("CLAUDE_CODE_OAUTH_TOKEN")
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("ANTHROPIC_API_KEY", "invalid")
            .env("ANTHROPIC_BASE_URL", "http://127.0.0.1:9")
            .env("CLAUDE_CODE_MAX_RETRIES", "0")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!o.stdout.is_empty());
        let mut found = vec![];
        for d in fs::read_dir(home.join(".claude\\projects")).unwrap().flatten() {
            for f in fs::read_dir(d.path()).unwrap().flatten().filter(|f| f.path().is_file()) {
                if fs::read_to_string(f.path()).unwrap().contains(prompt) {
                    found.push(f.path().file_stem().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        found
    };
    let before = ask("prompt-before");
    assert!(!before.contains(&id.to_string()), "Claude Code found the moved session by itself: {before:?}");
    // Remove what that attempt left behind, so that the repaired session is the only one.
    fs::remove_dir_all(home.join(".claude\\projects").join(encode(&new))).unwrap();
    let (e, txn) = repair(&home, "claude-code", &old, &new);
    assert_eq!(ask("prompt-after"), [id], "the old conversation must continue");
    // The session has grown since; undo keeps the new messages and restores the folder.
    assert_eq!(e.rollback(&txn).unwrap().state, State::RolledBack);
    let t = fs::read_to_string(dir.join(format!("{id}.jsonl"))).unwrap();
    assert!(t.contains("prompt-after"));
}

/// Asks `codex app-server` for the threads of a folder and for the folder a resumed thread uses.
fn codex(home: &Path, cwd: &Path, id: &str) -> (Vec<String>, String) {
    let mut p = Command::new("cmd")
        .args(["/c", "codex", "app-server"])
        .current_dir(cwd)
        .env("CODEX_HOME", home.join(".codex"))
        .env_remove("OPENAI_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = p.stdin.take().unwrap();
    let mut out = BufReader::new(p.stdout.take().unwrap()).lines();
    let mut call = |n: i32, method: &str, params: Value| -> Value {
        writeln!(input, "{}", json!({"id":n,"method":method,"params":params})).unwrap();
        loop {
            let v: Value = serde_json::from_str(&out.next().unwrap().unwrap()).unwrap();
            if v["id"] == json!(n) {
                if n == 0 {
                    writeln!(input, "{}", json!({"method":"initialized"})).unwrap();
                }
                return v["result"].clone();
            }
        }
    };
    call(0, "initialize", json!({"clientInfo":{"name":"pathrescue-test","version":"0"}}));
    let l = call(1, "thread/list", json!({"cwd":cwd}));
    let ids = l["data"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect();
    let r = call(2, "thread/resume", json!({"threadId":id}));
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &p.id().to_string()]).output();
    let _ = p.wait();
    std::thread::sleep(std::time::Duration::from_millis(300));
    (ids, r["cwd"].as_str().unwrap_or_default().to_string())
}

#[test]
#[ignore = "needs the Codex CLI"]
fn codex_lists_and_resumes_a_repaired_thread() {
    let (_t, home, old, new) = lab();
    let id = "01900000-0000-7000-8000-00000000000a";
    let ts = "2026-12-01T00:01:00.000Z";
    let dir = home.join(".codex\\sessions\\2026\\12\\01");
    fs::create_dir_all(&dir).unwrap();
    let text: String = [
        json!({"timestamp":ts,"type":"session_meta","payload":{"id":id,"timestamp":ts,"cwd":old,"originator":"codex_cli_rs","cli_version":"0.180.0","source":"cli","model_provider":"openai"}}),
        json!({"timestamp":ts,"type":"event_msg","payload":{"type":"user_message","message":"hello","images":[]}}),
        json!({"timestamp":ts,"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"hello"}]}}),
    ].iter().map(|v| v.to_string() + "\n").collect();
    fs::write(dir.join(format!("rollout-2026-12-01T00-01-00-{id}.jsonl")), text).unwrap();
    // The first start lets Codex build its own database from the log.
    let (ids, cwd) = codex(&home, &new, id);
    assert!(ids.is_empty());
    assert_eq!(paths::key(Path::new(&cwd)), paths::key(&old));
    let (e, txn) = repair(&home, "codex-cli", &old, &new);
    let (ids, cwd) = codex(&home, &new, id);
    assert_eq!(ids, [id]);
    assert_eq!(paths::key(Path::new(&cwd)), paths::key(&new));
    assert_eq!(e.rollback(&txn).unwrap().state, State::RolledBack);
    assert!(codex(&home, &new, id).0.is_empty());
}

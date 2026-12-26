/** A synthetic user profile in a temporary folder and the real application running against it. */
import { test as base, chromium, type Browser, type Page } from "@playwright/test";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
export const exe = process.env.PATHRESCUE_EXE ?? path.join(root, "target/debug/PathRescue.exe");

const write = (p: string, s: string) => { fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, s); };
const lines = (v: unknown[]) => v.map((x) => JSON.stringify(x) + "\n").join("");
const enc = (p: string) => p.replace(/[^A-Za-z0-9]/g, "-");
const freePort = () => new Promise<number>((ok) => {
  const s = net.createServer().listen(0, "127.0.0.1", () => { const { port } = s.address() as net.AddressInfo; s.close(() => ok(port)); });
});

export class Lab {
  readonly dir: string; readonly home: string; readonly work: string;
  page!: Page;
  private extra: ChildProcess[] = [];
  private child?: ChildProcess; private browser?: Browser;

  constructor(dir?: string) {
    this.dir = dir ?? fs.mkdtempSync(path.join(fs.realpathSync.native(os.tmpdir()), "pathrescue-e2e-"));
    this.home = path.join(this.dir, "home");
    this.work = path.join(this.dir, "Work");
    fs.mkdirSync(path.join(this.home, "Desktop"), { recursive: true });
    fs.mkdirSync(this.work, { recursive: true });
  }

  project(name: string) {
    const p = path.join(this.work, name);
    write(path.join(p, "src/main.rs"), `// ${name}`);
    write(path.join(p, "README.md"), `# ${name}`);
    write(path.join(p, "package.json"), JSON.stringify({ name }));
    return p;
  }
  claude(cwd: string, id: string) {
    const f = path.join(this.home, ".claude/projects", enc(cwd), `${id}.jsonl`);
    write(f, lines([{ type: "user", cwd, sessionId: id, message: { role: "user", content: `open ${cwd}` } }]));
    return f;
  }
  codex(cwds: string[]) {
    const home = path.join(this.home, ".codex");
    fs.mkdirSync(home, { recursive: true });
    const db = new DatabaseSync(path.join(home, "state_5.sqlite"));
    db.exec("CREATE TABLE threads(id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL, cwd TEXT NOT NULL, git_sha TEXT, git_origin_url TEXT); CREATE TABLE project_roots(project_id TEXT, position INTEGER, path TEXT, PRIMARY KEY(project_id,position));");
    cwds.forEach((cwd, i) => {
      const f = path.join(home, `sessions/2026/12/01/rollout-${i}.jsonl`);
      write(f, lines([{ type: "session_meta", payload: { id: `t${i}`, cwd } }, { type: "turn_context", payload: { cwd } }]));
      db.prepare("INSERT INTO threads VALUES(?,?,?,NULL,NULL)").run(`t${i}`, f, cwd);
    });
    db.close();
  }
  codexCwd(i: number) {
    const db = new DatabaseSync(path.join(this.home, ".codex/state_5.sqlite"));
    try { return (db.prepare("SELECT cwd FROM threads WHERE id=?").get(`t${i}`) as { cwd: string }).cwd; } finally { db.close(); }
  }
  shortcut(name: string, target: string) {
    // Values travel through the environment, so no quoting is involved.
    execFileSync("powershell", ["-NoProfile", "-Command", "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:L);$s.TargetPath=$env:T;$s.WorkingDirectory=Split-Path $env:T;$s.Save()"],
      { env: { ...process.env, L: path.join(this.home, "Desktop", `${name}.lnk`), T: target } });
  }
  move(from: string, to: string) { fs.mkdirSync(path.dirname(to), { recursive: true }); fs.renameSync(from, to); }

  async start(env: Record<string, string> = {}) {
    const port = await freePort();
    this.child = spawn(exe, [], {
      env: { ...process.env, PATHRESCUE_HOME: this.home, PATHRESCUE_TEST_PROCESSES: "", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --lang=en-US`, ...env },
      stdio: "inherit",
    });
    const until = Date.now() + 30_000;
    for (;;) {
      try { this.browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`); if (this.browser.contexts()[0]?.pages()[0]) break; } catch { /* not listening yet */ }
      if (Date.now() > until) throw new Error("the application did not start");
      await new Promise((r) => setTimeout(r, 100));
    }
    this.page = this.browser.contexts()[0].pages()[0];
    await this.page.waitForSelector("nav", { timeout: 20_000 });
    return this.page;
  }
  /** Starts the application without waiting for a window. */
  launch(args: string[], env: Record<string, string> = {}) {
    const child = spawn(exe, args, { env: { ...process.env, PATHRESCUE_HOME: this.home, PATHRESCUE_TEST_PROCESSES: "", ...env }, stdio: ["ignore", "ignore", "pipe"] });
    this.extra.push(child);
    return child;
  }
  background() {
    const child = this.launch(["--background"]);
    const r = { child, output: "", exit: new Promise<number | null>((ok) => child.once("exit", ok)) };
    child.stderr!.on("data", (d) => { r.output += d; });
    return r;
  }
  private db<T>(f: (db: DatabaseSync) => T) {
    const db = new DatabaseSync(path.join(this.home, "AppData/Local/PathRescue Data/pathrescue.db"), { timeout: 5000 });
    try { return f(db); } finally { db.close(); }
  }
  stored(key: string): unknown {
    const row = this.db((db) => db.prepare("SELECT value FROM settings WHERE key=?").get(key)) as { value: string } | undefined;
    return row && JSON.parse(row.value);
  }
  store(key: string, value: unknown) {
    this.db((db) => db.prepare("UPDATE settings SET value=? WHERE key=?").run(JSON.stringify(value), key));
  }
  async settings(patch: Record<string, unknown>) {
    await this.page.evaluate(async (p) => {
      const { invoke } = (window as unknown as { __TAURI_INTERNALS__: { invoke: <T>(c: string, a?: unknown) => Promise<T> } }).__TAURI_INTERNALS__;
      const s = await invoke<{ settings: object }>("status");
      await invoke("save_settings", { settings: { ...s.settings, ...p } });
    }, patch);
    await this.page.reload();
    await this.page.waitForSelector("nav");
  }
  get pid() { return this.child!.pid!; }
  get running() { return !!this.child && this.child.exitCode === null && this.child.signalCode === null; }
  async exited() {
    const until = Date.now() + 10_000;
    while (this.running && Date.now() < until) await new Promise((r) => setTimeout(r, 50));
    return !this.running;
  }
  async stop() {
    for (const c of this.extra) if (c.exitCode === null) c.kill();
    await this.browser?.close().catch(() => {});
    if (this.running) { this.child!.kill(); await this.exited(); }
  }
  async destroy() {
    await this.stop();
    // WebView2 child processes release their files a moment after the window is gone.
    for (let i = 0; ; i++) {
      try { return fs.rmSync(this.dir, { recursive: true, force: true }); } catch (e) { if (i === 60) throw e; }
      await new Promise((r) => setTimeout(r, 250));
    }
  }
}

export const test = base.extend<{ lab: Lab }>({
  // eslint-disable-next-line no-empty-pattern
  lab: async ({}, use) => { const l = new Lab(); await use(l); await l.destroy(); },
});
export { expect } from "@playwright/test";
export const read = (p: string) => fs.readFileSync(p, "utf8");
export const exists = fs.existsSync;
export const encodeClaude = enc;

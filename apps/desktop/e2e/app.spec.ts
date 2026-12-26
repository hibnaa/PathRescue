import type { Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { encodeClaude, exists, expect, Lab, read, test } from "./lab";

const axe = read(createRequire(import.meta.url).resolve("axe-core/axe.min.js"));
const nav = (p: Page, name: string) => p.getByRole("navigation").getByRole("button", { name });
const scan = async (p: Page) => {
  await nav(p, "Scan").click();
  await p.getByRole("button", { name: "Start scan" }).click();
  await expect(p.getByText("Scan finished")).toBeVisible({ timeout: 30_000 });
};
const option = (p: Page, name: string | RegExp) => p.getByRole("listbox", { name: "Broken links" }).getByRole("option", { name });

/** Moves a project after it was indexed, so the move is provable by file id. */
async function movedProject(lab: Lab) {
  const old = lab.project("Weather App");
  const log = lab.claude(old, "s1");
  lab.codex([old]);
  const page = await lab.start();
  await lab.settings({ roots: [lab.work], language: "en" });
  await scan(page);
  const now = path.join(lab.work, "Archive", "Weather App");
  lab.move(old, now);
  await scan(page);
  return { page, old, now, log, newLog: path.join(lab.home, ".claude/projects", encodeClaude(now), "s1.jsonl") };
}

test("finds, previews, repairs and restores a moved project", async ({ lab }) => {
  const { page, old, now, log, newLog } = await movedProject(lab);
  const before = read(log);
  await nav(page, "Broken links").click();
  await expect(page.getByRole("listbox", { name: "Broken links" }).getByRole("option")).toHaveCount(2);
  await option(page, /Claude Code/).click();
  await expect(page.getByText("PathRescue recorded this move").first()).toBeVisible();
  await page.getByRole("button", { name: "Approve this location" }).click();
  await expect(page.getByText("2 approved")).toBeVisible();
  await page.getByRole("button", { name: "Preview repair" }).click();
  await expect(page.getByRole("heading", { name: "Repair preview" })).toBeVisible();
  expect(read(log), "a preview changes nothing").toBe(before);

  await page.getByRole("button", { name: "Repair selected" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  expect(read(log)).toBe(before);
  await page.getByRole("button", { name: "Repair selected" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Repair", exact: true }).click();
  await expect(page.getByText("Claude Code: repaired")).toBeVisible();
  await expect(page.getByText("Codex CLI: repaired")).toBeVisible();
  expect(exists(log)).toBe(false);
  expect(JSON.parse(read(newLog)).cwd).toBe(now);
  expect(JSON.parse(read(newLog)).message.content).toBe(`open ${old}`);
  expect(lab.codexCwd(0)).toBe(now);

  await nav(page, "Repairs & backups").click();
  await expect(page.getByRole("checkbox")).toHaveCount(2);
  for (const b of await page.getByRole("checkbox").all()) await b.check();
  await page.getByRole("button", { name: "Restore selected (2)" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByText("Restored", { exact: true })).toHaveCount(2);
  expect(read(log)).toBe(before);
  expect(lab.codexCwd(0)).toBe(old);
  // Results from before the restore must not claim that everything is fine.
  await nav(page, "Overview").click();
  await expect(page.getByRole("heading", { name: "Ready to check" })).toBeVisible();
});

test("asks to close a running application and repairs nothing", async ({ lab }) => {
  const old = lab.project("App");
  const log = lab.claude(old, "s1");
  const page = await lab.start({ PATHRESCUE_TEST_PROCESSES: "claude.exe" });
  await lab.settings({ roots: [lab.work], language: "en" });
  await scan(page);
  lab.move(old, path.join(lab.work, "Moved", "App"));
  await scan(page);
  await nav(page, "Broken links").click();
  await page.getByRole("button", { name: /Approve all verified/ }).click();
  await page.getByRole("button", { name: "Preview repair" }).click();
  await expect(page.getByText(/Close claude.exe first/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Repair selected" })).toBeDisabled();
  expect(exists(log)).toBe(true);
});

test("a repair interrupted by a crash is offered for restoring after restart", async ({ lab }) => {
  const old = lab.project("App");
  const log = lab.claude(old, "s1");
  const before = read(log);
  const page = await lab.start({ PATHRESCUE_TEST_CRASH: "after_replace" });
  await lab.settings({ roots: [lab.work], language: "en" });
  await scan(page);
  lab.move(old, path.join(lab.work, "Moved", "App"));
  await scan(page);
  await nav(page, "Broken links").click();
  await page.getByRole("button", { name: /Approve all verified/ }).click();
  await page.getByRole("button", { name: "Preview repair" }).click();
  await page.getByRole("button", { name: "Repair selected" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Repair", exact: true }).click().catch(() => {});
  expect(await lab.exited(), "the process aborts in the middle of the repair").toBe(true);
  await lab.stop();
  const again = await lab.start();
  await expect(again.getByText("A repair was interrupted")).toBeVisible();
  await again.getByRole("button", { name: "Restore original files" }).click();
  await expect(again.getByText("A repair was interrupted")).toBeHidden();
  expect(read(log)).toBe(before);
});

test("ambiguous matches need a choice; manual locations are checked", async ({ lab }) => {
  const old = path.join(lab.work, "Site");
  lab.claude(old, "s1");
  for (const d of ["Copy A", "Copy B"]) fs.mkdirSync(path.join(lab.work, d, "Site"), { recursive: true });
  const page = await lab.start();
  await lab.settings({ roots: [lab.work], language: "en" });
  await scan(page);
  await nav(page, "Broken links").click();
  await expect(page.getByRole("button", { name: /Approve all verified/ })).toHaveCount(0);
  await option(page, /Site/).click();
  await expect(page.getByText("almost equally likely")).toBeVisible();
  const approve = page.getByRole("button", { name: "Approve this location" });
  await expect(approve).toBeDisabled();
  await page.getByRole("radio", { name: "Choose another location" }).check();
  const box = page.getByLabel("New location", { exact: true });
  await box.fill(path.join(lab.work, "nowhere"));
  await expect(page.getByText("This path does not exist.")).toBeVisible();
  await expect(approve).toBeDisabled();
  await box.fill(path.join(lab.work, "Copy B", "Site"));
  await expect(approve).toBeEnabled();
  await approve.click();
  await expect(page.getByText("1 approved")).toBeVisible();
});

test("keyboard, Turkish, theme and settings persist", async ({ lab }) => {
  for (let i = 0; i < 40; i++) lab.claude(path.join(lab.work, `gone-${String(i).padStart(2, "0")}`), `s${i}`);
  const page = await lab.start();
  await lab.settings({ roots: [lab.work], language: "en" });
  await scan(page);
  await page.keyboard.press("Control+3");
  await page.getByRole("listbox", { name: "Broken links" }).focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("End");
  await expect(page.locator('[aria-selected="true"]')).toHaveAttribute("aria-posinset", "40");
  await page.getByLabel("Search paths").fill("gone-07");
  await expect(page.getByRole("listbox", { name: "Broken links" }).getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Control+8");
  await page.getByLabel("Language").selectOption("tr");
  await expect(page.getByRole("heading", { name: "Ayarlar", level: 1 })).toBeVisible();
  await page.getByLabel("Tema").selectOption("dark");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await page.reload();
  await expect(page.getByRole("navigation").getByRole("button", { name: "Taşıma geçmişi" })).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("lang", "tr");
});

test("following moves notices a rename without a manual scan", async ({ lab }) => {
  const old = lab.project("Live");
  lab.claude(old, "s1");
  const page = await lab.start();
  await lab.settings({ roots: [lab.work], language: "en", watch: true, watch_interval_secs: 5 });
  await scan(page);
  lab.move(old, path.join(lab.work, "Renamed"));
  await expect(nav(page, "Broken links").locator(".badge")).toHaveText("1", { timeout: 30_000 });
  await nav(page, "Move history").click();
  await expect(page.getByText("By change journal").or(page.getByText("By file id")).first()).toBeVisible();
});

test("every section passes accessibility checks in both themes and a narrow window", async ({ lab }) => {
  test.setTimeout(120_000);
  const { page } = await movedProject(lab);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const run = async (where: string) => {
    await page.evaluate(axe);
    const v = await page.evaluate(async () => {
      const r = await (window as unknown as { axe: { run: (o: unknown) => Promise<{ violations: { id: string; nodes: { html: string; failureSummary: string }[] }[] }> } }).axe
        .run({ runOnly: ["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa", "best-practice"] });
      return r.violations.map((x) => `${x.id}: ${x.nodes.slice(0, 2).map((n) => `${n.html} ${n.failureSummary}`).join(" | ")}`);
    });
    expect.soft(v, where).toEqual([]);
  };
  for (const theme of ["light", "dark"]) {
    await lab.settings({ theme });
    for (let i = 1; i <= 9; i++) {
      await page.keyboard.press(`Control+${i}`);
      if (i === 3) { await option(page, /Claude Code/).click(); await page.getByRole("button", { name: "Approve this location" }).click(); }
      if (i === 4) { await page.keyboard.press("Control+3"); await page.getByRole("button", { name: "Preview repair" }).click(); await page.getByRole("button", { name: "Repair selected" }).waitFor(); }
      await page.waitForTimeout(250);
      await run(`${theme} section ${i}`);
    }
  }
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", { width: 620, height: 460, deviceScaleFactor: 1, mobile: false });
  for (let i = 1; i <= 9; i++) {
    await page.keyboard.press(`Control+${i}`);
    await page.waitForTimeout(100);
    const over = await page.evaluate(() => { const m = document.getElementById("content")!; return m.scrollWidth - m.clientWidth; });
    expect.soft(over, `section ${i} scrolls sideways`).toBeLessThanOrEqual(0);
  }
  expect(errors).toEqual([]);
});

test("follows moves in the background without a window and stops when switched off", async ({ lab }) => {
  const old = lab.project("App");
  lab.claude(old, "s1");
  const page = await lab.start();
  await lab.settings({ roots: [lab.work], language: "en", watch: true, background: true, watch_interval_secs: 5 });
  await scan(page);
  await lab.stop();
  const bg = lab.background();
  await expect.poll(() => lab.stored("last_check")).toMatchObject({ broken: 0 });
  lab.move(old, path.join(lab.work, "Moved", "App"));
  await expect.poll(() => lab.stored("last_check"), { timeout: 25_000 }).toMatchObject({ broken: 1 });
  await expect.poll(() => bg.output).toContain("notification shown: true, 1 broken link");
  expect(bg.child.exitCode).toBeNull();
  // A second one has nothing to do.
  expect(await lab.background().exit).toBe(0);
  lab.store("settings", { ...(lab.stored("settings") as object), background: false });
  expect(await bg.exit).toBe(0);
});

test("says why it cannot start instead of closing silently", async ({ lab }) => {
  // A missing web view, without the window that Edge itself opens for an unusable data folder.
  const child = lab.launch([], { WEBVIEW2_BROWSER_EXECUTABLE_FOLDER: path.join(lab.dir, "missing") });
  const title = () => execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${child.pid}).MainWindowTitle`], { encoding: "utf8" });
  await expect.poll(title, { timeout: 25_000 }).toMatch(/could not start|a.*lamad/);
  child.kill();
});

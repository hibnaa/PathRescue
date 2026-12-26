/** Regenerates the pictures in docs/images from the running application and synthetic data. */
import fs from "node:fs";
import path from "node:path";
import { expect, Lab, test as base } from "./lab";

const DIR = "C:\\Users\\Public\\Demo"; // a neutral path, so no user name appears in the pictures
const out = path.resolve(import.meta.dirname, "../../../docs/images");
base.skip(!process.env.SCREENSHOTS, "only on request");

base("screenshots", async ({}) => {
  base.setTimeout(120_000);
  if (fs.existsSync(DIR)) throw new Error(`${DIR} already exists`);
  const lab = new Lab(DIR);
  try {
    const names = ["weather-station", "Invoice Tool", "game-jam-2026", "Photo Sorter", "thesis"];
    const projects = names.map((n) => lab.project(n));
    projects.forEach((p, i) => { for (let k = 0; k <= i % 3; k++) lab.claude(p, `s${i}-${k}`); });
    lab.codex(projects.slice(1));
    lab.claude(path.join(lab.work, "old-experiment"), "gone");
    fs.mkdirSync(path.join(lab.work, "Tools")); fs.copyFileSync("C:\\Windows\\System32\\where.exe", path.join(lab.work, "Tools", "render.exe"));
    lab.shortcut("Render", path.join(lab.work, "Tools", "render.exe"));
    const page = await lab.start();
    await lab.settings({ roots: [lab.work], language: "en", theme: "light" });
    const check = async () => {
      await page.keyboard.press("Control+2");
      await page.getByRole("button", { name: "Start scan" }).click();
      await expect(page.getByText("Scan finished")).toBeVisible();
      await page.getByRole("status").getByRole("button").click();
    };
    await check();
    lab.move(projects[0], path.join(lab.work, "2026", "weather-station"));
    lab.move(projects[1], path.join(lab.work, "Clients", "Invoice Tool"));
    lab.move(projects[3], path.join(lab.work, "Photo Sorter v2"));
    lab.move(path.join(lab.work, "Tools"), path.join(lab.work, "Apps", "Tools"));
    lab.project("Backup\\thesis"); lab.move(projects[4], path.join(lab.work, "University", "thesis"));
    await check();
    const cdp = await page.context().newCDPSession(page);
    const size = (width: number, height: number) => cdp.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1.5, mobile: false });
    const shot = async (name: string) => { await page.mouse.move(0, 0); await page.waitForTimeout(250); await page.screenshot({ path: path.join(out, `${name}.png`) }); };
    fs.mkdirSync(out, { recursive: true });
    await size(1180, 760);
    await page.keyboard.press("Control+1"); await shot("overview");
    await page.keyboard.press("Control+2"); await shot("scan");
    await page.keyboard.press("Control+3");
    await page.getByRole("option", { name: /weather-station/ }).click(); await shot("broken-links");
    await lab.settings({ theme: "dark", language: "tr" });
    await size(640, 560);
    await page.keyboard.press("Control+3"); await shot("narrow-dark-tr");
    await size(1180, 760);
    await page.keyboard.press("Control+1"); await shot("overview-dark-tr");
    await lab.settings({ theme: "light", language: "en" });
    await size(1180, 760);
    await page.keyboard.press("Control+3");
    await page.getByRole("button", { name: /Approve all verified/ }).click();
    await page.getByRole("button", { name: "Preview repair" }).click();
    await page.getByRole("button", { name: "Repair selected" }).waitFor(); await shot("preview");
    await page.getByRole("button", { name: "Repair selected" }).click(); await shot("confirm");
    await page.getByRole("dialog").getByRole("button", { name: "Repair", exact: true }).click();
    await page.getByText("Codex CLI: repaired").waitFor(); await shot("repaired");
    for (const [i, n] of [[5, "repairs"], [6, "moves"], [7, "applications"], [8, "settings"], [9, "diagnostics"]] as const) { await page.keyboard.press(`Control+${i}`); await shot(n); }
  } finally { await lab.destroy(); }
});

/** Measures the released application: `node e2e/measure.ts <PathRescue.exe>`. Prints JSON. */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

process.env.PATHRESCUE_EXE = path.resolve(process.argv[2]);
const { Lab } = await import("./lab.ts");
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const median = (v: number[]) => v.toSorted((a, b) => a - b)[v.length >> 1];

/** CPU seconds and private memory of the application and its WebView2 processes. */
function usage(pid: number) {
  const script = `$all=Get-CimInstance Win32_Process|Select ProcessId,ParentProcessId,KernelModeTime,UserModeTime,PrivatePageCount,WorkingSetSize,Name
$ids=@(${pid});do{$n=$ids.Count;$ids+=@($all|?{$ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId}|%{$_.ProcessId})}while($ids.Count -gt $n)
$all|?{$ids -contains $_.ProcessId}|ConvertTo-Json -Compress`;
  const rows = JSON.parse(execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" }));
  const sum = (f: (r: Record<string, number>) => number) => [rows].flat().reduce((s, r) => s + f(r), 0);
  const own = [rows].flat().filter((r) => r.Name === "PathRescue.exe");
  return {
    cpu: sum((r) => r.KernelModeTime + r.UserModeTime) / 1e7,
    own_cpu: own.reduce((s, r) => s + r.KernelModeTime + r.UserModeTime, 0) / 1e7,
    private_mb: Math.round(sum((r) => r.PrivatePageCount) / 1048576),
    own_private_mb: Math.round(own.reduce((s, r) => s + r.PrivatePageCount, 0) / 1048576),
  };
}

async function launch(lab: InstanceType<typeof Lab>) {
  const t = Date.now();
  const page = await lab.start();
  // The moment the first content was painted, by the page's own clock.
  const painted = await page.evaluate(() => new Promise<number>((ok) => {
    new PerformanceObserver((l) => {
      const e = l.getEntriesByName("first-contentful-paint")[0];
      if (e) ok(performance.timeOrigin + e.startTime);
    }).observe({ type: "paint", buffered: true });
  }));
  return painted - t;
}

/** Several consecutive windows, because WebView2 does background work of its own now and then. */
async function idle(pid: number, windows: number, seconds: number) {
  const all: number[] = [], own: number[] = [];
  let a = usage(pid), t = Date.now();
  for (let i = 0; i < windows; i++) {
    await sleep(seconds * 1000);
    const b = usage(pid), now = Date.now(), k = 100 / ((now - t) / 1000);
    all.push(+((b.cpu - a.cpu) * k).toFixed(2));
    own.push(+((b.own_cpu - a.own_cpu) * k).toFixed(2));
    [a, t] = [b, now];
  }
  return { cpu_percent_of_one_core: all, of_which_pathrescue_process: own, private_mb: a.private_mb, own_private_mb: a.own_private_mb };
}

const lab = new Lab();
try {
  for (let d = 0; d < 500; d++) {
    const dir = path.join(lab.work, `p${d % 25}`, `d${d}`);
    fs.mkdirSync(dir, { recursive: true });
    for (let f = 0; f < 20; f++) fs.writeFileSync(path.join(dir, `f${f}.txt`), "x");
  }
  const first = await launch(lab);
  await lab.settings({ roots: [lab.work], language: "en" });
  await lab.stop();
  const again: number[] = [];
  for (let i = 0; i < 5; i++) { again.push(await launch(lab)); await lab.stop(); }
  const page = await lab.start();
  await page.getByRole("button", { name: "Check now" }).click();
  await page.getByText("Scan finished").waitFor();
  await sleep(15000);
  const off = await idle(lab.pid, 5, 6);
  await lab.settings({ watch: true, watch_interval_secs: 5 });
  await sleep(4000);
  const on = await idle(lab.pid, 5, 6);
  console.log(JSON.stringify({ first_start_new_profile_ms: Math.round(first), repeated_start_ms: again.map(Math.round), repeated_start_median_ms: Math.round(median(again)), idle_not_following: off, idle_following_every_5_s: on }, null, 2));
} finally { await lab.destroy(); }
process.exit(0);

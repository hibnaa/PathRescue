import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import App from "../src/App";
import type { Status } from "../src/api";

afterEach(async () => {
  cleanup();
  await new Promise((r) => setTimeout(r)); // listeners are removed asynchronously
  clearMocks();
});

const status: Status = {
  version: "0", running: false, paused: false, has_analysis: false, last_check: null, interrupted: [], volumes: [], can_run_in_background: true,
  index: { roots: [], entries: 0, moves: 0, db_bytes: 0 },
  settings: { theme: "system", language: "en", roots: [], excludes: [], disabled_adapters: [], enabled_adapters: [], shortcut_dirs: [], config_paths: [], edit_config_files: false, watch: false, watch_interval_secs: 15, background: false, check_network: false },
};

const mock = (f: Parameters<typeof mockIPC>[0]) => {
  mockIPC(f, { shouldMockEvents: true });
  // Not provided by the official mock.
  Object.assign(window, { __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} } });
};

it("is silent when idle", async () => {
  const calls: string[] = [];
  mock((cmd) => {
    calls.push(cmd);
    return cmd === "status" ? structuredClone(status) : cmd === "adapters" ? { adapters: [], problems: [] } : null;
  });
  render(<App />);
  await screen.findByRole("heading", { name: "Choose where your files live" });
  await new Promise((r) => setTimeout(r, 150));
  const settled = calls.length;
  await new Promise((r) => setTimeout(r, 300));
  expect(calls.length).toBe(settled);
  expect(calls.filter((c) => c === "status").length).toBeLessThan(5);
});

it("explains why it could not start", async () => {
  mock(() => { throw { code: "db", message: "database disk image is malformed" }; });
  render(<App />);
  expect((await screen.findByRole("alert")).textContent).toContain("malformed");
});

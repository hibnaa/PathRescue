import { defineConfig } from "@playwright/test";

// The tests drive the real application window, so there is no browser project and no web server.
export default defineConfig({
  testDir: "e2e",
  timeout: 60_000,
  workers: process.env.CI ? 2 : 4,
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
});

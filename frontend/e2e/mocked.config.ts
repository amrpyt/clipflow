import { defineConfig, devices } from "@playwright/test";
import { resolve } from "node:path";

// Isolated Vite development preview; every /api request is stubbed by the test.
// Never starts ClipFlow or proxies requests to a live backend. No dist rebuild.
export default defineConfig({
  testDir: ".",
  testMatch: "**/*.mock.e2e.ts",
  timeout: 45_000,
  expect: { timeout: 10_000 },
  workers: 1,
  retries: 0,
  reporter: [["list"]],
  outputDir: resolve(import.meta.dirname, "../../staging/qa-mocked-playwright"),
  use: {
    ...devices["Desktop Chrome"],
    channel: "chrome",
    baseURL: "http://127.0.0.1:5299",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  webServer: {
    command: "bun run dev -- --host 127.0.0.1 --port 5299 --strictPort",
    url: "http://127.0.0.1:5299",
    cwd: "..",
    reuseExistingServer: false,
    timeout: 30_000,
  },
});

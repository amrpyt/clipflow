import { defineConfig, devices } from "@playwright/test";
import { existsSync, mkdirSync, realpathSync } from "node:fs";
import { dirname, join, resolve, relative, isAbsolute } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const executable = process.env.CLIPFLOW_E2E_EXE || join(root, "staging", "clipflow.exe");
if (!existsSync(executable)) throw new Error(`Staged test binary is missing: ${executable}`);
const stage = realpathSync(join(root, "staging"));
const relativeExe = relative(stage, realpathSync(executable));
if (!relativeExe || relativeExe.startsWith("..") || isAbsolute(relativeExe)) {
  throw new Error("Browser tests require an executable inside staging.");
}

// A distinct port and app-data directory guarantee that the live portable
// installation, its database, and its media output are never touched.
const port = Number(process.env.CLIPFLOW_E2E_PORT || "3899");
if (port === 3845 || port < 1024 || port > 65535) {
  throw new Error("Use an isolated port other than the live ClipFlow port (3845).");
}
const qaRoot = process.env.CLIPFLOW_E2E_ROOT || join(root, "staging", `qa-frontend-e2e-${process.pid}`);
const relativeQa = relative(stage, resolve(qaRoot));
if (!relativeQa || relativeQa.startsWith("..") || isAbsolute(relativeQa)) {
  throw new Error("Browser tests require an isolated directory inside staging.");
}
mkdirSync(qaRoot, { recursive: true });
const realQa = relative(stage, realpathSync(qaRoot));
if (!realQa || realQa.startsWith("..") || isAbsolute(realQa)) throw new Error("Unsafe QA directory.");
process.env.CLIPFLOW_E2E_ROOT = qaRoot;

export default defineConfig({
  testDir: ".",
  // Real-backend stage must never include API-mocked browser tests.
  testMatch: ["**/local-smoke.e2e.ts", "**/public-video.real.e2e.ts"],
  timeout: 180_000,
  expect: { timeout: 20_000 },
  workers: 1,
  retries: 0,
  reporter: [["list"]],
  outputDir: join(qaRoot, "playwright-artifacts"),
  use: {
    ...devices["Desktop Chrome"],
    channel: "chrome",
    headless: true,
    baseURL: `http://127.0.0.1:${port}`,
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  webServer: {
    command: `"${executable}"`,
    url: `http://127.0.0.1:${port}/api/health`,
    reuseExistingServer: false,
    timeout: 120_000,
    env: {
      ...process.env,
      CLIPFLOW_PORT: String(port),
      CLIPFLOW_NO_OPEN: "1",
      LOCALAPPDATA: qaRoot,
    },
  },
});

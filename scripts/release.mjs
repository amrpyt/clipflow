import { execFileSync } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

process.chdir(fileURLToPath(new URL("../", import.meta.url)));
const repo = "amrpyt/clipflow";
const version = process.argv[2];
const valid = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
assert(process.platform === "win32" && valid.test(version), "Run on Windows: node scripts/release.mjs X.Y.Z [notes.md]");
assert(!process.env.CLIPFLOW_GOOGLE_CLIENT_SECRET, "Do not bundle a Google client secret in a public release");
const tag = "v" + version;
const out = resolve("staging", "release-" + tag);
const exe = join(out, "ClipFlow.exe");
const notes = process.argv[3] && readFileSync(process.argv[3], "utf8");
const run = (cmd, args, cwd = ".", env = {}) =>
  execFileSync(cmd, args, { cwd, env: { ...process.env, ...env }, stdio: "inherit", windowsHide: true });
const query = (cmd, ...args) => execFileSync(cmd, args, { encoding: "utf8", windowsHide: true }).trim();
const git = (...args) => query("git", ...args);
const sha = path => createHash("sha256").update(readFileSync(path)).digest("hex");

assert.equal(git("branch", "--show-current"), "main");
assert.equal(git("remote", "get-url", "--push", "origin"), "https://github.com/" + repo + ".git");
assert.equal(git("status", "--porcelain", "--untracked-files=no"), "", "Commit tracked changes first");
assert.equal(git("ls-files", "--others", "--exclude-standard", "backend", "frontend", "scripts", "installer"), "", "Untracked source files");
run("git", ["fetch", "origin", "--tags"]);
run("git", ["merge-base", "--is-ancestor", "origin/main", "HEAD"]);
assert.equal(git("tag", "--list", tag), "", "Tag already exists");
const latest = query("gh", "release", "view", "-R", repo, "--json", "tagName", "--jq", ".tagName").replace(/^v/, "");
assert(valid.test(latest) && version.localeCompare(latest, "en", { numeric: true }) > 0, "Choose a newer version");

const files = ["backend/Cargo.toml", "backend/Cargo.lock", "installer/ClipFlow.iss"];
const old = readFileSync(files[0], "utf8").match(/^version = "([^"]+)"/m)[1];
assert(valid.test(old) && version.localeCompare(old, "en", { numeric: true }) >= 0);
if (old !== version) {
  for (const file of files) {
    const text = readFileSync(file, "utf8");
    const updated = file.endsWith(".iss")
      ? text.replace(/(#define AppVersion ")[^"]+"/, '$1' + version + '"')
      : text.replace(/(name = "clipflow"\r?\nversion = ")[^"]+"/, '$1' + version + '"');
    assert.notEqual(text, updated, "Failed to update version in " + file);
    writeFileSync(file, updated);
  }
}
run("bun", ["run", "build"], "frontend");
run("bun", ["test", "./src"], "frontend");
run("cargo", ["build", "--locked", "--release"], "backend");
mkdirSync(out, { recursive: true });
copyFileSync("backend/target/release/clipflow.exe", exe);
const digest = sha(exe);
const url = "https://github.com/" + repo + "/releases/download/" + tag + "/ClipFlow.exe";

// Never pass private key material in command arguments, environment variables or files.
function signRelease() {
  const script = [
    '$ErrorActionPreference="Stop"',
    'Add-Type -AssemblyName System.Security',
    '$path=Join-Path $env:LOCALAPPDATA "ClipFlowPublisher/release.dpapi"',
    '$key=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($path),$null,"CurrentUser")',
    '[Console]::OpenStandardOutput().Write($key,0,$key.Length)',
  ].join("; ");
  const der = execFileSync(join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe"),
    ["-NoProfile", "-NonInteractive", "-Command", script], { windowsHide: true });
  const key = createPrivateKey({ key: der, type: "pkcs8", format: "der" });
  der.fill(0);
  const x = createPublicKey(key).export({ format: "jwk" }).x;
  assert.equal(Buffer.from(x, "base64url").toString("hex"), readFileSync("backend/release-public-key.hex", "utf8").trim());
  const message = [Buffer.from("ClipFlow release signature v1\0")];
  for (const data of [Buffer.from(version), Buffer.from(url), Buffer.from(digest, "hex")]) {
    const length = Buffer.alloc(8);
    length.writeBigUInt64BE(BigInt(data.length));
    message.push(length, data);
  }
  return sign(null, Buffer.concat(message), key);
}
writeFileSync(exe + ".sig", signRelease());
writeFileSync(exe + ".sha256", digest + "  ClipFlow.exe\n");
run("cargo", ["test", "--locked", "--", "--include-ignored", "--skip", "live_hook", "--test-threads=2"], "backend", {
  CLIPFLOW_VERIFY_RELEASE_DIR: out, CLIPFLOW_TEST_FFMPEG: resolve("staging/tools/ffmpeg.exe"),
});
run("bun", ["run", "test:e2e", "local-smoke"], "frontend", {
  CLIPFLOW_E2E_EXE: exe, CLIPFLOW_E2E_PORT: "39828", CLIPFLOW_E2E_ROOT: join(out, "smoke-" + process.pid),
  Path: resolve("staging/tools") + ";" + process.env.Path,
});

assert.equal(sha(exe), digest);
const toolsDir = resolve("staging", "tools");
const requiredBundledTools = [
  "ffmpeg.exe",
  "ffprobe.exe",
  "yt-dlp.exe",
  "_internal",
  "deno.exe",
  "MicrosoftEdgeWebview2Setup.exe",
];
for (const tool of requiredBundledTools) {
  assert(existsSync(join(toolsDir, tool)), `Missing required bundled tool: ${join(toolsDir, tool)}`);
}
const isccCandidates = [
  process.env.ISCC_PATH || "",
  join(process.env.LOCALAPPDATA || "", "Programs", "Inno Setup 6", "ISCC.exe"),
  "C:\\Program Files (x86)\\Inno Setup 6\\ISCC.exe",
  "C:\\Program Files\\Inno Setup 6\\ISCC.exe",
].filter(Boolean);
const iscc = isccCandidates.find(p => existsSync(p));
assert(iscc, "Inno Setup 6 (ISCC.exe) is required to build ClipFlow-Setup.exe");
run(iscc, [
  "/Q",
  "/DAppVersion=" + version,
  "/DSourceExe=" + exe,
  "/DToolsDir=" + toolsDir,
  "/DOutputDir=" + out,
  resolve("installer", "ClipFlow.iss"),
]);
const setupExe = join(out, "ClipFlow-Setup-" + tag + ".exe");
assert(existsSync(setupExe), "Expected installer output " + setupExe);
const setupDigest = sha(setupExe);
writeFileSync(setupExe + ".sha256", setupDigest + "  ClipFlow-Setup-" + tag + ".exe\n");

assert.equal(git("diff", "--name-only", "HEAD", "--", ".", ...files.map(f => ":(exclude)" + f)), "");
if (old !== version) run("git", ["commit", "-m", "Release ClipFlow " + version, "--", ...files]);
run("git", ["tag", "-a", tag, "-m", "ClipFlow " + version]);
run("git", ["push", "--atomic", "origin", "main", "refs/tags/" + tag]);
const assets = [exe, exe + ".sig", exe + ".sha256", setupExe, setupExe + ".sha256"];
run("gh", ["release", "create", tag, "-R", repo, "--verify-tag", "--latest", "--title", "ClipFlow " + tag,
  ...(notes ? ["--notes", notes] : ["--generate-notes"]), ...assets]);
const release = JSON.parse(query("gh", "api", "repos/" + repo + "/releases/latest"));
assert.equal(release.tag_name, tag);
for (const path of assets) {
  const name = path.split(/[\\/]/).pop();
  const asset = release.assets.find(a => a.name === name);
  assert.equal(asset?.digest, "sha256:" + sha(path));
}
console.log("Verified", release.html_url);

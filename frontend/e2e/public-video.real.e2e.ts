import { expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const qaRoot = process.env.CLIPFLOW_E2E_ROOT;
const publicVideo = "https://www.youtube.com/watch?v=aqz-KE-bpKQ"; // Big Buck Bunny, public test media

/**
 * OPT-IN ONLY: real public YouTube analysis and short render, on the isolated
 * staged ClipFlow binary. Never connects an account or calls publish endpoints.
 * Run with CLIPFLOW_E2E_PUBLIC_VIDEO=1 and CLIPFLOW_E2E_EXE=<fresh staged exe>.
 */
test("PUBLIC opt-in real YouTube analysis, 0..2.75s logo 50% render and preview, no publish", async ({ page, request }, info) => {
  test.skip(process.env.CLIPFLOW_E2E_PUBLIC_VIDEO !== "1", "Real YouTube traffic requires explicit opt-in.");
  test.setTimeout(360_000);
  if (!qaRoot) throw new Error("Must run through the isolated real E2E configuration.");

  // Hard guard: a test environment with saved real accounts must NEVER enqueue.
  const accountsRes = await request.get("/api/accounts");
  expect(accountsRes.ok()).toBeTruthy();
  expect(await accountsRes.json()).toEqual([]);

  mkdirSync(qaRoot, { recursive: true });
  const ffmpeg = join(root, "staging", "tools", "ffmpeg.exe");
  if (!existsSync(ffmpeg)) throw new Error(`Bundled FFmpeg is missing: ${ffmpeg}`);
  const logoFile = join(qaRoot, "public-smoke-logo.png");
  execFileSync(ffmpeg, [
    "-hide_banner", "-loglevel", "error", "-y",
    "-f", "lavfi", "-i", "color=c=yellow:s=128x128",
    "-frames:v", "1", "-update", "1", logoFile,
  ], { timeout: 20_000, windowsHide: true });

  const settings = await (await request.get("/api/settings")).json();
  const outputDir = join(qaRoot, "public-video-output");
  mkdirSync(outputDir, { recursive: true });
  const saveSettings = await request.put("/api/settings", {
    data: { ...settings, outputDir, googleClientSecret: "" },
  });
  expect(saveSettings.ok()).toBeTruthy();

  const pageErrors: string[] = [];
  const submitted: any[] = [];
  page.on("pageerror", (error) => pageErrors.push(error.message));
  page.on("request", (req) => {
    if (new URL(req.url()).pathname === "/api/jobs/bulk" && req.method() === "POST") {
      submitted.push(req.postDataJSON());
    }
  });
  await page.goto("/");

  // User flow: upload a real valid PNG, apply 50% and save a composition.
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  await page.getByTestId("quick-new-template-btn").click();
  await page.getByTestId("template-name-input").fill("قالب اختبار عام بدون نشر");
  await page.getByTestId("upload-logo-input").setInputFiles(logoFile);
  await expect(page.getByTestId("opacity-input")).toBeVisible();
  await page.getByTestId("opacity-preset-50").click();
  await expect(page.getByTestId("opacity-input")).toHaveValue("50");
  await page.getByTestId("inspector-tab-captions").click();
  await page.getByTestId("captions-enabled-toggle").check();
  await page.getByTestId("caption-srt-file").setInputFiles({
    name: "public-video-captions.srt",
    mimeType: "application/x-subrip",
    buffer: Buffer.from(
      "1\n00:00:00,500 --> 00:00:01,200\nمرحباً بكم في الفيديو\n\n2\n00:00:01,500 --> 00:00:02,400\nهذا اختبار ترجمة فعلية\n",
      "utf8",
    ),
  });
  await expect(page.getByTestId("caption-cue-0")).toBeVisible();
  await expect(page.getByTestId("caption-cue-text-0")).toHaveValue("مرحباً بكم في الفيديو");
  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/تم حفظ النسخة بنجاح/)).toBeVisible();
  const docs = await (await request.get("/api/compositions")).json();
  const saved = docs.find((doc: any) => doc.name === "قالب اختبار عام بدون نشر");
  expect(saved?.templateId).toBeTruthy();
  expect(saved.layers.find((layer: any) => layer.kind === "image")?.opacity).toBe(0.5);
  expect(saved.captions.enabled).toBe(true);
  expect(saved.captions.cues).toEqual([
    { startUs: 500_000, endUs: 1_200_000, text: "مرحباً بكم في الفيديو" },
    { startUs: 1_500_000, endUs: 2_400_000, text: "هذا اختبار ترجمة فعلية" },
  ]);
  await page.screenshot({ path: info.outputPath("public-video-logo-saved.png"), fullPage: true });

  // User flow: actual public video analysis; no API interception, no credentials.
  await page.getByTestId("back-to-studio-btn").click();
  await page.getByTestId("row-url-0").fill(publicVideo);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("interactive-timeline")).toBeVisible({ timeout: 120_000 });
  await page.getByTestId("row-from-0").fill("00:00");
  await page.getByTestId("row-to-0").fill("00:02.75");
  await page.getByTestId("row-template-0").click();
  await page.getByRole("option", { name: new RegExp(saved.name) }).first().click();
  // Validate raw clip duration separately from intentional silence removal.
  await page.getByTestId("silence-mode-select").click();
  await page.getByRole("option", { name: /بدون قص/ }).first().click();
  await expect(page.getByTestId("auto-publish-toggle")).not.toBeChecked();
  await page.getByTestId("row-title-0").fill("Public video isolated 2.75 sec QA");
  await page.screenshot({ path: info.outputPath("public-video-analysis.png"), fullPage: true });
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => submitted.length, { timeout: 30_000 }).toBe(1);
  expect(submitted[0].clips).toHaveLength(1);
  expect(submitted[0].silenceOverride.enabled).toBe(false);
  expect(submitted[0].clips[0]).toMatchObject({
    url: publicVideo, startSec: 0, endSec: 2.75,
    templateId: saved.templateId, autoPublish: null, targetAccountId: null,
  });

  await expect.poll(async () => {
    const response = await request.get("/api/jobs");
    const jobs = await response.json();
    const job = jobs.find((j: any) => j.title === "Public video isolated 2.75 sec QA");
    if (job?.stage === "failed") throw new Error(`Public video processing failed: ${job.error}`);
    return job?.stage;
  }, { timeout: 270_000, intervals: [1000, 2000, 4000, 6000] }).toBe("ready");
  const jobs = await (await request.get("/api/jobs")).json();
  const job = jobs.find((j: any) => j.title === "Public video isolated 2.75 sec QA");
  expect(job?.id).toBeTruthy();
  const ffprobe = join(root, "staging", "tools", "ffprobe.exe");
  const duration = Number(execFileSync(ffprobe, ["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1", job.outputFilePath], { encoding: "utf8", timeout: 20_000 }).trim());
  expect(Math.abs(duration - 2.75)).toBeLessThanOrEqual(0.05);
  console.log(`Public URL actual exported duration: ${duration.toFixed(6)}s`);
  await page.getByRole("button", { name: /المهام والنشر/ }).click();
  await expect(page.getByRole("heading", { name: "Public video isolated 2.75 sec QA", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "معاينة الفيديو" }).click();
  await expect(page.locator("video")).toBeVisible();
  expect((await request.get(`/api/jobs/${job.id}/video`)).status()).toBe(200);
  await page.screenshot({ path: info.outputPath("public-video-render-preview.png"), fullPage: true });
  await page.keyboard.press("Escape");
  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "حذف", exact: true }).click();
  await expect.poll(async () => {
    const remaining = await (await request.get("/api/jobs")).json();
    return remaining.some((j: any) => j.id === job.id);
  }).toBe(false);
  expect(pageErrors).toEqual([]);
});

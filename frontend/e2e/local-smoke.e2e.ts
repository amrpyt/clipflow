import { expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const qaRoot = process.env.CLIPFLOW_E2E_ROOT;
if (!qaRoot) throw new Error("This test requires the isolated Playwright configuration.");
const sample = join(qaRoot, "synthetic-source.mp4");

test("unsaved editor draft survives tab navigation; isolated local job renders, previews and deletes safely", async ({ page, request }) => {
  mkdirSync(qaRoot, { recursive: true });
  const ffmpeg = join(root, "staging", "tools", "ffmpeg.exe");
  if (!existsSync(ffmpeg)) throw new Error(`Bundled FFmpeg is missing: ${ffmpeg}`);
  execFileSync(ffmpeg, [
    "-hide_banner", "-loglevel", "error", "-y",
    "-f", "lavfi", "-i", "color=c=0x203050:s=320x180:r=24",
    "-f", "lavfi", "-i", "sine=frequency=500:sample_rate=48000",
    "-t", "5", "-c:v", "mpeg4", "-q:v", "4", "-c:a", "aac",
    "-pix_fmt", "yuv420p", sample,
  ], { timeout: 30_000, windowsHide: true });

  const pageErrors: string[] = [];
  page.on("pageerror", (error) => pageErrors.push(error.message));
  await page.goto("/");
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  const name = page.getByTestId("template-name-input");
  await name.fill("مسودة اختبار التصفح الآمن");
  await page.getByRole("button", { name: "الكليبس" }).click();
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  await expect(name).toHaveValue("مسودة اختبار التصفح الآمن");
  await page.reload();
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  await expect(page.getByText("توجد مسودة محفوظة تلقائياً لهذا القالب. هل تريد استعادتها؟")).toBeVisible();
  await page.getByRole("button", { name: "استعادة" }).click();
  await expect(name).toHaveValue("مسودة اختبار التصفح الآمن");
  await page.screenshot({ path: join(qaRoot, "draft-restored.png"), fullPage: true });
  const logo = join(qaRoot, "synthetic-logo.png");
  execFileSync(ffmpeg, ["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=yellow:s=64x64", "-frames:v", "1", "-update", "1", logo], { timeout: 20_000, windowsHide: true });
  await page.getByTestId("upload-logo-input").setInputFiles(logo);
  await page.getByTestId("opacity-preset-50").click();
  await expect(page.getByTestId("opacity-input")).toHaveValue("50");
  await page.getByTestId("inspector-tab-captions").click();
  await page.getByTestId("captions-enabled-toggle").check();
  await page.getByTestId("caption-srt-file").setInputFiles({
    name: "synthetic.srt", mimeType: "application/x-subrip",
    buffer: Buffer.from("1\n00:00:00,500 --> 00:00:01,500\nمرحبا بالعالم\n", "utf8"),
  });
  await expect(page.getByTestId("caption-cue-text-0")).toHaveValue("مرحبا بالعالم");
  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/تم حفظ النسخة بنجاح/)).toBeVisible();
  const docs = await (await request.get("/api/compositions")).json();
  const saved = docs.find((doc: any) => doc.name === "مسودة اختبار التصفح الآمن");
  expect(saved?.templateId).toBeTruthy();
  expect(saved.layers.find((layer: any) => layer.kind === "image")?.opacity).toBe(0.5);
  expect(saved.captions.cues).toEqual([{ startUs: 500000, endUs: 1500000, text: "مرحبا بالعالم" }]);
  await page.reload();
  await page.getByRole("button", { name: "شكل الفيديو" }).click();
  await expect(name).toHaveValue("مسودة اختبار التصفح الآمن");
  await page.getByTestId("inspector-tab-captions").click();
  await expect(page.getByTestId("caption-cue-text-0")).toHaveValue("مرحبا بالعالم");

  const settingsResponse = await request.get("/api/settings");
  expect(settingsResponse.ok()).toBeTruthy();
  const settings = await settingsResponse.json();
  const outputDir = join(qaRoot, "rendered-output");
  mkdirSync(outputDir, { recursive: true });
  const settingsSave = await request.put("/api/settings", {
    data: { ...settings, outputDir, googleClientSecret: "" },
  });
  expect(settingsSave.ok()).toBeTruthy();
  const bulkData = {
      clips: [{
        url: "",
        localSourcePath: sample,
        templateId: saved.templateId,
        forceNeutral: false,
        targetAccountId: null,
        hookIntro: null,
        autoPublish: null,
        title: "اختبار الفيديو المحلي",
        startSec: 0,
        endSec: 0,
      }],
      quality: "mp4480",
      templateId: null,
      requestId: `qa-${randomUUID()}`,
      silenceOverride: {
        enabled: false, thresholdDb: -32, marginBefore: 0.15,
        marginAfter: 0.15, minCut: 0.25, minClip: 0.2,
      },
  };
  const enqueue = await request.post("/api/jobs/bulk", { data: bulkData });
  if (!enqueue.ok()) throw new Error(`Synthetic enqueue failed: ${enqueue.status()} ${await enqueue.text()}`);
  const created = await enqueue.json();
  expect(created).toHaveLength(1);
  const id = created[0].id as string;
  const replay = await request.post("/api/jobs/bulk", { data: bulkData });
  expect(replay.ok()).toBeTruthy();
  expect((await replay.json())[0].id).toBe(id);

  await page.getByRole("button", { name: /المهام والنشر/ }).click();
  await expect(page.getByText("اختبار الفيديو المحلي")).toBeVisible();
  await expect.poll(async () => {
    const jobs = await (await request.get("/api/jobs")).json();
    return jobs.find((job: { id: string }) => job.id === id)?.stage;
  }, { timeout: 150_000 }).toBe("ready");
  const job = (await (await request.get("/api/jobs")).json()).find((j: any) => j.id === id);
  // Verify the actual encoded file from the browser-authored composition, not
  // just the stored JSON or an editor screenshot. Dark fixture + yellow logo
  // cannot produce white glyph pixels on their own.
  function whitePixels(at: number) {
    const raw = execFileSync(ffmpeg, ["-v", "error", "-i", job.outputFilePath, "-ss", String(at), "-frames:v", "1", "-vf", "scale=640:360", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"], { timeout: 20_000, windowsHide: true, maxBuffer: 8 * 1024 * 1024 });
    expect(raw.length).toBe(640 * 360 * 3);
    let white = 0;
    for (let i = 0; i < raw.length; i += 3) if (raw[i] > 190 && raw[i+1] > 190 && raw[i+2] > 190) white++;
    return white;
  }
  const glyphs = [whitePixels(0.2), whitePixels(0.8), whitePixels(2.0)];
  console.log("browser-authored caption white-pixel counts before/during/after", glyphs);
  expect(glyphs[1]).toBeGreaterThan(Math.max(glyphs[0], glyphs[2]) + 50);

  await page.getByRole("button", { name: "معاينة الفيديو" }).click();
  await expect(page.locator("video")).toBeVisible();
  await page.screenshot({ path: join(qaRoot, "render-preview.png"), fullPage: true });
  const videoResponse = await request.get(`/api/jobs/${id}/video`);
  expect(videoResponse.status()).toBe(200);
  await page.keyboard.press("Escape");
  expect(await (await request.get("/api/accounts")).json()).toEqual([]);
  await page.getByRole("button", { name: "انشر على يوتيوب" }).click();
  await expect(page.getByRole("dialog", { name: "النشر على قناتك" })).toBeVisible();
  await expect(page.getByRole("button", { name: "تسجيل الدخول بحساب جوجل" })).toBeVisible();
  await page.keyboard.press("Escape");

  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "حذف", exact: true }).click();
  await expect.poll(async () => {
    const jobs = await (await request.get("/api/jobs")).json();
    return jobs.some((job: { id: string }) => job.id === id);
  }).toBe(false);
  expect(existsSync(sample)).toBe(true);
  expect(pageErrors).toEqual([]);
});

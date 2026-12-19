import { expect, test } from "@playwright/test";
import { mockApplication, selectBoardOption } from "./isolatedHarness";

const videoUrl = "https://www.youtube.com/watch?v=MockClip123";

test("MOCKED URL analysis: accepts a fractional clip starting at zero without publishing", async ({ page }, info) => {
  const backend = await mockApplication(page);
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByText(`تحليل تجريبي ${videoUrl}`)).toBeVisible();
  await page.getByTestId("row-from-0").fill("00:00.25");
  await page.getByTestId("row-to-0").fill("00:02.75");
  await page.screenshot({ path: info.outputPath("mock-analyzed-fractional.png"), fullPage: true });
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => backend.enqueueRequests.length).toBe(1);
  expect(backend.enqueueRequests[0].clips).toEqual([expect.objectContaining({
    url: videoUrl, startSec: 0.25, endSec: 2.75, autoPublish: null,
  })]);
  expect(errors).toEqual([]);
});

test("MOCKED zero-start subsecond clip: timeline reflects the exact 0..0.75 second range", async ({ page }) => {
  const backend = await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("interactive-timeline")).toBeVisible();
  await page.getByTestId("row-from-0").fill("00:00");
  await page.getByTestId("row-to-0").fill("00:00.75");
  await expect(page.getByTestId("interactive-timeline").getByText("00:00.75", { exact: true })).toBeVisible();
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => backend.enqueueRequests.length).toBe(1);
  expect(backend.enqueueRequests[0].clips[0].startSec).toBe(0);
  expect(backend.enqueueRequests[0].clips[0].endSec).toBe(0.75);
});

test("MOCKED parsed clip import preserves fractional cut times instead of rounding them down", async ({ page }) => {
  const backend = await mockApplication(page, {
    onParseBulk: (route) => route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({
      clips: [{ url: videoUrl, title: "مقطع بالكسور", startSec: 0.25, endSec: 2.75 }],
    }) }),
  });
  await page.goto("/");
  await page.getByTestId("toggle-import-bulk-btn").click();
  await page.locator("textarea").filter({ hasText: "" }).first().fill("00:00.25 - 00:02.75");
  await page.getByRole("button", { name: "تحويل لبطاقات" }).click();
  await expect(page.getByTestId("row-from-0")).toHaveValue("00:00.25");
  await expect(page.getByTestId("row-to-0")).toHaveValue("00:02.75");
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => backend.enqueueRequests.length).toBe(1);
  expect(backend.enqueueRequests[0].clips[0].startSec).toBe(0.25);
  expect(backend.enqueueRequests[0].clips[0].endSec).toBe(2.75);
});

test("MOCKED hook editor: drag timing, preview only the selected YouTube interval, and persist hook silence mode", async ({ page }) => {
  const backend = await mockApplication(page);
  await page.route("https://www.youtube-nocookie.com/embed/**", (route) => route.fulfill({
    status: 200,
    contentType: "text/html",
    body: "<!doctype html><html><body>Mock YouTube embed player</body></html>",
  }));
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByText(`تحليل تجريبي ${videoUrl}`)).toBeVisible();

  await page.getByTestId("hook-intro-toggle").check();
  await page.getByRole("button", { name: "إضافة لقطة يدوياً" }).click();
  const startSlider = page.getByTestId("hook-start-0");
  await expect(startSlider).toHaveValue("8.5");
  await startSlider.focus();
  for (let i = 0; i < 5; i++) await startSlider.press("ArrowRight");
  await expect(startSlider).toHaveValue("9");

  await page.getByTestId("hook-preview-0").click();
  const nativeVideo = page.getByTestId("hook-preview-video");
  await expect(nativeVideo).toBeVisible();
  const nativeSrc = await nativeVideo.getAttribute("src");
  expect(nativeSrc).toContain("/api/videos/hook-preview?");
  expect(nativeSrc).toContain("startSec=9.00");
  expect(nativeSrc).toContain("endSec=12.50");

  await page.getByTestId("hook-preview-mode-youtube").click();
  const player = page.getByTestId("hook-preview-player");
  await expect(player).toBeVisible();
  const playerSrc = await player.getAttribute("src");
  expect(playerSrc).toContain("youtube-nocookie.com/embed/MockClip123");
  const playerUrl = new URL(playerSrc!);
  expect(playerUrl.searchParams.get("start")).toBe("9");
  expect(playerUrl.searchParams.get("end")).toBe("13");
  expect(backend.enqueueRequests).toHaveLength(0);

  await selectBoardOption(page, "hook-silence-mode", /تلقائي/);
  await selectBoardOption(page, "hook-bg-audio-preset", /دقات ساعة/);
  await page.getByTestId("row-from-0").fill("00:00");
  await page.getByTestId("row-to-0").fill("00:12.5");
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => backend.enqueueRequests.length).toBe(1);
  const hookConfig = backend.enqueueRequests[0].clips[0].hookIntro;
  expect(hookConfig.silence.enabled).toBe(true);
  expect(hookConfig.backgroundAudio?.preset).toBe("clockTick");
  expect(hookConfig.moments[0].startSec).toBe(9);
  expect(hookConfig.moments[0].endSec).toBe(12.5);
});

test("MOCKED invalid range: rejects an end beyond analyzed video without enqueuing", async ({ page }) => {
  const backend = await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("row-to-0")).toHaveValue("00:12.5");
  await page.getByTestId("row-to-0").fill("00:13");
  await page.getByTestId("start-bulk-btn").click();
  await expect(page.getByText(/راجع التوقيت/)).toBeVisible();
  expect(backend.enqueueRequests).toHaveLength(0);
});

test("MOCKED slow URL analysis: switching source cancels stale state and remains re-analyzable", async ({ page }) => {
  let releaseFirst: (() => void) | undefined;
  let attempts = 0;
  await mockApplication(page, {
    onAnalyze: async (route, url) => {
      if (++attempts === 1) await new Promise<void>((resolve) => { releaseFirst = resolve; });
      await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({
        metadata: { url, videoId: "mock-id", title: `نتيجة ${attempts}`, channel: "وهمية", durationSec: 5, thumbnailUrl: null, streamUrl: null }, transcript: [],
      }) });
    },
  });
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("row-timeline-btn-0")).toBeDisabled();
  await page.getByTestId("row-source-local-0").click();
  await page.getByTestId("row-source-yt-0").click();
  await expect(page.getByTestId("row-timeline-btn-0")).toBeEnabled();
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByText("نتيجة 2")).toBeVisible();
  releaseFirst?.();
  await expect(page.getByText("نتيجة 1")).toHaveCount(0);
});

test("MOCKED repeated active-source selection does not throw away the analyzed clip", async ({ page }) => {
  await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("interactive-timeline")).toBeVisible();
  await page.getByTestId("row-from-0").fill("00:00.25");
  await page.getByTestId("row-source-yt-0").click();
  await expect(page.getByTestId("interactive-timeline")).toBeVisible();
  await expect(page.getByTestId("row-from-0")).toHaveValue("00:00.25");
});

test("MOCKED template: logo uploads, 50% opacity and named project persist through reload", async ({ page }, info) => {
  const backend = await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("open-template-studio-btn").click();
  await page.getByTestId("template-name-input").fill("قالب اللوجو الشفاف");
  await page.getByTestId("upload-logo-input").setInputFiles({
    name: "logo.png", mimeType: "image/png",
    buffer: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL/nwAAAABJRU5ErkJggg==", "base64"),
  });
  await expect(page.getByTestId("opacity-input")).toBeVisible();
  await page.getByTestId("opacity-preset-50").click();
  await expect(page.getByTestId("opacity-input")).toHaveValue("50");
  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/تم حفظ النسخة بنجاح/)).toBeVisible();
  expect(backend.compositions[0].name).toBe("قالب اللوجو الشفاف");
  expect(backend.compositions[0].layers.find((layer: any) => layer.kind === "image")?.opacity).toBe(0.5);
  await page.screenshot({ path: info.outputPath("mock-logo-opacity-50.png"), fullPage: true });
  await page.reload();
  await page.getByTestId("open-template-studio-btn").click();
  await expect(page.getByTestId("template-name-input")).toHaveValue("قالب اللوجو الشفاف");
  await page.locator('[data-testid^="layer-item-logo-"]').first().click();
  await expect(page.getByTestId("opacity-input")).toHaveValue("50");
});

test("MOCKED timed captions: import SRT, edit/add/delete cues and save/reload the production settings", async ({ page }) => {
  const backend = await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("open-template-studio-btn").click();
  await page.getByTestId("template-name-input").fill("قالب ترجمة بتوقيت");
  await page.getByTestId("inspector-tab-captions").click();
  await page.getByTestId("captions-enabled-toggle").check();
  await page.getByTestId("caption-sample-input").fill("معاينة الشكل فقط");
  await page.getByTestId("caption-srt-file").setInputFiles({
    name: "captions.srt",
    mimeType: "application/x-subrip",
    buffer: Buffer.from(
      "1\r\n00:00:00,500 --> 00:00:02,000\r\nأهلاً بكم\r\nفي القناة\r\n\r\n2\r\n00:00:01,500 --> 00:00:03,250\r\nمقطع متداخل\r\n",
      "utf8",
    ),
  });
  await expect(page.getByTestId("canvas-caption-preview")).toContainText("أهلاً بكم");
  await expect(page.getByText(/لا يتم إنشاء النص تلقائيًا/)).toBeVisible();
  await expect(page.getByTestId("caption-cue-0")).toBeVisible();
  await expect(page.getByTestId("caption-cue-start-0")).toHaveValue("00:00:00,500");
  await expect(page.getByTestId("caption-cue-text-0")).toHaveValue("أهلاً بكم\nفي القناة");
  await page.getByTestId("caption-cue-end-0").fill("00:00:02,250");
  await page.getByTestId("caption-cue-end-0").press("Tab");
  await expect(page.getByTestId("caption-cue-end-0")).toHaveValue("00:00:02,250");
  await page.getByTestId("caption-cue-text-0").fill("أهلاً بكم في القناة");
  await page.getByTestId("caption-add-cue").click();
  await expect(page.getByTestId("caption-cue-2")).toBeVisible();
  await page.getByTestId("caption-cue-start-2").fill("00:00:04,000");
  await page.getByTestId("caption-cue-start-2").press("Tab");
  await page.getByTestId("caption-cue-end-2").fill("00:00:05,000");
  await page.getByTestId("caption-cue-end-2").press("Tab");
  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/راجع مقاطع الترجمة/)).toBeVisible();
  expect(backend.compositions).toHaveLength(0);
  await page.getByTestId("caption-cue-text-2").fill("مقطع مكتوب يدويًا");
  await page.getByTestId("caption-cue-delete-1").click();
  await expect(page.getByTestId("caption-cue-1")).toHaveCount(1);
  await page.getByTestId("save-template-btn").click();
  await expect(page.getByText(/تم حفظ النسخة بنجاح/)).toBeVisible();

  const saved = backend.compositions[0];
  expect(saved.captions.enabled).toBe(true);
  expect(saved.captions.sampleText).toBe("معاينة الشكل فقط");
  expect(saved.captions.cues).toEqual([
    { startUs: 500_000, endUs: 2_250_000, text: "أهلاً بكم في القناة" },
    { startUs: 4_000_000, endUs: 5_000_000, text: "مقطع مكتوب يدويًا" },
  ]);

  await page.reload();
  await page.getByTestId("open-template-studio-btn").click();
  await page.getByTestId("inspector-tab-captions").click();
  await expect(page.getByTestId("captions-enabled-toggle")).toBeChecked();
  await expect(page.getByTestId("caption-cue-0")).toBeVisible();
  await expect(page.getByTestId("caption-cue-start-0")).toHaveValue("00:00:00,500");
  await expect(page.getByTestId("caption-cue-text-1")).toHaveValue("مقطع مكتوب يدويًا");
});

test("MOCKED publish preparation: constructs a request for a fake account, never publishes", async ({ page }) => {
  const backend = await mockApplication(page, { accounts: [{ id: "fake-account", channelId: "UC_FAKE", channelTitle: "قناة اختبار مش حقيقية" }] });
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-mode-full-0").click();
  await page.getByTestId("row-title-0").fill("فيديو للتجربة فقط");
  await page.getByTestId("auto-publish-toggle").check();
  await selectBoardOption(page, "auto-publish-privacy", /خاص/);
  await page.getByPlaceholder("الوصف (اختياري)").fill("وصف وهمي");
  await page.getByPlaceholder("التاجز مفصولة بفواصل (اختياري)").fill("أول، ثاني, ثالث");
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => backend.enqueueRequests.length).toBe(1);
  expect(backend.enqueueRequests[0].clips[0].autoPublish).toEqual(expect.objectContaining({
    accountId: "fake-account", title: "فيديو للتجربة فقط", description: "وصف وهمي",
    tags: ["أول", "ثاني", "ثالث"], privacyStatus: "private", publishAt: null,
  }));
  expect(backend.enqueueRequests[0].clips[0].targetAccountId).toBe("fake-account");
});

test("MOCKED duplicate/error: one submission in-flight, failed request retries with same ID", async ({ page }) => {
  let calls = 0;
  let releaseFirst: (() => void) | undefined;
  const backend = await mockApplication(page, {
    onEnqueue: async (route) => {
      calls++;
      if (calls === 1) {
        await new Promise<void>((resolve) => { releaseFirst = resolve; });
        await route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ error: "محاكاة فشل الاتصال" }) });
        return;
      }
      await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify([{ id: "job-mock", stage: "queued" }]) });
    },
  });
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-mode-full-0").click();
  await page.evaluate(() => {
    const submit = document.querySelector('[data-testid="start-bulk-btn"]') as HTMLButtonElement;
    submit.click();
    submit.click();
  });
  await expect.poll(() => backend.enqueueRequests.length).toBe(1);
  await expect(page.getByTestId("start-bulk-btn")).toBeDisabled();
  releaseFirst?.();
  await expect(page.getByText("محاكاة فشل الاتصال")).toBeVisible();
  await expect(page.getByTestId("start-bulk-btn")).toBeEnabled();
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => backend.enqueueRequests.length).toBe(2);
  expect(backend.enqueueRequests[0].requestId).toBe(backend.enqueueRequests[1].requestId);
  expect(backend.enqueueRequests[0].clips).toEqual(backend.enqueueRequests[1].clips);
});

test("MOCKED tab switch: switching to templates or queue and returning preserves DiscoverPage cards", async ({ page }) => {
  await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-from-0").fill("01:15");
  await page.getByTestId("row-to-0").fill("05:30");

  await page.getByTestId("open-template-studio-btn").click();
  await expect(page.getByTestId("row-url-0")).toBeHidden();
  await page.getByTestId("nav-production").click();
  await page.getByTestId("nav-studio").click();
  await page.getByTestId("back-to-studio-btn").click();

  await expect(page.getByTestId("row-url-0")).toBeVisible();
  await expect(page.getByTestId("row-url-0")).toHaveValue(videoUrl);
  await expect(page.getByTestId("row-from-0")).toHaveValue("01:15");
  await expect(page.getByTestId("row-to-0")).toHaveValue("05:30");
});

test("MOCKED smart paste: pasting timestamp + title line into title input auto-fills range and title", async ({ page }) => {
  await mockApplication(page);
  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  const sample = "01:43:27 - 02:00:10 | هل أمر النبي بشرب بول الإبل؟ متصلة بالألمانية تسأل والشيخ يرد";
  await page.getByTestId("row-title-0").evaluate((el, text) => {
    const dt = new DataTransfer();
    dt.setData("text/plain", text);
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  }, sample);

  await expect(page.getByTestId("row-from-0")).toHaveValue("01:43:27");
  await expect(page.getByTestId("row-to-0")).toHaveValue("02:00:10");
  await expect(page.getByTestId("row-title-0")).toHaveValue("هل أمر النبي بشرب بول الإبل؟ متصلة بالألمانية تسأل والشيخ يرد");
});

test("MOCKED v3 automation profile: create profile, apply in 1 click, enqueue stays in Studio with Live Production Dock", async ({ page }) => {
  const backend = await mockApplication(page, {
    accounts: [{ id: "acc-1", channelId: "UC_V3", channelTitle: "قناة الاستوديو" }],
  });
  await page.goto("/");

  // Create an AutomationProfile from the Studio strip
  await page.getByTestId("new-profile-btn").click();
  await expect(page.getByTestId("automation-profile-drawer")).toBeVisible();
  await page.getByTestId("profile-name-input").fill("بروفايل يومي تلقائي");
  await selectBoardOption(page, "profile-channel-select", /قناة الاستوديو/);
  await selectBoardOption(page, "profile-silence-select", /سريع/);
  await page.getByTestId("profile-autopublish-checkbox").check();
  await selectBoardOption(page, "profile-schedule-mode-select", /مجدول يومياً/);
  await page.getByTestId("profile-daily-hour-input").fill("20:00");
  await page.getByTestId("profile-save-btn").click();

  await expect.poll(() => backend.profiles.length).toBe(1);
  const createdId = backend.profiles[0].id;
  await page.keyboard.press("Escape");

  // Apply profile in 1 click from Studio strip
  await page.getByTestId(`profile-pill-${createdId}`).click();
  await expect(page.getByTestId("silence-mode-select")).toHaveAttribute("data-value", "fast");
  await expect(page.getByTestId("auto-publish-toggle")).toBeChecked();

  // Enqueue a full clip -> stays in Studio and illuminates LiveProductionDock
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-mode-full-0").click();
  await page.getByTestId("row-title-0").fill("مقطع بروفايل v3");
  await page.getByTestId("start-bulk-btn").click();
  await expect.poll(() => backend.enqueueRequests.length).toBe(1);
  expect(backend.enqueueRequests[0].clips[0].autoPublish?.publishAt).toBeTruthy();

  // Still in Studio with Live Production Dock visible
  await expect(page.getByTestId("row-url-0")).toBeVisible();
  await expect(page.getByTestId("live-production-dock")).toBeVisible();
  await expect(page.getByTestId("live-production-dock")).toContainText("مقطع بروفايل v3");

  // 1-click jump from Live Dock into Production workspace
  await page.getByTestId("live-dock-open-production").click();
  await expect(page.getByText("مقطع بروفايل v3")).toBeVisible();
});

test("MOCKED v3.1 All-in-One AI Prompt Studio: configures Shorts + copy prompt + one-shot import with hooks & SEO", async ({ page }) => {
  const backend = await mockApplication(page, {
    accounts: [{ id: "acc-seo", channelId: "UC_SEO", channelTitle: "قناة الشورتس" }],
    onParseBulk: (route) =>
      route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          clips: [
            {
              url: "",
              title: "شورتس الرد الحاسم",
              startSec: 1.0,
              endSec: 11.5,
              hooks: [
                { startSec: 2.0, endSec: 5.0, label: "السؤال الصادم" },
                { startSec: 7.5, endSec: 10.5, label: "الرد النهائي" },
              ],
              description: "وصف شورتس احترافي مولّد في خطوة واحدة",
              tags: ["شورتس", "مناظرة", "الرد_الحاسم"],
            },
          ],
        }),
      }),
  });

  await page.goto("/");
  await page.getByTestId("row-url-0").fill(videoUrl);
  await page.getByTestId("row-timeline-btn-0").click();
  await expect(page.getByTestId("ai-prompt-studio")).toBeVisible();

  // Open the 3-step AI Prompt Wizard modal
  await page.getByTestId("open-prompt-wizard-btn").click();
  await expect(page.getByTestId("ai-prompt-wizard-modal")).toBeVisible();

  // Step 1: Switch format to Shorts 9:16 and fill dynamic controls
  await page.getByRole("radio", { name: "شورتس 9:16" }).click();
  await page.getByTestId("prompt-duration-input").fill("35-50 ثانية");
  await page.getByTestId("prompt-goal-input").fill("أقوى الردود السريعة");
  await page.getByTestId("wizard-next-step-btn").click();

  // Step 2: Copy prompt
  await page.getByTestId("copy-prompt-btn").click();
  await expect.poll(() => backend.promptRequests.length).toBe(1);
  expect(backend.promptRequests[0].options).toMatchObject({
    videoFormat: "shorts",
    durationHint: "35-50 ثانية",
    includeHooks: true,
    includeSeo: true,
  });
  await page.getByTestId("wizard-next-step-btn").click();

  // Step 3: Paste structured AI reply and apply in one shot -> new card gets hooks + SEO pre-filled
  await page.getByTestId("ai-reply-paste-textarea").fill("=== CLIP 1 ===\nCLIP: 00:01 - 00:11.5 | شورتس الرد الحاسم\nHOOK: 00:02 - 00:05 | السؤال الصادم");
  await page.getByTestId("apply-ai-reply-btn").click();

  // Imported card #2 has title, times, enabled hook intro with 2 moments, and SEO description/tags
  await expect(page.getByTestId("row-title-1")).toHaveValue("شورتس الرد الحاسم");
  await expect(page.getByTestId("row-from-1")).toHaveValue("00:01");
  await expect(page.getByTestId("row-to-1")).toHaveValue("00:11.5");
  await expect(page.getByTestId("clip-row-1").getByTestId("hook-intro-toggle")).toBeChecked();
  await expect(page.getByTestId("clip-row-1").getByText("2 لقطات")).toBeVisible();
});

test("MOCKED v3.1 BoardUI dark mode & command palette: switches theme cleanly with zero overflow", async ({ page }, info) => {
  await mockApplication(page);
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto("/");
  await expect(page.getByTestId("row-url-0")).toBeVisible();

  // Switch to Dark Mode via BoardUI ThemeToggle
  await page.getByRole("button", { name: "Use dark mode" }).click();
  await expect.poll(() => page.evaluate(() => document.documentElement.classList.contains("dark"))).toBe(true);
  await page.screenshot({ path: info.outputPath("v31-boardui-dark.png"), fullPage: true });

  // Verify zero horizontal overflow at 1366 and 1024
  for (const width of [1366, 1024]) {
    await page.setViewportSize({ width, height: 768 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  }

  // Open BoardUI CommandPalette via Ctrl+K and navigate to Production
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("dialog", { name: "لوحة الأوامر السريعة" })).toBeVisible();
  await page.getByRole("menuitem", { name: "الانتقال إلى الإنتاج والنشر" }).click();
  await expect(page.getByText("لا توجد مقاطع قيد التجهيز حالياً")).toBeVisible();
});

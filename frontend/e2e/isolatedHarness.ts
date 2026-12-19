import type { Page, Route } from "@playwright/test";

/** Entirely fake in-memory API: never uses a real backend, YouTube account or publisher. */
export interface MockOptions {
  accounts?: { id: string; channelId: string; channelTitle: string }[];
  onAnalyze?: (route: Route, url: string) => Promise<void>;
  onEnqueue?: (route: Route, body: any) => Promise<void>;
  onParseBulk?: (route: Route, input: string) => Promise<void>;
}

export async function mockApplication(page: Page, options: MockOptions = {}) {
  const compositions: Record<string, any>[] = [];
  const profiles: Record<string, any>[] = [];
  const assets: Record<string, any>[] = [];
  const queued: any[] = [];
  const enqueueRequests: any[] = [];
  const promptRequests: any[] = [];
  let nextId = 0;
  await page.addInitScript(() => {
    class MockEventSource {
      constructor() {
        (window as any).sendJobEvent = (data: unknown) =>
          this.onmessage?.(new MessageEvent("message", { data: JSON.stringify(data) }));
      }
      onopen: ((event: Event) => void) | null = null;
      onerror: ((event: Event) => void) | null = null;
      onmessage: ((event: MessageEvent) => void) | null = null;
      close() {}
    }
    window.EventSource = MockEventSource as unknown as typeof EventSource;
  });

  await page.route("https://www.youtube-nocookie.com/**", route => route.abort());
  await page.route("**/api/**", async (route) => {
    const { pathname } = new URL(route.request().url());
    const method = route.request().method();
    const json = (body: unknown, status = 200) => route.fulfill({
      status, contentType: "application/json", body: JSON.stringify(body),
    });
    if (pathname === "/api/health") return json({ ok: true, version: "test", encoder: "x264", encoderLabel: "Test", tools: {} });
    if (pathname === "/api/tools/bootstrap") return json({ ready: true, downloading: false, progress: 1, step: "", missing: [], error: null });
    if (pathname === "/api/app/update") return json({ currentVersion: "test", latestVersion: "test", updateAvailable: false, downloadUrl: null, releaseUrl: "", notes: "" });
    if (pathname === "/api/compositions" && method === "POST") {
      const doc = route.request().postDataJSON();
      const saved = { ...doc, templateId: doc.templateId || `template-${++nextId}`, revisionId: `revision-${++nextId}`, createdAt: new Date().toISOString() };
      const i = compositions.findIndex((item) => item.templateId === saved.templateId);
      if (i >= 0) compositions.splice(i, 1, saved);
      else compositions.push(saved);
      return json(saved);
    }
    if (pathname === "/api/compositions") return json(compositions);
    if (pathname === "/api/assets" && method === "POST") {
      const saved = { id: `asset-${++nextId}`, kind: "logo", name: "mock-logo.png", filePath: "C:\\isolated\\mock-logo.png", createdAt: new Date().toISOString() };
      assets.push(saved);
      return json(saved);
    }
    if (pathname === "/api/assets") return json(assets);
    if (/^\/api\/assets\/[^/]+\/file$/.test(pathname)) {
      return route.fulfill({ status: 200, contentType: "image/png", body: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScL/nwAAAABJRU5ErkJggg==", "base64") });
    }
    if (pathname === "/api/jobs/bulk" && method === "POST") {
      const body = route.request().postDataJSON();
      enqueueRequests.push(body);
      if (options.onEnqueue) return options.onEnqueue(route, body);
      const created = body.clips.map((clip: any) => ({ ...clip, id: `job-${++nextId}`, stage: "queued" }));
      queued.push(...created);
      return json(created);
    }
    if (pathname === "/api/jobs") return json(queued);
    if (pathname === "/api/videos/waveform") return route.fulfill({json:{durationSec:12.5,peaks:[0,1]}});
    if (pathname === "/api/videos/analyze" && method === "POST") {
      const { url } = route.request().postDataJSON();
      if (options.onAnalyze) return options.onAnalyze(route, url);
      return json({ metadata: { url, videoId: "mock-id", title: `تحليل تجريبي ${url}`, channel: "قناة وهمية", durationSec: 12.5, thumbnailUrl: null, streamUrl: null }, transcript: [{ startSec: 0.25, endSec: 2.75, text: "جملة تجربة" }] });
    }
    if (pathname === "/api/videos/parse-bulk" && method === "POST") {
      if (options.onParseBulk) return options.onParseBulk(route, route.request().postDataJSON().text);
      return json({ clips: [] });
    }
    if (pathname === "/api/videos/prompt/clips" && method === "POST") {
      const body = route.request().postDataJSON();
      promptRequests.push(body);
      return json({ prompt: `MOCK_PROMPT format=${body.options?.videoFormat ?? "long"} hooks=${body.options?.includeHooks ?? true}` });
    }
    if (pathname === "/api/template-bindings") return json([]);
    if (pathname === "/api/profiles" && method === "POST") {
      const body = route.request().postDataJSON();
      const saved = {
        ...body,
        id: body.id || `profile-${++nextId}`,
        updatedAt: new Date().toISOString(),
      };
      if (saved.isDefault) {
        for (const p of profiles) p.isDefault = false;
      }
      const idx = profiles.findIndex((p) => p.id === saved.id);
      if (idx >= 0) profiles.splice(idx, 1, saved);
      else profiles.push(saved);
      return json(saved);
    }
    if (/^\/api\/profiles\/[^/]+$/.test(pathname) && method === "DELETE") {
      const id = decodeURIComponent(pathname.split("/").pop() || "");
      const idx = profiles.findIndex((p) => p.id === id);
      if (idx >= 0) profiles.splice(idx, 1);
      return route.fulfill({ status: 204 });
    }
    if (pathname === "/api/profiles") return json(profiles);
    if (pathname === "/api/tools/update-ytdlp" && method === "POST") {
      return json({ ok: true, path: "C:\\isolated\\tools\\yt-dlp.exe" });
    }
    if (pathname === "/api/accounts") return json(options.accounts ?? []);
    if (pathname === "/api/settings") return json({ cookiesFile: "", outputDir: "C:\\isolated", maxConcurrentDownloads: 2, maxConcurrentRenders: 1, googleClientId: "", googleClientSecret: "" });
    return route.fulfill({ status: 404, body: `Unexpected mocked API ${method} ${pathname}` });
  });
  return { compositions, profiles, assets, queued, enqueueRequests, promptRequests };
}

export async function selectBoardOption(page: Page, testId: string, optionLabel: string | RegExp) {
  await page.getByTestId(testId).click();
  await page.getByRole("option", { name: optionLabel }).first().click();
}

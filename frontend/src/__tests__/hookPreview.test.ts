import { describe, expect, test } from "bun:test";
import { buildHookClipPreviewApiUrl, buildYouTubeHookPreviewUrl, parseYouTubeVideoId } from "../components/hookPreview";

test("edited local preview includes only the selected range and chosen effects", () => {
  const url = buildHookClipPreviewApiUrl("local:D:/video.mp4", 3, 54, {
    mainStart: 2,
    config: {
      enabled: true, badgeText: "A & B", badgePosition: "topLeft",
      visualFilter: "monochrome", transition: "lightPulse", openingImpact: true,
      moments: [{ startSec: 8, endSec: 11, label: "other" }],
      silence: { enabled: false, thresholdDb: -32, marginBefore: 0.15, marginAfter: 0.15, minCut: 0.25, minClip: 0.2 },
    },
  });
  const params = new URL(url!, "http://localhost").searchParams;
  expect(params.get("endSec")).toBe("33.00");
  expect(params.get("mainStart")).toBe("2");
  expect(JSON.parse(params.get("effects")!)).toMatchObject({
    moments: [], badgeText: "A & B", openingImpact: true, transition: "lightPulse",
  });
  expect(buildYouTubeHookPreviewUrl("local:D:/video.mp4", 3, 54)).toBeNull();
});

test("full hook keeps every original range without including unused gaps or labels", () => {
  const url = buildHookClipPreviewApiUrl("local:D:/source.mp4", 3, 5, {
    fullHook: true, mainStart: 55,
    config: {
      enabled: true, badgeText: "", badgePosition: "topLeft",
      visualFilter: "monochrome", transition: "glitch", openingImpact: true,
      moments: [{ startSec: 3, endSec: 5, label: "first" }, { startSec: 800, endSec: 834, label: "second" }],
      silence: { enabled: false, thresholdDb: -32, marginBefore: 0.15, marginAfter: 0.15, minCut: 0.25, minClip: 0.2 },
    },
  });
  const params = new URL(url!, "http://localhost").searchParams;
  expect(params.get("mainStart")).toBe("55");
  expect(JSON.parse(params.get("effects")!)).toMatchObject({
    moments: [{ startSec: 3, endSec: 5 }, { startSec: 800, endSec: 834 }],
    transition: "glitch", openingImpact: true,
  });
});

describe("YouTube hook preview URLs", () => {
  test("extracts IDs from watch, short, shorts and embed URLs", () => {
    const id = "yPHoPUbnSZw";
    expect(parseYouTubeVideoId(`https://www.youtube.com/watch?v=${id}&t=20`)).toBe(id);
    expect(parseYouTubeVideoId(`https://youtu.be/${id}`)).toBe(id);
    expect(parseYouTubeVideoId(`https://www.youtube.com/shorts/${id}`)).toBe(id);
    expect(parseYouTubeVideoId(`https://www.youtube-nocookie.com/embed/${id}`)).toBe(id);
  });

  test("limits the embedded player to the selected hook interval", () => {
    const url = buildYouTubeHookPreviewUrl("https://youtu.be/yPHoPUbnSZw", 180.4, 185.2);
    expect(url).not.toBeNull();
    const parsed = new URL(url!);
    expect(parsed.hostname).toBe("www.youtube-nocookie.com");
    expect(parsed.pathname).toBe("/embed/yPHoPUbnSZw");
    expect(parsed.searchParams.get("start")).toBe("180");
    expect(parsed.searchParams.get("end")).toBe("186");
    expect(parsed.searchParams.get("autoplay")).toBe("1");
    expect(parsed.searchParams.get("mute")).toBe("1");
  });

  test("rejects non-YouTube URLs and invalid ranges", () => {
    expect(parseYouTubeVideoId("https://example.com/watch?v=yPHoPUbnSZw")).toBeNull();
    expect(buildYouTubeHookPreviewUrl("https://youtube.com/watch?v=yPHoPUbnSZw", 5, 5)).toBeNull();
    expect(buildYouTubeHookPreviewUrl("not a url", 0, 3)).toBeNull();
  });
});

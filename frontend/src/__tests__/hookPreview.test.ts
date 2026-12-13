import { describe, expect, test } from "bun:test";
import { buildYouTubeHookPreviewUrl, parseYouTubeVideoId } from "../components/hookPreview";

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

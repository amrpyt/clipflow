import { api } from "@/shared/api";
import type { HookIntroConfig } from "@/shared/types";

const YOUTUBE_ID = /^[A-Za-z0-9_-]{11}$/;

export function parseYouTubeVideoId(rawUrl: string): string | null {
  const value = rawUrl.trim();
  if (!value) return null;

  try {
    const url = new URL(value.includes("://") ? value : `https://${value}`);
    const host = url.hostname.toLowerCase().replace(/^www\./, "");
    let id: string | null = null;

    if (host === "youtu.be") {
      id = url.pathname.split("/").filter(Boolean)[0] ?? null;
    } else if (
      host === "youtube.com" ||
      host.endsWith(".youtube.com") ||
      host === "youtube-nocookie.com"
    ) {
      id = url.searchParams.get("v");
      if (!id) {
        id = url.pathname.match(/^\/(?:embed|shorts|live)\/([^/?]+)/)?.[1] ?? null;
      }
    }

    return id && YOUTUBE_ID.test(id) ? id : null;
  } catch {
    return null;
  }
}

/** Build a privacy-enhanced YouTube player URL for one selected hook interval. */
export function buildYouTubeHookPreviewUrl(
  videoUrl: string,
  startSec: number,
  endSec: number,
): string | null {
  const id = parseYouTubeVideoId(videoUrl);
  if (!id || !Number.isFinite(startSec) || !Number.isFinite(endSec) || endSec <= startSec) {
    return null;
  }

  const start = Math.max(0, Math.floor(startSec));
  const end = Math.max(start + 1, Math.ceil(endSec));
  const query = new URLSearchParams({
    autoplay: "1",
    mute: "1",
    controls: "1",
    rel: "0",
    playsinline: "1",
    start: String(start),
    end: String(end),
  });
  return `https://www.youtube-nocookie.com/embed/${id}?${query.toString()}`;
}

/** Direct YouTube watch link jumping to the exact hook start second. */
export function buildYouTubeWatchAtUrl(videoUrl: string, startSec: number): string | null {
  const id = parseYouTubeVideoId(videoUrl);
  if (!id || !Number.isFinite(startSec) || startSec < 0) return null;
  return `https://www.youtube.com/watch?v=${id}&t=${Math.floor(startSec)}s`;
}

/** Local backend endpoint returning a fast, range-only native MP4 preview (with sound). */
export function buildHookClipPreviewApiUrl(
  videoUrl: string,
  startSec: number,
  endSec: number,
  edit?: { config: HookIntroConfig; mainStart: number; fullHook?: boolean },
): string | null {
  const supported = videoUrl.startsWith("local:") ? videoUrl.length > 6 : parseYouTubeVideoId(videoUrl);
  if (!supported || !Number.isFinite(startSec) || !Number.isFinite(endSec) || endSec <= startSec) {
    return null;
  }
  const query = new URLSearchParams({
    url: videoUrl.trim(),
    startSec: startSec.toFixed(2),
    endSec: Math.min(endSec, startSec + 30).toFixed(2),
  });
  if (edit) {
    const moments = edit.fullHook
      ? edit.config.moments.map(({ startSec, endSec }) => ({ startSec, endSec }))
      : [];
    query.set("effects", JSON.stringify({ ...edit.config, moments }));
    query.set("mainStart", String(edit.mainStart));
  }
  return api.hookPreviewUrl(query);
}

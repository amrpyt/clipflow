import { useState } from "react";
import {
  buildHookClipPreviewApiUrl,
  buildYouTubeHookPreviewUrl,
  buildYouTubeWatchAtUrl,
} from "@/shared/lib/hookPreview";
import type { HookIntroConfig } from "@/shared/types";

interface Options {
  config: HookIntroConfig;
  videoUrl?: string;
  localFilePath?: string;
  rangeStart: number;
}

/** Which preview is open (one moment or the whole hook) and the URLs behind it. */
export function useHookPreview({ config, videoUrl, localFilePath, rangeStart }: Options) {
  const [previewMomentIndex, setPreviewMomentIndex] = useState<number | null>(null);
  const [fullPreview, setFullPreview] = useState<string | null>(null);
  const [rendered, setRendered] = useState<string | null>(null);
  const [previewMode, setPreviewMode] = useState<"native" | "youtube">("native");
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewAttempt, setPreviewAttempt] = useState(0);
  const previewMoment = previewMomentIndex === null ? null : config.moments[previewMomentIndex] ?? null;
  const source = localFilePath ? `local:${localFilePath}` : videoUrl;
  const first = config.moments[0];
  const fullSrc =
    first && source
      ? buildHookClipPreviewApiUrl(source, first.startSec, first.endSec, {
          config,
          mainStart: rangeStart,
          fullHook: true,
        })
      : null;
  const tooLong =
    config.moments.length > 32 ||
    config.moments.reduce((sum, m) => sum + m.endSec - m.startSec, 0) > 300;
  const editedSrc =
    previewMoment && source
      ? buildHookClipPreviewApiUrl(source, previewMoment.startSec, previewMoment.endSec, {
          config,
          mainStart: rangeStart,
        })
      : null;
  const rawPreviewSrc =
    previewMoment && source
      ? buildHookClipPreviewApiUrl(source, previewMoment.startSec, previewMoment.endSec)
      : null;
  const nativePreviewSrc = rendered ?? rawPreviewSrc;
  const youtubePreviewSrc =
    previewMoment && videoUrl
      ? buildYouTubeHookPreviewUrl(videoUrl, previewMoment.startSec, previewMoment.endSec)
      : null;
  const youtubeWatchUrl =
    previewMoment && videoUrl ? buildYouTubeWatchAtUrl(videoUrl, previewMoment.startSec) : null;

  function openPreview(idx: number, src: string | null = null) {
    setFullPreview(null);
    setRendered(src);
    setPreviewMomentIndex(idx);
    setPreviewMode("native");
    setPreviewLoading(true);
    setPreviewError(null);
    setPreviewAttempt((n) => n + 1);
  }

  return {
    previewMomentIndex,
    setPreviewMomentIndex,
    previewMoment,
    fullPreview,
    setFullPreview,
    fullSrc,
    tooLong,
    rendered,
    setRendered,
    previewMode,
    setPreviewMode,
    previewLoading,
    setPreviewLoading,
    previewError,
    setPreviewError,
    previewAttempt,
    editedSrc,
    nativePreviewSrc,
    youtubePreviewSrc,
    youtubeWatchUrl,
    openPreview,
  };
}

export type HookPreview = ReturnType<typeof useHookPreview>;

import { api } from "@/shared/api";
import { parseYouTubeVideoId } from "@/shared/lib/hookPreview";
import { isCurrentAnalysis, parseTimeInput, validateClipRange } from "./discoverModel";
import { fmtClipTime } from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";
import { useRef } from "react";
import type { ClipRow } from "./clipRow";
import type { ClipRows } from "./useClipRows";

/** Fetches what a card needs: local file, clipboard link, video info, transcript. */
export function useRowMedia({
  cards,
  onNotify,
  setError,
  setSuccessMsg,
}: {
  cards: ClipRows;
  onNotify: (msg: string) => void;
  setError: (error: string | null) => void;
  setSuccessMsg: (msg: string | null) => void;
}) {
  const {
    setRows,
    updateRow,
    analysisRequestsRef,
  } = cards;
  const nextAnalysisTokenRef = useRef(0);

  async function handlePickLocalFile(rowId: string, previous?: ClipRow) {
    setError(null);
    updateRow(rowId, { pickingLocal: true });
    try {
      const info = await api.pickLocalVideo();
      if (info.cancelled || !info.filePath) {
        updateRow(rowId, { pickingLocal: false });
        return;
      }
      const dur = info.durationSec ?? 0;
      const start = parseTimeInput(previous?.fromText ?? "");
      const end = parseTimeInput(previous?.toText ?? "");
      const keep =
        previous?.mode === "range" && start != null && end != null && validateClipRange(start, end, dur);
      updateRow(rowId, {
        pickingLocal: false,
        sourceKind: "local",
        localFilePath: info.filePath,
        localFileName: info.fileName ?? "video.mp4",
        localDurationSec: dur,
        localPeaks: info.peaks ?? [],
        localPreviewId: info.previewId,
        mode: keep ? "range" : "full",
        fromText: keep ? previous.fromText : fmtClipTime(0),
        toText: keep ? previous.toText : dur > 0 ? fmtClipTime(dur) : "",
        timelineOpen: dur > 0,
      });
      onNotify(`تم اختيار «${info.fileName}» وتجهيز التايم لاين الصوتي.`);
    } catch (err) {
      updateRow(rowId, { pickingLocal: false });
      setError(err instanceof Error ? err.message : "تعذر اختيار الملف المحلي");
    }
  }

  async function pasteIntoRow(id: string) {
    try {
      const text = (await navigator.clipboard.readText()).trim();
      if (text) updateRow(id, { url: text });
    } catch {
      onNotify("تعذر قراءة الحافظة. اضغط Ctrl+V للصق الرابط.");
    }
  }

  async function openRowTimeline(row: ClipRow, forceRetry = false) {
    if (!row.url.trim()) {
      setError("الصق رابط الفيديو أولاً لفتح التايم لاين.");
      return;
    }
    const isFallbackMeta = !!(
      row.meta &&
      row.meta.durationSec === 0 &&
      !row.meta.isLive &&
      row.transcriptError
    );
    if (row.meta && !forceRetry && !isFallbackMeta) {
      updateRow(row.id, { timelineOpen: !row.timelineOpen });
      return;
    }
    setSuccessMsg(null);
    const requestUrl = row.url.trim();
    const request = { url: requestUrl, token: ++nextAnalysisTokenRef.current };
    analysisRequestsRef.current.set(row.id, request);
    setError(null);
    updateRow(row.id, { analyzing: true });
    try {
      const res = await api.analyzeVideo(requestUrl).catch((error) => {
        const msg = error instanceof Error ? error.message : "تعذر جلب بيانات الفيديو";
        if (localizeError(msg).isBotCheck) throw error;
        const videoId = parseYouTubeVideoId(requestUrl);
        if (!videoId) throw error;
        return {
          metadata: {
            url: requestUrl,
            videoId,
            durationSec: 0,
            title: "YouTube",
            channel: "",
            thumbnailUrl: null,
            streamUrl: null,
          },
          transcript: [],
          transcriptError: msg,
        };
      });
      if (analysisRequestsRef.current.get(row.id) !== request) return;
      const defaultEnd = res.metadata.durationSec > 0 ? Math.min(res.metadata.durationSec, 120) : 0;
      setRows((prev) =>
        prev.map((current) =>
          current.id === row.id && isCurrentAnalysis(requestUrl, current.url, current.sourceKind)
            ? {
                ...current,
                analyzing: false,
                meta: res.metadata,
                segments: res.transcript,
                transcriptError: res.transcriptError ?? null,
                timelineOpen: true,
                fromText: current.fromText || fmtClipTime(0),
                toText: current.toText || (defaultEnd ? fmtClipTime(defaultEnd) : ""),
              }
            : current,
        ),
      );
    } catch (err) {
      if (analysisRequestsRef.current.get(row.id) !== request) return;
      updateRow(row.id, { analyzing: false });
      setError(err instanceof Error ? err.message : "تعذر قراءة بيانات الفيديو");
    } finally {
      if (analysisRequestsRef.current.get(row.id) === request) {
        analysisRequestsRef.current.delete(row.id);
      }
    }
  }

  async function handleRetryTranscript(row: ClipRow) {
    const requestUrl = row.url.trim();
    if (!requestUrl) return;
    updateRow(row.id, { fetchingTranscript: true, transcriptError: null });
    try {
      const res = await api.fetchTranscript(requestUrl);
      const segs = res.segments ?? [];
      updateRow(row.id, {
        fetchingTranscript: false,
        segments: segs,
        transcriptError:
          segs.length > 0 ? null : "لا يوجد ترانسكريبت متاح لهذا الفيديو على يوتيوب بعد.",
        transcriptOpen: segs.length > 0,
      });
      if (segs.length > 0) {
        onNotify(`تم جلب الترانسكريبت (${segs.length} جملة).`);
      }
    } catch (err) {
      const raw = err instanceof Error ? err.message : "تعذر جلب الترانسكريبت من يوتيوب";
      const loc = localizeError(raw);
      if (loc.isBotCheck) setError(raw);
      updateRow(row.id, {
        fetchingTranscript: false,
        transcriptError: loc.friendly,
      });
    }
  }

  return { handlePickLocalFile, pasteIntoRow, openRowTimeline, handleRetryTranscript };
}

export type RowMedia = ReturnType<typeof useRowMedia>;

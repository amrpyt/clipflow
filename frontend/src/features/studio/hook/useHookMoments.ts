import { useRef, useState } from "react";
import { api } from "@/shared/api";
import type { HookIntroConfig, TranscriptSegment } from "@/shared/types";

interface Options {
  config: HookIntroConfig;
  videoUrl?: string;
  clipStartSec: number;
  clipEndSec: number;
  rangeStart: number;
  rangeEnd: number;
  segments: TranscriptSegment[];
  onChange: (next: HookIntroConfig) => void;
  onNotify: (msg: string) => void;
}

/** Where hook moments come from (transcript, AI reply, by hand) and how they are edited. */
export function useHookMoments({
  config,
  videoUrl,
  clipStartSec,
  clipEndSec,
  rangeStart,
  rangeEnd,
  segments,
  onChange,
  onNotify,
}: Options) {
  const [aiPasteText, setAiPasteText] = useState("");
  const [parsing, setParsing] = useState(false);
  const [suggesting, setSuggesting] = useState(false);
  const transcriptCacheRef = useRef<{ url: string; promise: Promise<TranscriptSegment[]> } | null>(null);
  const pasteTokenRef = useRef(0);
  const configRef = useRef(config);
  configRef.current = config;
  const scopeRef = useRef("");
  scopeRef.current = `${videoUrl?.trim() || ""}|${clipStartSec}|${clipEndSec}`;

  async function ensureSegments(): Promise<TranscriptSegment[]> {
    if (segments.length > 0) return segments;
    const url = videoUrl?.trim();
    if (url) {
      if (transcriptCacheRef.current?.url === url) return transcriptCacheRef.current.promise;
      onNotify("جاري جلب ترانسكريبت المقطع المحدد…");
      const promise = api.fetchTranscript(url).then((res) => res.segments ?? []);
      transcriptCacheRef.current = { url, promise };
      try {
        const segs = await promise;
        if (segs.length === 0 && transcriptCacheRef.current?.promise === promise) {
          transcriptCacheRef.current = null;
        }
        return segs;
      } catch (err) {
        if (transcriptCacheRef.current?.promise === promise) transcriptCacheRef.current = null;
        throw err;
      }
    }
    return [];
  }

  /** Sentence numbers need the transcript; a reply with timestamps does not. */
  async function segmentsFor(reply: string): Promise<TranscriptSegment[]> {
    return /\d{1,2}:\d{2}\s*\S+\s*\d{1,2}:\d{2}/.test(reply) ? segments : ensureSegments();
  }

  async function handleAutoSuggest() {
    const scope = scopeRef.current;
    setSuggesting(true);
    try {
      const segs = await ensureSegments();
      if (segs.length === 0) {
        onNotify("لا يوجد ترانسكريبت لهذا الفيديو. يمكنك إضافة لقطات الهوك يدوياً.");
        return;
      }
      const { moments } = await api.suggestHooks(segs, clipStartSec, clipEndSec, 3);
      if (scopeRef.current !== scope) return;
      if (moments.length === 0) {
        onNotify("لم يُعثر على لقطات كافية داخل هذا النطاق. أضفها يدوياً أو عبر الذكاء الاصطناعي.");
      } else {
        onChange({ ...configRef.current, enabled: true, moments });
        onNotify(`تم اقتراح ${moments.length} لقطات هوك من داخل نطاق المقطع.`);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر اقتراح لقطات الهوك.");
    } finally {
      setSuggesting(false);
    }
  }

  async function handleParseAiReply() {
    if (!aiPasteText.trim()) return;
    const scope = scopeRef.current;
    ++pasteTokenRef.current;
    setParsing(true);
    try {
      const reply = aiPasteText.trim();
      const { moments } = await api.parseHooks(reply, clipStartSec, clipEndSec, await segmentsFor(reply));
      if (scopeRef.current !== scope) return;
      if (moments.length === 0) {
        onNotify("لم يُعثر على توقيتات داخل نطاق المقطع المحدد. راجع البداية والنهاية.");
      } else {
        onChange({ ...configRef.current, enabled: true, moments });
        setAiPasteText("");
        onNotify(`تم استخراج ${moments.length} لقطات هوك من داخل نطاق المقطع.`);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تحليل رد الذكاء الاصطناعي.");
    } finally {
      setParsing(false);
    }
  }

  /** Apply a pasted AI reply immediately when it already contains timestamps. */
  function handlePaste(pasted: string) {
    if (!pasted || !/\d{1,2}:\d{2}|HOOK[^:\n]*:\s*\[?\s*\d/i.test(pasted)) return;
    const token = ++pasteTokenRef.current;
    const scope = scopeRef.current;
    setTimeout(async () => {
      try {
        const reply = pasted.trim();
        const { moments } = await api.parseHooks(reply, clipStartSec, clipEndSec, await segmentsFor(reply));
        if (moments.length > 0 && scopeRef.current === scope && pasteTokenRef.current === token) {
          onChange({ ...configRef.current, enabled: true, moments });
          setAiPasteText("");
          onNotify(`تم تطبيق ${moments.length} لقطات هوك من داخل نطاق المقطع.`);
        }
      } catch {
        // user can click تطبيق manually
      }
    }, 50);
  }

  function updateMoment(index: number, patch: Partial<HookIntroConfig["moments"][number]>) {
    const current = config.moments[index];
    if (!current) return;
    const minimumDuration = 0.5;
    const nextStart =
      patch.startSec === undefined
        ? current.startSec
        : Math.max(rangeStart, Math.min(patch.startSec, rangeEnd - minimumDuration));
    const nextEnd =
      patch.endSec === undefined
        ? current.endSec
        : Math.min(rangeEnd, Math.max(patch.endSec, nextStart + minimumDuration));
    onChange({
      ...config,
      moments: config.moments.map((moment, i) =>
        i === index
          ? {
              ...moment,
              ...patch,
              startSec: nextStart,
              endSec: Math.max(nextStart + minimumDuration, nextEnd),
            }
          : moment,
      ),
    });
  }

  function addManualMoment() {
    const suggested = Math.max(rangeStart + 10, (config.moments.at(-1)?.endSec ?? rangeStart + 10) + 15);
    const base = Math.min(suggested, rangeEnd - 4);
    if (base < rangeStart || base + 4 > rangeEnd) {
      onNotify("لا توجد مساحة كافية لإضافة لقطة جديدة داخل النطاق المحدد.");
      return;
    }
    onChange({
      ...config,
      enabled: true,
      moments: [
        ...config.moments,
        { startSec: base, endSec: base + 4, label: `لقطة هوك #${config.moments.length + 1}` },
      ],
    });
  }

  return {
    aiPasteText,
    setAiPasteText,
    parsing,
    suggesting,
    ensureSegments,
    handleAutoSuggest,
    handleParseAiReply,
    handlePaste,
    updateMoment,
    addManualMoment,
  };
}

export type HookMoments = ReturnType<typeof useHookMoments>;

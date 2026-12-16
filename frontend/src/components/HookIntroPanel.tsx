import React, { useRef, useState } from "react";
import { ClipboardPaste, ExternalLink, Loader2, Play, Plus, Trash2, Wand2, X, Zap } from "lucide-react";
import { api } from "@/api";
import { AiLaunchButtons } from "@/components/AiLaunchButtons";
import {
  buildHookClipPreviewApiUrl,
  buildYouTubeHookPreviewUrl,
  buildYouTubeWatchAtUrl,
  parseYouTubeVideoId,
} from "@/components/hookPreview";
import { detectSilencePresetId, SILENCE_PRESET_CONFIGS } from "@/editor/silencePresets";
import {
  fmtTime,
  type CornerPosition,
  type HookIntroConfig,
  type HookTransition,
  type HookVisualFilter,
  type TranscriptSegment,
} from "@/types";

interface Props {
  config: HookIntroConfig;
  videoTitle: string;
  videoUrl?: string;
  localFilePath?: string;
  clipStartSec: number;
  clipEndSec: number;
  segments: TranscriptSegment[];
  onChange: (next: HookIntroConfig) => void;
  onNotify: (msg: string) => void;
}

export function createDefaultHookIntro(): HookIntroConfig {
  return {
    enabled: false,
    moments: [],
    badgeText: "تشاهدون في هذه الحلقة 🔥",
    badgePosition: "topRight",
    visualFilter: "monochrome",
    transition: "glitch",
    openingImpact: true,
    silence: { ...SILENCE_PRESET_CONFIGS.off },
  };
}

/**
 * Modular Progressive-Disclosure Hook Intro Panel ("تشاهدون في هذه الحلقة 🔥")
 * Supports 1-click ChatGPT/Gemini Round-Trip (auto-fetching transcript scoped to clip range),
 * instant local auto-suggestion, and full manual editing.
 */
export const HookIntroPanel: React.FC<Props> = ({
  config,
  videoTitle,
  videoUrl,
  localFilePath,
  clipStartSec,
  clipEndSec,
  segments,
  onChange,
  onNotify,
}) => {
  const [aiPasteText, setAiPasteText] = useState("");
  const [parsing, setParsing] = useState(false);
  const [suggesting, setSuggesting] = useState(false);
  const [previewMomentIndex, setPreviewMomentIndex] = useState<number | null>(null);
  const [fullPreview, setFullPreview] = useState<string | null>(null);
  const [rendered, setRendered] = useState<string | null>(null);
  const [previewMode, setPreviewMode] = useState<"native" | "youtube">("native");
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewAttempt, setPreviewAttempt] = useState(0);
  const transcriptCacheRef = useRef<{ url: string; promise: Promise<TranscriptSegment[]> } | null>(null);
  const pasteTokenRef = useRef(0);
  const configRef = useRef(config);
  configRef.current = config;
  const scopeRef = useRef("");
  scopeRef.current = `${videoUrl?.trim() || ""}|${clipStartSec}|${clipEndSec}`;

  const rangeStart = Math.max(0, Number.isFinite(clipStartSec) ? clipStartSec : 0);
  const inferredEnd = Math.max(
    rangeStart + 60,
    ...segments.map((segment) => segment.endSec),
    ...config.moments.map((moment) => moment.endSec),
  );
  const rangeEnd = clipEndSec > rangeStart ? clipEndSec : inferredEnd;
  const hookSilence = config.silence ?? SILENCE_PRESET_CONFIGS.off;
  const hookSilenceMode = detectSilencePresetId(hookSilence);
  const previewMoment = previewMomentIndex === null ? null : config.moments[previewMomentIndex] ?? null;
  const source = localFilePath ? `local:${localFilePath}` : videoUrl;
  const first = config.moments[0];
  const fullSrc = first && source
    ? buildHookClipPreviewApiUrl(source, first.startSec, first.endSec, { config, mainStart: rangeStart, fullHook: true })
    : null;
  const tooLong = config.moments.length > 32 ||
    config.moments.reduce((sum, m) => sum + m.endSec - m.startSec, 0) > 300;
  const editedSrc = previewMoment && source
    ? buildHookClipPreviewApiUrl(source, previewMoment.startSec, previewMoment.endSec, { config, mainStart: rangeStart })
    : null;
  const rawPreviewSrc = previewMoment && source
    ? buildHookClipPreviewApiUrl(source, previewMoment.startSec, previewMoment.endSec)
    : null;
  const nativePreviewSrc = rendered ?? rawPreviewSrc;
  const youtubePreviewSrc = previewMoment && videoUrl
    ? buildYouTubeHookPreviewUrl(videoUrl, previewMoment.startSec, previewMoment.endSec)
    : null;
  const youtubeWatchUrl = previewMoment && videoUrl
    ? buildYouTubeWatchAtUrl(videoUrl, previewMoment.startSec)
    : null;

  function openPreview(idx: number, src: string | null = null) {
    setFullPreview(null);
    setRendered(src);
    setPreviewMomentIndex(idx);
    setPreviewMode("native");
    setPreviewLoading(true);
    setPreviewError(null);
    setPreviewAttempt((n) => n + 1);
  }

  function updateMoment(index: number, patch: Partial<HookIntroConfig["moments"][number]>) {
    const current = config.moments[index];
    if (!current) return;
    const minimumDuration = 0.5;
    const nextStart = patch.startSec === undefined
      ? current.startSec
      : Math.max(rangeStart, Math.min(patch.startSec, rangeEnd - minimumDuration));
    const nextEnd = patch.endSec === undefined
      ? current.endSec
      : Math.min(rangeEnd, Math.max(patch.endSec, nextStart + minimumDuration));
    onChange({
      ...config,
      moments: config.moments.map((moment, i) => i === index
        ? { ...moment, ...patch, startSec: nextStart, endSec: Math.max(nextStart + minimumDuration, nextEnd) }
        : moment),
    });
  }

  async function ensureSegments(): Promise<TranscriptSegment[]> {
    if (segments.length > 0) return segments;
    const url = videoUrl?.trim();
    if (url) {
      if (transcriptCacheRef.current?.url === url) return transcriptCacheRef.current.promise;
      onNotify("جاري سحب ترانسكريبت المقطع المحدد تلقائياً...");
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

  async function handleAutoSuggest() {
    const scope = scopeRef.current;
    setSuggesting(true);
    try {
      const segs = await ensureSegments();
      if (segs.length === 0) {
        onNotify("لا يوجد ترانسكريبت لهذا الفيديو — تقدر تضيف لقطات الهوك يدوياً.");
        return;
      }
      const { moments } = await api.suggestHooks(segs, clipStartSec, clipEndSec, 3);
      if (scopeRef.current !== scope) return;
      if (moments.length === 0) {
        onNotify("لم يتم العثور على لقطات كافية داخل هذا النطاق — جرب إضافتها يدوياً أو عبر ChatGPT.");
      } else {
        onChange({ ...configRef.current, enabled: true, moments });
        onNotify(`تم اقتراح ${moments.length} لقطات هوك من داخل نطاق المقطع فقط!`);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر اقتراح الهوكات");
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
      const { moments } = await api.parseHooks(aiPasteText.trim(), clipStartSec, clipEndSec);
      if (scopeRef.current !== scope) return;
      if (moments.length === 0) {
        onNotify("لم يتم العثور على توقيتات داخل نطاق المقطع المحدد — تأكد إن التوقيتات بين البداية والنهاية.");
      } else {
        onChange({ ...configRef.current, enabled: true, moments });
        setAiPasteText("");
        onNotify(`تم استخراج ${moments.length} لقطات هوك من داخل نطاق المقطع بنجاح!`);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تحليل الرد");
    } finally {
      setParsing(false);
    }
  }

  function addManualMoment() {
    const suggested = Math.max(rangeStart + 10, (config.moments.at(-1)?.endSec ?? rangeStart + 10) + 15);
    const base = Math.min(suggested, rangeEnd - 4);
    if (base < rangeStart || base + 4 > rangeEnd) {
      onNotify("مفيش مساحة كافية لإضافة لقطة جديدة داخل النطاق المحدد.");
      return;
    }
    onChange({
      ...config,
      enabled: true,
      moments: [...config.moments, { startSec: base, endSec: base + 4, label: `لقطة هوك #${config.moments.length + 1}` }],
    });
  }

  return (
    <div className="rounded-2xl border border-border-button-default bg-background-secondary-default/50 p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label className="inline-flex cursor-pointer items-center gap-2 text-xs font-bold text-text-primary">
          <input
            type="checkbox"
            data-testid="hook-intro-toggle"
            checked={config.enabled}
            onChange={(e) => onChange({ ...config, enabled: e.target.checked })}
            className="h-4 w-4 accent-accent-600"
          />
          <Zap className="h-3.5 w-3.5 text-amber-500" />
          <span>انترو هوك (تشاهدون في هذا الفيديو)</span>
          {config.enabled && config.moments.length > 0 && (
            <span className="rounded-full bg-accent-100 px-2 py-0.5 text-[10px] font-bold text-accent-700">
              {config.moments.length} لقطات
            </span>
          )}
        </label>
        <span className="text-[11px] text-text-tertiary">فلتر سينمائي + شارة + فلاش ترانزيشن</span>
      </div>

      {config.enabled && (
        <div className="mt-3 space-y-3 border-t border-separator-border pt-3">
          {/* Step 1: Send to ChatGPT / Gemini OR Auto-Suggest locally */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[11px] font-bold text-text-secondary">
              1) استخرج أقوى لقطات الهوك:
            </span>
            <div className="flex flex-wrap items-center gap-1.5">
              <AiLaunchButtons
                compact
                labelPrefix="هوكات بـ"
                onNotify={onNotify}
                getPrompt={async () => {
                  const segs = await ensureSegments();
                  const { prompt } = await api.buildHookPrompt(
                    videoTitle || "فيديو يوتيوب",
                    clipStartSec,
                    clipEndSec,
                    3,
                    segs,
                  );
                  return prompt;
                }}
              />
              <button
                type="button"
                disabled={suggesting}
                onClick={handleAutoSuggest}
                className="inline-flex items-center gap-1 rounded-xl border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[11px] font-bold text-amber-800 hover:bg-amber-100 disabled:opacity-50"
              >
                <Wand2 className="h-3.5 w-3.5" />
                {suggesting ? "جاري التحليل..." : "اقتراح تلقائي"}
              </button>
            </div>
          </div>

          {/* Step 2: Paste ChatGPT/Gemini reply back */}
          <div className="space-y-1.5">
            <label className="text-[11px] font-bold text-text-secondary">
              2) الصق رد ChatGPT / Gemini هنا (البرنامج هيفهم التوقيتات تلقائياً):
            </label>
            <div className="flex gap-2">
              <textarea
                rows={2}
                data-testid="hook-ai-paste-input"
                value={aiPasteText}
                onChange={(e) => setAiPasteText(e.target.value)}
                onPaste={(e) => {
                  const pasted = e.clipboardData.getData("text");
                  if (pasted && /\d{1,2}:\d{2}/.test(pasted)) {
                    const token = ++pasteTokenRef.current;
                    const scope = scopeRef.current;
                    setTimeout(async () => {
                      try {
                        const { moments } = await api.parseHooks(pasted.trim(), clipStartSec, clipEndSec);
                        if (moments.length > 0 && scopeRef.current === scope && pasteTokenRef.current === token) {
                          onChange({ ...configRef.current, enabled: true, moments });
                          setAiPasteText("");
                          onNotify(`تم استخراج وتطبيق ${moments.length} لقطات هوك من داخل نطاق المقطع تلقائياً!`);
                        }
                      } catch {
                        // user can still click تطبيق manually
                      }
                    }, 50);
                  }
                }}
                placeholder={"HOOK: 03:12 - 03:17 | لحظة الاعتراف\nHOOK: 08:45 - 08:50 | الرد القاضي"}
                className="flex-1 rounded-xl border border-border-button-default bg-background-primary-default p-2 font-mono text-[11px] text-text-primary outline-none focus:border-accent-500"
              />
              <button
                type="button"
                data-testid="hook-ai-parse-btn"
                disabled={parsing || !aiPasteText.trim()}
                onClick={handleParseAiReply}
                className="inline-flex shrink-0 items-center gap-1 rounded-xl bg-accent-600 px-3 py-2 text-xs font-bold text-white hover:bg-accent-700 disabled:opacity-40"
              >
                <ClipboardPaste className="h-3.5 w-3.5" />
                تطبيق
              </button>
            </div>
          </div>

          {fullSrc && (
            <section className="space-y-2 rounded-xl border border-accent-200 bg-white p-3">
              <div className="flex flex-wrap items-center gap-3">
                <button type="button" data-testid="full-hook-preview"
                  className="inline-flex items-center gap-2 rounded-lg bg-accent-600 px-3 py-2 text-xs font-bold text-white disabled:opacity-60"
                  disabled={tooLong}
                  onClick={() => {
                    setPreviewMomentIndex(null);
                    setPreviewError(null);
                    setPreviewLoading(fullPreview !== fullSrc);
                    setFullPreview(fullPreview === fullSrc ? null : fullSrc);
                  }}>
                  <Play className="h-4 w-4" />
                  {fullPreview === fullSrc ? "إغلاق المعاينة" : "معاينة الهوك كاملًا بالصوت"}
                </button>
                <span className="text-xs text-text-secondary" role="status">
                  {tooLong ? "حد المعاينة ٣٢ لقطة وخمس دقائق إجمالًا"
                    : fullPreview === fullSrc && previewLoading ? "جاري تجهيز الهوك فقط…"
                    : "كل اللقطات بترتيبها الزمني ثم أول ثانيتين من المقطع بدون القالب"}
                </span>
              </div>
              {fullPreview === fullSrc && !tooLong && (
                <video key={fullSrc} src={fullSrc} autoPlay controls playsInline
                  aria-label="معاينة الهوك كاملًا بالصوت"
                  className="max-h-96 w-full rounded-lg bg-slate-950"
                  onLoadedData={() => setPreviewLoading(false)}
                  onError={() => {
                    setPreviewLoading(false);
                    setFullPreview(null);
                    onNotify("تعذّر تجهيز الهوك كاملًا. تحقق من المصدر وأوقات اللقطات ثم أعد المحاولة.");
                  }} />
              )}
            </section>
          )}

          {/* Active Hook Moments List */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-bold text-text-secondary">
                لقطات الانترو ({config.moments.length}):
              </span>
              <button
                type="button"
                onClick={addManualMoment}
                className="inline-flex items-center gap-1 rounded-lg border border-border-button-default bg-background-primary-default px-2 py-1 text-[11px] font-semibold text-accent-700 hover:bg-accent-50"
              >
                <Plus className="h-3 w-3" />
                إضافة لقطة يدوياً
              </button>
            </div>

            {config.moments.length > 0 && (
              <div className="space-y-2">
                {config.moments.map((m, idx) => {
                  const durSec = Math.max(0.5, m.endSec - m.startSec);
                  const isPreviewing = previewMomentIndex === idx;
                  // Zoom sliders to ±15s around this moment so dragging works smoothly even on 3-hour streams!
                  const winStart = Math.max(rangeStart, Math.floor((m.startSec - 15) * 10) / 10);
                  const winEnd = Math.min(rangeEnd, Math.ceil((m.endSec + 15) * 10) / 10);
                  const startMax = Math.max(winStart, Math.min(winEnd, m.endSec) - 0.5);
                  const endMin = Math.min(winEnd, m.startSec + 0.5);

                  return (
                    <div
                      key={idx}
                      className={`space-y-2 rounded-2xl border p-3 text-xs transition ${
                        isPreviewing
                          ? "border-accent-400 bg-accent-50/30 shadow-sm"
                          : "border-border-button-default bg-background-primary-default"
                      }`}
                    >
                      {/* Row 1: Index + Editable Label + Duration + Preview + Delete */}
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="rounded-lg bg-accent-100 px-2 py-0.5 font-mono text-[10px] font-bold text-accent-700">
                          #{idx + 1}
                        </span>
                        <input
                          type="text"
                          value={m.label}
                          onChange={(e) => updateMoment(idx, { label: e.target.value })}
                          placeholder="وصف اللقطة..."
                          className="min-w-[140px] flex-1 rounded-lg border border-transparent bg-transparent px-1.5 py-0.5 text-xs font-semibold text-text-primary outline-none hover:border-border-button-default focus:border-accent-400 focus:bg-white"
                        />
                        <span className="rounded-full bg-slate-100 px-2 py-0.5 font-mono text-[10px] font-bold text-slate-600">
                          {durSec.toFixed(1)} ث
                        </span>
                        {(localFilePath || (videoUrl && parseYouTubeVideoId(videoUrl))) && (
                          <button
                            type="button"
                            data-testid={`hook-preview-${idx}`}
                            onClick={() => (isPreviewing ? setPreviewMomentIndex(null) : openPreview(idx))}
                            className={`inline-flex items-center gap-1 rounded-xl px-2.5 py-1 text-[11px] font-bold transition ${
                              isPreviewing
                                ? "bg-accent-600 text-white shadow-sm"
                                : "border border-accent-200 bg-accent-50 text-accent-700 hover:bg-accent-100"
                            }`}
                          >
                            <Play className="h-3 w-3" />
                            {isPreviewing ? "إخفاء المعاينة" : "معاينة"}
                          </button>
                        )}
                        <button
                          type="button"
                          aria-label={`حذف لقطة الهوك ${idx + 1}`}
                          onClick={() => {
                            onChange({ ...config, moments: config.moments.filter((_, i) => i !== idx) });
                            if (previewMomentIndex === idx) setPreviewMomentIndex(null);
                            else if (previewMomentIndex !== null && previewMomentIndex > idx) {
                              setPreviewMomentIndex(previewMomentIndex - 1);
                            }
                          }}
                          className="rounded-lg p-1 text-text-placeholder hover:bg-rose-50 hover:text-rose-600"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      {/* Row 2: Clean Start/End Stepper Pills + Local Zoomed Sliders */}
                      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <div className="rounded-xl border border-slate-100 bg-slate-50/70 p-2">
                          <div className="mb-1.5 flex items-center justify-between gap-1">
                            <span className="text-[10px] font-bold text-slate-500">البداية</span>
                            <div dir="ltr" className="inline-flex items-center gap-1">
                              <button
                                type="button"
                                onClick={() => updateMoment(idx, { startSec: m.startSec - 1 })}
                                className="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 font-mono text-[10px] font-bold text-slate-600 hover:bg-slate-100"
                              >
                                -1s
                              </button>
                              <span className="min-w-[62px] text-center font-mono text-[11px] font-bold text-slate-900">
                                {fmtTime(m.startSec)}
                              </span>
                              <button
                                type="button"
                                onClick={() => updateMoment(idx, { startSec: m.startSec + 1 })}
                                className="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 font-mono text-[10px] font-bold text-slate-600 hover:bg-slate-100"
                              >
                                +1s
                              </button>
                            </div>
                          </div>
                          <input
                            type="range"
                            dir="ltr"
                            min={winStart}
                            max={startMax}
                            step={0.1}
                            value={Math.max(winStart, Math.min(m.startSec, startMax))}
                            onChange={(e) => updateMoment(idx, { startSec: Number(e.target.value) })}
                            aria-label={`بداية لقطة الهوك ${idx + 1}`}
                            data-testid={`hook-start-${idx}`}
                            className="h-1.5 w-full cursor-pointer accent-accent-600"
                          />
                        </div>

                        <div className="rounded-xl border border-slate-100 bg-slate-50/70 p-2">
                          <div className="mb-1.5 flex items-center justify-between gap-1">
                            <span className="text-[10px] font-bold text-slate-500">النهاية</span>
                            <div dir="ltr" className="inline-flex items-center gap-1">
                              <button
                                type="button"
                                onClick={() => updateMoment(idx, { endSec: m.endSec - 1 })}
                                className="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 font-mono text-[10px] font-bold text-slate-600 hover:bg-slate-100"
                              >
                                -1s
                              </button>
                              <span className="min-w-[62px] text-center font-mono text-[11px] font-bold text-slate-900">
                                {fmtTime(m.endSec)}
                              </span>
                              <button
                                type="button"
                                onClick={() => updateMoment(idx, { endSec: m.endSec + 1 })}
                                className="rounded-md border border-slate-200 bg-white px-1.5 py-0.5 font-mono text-[10px] font-bold text-slate-600 hover:bg-slate-100"
                              >
                                +1s
                              </button>
                            </div>
                          </div>
                          <input
                            type="range"
                            dir="ltr"
                            min={endMin}
                            max={winEnd}
                            step={0.1}
                            value={Math.min(winEnd, Math.max(m.endSec, endMin))}
                            onChange={(e) => updateMoment(idx, { endSec: Number(e.target.value) })}
                            aria-label={`نهاية لقطة الهوك ${idx + 1}`}
                            data-testid={`hook-end-${idx}`}
                            className="h-1.5 w-full cursor-pointer accent-accent-600"
                          />
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {previewMoment && (nativePreviewSrc || youtubePreviewSrc) && (
            <section data-testid="hook-preview-panel" className="space-y-2.5 rounded-2xl border border-accent-200 bg-white p-3 shadow-sm">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="rounded-md bg-accent-100 px-1.5 py-0.5 font-mono text-[10px] font-bold text-accent-700">
                    #{previewMomentIndex! + 1}
                  </span>
                  <span className="text-xs font-bold text-text-primary">
                    معاينة اللقطة — <span dir="ltr" className="font-mono">{fmtTime(previewMoment.startSec)} → {fmtTime(previewMoment.endSec)}</span>
                  </span>
                </div>
                <div className="flex items-center gap-1.5">
                  <div className="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-0.5 text-[10px] font-bold">
                    <button
                      type="button"
                      data-testid="hook-preview-mode-native"
                      onClick={() => {
                        setRendered(null);
                        setPreviewMode("native");
                        setPreviewLoading(previewMode !== "native" || !!rendered);
                        setPreviewError(null);
                      }}
                      className={`rounded-md px-2 py-1 transition ${
                        previewMode === "native" && !rendered ? "bg-accent-600 text-white" : "text-slate-600 hover:text-slate-900"
                      }`}
                    >
                      الأصل بالصوت
                    </button>
                    <button
                      type="button"
                      hidden={!youtubePreviewSrc}
                      data-testid="hook-preview-mode-youtube"
                      onClick={() => {
                        setPreviewMode("youtube");
                        setPreviewLoading(false);
                        setPreviewError(null);
                      }}
                      className={`rounded-md px-2 py-1 transition ${
                        previewMode === "youtube" ? "bg-accent-600 text-white" : "text-slate-600 hover:text-slate-900"
                      }`}
                    >
                      مشغّل يوتيوب
                    </button>
                  </div>
                  {youtubeWatchUrl && (
                    <a
                      href={youtubeWatchUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-[10px] font-semibold text-slate-600 hover:bg-slate-50 hover:text-slate-900"
                    >
                      <ExternalLink className="h-3 w-3" />
                      يوتيوب
                    </a>
                  )}
                  <button
                    type="button"
                    onClick={() => setPreviewMomentIndex(null)}
                    aria-label="إغلاق المعاينة"
                    className="rounded-lg p-1 text-text-tertiary hover:bg-background-secondary-default"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>

              {editedSrc && (
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  <button type="button" disabled={previewMode === "native" && rendered === editedSrc && !previewError}
                    onClick={() => openPreview(previewMomentIndex!, editedSrc)}
                    className="rounded-lg bg-accent-600 px-3 py-2 font-bold text-white disabled:opacity-60">
                    معاينة التعديلات بالصوت
                  </button>
                  <span role="status">
                    {rendered && rendered !== editedSrc && previewMode === "native"
                      ? "تغيّرت الإعدادات. اضغط لتحديث المعاينة."
                      : "لقطة واحدة حتى ٣٠ ثانية ثم بداية المقطع بدون القالب"}
                  </span>
                </div>
              )}
              <div className="relative aspect-video overflow-hidden rounded-xl bg-slate-950">
                {previewMode === "native" && nativePreviewSrc ? (
                  <>
                    {previewLoading && !previewError && (
                      <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 bg-slate-950/90 text-white">
                        <Loader2 className="h-6 w-6 animate-spin text-accent-400" />
                        <span className="text-xs font-semibold">
                          جاري تجهيز معاينة الـ {Math.max(1, Math.round(previewMoment.endSec - previewMoment.startSec))} ثواني بالصوت...
                        </span>
                      </div>
                    )}
                    {previewError && (
                      <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 bg-slate-950/95 p-4 text-center text-white">
                        <p className="text-xs font-semibold text-rose-300">{previewError}</p>
                        <div className="flex items-center gap-2">
                          <button
                            type="button"
                            onClick={() => openPreview(previewMomentIndex!, rendered)}
                            className="rounded-lg bg-accent-600 px-3 py-1.5 text-[11px] font-bold text-white hover:bg-accent-700"
                          >
                            إعادة المحاولة
                          </button>
                          {youtubeWatchUrl && (
                            <a
                              href={youtubeWatchUrl}
                              target="_blank"
                              rel="noreferrer"
                              className="rounded-lg border border-slate-600 px-3 py-1.5 text-[11px] font-bold text-slate-200 hover:bg-slate-800"
                            >
                              فتح على يوتيوب
                            </a>
                          )}
                        </div>
                      </div>
                    )}
                    <video
                      key={`${nativePreviewSrc}#${previewAttempt}`}
                      data-testid="hook-preview-video"
                      src={nativePreviewSrc}
                      controls
                      loop={!!rendered}
                      autoPlay
                      playsInline
                      onLoadedData={() => {
                        setPreviewLoading(false);
                        setPreviewError(null);
                      }}
                      onError={() => {
                        setPreviewLoading(false);
                        setPreviewError("تعذر تجهيز المعاينة. تحقق من المصدر وأعد المحاولة.");
                      }}
                      className="h-full w-full object-contain"
                    />
                  </>
                ) : (
                  youtubePreviewSrc && (
                    <iframe
                      key={youtubePreviewSrc}
                      data-testid="hook-preview-player"
                      src={youtubePreviewSrc}
                      title={`معاينة لقطة الهوك ${previewMomentIndex! + 1}`}
                      allow="autoplay; encrypted-media; picture-in-picture; web-share"
                      referrerPolicy="strict-origin-when-cross-origin"
                      allowFullScreen
                      className="h-full w-full border-0"
                    />
                  )
                )}
              </div>
              <p className="text-[10px] text-text-tertiary">
                المعاينة بتسحب الجزء المحدد فقط (ثواني معدودة بالصوت) — البرنامج مش بينزّل الفيديو كاملًا.
              </p>
            </section>
          )}

          {/* Dynamic Style Controls (Badge Text, Corner, Visual Filter, Transition) */}
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-5">
            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              نص الشارة
              <input
                type="text"
                value={config.badgeText}
                onChange={(e) => onChange({ ...config, badgeText: e.target.value })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              />
            </label>

            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              مكان الشارة
              <select
                value={config.badgePosition}
                onChange={(e) => onChange({ ...config, badgePosition: e.target.value as CornerPosition })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              >
                <option value="topRight">أعلى اليمين</option>
                <option value="topLeft">أعلى اليسار</option>
                <option value="bottomRight">أسفل اليمين</option>
                <option value="bottomLeft">أسفل اليسار</option>
              </select>
            </label>

            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              فلتر الهوك
              <select
                value={config.visualFilter}
                onChange={(e) => onChange({ ...config, visualFilter: e.target.value as HookVisualFilter })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              >
                <option value="monochrome">أبيض وأسود مع عنوان أصفر</option>
                <option value="cinematicContrast">سينمائي حاد</option>
                <option value="dramaticNoir">درامي غامق</option>
                <option value="warmHighlight">دافئ ذهبي</option>
                <option value="none">بدون فلتر</option>
              </select>
            </label>

            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              حركة الانتقال
              <select
                value={config.transition}
                onChange={(e) => onChange({ ...config, transition: e.target.value as HookTransition })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              >
                <option value="glitch">جليتش سريع بين اللقطات وعند النهاية</option>
                <option value="lightPulse">ومضة ضوئية بين اللقطات وعند النهاية</option>
                <option value="smoothLeft">انزلاق ناعم لليسار</option>
                <option value="whiteFlash">فلاش أبيض ⚡</option>
                <option value="fastDipToBlack">ومضة سوداء سريعة</option>
                <option value="crossfade">تلاشي ناعم</option>
              </select>
            </label>

            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              <input type="checkbox" checked={config.openingImpact ?? false}
                onChange={(e) => onChange({ ...config, openingImpact: e.target.checked })} />
              {" "}ضربة صوتية في بداية الهوك
            </label>
            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              قص السكتات داخل الهوك
              <select
                value={hookSilenceMode}
                onChange={(e) => {
                  const mode = e.target.value as keyof typeof SILENCE_PRESET_CONFIGS;
                  onChange({ ...config, silence: { ...SILENCE_PRESET_CONFIGS[mode] } });
                }}
                data-testid="hook-silence-mode"
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              >
                <option value="off">بدون قص</option>
                <option value="auto">تلقائي — قص متوازن</option>
                <option value="fast">سريع — قص أكثر</option>
              </select>
            </label>
          </div>
        </div>
      )}
    </div>
  );
};

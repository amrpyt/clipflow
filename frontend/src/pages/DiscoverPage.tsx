import React, { useEffect, useState } from "react";
import {
  Check,
  ChevronDown,
  ChevronUp,
  ClipboardPaste,
  Copy,
  FileText,
  Layers,
  Loader2,
  Plus,
  Sparkles,
  Trash2,
  Upload,
  Zap,
} from "lucide-react";
import { api } from "../api";
import { Timeline, peaksFromTranscript } from "../editor/Timeline";
import {
  fmtTime,
  type ChannelBinding,
  type CompositionDocument,
  type ParsedClipRange,
  type QualityPreset,
  type TranscriptSegment,
  type VideoMetadata,
} from "../types";

interface Props {
  compositions: CompositionDocument[];
  bindings: ChannelBinding[];
  maxConcurrentDownloads: number;
  onChangeMaxDownloads: (n: number) => void;
  onNotify: (msg: string) => void;
  onRefreshBindings: () => void;
  onJobsQueued: () => void;
}

const URL_EXTRACT_RE = /https?:\/\/[^\s|]+/;

export const DiscoverPage: React.FC<Props> = ({
  compositions,
  bindings,
  maxConcurrentDownloads,
  onChangeMaxDownloads,
  onNotify,
  onRefreshBindings,
  onJobsQueued,
}) => {
  const [inputText, setInputText] = useState("");
  const [clips, setClips] = useState<ParsedClipRange[]>([]);
  const [quality, setQuality] = useState<QualityPreset>("mp41080");
  const [templateId, setTemplateId] = useState<string>(compositions[0]?.templateId ?? "");
  const [resolvedReason, setResolvedReason] = useState<string | null>(null);
  const [enqueuing, setEnqueuing] = useState(false);

  // Optional single-video inspection (Transcript + Interactive Timeline + AI Prompt)
  const [analyzing, setAnalyzing] = useState(false);
  const [meta, setMeta] = useState<VideoMetadata | null>(null);
  const [segments, setSegments] = useState<TranscriptSegment[]>([]);
  const [showTranscript, setShowTranscript] = useState(false);
  const [trimStart, setTrimStart] = useState(0);
  const [trimEnd, setTrimEnd] = useState(60);
  const [goal, setGoal] = useState("أقوى المكالمات والمقاطع المثيرة التي تجيب مشاهدات عالية");
  const [copiedPrompt, setCopiedPrompt] = useState(false);
  const [copiedTranscript, setCopiedTranscript] = useState(false);

  // YouTube bot-check recovery
  const [uploadingCookies, setUploadingCookies] = useState(false);
  const [watchingDownloads, setWatchingDownloads] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!templateId && compositions.length > 0) {
      setTemplateId(compositions[0].templateId);
    }
  }, [compositions, templateId]);

  // Auto-select bound template when channel is detected
  useEffect(() => {
    const ch = meta?.channel?.trim();
    if (!ch) return;
    const match = bindings.find((b) => b.channelKey.toLowerCase() === ch.toLowerCase());
    if (match && compositions.some((c) => c.templateId === match.templateId)) {
      setTemplateId(match.templateId);
      setResolvedReason(`مربوط تلقائياً بقناة «${ch}»`);
    }
  }, [meta?.channel, bindings, compositions]);

  const firstDetectedUrl = inputText.match(URL_EXTRACT_RE)?.[0] ?? meta?.url ?? "";
  const isBotCheck = Boolean(error && /confirm you.?re not a bot|cookies|sign in/i.test(error));

  async function runAnalyze(target: string) {
    if (!target.trim()) return;
    setError(null);
    setSuccessMsg(null);
    setAnalyzing(true);
    try {
      const res = await api.analyzeVideo(target.trim());
      setMeta(res.metadata);
      setSegments(res.transcript);
      setTrimStart(0);
      setTrimEnd(Math.max(10, Math.min(res.metadata.durationSec || 60, 120)));
      onNotify("تم جلب الفيديو والتايم لاين والترانسكريبت!");
    } catch (err) {
      setError(err instanceof Error ? err.message : "تعذر قراءة الفيديو");
    } finally {
      setAnalyzing(false);
    }
  }

  async function handleAddToQueueList() {
    const raw = inputText.trim();
    if (!raw) return;
    setError(null);
    const { clips: parsed } = await api.parseBulk(raw);
    if (parsed.length === 0) {
      setError("الصق لينك يوتيوب واحد أو أكتر (كل لينك في سطر)، أو توقيتات مثل: 10:15 - 24:30 | عنوان الكليب");
      return;
    }
    // Attach analyzed video URL to any timestamp-only entries
    const enriched = parsed.map((c) => ({
      ...c,
      url: c.url || meta?.url || null,
    }));
    setClips((prev) => [...prev, ...enriched]);
    setInputText("");
    onNotify(`تمت إضافة ${enriched.length} ${enriched.length === 1 ? "فيديو/كليب" : "فيديوهات/كليبس"} للقائمة!`);
  }

  async function handleQuickPaste() {
    try {
      const clip = await navigator.clipboard.readText();
      if (clip) {
        setInputText((prev) => (prev.trim() ? `${prev.trim()}\n${clip.trim()}` : clip.trim()));
      }
    } catch {
      // clipboard permission denied
    }
  }

  async function handleEnqueueAll() {
    // Auto-parse anything still typed in the box if user clicks Start directly!
    let list = [...clips];
    if (inputText.trim()) {
      const { clips: parsed } = await api.parseBulk(inputText.trim());
      if (parsed.length > 0) {
        list = [...list, ...parsed.map((c) => ({ ...c, url: c.url || meta?.url || null }))];
      }
    }
    if (list.length === 0) {
      setError("الصق لينك فيديو واحد أو أكتر الأول.");
      return;
    }
    const missingUrl = list.some((c) => !(c.url || meta?.url));
    if (missingUrl) {
      setError("فيه توقيت بدون لينك فيديو — الصق لينك الفيديو مع التوقيت أو اعمل استخراج للفيديو الأول.");
      return;
    }

    setEnqueuing(true);
    setError(null);
    try {
      await api.enqueueBulk(
        list.map((c) => ({
          url: (c.url || meta?.url || "").trim(),
          title: c.title,
          startSec: c.startSec,
          endSec: c.endSec,
        })),
        quality,
        templateId || null,
      );
      setClips([]);
      setInputText("");
      onJobsQueued();
    } catch (err) {
      setError(err instanceof Error ? err.message : "تعذر بدء التحميل");
    } finally {
      setEnqueuing(false);
    }
  }

  async function handleQuickCookiesUpload(file: File | undefined) {
    if (!file) return;
    setUploadingCookies(true);
    try {
      await api.uploadCookies(file);
      setError(null);
      setSuccessMsg("تم تفعيل يوتيوب بنجاح!");
      if (firstDetectedUrl) await runAnalyze(firstDetectedUrl);
    } catch (err) {
      setError(err instanceof Error ? err.message : "فشل رفع الملف");
    } finally {
      setUploadingCookies(false);
    }
  }

  async function handleAutoWatchCookies() {
    window.open("https://www.youtube.com", "_blank");
    setWatchingDownloads(true);
    const deadline = Date.now() + 90_000;
    while (Date.now() < deadline) {
      try {
        const res = await api.autoImportCookies();
        if (res.found) {
          setWatchingDownloads(false);
          setError(null);
          setSuccessMsg("تم ربط يوتيوب تلقائياً!");
          if (firstDetectedUrl) await runAnalyze(firstDetectedUrl);
          return;
        }
      } catch {
        // continue polling
      }
      await new Promise((r) => setTimeout(r, 2000));
    }
    setWatchingDownloads(false);
  }

  async function handleCopyPrompt() {
    if (!meta) return;
    const { prompt } = await api.buildClipPrompt(meta.title, goal, segments);
    await navigator.clipboard.writeText(prompt);
    setCopiedPrompt(true);
    onNotify("تم نسخ البرومبت + الترانسكريبت! الصقه في ChatGPT أو Gemini");
    setTimeout(() => setCopiedPrompt(false), 2500);
  }

  async function handleCopyTranscriptOnly() {
    const text = segments.map((s) => `[${fmtTime(s.startSec)}] ${s.text}`).join("\n");
    await navigator.clipboard.writeText(text);
    setCopiedTranscript(true);
    onNotify("تم نسخ الترانسكريبت!");
    setTimeout(() => setCopiedTranscript(false), 2000);
  }

  const totalReadyToStart = clips.length;

  return (
    <div className="mx-auto max-w-4xl space-y-5">
      {/* Unified Smart Workspace: 1 Box for 1 Video, Many Videos, or Timestamps */}
      <section className="space-y-4 rounded-3xl border border-slate-200 bg-white p-6 shadow-sm">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h1 className="text-lg font-extrabold text-slate-900">
              تحميل وتجهيز الفيديوهات والكليبس بالتوازي
            </h1>
            <p className="text-xs text-slate-500">
              الصق لينك واحد أو عدة لينكات (كل لينك في سطر) أو توقيتات — هيحملهم ويجهزهم مع بعض بالتوازي.
            </p>
          </div>
          <button
            type="button"
            onClick={handleQuickPaste}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-100"
          >
            <ClipboardPaste className="h-3.5 w-3.5" />
            لصق من الحافظة
          </button>
        </div>

        <textarea
          rows={4}
          dir="auto"
          data-testid="unified-links-input"
          value={inputText}
          onChange={(e) => setInputText(e.target.value)}
          placeholder={
            "أمثلة (كل سطر فيديو أو كليب):\nhttps://youtu.be/VIDEO_1\nhttps://youtu.be/VIDEO_2 10:15 - 24:30 | أقوى مكالمة\n10:15 - 24:30 | مقطع من الفيديو المفتوح"
          }
          className="w-full rounded-2xl border border-slate-300 bg-slate-50/70 p-4 font-mono text-xs leading-relaxed text-slate-900 placeholder:text-slate-400 focus:border-violet-500 focus:bg-white focus:outline-none"
        />

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="add-to-queue-list-btn"
            disabled={!inputText.trim()}
            onClick={handleAddToQueueList}
            className="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2.5 text-xs font-semibold text-white shadow-sm hover:bg-slate-800 disabled:opacity-40"
          >
            <Plus className="h-4 w-4" />
            إضافة للقائمة
          </button>

          <button
            type="button"
            data-testid="inspect-video-btn"
            disabled={analyzing || !firstDetectedUrl}
            onClick={() => runAnalyze(firstDetectedUrl)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-indigo-200 bg-indigo-50 px-4 py-2.5 text-xs font-semibold text-indigo-700 hover:bg-indigo-100 disabled:opacity-40"
          >
            {analyzing ? <Loader2 className="h-4 w-4 animate-spin" /> : <Sparkles className="h-4 w-4" />}
            استخراج التايم لاين والترانسكريبت (اختياري)
          </button>
        </div>

        {/* Friendly Error / 1-Click YouTube Activation */}
        {error && (
          <div className="rounded-2xl border border-rose-200 bg-rose-50 p-4 text-sm text-rose-800">
            {isBotCheck ? (
              <div className="space-y-3">
                <p className="font-semibold text-amber-950">يوتيوب طالب تأكيد سريع مرة واحدة على جهازك:</p>
                <div className="flex flex-wrap items-center gap-2">
                  <a
                    href="https://chromewebstore.google.com/detail/get-cookies-txt-locally/cclelndahbckbenkjhflpdbgdldlbecc"
                    target="_blank"
                    rel="noreferrer"
                    className="rounded-xl border border-amber-300 bg-white px-3.5 py-2 text-xs font-semibold text-amber-900 hover:bg-amber-100"
                  >
                    1) إضافة Chrome
                  </a>
                  <button
                    type="button"
                    onClick={handleAutoWatchCookies}
                    disabled={watchingDownloads}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-amber-600 px-4 py-2 text-xs font-semibold text-white hover:bg-amber-700 disabled:opacity-60"
                  >
                    {watchingDownloads && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                    {watchingDownloads ? "مستني تضغط Export..." : "2) افتح يوتيوب واسحب تلقائياً"}
                  </button>
                  <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50">
                    {uploadingCookies ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Upload className="h-3.5 w-3.5" />}
                    اختيار الملف
                    <input
                      type="file"
                      accept=".txt"
                      className="hidden"
                      onChange={(e) => handleQuickCookiesUpload(e.target.files?.[0])}
                    />
                  </label>
                </div>
              </div>
            ) : (
              <p className="text-xs">{error}</p>
            )}
          </div>
        )}

        {successMsg && (
          <div className="rounded-2xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-xs font-medium text-emerald-800">
            {successMsg}
          </div>
        )}

        {/* Optional Video Card + Interactive Timeline + AI Prompt */}
        {meta && (
          <div className="space-y-4 rounded-2xl border border-slate-200 bg-slate-50/70 p-4">
            <div className="flex flex-col gap-4 sm:flex-row sm:items-center">
              {meta.thumbnailUrl && (
                <img
                  src={meta.thumbnailUrl}
                  alt={meta.title}
                  className="h-20 w-36 shrink-0 rounded-xl border border-slate-200 object-cover"
                />
              )}
              <div className="min-w-0 flex-1 space-y-1">
                <h2 className="line-clamp-2 text-sm font-bold text-slate-900">{meta.title}</h2>
                <p className="text-xs text-slate-500">
                  {meta.channel} • المدة {fmtTime(meta.durationSec)} • {segments.length} سطر كلام
                </p>
              </div>
            </div>

            {meta.durationSec > 0 && (
              <div className="space-y-2 border-t border-slate-200 pt-3">
                <Timeline
                  durationSec={meta.durationSec}
                  startSec={trimStart}
                  endSec={trimEnd}
                  peaks={peaksFromTranscript(segments, meta.durationSec, 120)}
                  onChangeRange={(s, e) => {
                    setTrimStart(s);
                    setTrimEnd(e);
                  }}
                />
                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    data-testid="timeline-add-clip-btn"
                    onClick={() => {
                      const title = `${meta.title.slice(0, 45)} (${fmtTime(trimStart)}-${fmtTime(trimEnd)})`;
                      setClips((prev) => [
                        ...prev,
                        { url: meta.url, title, startSec: trimStart, endSec: trimEnd },
                      ]);
                      onNotify(`تمت إضافة المقطع ${fmtTime(trimStart)} → ${fmtTime(trimEnd)}`);
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-2 text-xs font-semibold text-white hover:bg-indigo-700"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    إضافة المقطع المحدد للقائمة
                  </button>
                  {segments.length > 0 && (
                    <button
                      type="button"
                      data-testid="timeline-export-srt-btn"
                      onClick={async () => {
                        const res = await api.exportSrt(segments, trimStart, trimEnd);
                        const blob = new Blob([res.srt], { type: "text/plain;charset=utf-8" });
                        const dl = URL.createObjectURL(blob);
                        const a = document.createElement("a");
                        a.href = dl;
                        a.download = `clip-${Math.round(trimStart)}-${Math.round(trimEnd)}.srt`;
                        a.click();
                        URL.revokeObjectURL(dl);
                        onNotify(`تم تحميل ملف SRT (${res.cueCount} جملة)`);
                      }}
                      className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-100"
                    >
                      <FileText className="h-3.5 w-3.5" />
                      تحميل ترجمة SRT
                    </button>
                  )}
                </div>
              </div>
            )}

            <div className="space-y-2 border-t border-slate-200 pt-3">
              <input
                type="text"
                value={goal}
                onChange={(e) => setGoal(e.target.value)}
                placeholder="عايز تطلّع كليبس لإيه بالظبط؟"
                className="w-full rounded-xl border border-slate-300 bg-white px-3.5 py-2 text-xs text-slate-800 focus:border-violet-500 focus:outline-none"
              />
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={handleCopyPrompt}
                  className="inline-flex flex-1 items-center justify-center gap-2 rounded-xl bg-emerald-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-emerald-700"
                >
                  {copiedPrompt ? <Check className="h-4 w-4" /> : <Sparkles className="h-4 w-4" />}
                  {copiedPrompt ? "اتنسخ! الصقه في ChatGPT أو Gemini" : "نسخ البرومبت + الترانسكريبت"}
                </button>
                <button
                  type="button"
                  onClick={handleCopyTranscriptOnly}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-100"
                >
                  {copiedTranscript ? <Check className="h-3.5 w-3.5 text-emerald-600" /> : <Copy className="h-3.5 w-3.5" />}
                  النص فقط
                </button>
                <button
                  type="button"
                  onClick={() => setShowTranscript((v) => !v)}
                  className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs text-slate-600 hover:bg-slate-100"
                >
                  عرض النص
                  {showTranscript ? <ChevronUp className="h-3.5 w-3.5" /> : <ChevronDown className="h-3.5 w-3.5" />}
                </button>
              </div>
            </div>

            {showTranscript && (
              <div className="max-h-52 space-y-1 overflow-y-auto rounded-xl border border-slate-200 bg-white p-3 text-xs">
                {segments.length === 0 ? (
                  <p className="py-4 text-center text-slate-400">مفيش ترجمة متاحة للفيديو ده.</p>
                ) : (
                  segments.slice(0, 300).map((seg, idx) => (
                    <div key={idx} className="flex gap-2 py-0.5">
                      <span className="shrink-0 font-mono text-violet-600">[{fmtTime(seg.startSec)}]</span>
                      <span className="text-slate-700">{seg.text}</span>
                    </div>
                  ))
                )}
              </div>
            )}
          </div>
        )}

        {/* Queued Clips List */}
        {clips.length > 0 && (
          <div className="space-y-2 rounded-2xl border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold text-slate-700">
                قائمة التحميل الجاهزة ({clips.length})
              </span>
              <button
                type="button"
                onClick={() => setClips([])}
                className="text-xs font-medium text-rose-600 hover:underline"
              >
                مسح الكل
              </button>
            </div>
            <div className="grid gap-2 sm:grid-cols-2">
              {clips.map((c, idx) => (
                <div
                  key={idx}
                  className="flex items-center justify-between gap-2 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs"
                >
                  <div className="min-w-0">
                    <p className="truncate font-semibold text-slate-900">{c.title}</p>
                    <p dir="ltr" className="font-mono text-[11px] text-violet-600">
                      {c.startSec === 0 && c.endSec === 0
                        ? "فيديو كامل"
                        : `${fmtTime(c.startSec)} → ${fmtTime(c.endSec)}`}
                    </p>
                    {c.url && <p dir="ltr" className="truncate font-mono text-[10px] text-slate-400">{c.url}</p>}
                  </div>
                  <button
                    type="button"
                    onClick={() => setClips((prev) => prev.filter((_, i) => i !== idx))}
                    className="text-slate-400 hover:text-rose-600"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Parallel Download Controls + Start CTA */}
        <div className="grid gap-3 border-t border-slate-100 pt-4 sm:grid-cols-4">
          <div>
            <label className="mb-1 block text-xs font-medium text-slate-600">الجودة</label>
            <select
              value={quality}
              onChange={(e) => setQuality(e.target.value as QualityPreset)}
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2.5 text-xs font-medium text-slate-900"
            >
              <option value="mp41080">عالية 1080p (موصى به)</option>
              <option value="mp4720">متوسطة 720p (سريعة)</option>
              <option value="mp4480">خفيفة 480p</option>
            </select>
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-slate-600">شكل الفيديو (التمبلت)</label>
            <select
              data-testid="discover-template-select"
              value={templateId}
              onChange={(e) => {
                setTemplateId(e.target.value);
                setResolvedReason(null);
              }}
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2.5 text-xs font-medium text-slate-900"
            >
              <option value="">بدون تمبلت (قص فقط)</option>
              {compositions.map((c) => (
                <option key={c.templateId} value={c.templateId}>
                  {c.name}
                </option>
              ))}
            </select>
            {(() => {
              const sel = compositions.find((c) => c.templateId === templateId);
              if (!sel) return null;
              return (
                <div className="mt-1 flex flex-wrap items-center gap-1 text-[10px] text-slate-500">
                  {resolvedReason && (
                    <span className="rounded-full bg-indigo-50 px-1.5 py-0.5 font-semibold text-indigo-700">
                      {resolvedReason}
                    </span>
                  )}
                  {meta?.channel && (
                    <button
                      type="button"
                      onClick={async () => {
                        await api.saveBinding(meta.channel, sel.templateId);
                        onRefreshBindings();
                        setResolvedReason(`مربوط تلقائياً بقناة «${meta.channel}»`);
                        onNotify(`تم ربط قناة "${meta.channel}" بقالب "${sel.name}"`);
                      }}
                      className="font-semibold text-indigo-600 hover:underline"
                    >
                      ربط بالقناة دائماً
                    </button>
                  )}
                </div>
              );
            })()}
          </div>

          <div>
            <label className="mb-1 flex items-center gap-1 text-xs font-medium text-slate-600">
              <Zap className="h-3 w-3 text-amber-500" />
              التحميل المتوازي
            </label>
            <select
              data-testid="parallel-downloads-select"
              value={maxConcurrentDownloads}
              onChange={(e) => onChangeMaxDownloads(Number(e.target.value))}
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2.5 text-xs font-medium text-slate-900"
            >
              <option value={1}>فيديو واحد في المرة</option>
              <option value={2}>2 فيديوهات معاً</option>
              <option value={3}>3 فيديوهات معاً (موصى به)</option>
              <option value={4}>4 فيديوهات معاً (سريع)</option>
              <option value={6}>6 فيديوهات معاً (أقصى سرعة)</option>
            </select>
          </div>

          <div className="flex items-end">
            <button
              type="button"
              data-testid="start-bulk-btn"
              onClick={handleEnqueueAll}
              disabled={enqueuing || (totalReadyToStart === 0 && !inputText.trim())}
              className="inline-flex w-full items-center justify-center gap-2 rounded-xl bg-violet-600 px-4 py-2.5 text-sm font-semibold text-white shadow-sm transition hover:bg-violet-700 disabled:opacity-40"
            >
              {enqueuing ? <Loader2 className="h-4 w-4 animate-spin" /> : <Layers className="h-4 w-4" />}
              ابدأ الآن {totalReadyToStart > 0 ? `(${totalReadyToStart})` : ""}
            </button>
          </div>
        </div>
      </section>
    </div>
  );
};

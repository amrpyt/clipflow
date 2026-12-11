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
  Play,
  Plus,
  Sparkles,
  Trash2,
  Upload,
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
  onNotify: (msg: string) => void;
  onRefreshBindings: () => void;
  onJobsQueued: () => void;
}

export const DiscoverPage: React.FC<Props> = ({
  compositions,
  bindings,
  onNotify,
  onRefreshBindings,
  onJobsQueued,
}) => {
  const [url, setUrl] = useState("");
  const [analyzing, setAnalyzing] = useState(false);
  const [uploadingCookies, setUploadingCookies] = useState(false);
  const [watchingDownloads, setWatchingDownloads] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);

  const [meta, setMeta] = useState<VideoMetadata | null>(null);
  const [segments, setSegments] = useState<TranscriptSegment[]>([]);
  const [showTranscript, setShowTranscript] = useState(false);
  const [trimStart, setTrimStart] = useState(0);
  const [trimEnd, setTrimEnd] = useState(60);

  const [goal, setGoal] = useState("أقوى المكالمات والمقاطع المثيرة التي تجيب مشاهدات عالية");
  const [copiedPrompt, setCopiedPrompt] = useState(false);
  const [copiedTranscript, setCopiedTranscript] = useState(false);

  const [bulkText, setBulkText] = useState("");
  const [clips, setClips] = useState<ParsedClipRange[]>([]);
  const [quality, setQuality] = useState<QualityPreset>("mp41080");
  const [templateId, setTemplateId] = useState<string>(compositions[0]?.templateId ?? "");
  const [resolvedReason, setResolvedReason] = useState<string | null>(null);
  const [enqueuing, setEnqueuing] = useState(false);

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

  // Compact optional drawer for unlisted video transcript
  const [showQuickTranscript, setShowQuickTranscript] = useState(false);
  const [quickUrl, setQuickUrl] = useState("");
  const [quickLoading, setQuickLoading] = useState(false);
  const [quickText, setQuickText] = useState<string | null>(null);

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
    } catch (err) {
      setError(err instanceof Error ? err.message : "تعذر قراءة الفيديو");
    } finally {
      setAnalyzing(false);
    }
  }

  async function handleQuickCookiesUpload(file: File | undefined) {
    if (!file) return;
    setUploadingCookies(true);
    try {
      await api.uploadCookies(file);
      setError(null);
      setSuccessMsg("تم تفعيل يوتيوب بنجاح! جاري قراءة الفيديو...");
      if (url.trim()) await runAnalyze(url);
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
          setSuccessMsg("تم ربط يوتيوب تلقائياً! جاري قراءة الفيديو...");
          if (url.trim()) await runAnalyze(url);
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

  async function parseAndAdd(raw: string) {
    if (!raw.trim()) return;
    const { clips: parsed } = await api.parseBulk(raw);
    if (parsed.length === 0) {
      setError("اكتب التوقيتات بالشكل ده: 10:15 - 24:30 | عنوان الكليب");
      return;
    }
    setError(null);
    setClips((prev) => [...prev, ...parsed]);
    setBulkText("");
    onNotify(`تم استخراج ${parsed.length} كليب جاهز للتشغيل`);
  }

  async function handleParseBulk() {
    await parseAndAdd(bulkText);
  }

  async function handleEnqueueAll() {
    const fallbackUrl = meta?.url || url.trim();
    if (clips.length === 0) {
      setError("أضف رابط أو توقيت كليب واحد على الأقل.");
      return;
    }
    const missingUrl = clips.some((c) => !c.url && !fallbackUrl);
    if (missingUrl) {
      setError("حط رابط فيديو اليوتيوب فوق أو الصق الرابط في نفس السطر.");
      return;
    }
    setEnqueuing(true);
    setError(null);
    try {
      const payload = clips.map((c) => ({
        url: c.url || fallbackUrl,
        title: c.title,
        startSec: c.startSec,
        endSec: c.endSec,
      }));
      await api.enqueueBulk(payload, quality, templateId || null);
      setClips([]);
      onJobsQueued();
    } catch (err) {
      setError(err instanceof Error ? err.message : "فشل بدء المعالجة");
    } finally {
      setEnqueuing(false);
    }
  }

  async function handleQuickTranscript(e: React.FormEvent) {
    e.preventDefault();
    if (!quickUrl.trim()) return;
    setQuickLoading(true);
    try {
      const res = await api.fetchTranscript(quickUrl.trim());
      setQuickText(res.text || "لا توجد ترجمة متاحة لهذا الفيديو حالياً.");
    } catch (err) {
      setError(err instanceof Error ? err.message : "تعذر جلب الترانسكريبت");
    } finally {
      setQuickLoading(false);
    }
  }

  const isBotCheck = error && (error.includes("Sign in to confirm") || error.includes("not a bot"));

  return (
    <div className="mx-auto max-w-4xl space-y-6">
      {/* Hero Step 1: Paste YouTube Link */}
      <section className="rounded-3xl border border-slate-200 bg-white p-6 shadow-sm">
        <div className="mb-4 text-center">
          <h1 className="text-2xl font-bold text-slate-900">حوّل أي فيديو طويل لكليبس جاهزة للنشر</h1>
          <p className="mt-1 text-sm text-slate-500">
            حط رابط الفيديو، انسخ البرومبت لـ ChatGPT أو Gemini، والصق التوقيتات والباقي علينا.
          </p>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            runAnalyze(url);
          }}
          className="flex flex-col gap-2.5 sm:flex-row"
        >
          <div className="relative flex flex-1 items-center">
            <input
              type="url"
              dir="ltr"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="https://www.youtube.com/watch?v=..."
              className="w-full rounded-2xl border border-slate-300 bg-slate-50/50 py-3 pl-20 pr-4 text-sm text-slate-900 placeholder-slate-400 focus:border-violet-500 focus:bg-white focus:outline-none focus:ring-4 focus:ring-violet-500/10"
            />
            <button
              type="button"
              onClick={async () => {
                const txt = await navigator.clipboard.readText().catch(() => "");
                if (txt.trim()) {
                  setUrl(txt.trim());
                  onNotify("تم لصق الرابط!");
                }
              }}
              className="absolute left-2 inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100"
            >
              <ClipboardPaste className="h-3.5 w-3.5" />
              لصق
            </button>
          </div>
          <button
            type="submit"
            disabled={analyzing || !url.trim()}
            className="inline-flex items-center justify-center gap-2 rounded-2xl bg-violet-600 px-6 py-3 text-sm font-semibold text-white shadow-sm transition hover:bg-violet-700 disabled:opacity-50"
          >
            {analyzing ? <Loader2 className="h-4 w-4 animate-spin" /> : <Play className="h-4 w-4" />}
            هات الفيديو
          </button>
        </form>

        {/* Friendly Error / 1-Click YouTube Activation */}
        {error && (
          <div className="mt-4 rounded-2xl border border-rose-200 bg-rose-50 p-4 text-sm text-rose-800">
            {isBotCheck ? (
              <div className="space-y-3">
                <p className="font-semibold text-amber-950">
                  يوتيوب طالب تأكيد سريع مرة واحدة على جهازك:
                </p>
                <p className="text-xs leading-relaxed text-amber-900">
                  ثبّت إضافة Chrome الرسمية، وبعدها اضغط الزرار التاني وادوس <strong>Export</strong> على يوتيوب — وهنسحبه تلقائياً ونشغّل الفيديو فوراً!
                </p>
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
          <div className="mt-4 rounded-2xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-xs font-medium text-emerald-800">
            {successMsg}
          </div>
        )}

        {/* Video Card + 1-Click Prompt Copy */}
        {meta && (
          <div className="mt-5 space-y-4 rounded-2xl border border-slate-200 bg-slate-50/70 p-4">
            <div className="flex flex-col gap-4 sm:flex-row sm:items-center">
              {meta.thumbnailUrl && (
                <img
                  src={meta.thumbnailUrl}
                  alt={meta.title}
                  className="h-24 w-40 shrink-0 rounded-xl border border-slate-200 object-cover"
                />
              )}
              <div className="min-w-0 flex-1 space-y-1">
                <h2 className="line-clamp-2 text-base font-bold text-slate-900">{meta.title}</h2>
                <p className="text-xs text-slate-500">
                  {meta.channel} • المدة {fmtTime(meta.durationSec)} • {segments.length} سطر كلام
                </p>
              </div>
            </div>

            {/* Interactive Timeline & Waveform */}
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
                      تحميل ترجمة SRT للمقطع
                    </button>
                  )}
                </div>
              </div>
            )}

            <div className="space-y-2.5 border-t border-slate-200 pt-3">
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
                  className="inline-flex flex-1 items-center justify-center gap-2 rounded-xl bg-emerald-600 px-4 py-2.5 text-xs font-semibold text-white shadow-sm hover:bg-emerald-700"
                >
                  {copiedPrompt ? <Check className="h-4 w-4" /> : <Sparkles className="h-4 w-4" />}
                  {copiedPrompt ? "اتنسخ! الصقه في ChatGPT أو Gemini" : "نسخ البرومبت + الترانسكريبت لـ ChatGPT / Gemini"}
                </button>
                <button
                  type="button"
                  onClick={handleCopyTranscriptOnly}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3.5 py-2.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
                >
                  {copiedTranscript ? <Check className="h-3.5 w-3.5 text-emerald-600" /> : <Copy className="h-3.5 w-3.5" />}
                  الترانسكريبت فقط
                </button>
                <button
                  type="button"
                  onClick={() => setShowTranscript((v) => !v)}
                  className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-2.5 text-xs text-slate-600 hover:bg-slate-100"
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
      </section>

      {/* Step 2: Paste AI Timestamps & Run Bulk */}
      <section className="rounded-3xl border border-slate-200 bg-white p-6 shadow-sm space-y-4">
        <div>
          <h2 className="text-base font-bold text-slate-900">الصق التوقيتات أو عدة روابط يوتيوب للتشغيل بالتوازي</h2>
          <p className="text-xs text-slate-500">
            الصق رد ChatGPT / Gemini (<code dir="ltr" className="text-violet-700">10:15 - 24:30 | عنوان</code>) أو الصق عدة روابط يوتيوب مختلفة (سطر لكل فيديو) ويتحملوا سوا.
          </p>
        </div>

        <div className="space-y-2.5">
          <textarea
            rows={4}
            value={bulkText}
            onChange={(e) => setBulkText(e.target.value)}
            placeholder={"10:15 - 24:30 | أقوى مكالمة في اللايف\nhttps://youtu.be/abc123 02:00 - 08:30 | كليب من فيديو تاني\nhttps://youtu.be/xyz789 | تحميل فيديو كامل بالتمبلت"}
            className="w-full rounded-2xl border border-slate-300 bg-slate-50/50 p-3.5 text-sm text-slate-900 placeholder-slate-400 focus:border-violet-500 focus:bg-white focus:outline-none"
          />
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={handleParseBulk}
              disabled={!bulkText.trim()}
              className="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-40"
            >
              <Plus className="h-4 w-4" />
              أضف التوقيتات للقائمة
            </button>
            <button
              type="button"
              onClick={async () => {
                const txt = await navigator.clipboard.readText().catch(() => "");
                if (txt.trim()) await parseAndAdd(txt);
              }}
              className="inline-flex items-center gap-1.5 rounded-xl border border-violet-200 bg-violet-50 px-3.5 py-2 text-xs font-semibold text-violet-700 hover:bg-violet-100"
            >
              <ClipboardPaste className="h-3.5 w-3.5" />
              لصق وإضافة تلقائياً من الحافظة
            </button>
          </div>
        </div>

        {clips.length > 0 && (
          <div className="space-y-3 rounded-2xl border border-slate-200 bg-slate-50 p-4">
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold text-slate-800">الكليبس الجاهزة ({clips.length})</span>
              <button
                type="button"
                onClick={() => setClips([])}
                className="text-xs text-rose-600 hover:underline"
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

        <div className="grid gap-3 sm:grid-cols-3">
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
              const logoCount = sel.layers.filter((l) => l.kind === "image").length;
              return (
                <div className="mt-1 flex flex-wrap items-center justify-between gap-1 text-[11px] text-slate-500">
                  <span>
                    {sel.silence.enabled ? "قص سكتات ✓" : "بدون قص"} • {sel.canvas.width}×{sel.canvas.height} • {logoCount} لوجو
                  </span>
                  {resolvedReason && (
                    <span className="rounded-full bg-indigo-50 px-2 py-0.5 text-[10px] font-semibold text-indigo-700">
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
                      className="text-[10px] font-semibold text-indigo-600 hover:underline"
                    >
                      ربط بالقناة دائماً
                    </button>
                  )}
                </div>
              );
            })()}
          </div>
          <div className="flex items-end">
            <button
              type="button"
              onClick={handleEnqueueAll}
              disabled={enqueuing || clips.length === 0}
              className="inline-flex w-full items-center justify-center gap-2 rounded-xl bg-violet-600 px-4 py-2.5 text-sm font-semibold text-white shadow-sm transition hover:bg-violet-700 disabled:opacity-40"
            >
              {enqueuing ? <Loader2 className="h-4 w-4 animate-spin" /> : <Layers className="h-4 w-4" />}
              ابدأ التجهيز ({clips.length})
            </button>
          </div>
        </div>
      </section>

      {/* Secondary Quiet Tool: Unlisted Transcript */}
      <div className="text-center">
        <button
          type="button"
          onClick={() => setShowQuickTranscript((v) => !v)}
          className="inline-flex items-center gap-1.5 text-xs font-medium text-slate-500 hover:text-violet-700"
        >
          <FileText className="h-3.5 w-3.5" />
          عايز تسحب ترانسكريبت فيديو غير مدرج (Unlisted) فقط؟
        </button>

        {showQuickTranscript && (
          <div className="mt-3 rounded-2xl border border-slate-200 bg-white p-4 text-right shadow-sm">
            <form onSubmit={handleQuickTranscript} className="flex gap-2">
              <input
                type="url"
                dir="ltr"
                value={quickUrl}
                onChange={(e) => setQuickUrl(e.target.value)}
                placeholder="https://youtu.be/..."
                className="flex-1 rounded-xl border border-slate-300 px-3 py-2 text-xs"
              />
              <button
                type="submit"
                disabled={quickLoading || !quickUrl.trim()}
                className="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50"
              >
                {quickLoading && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                هات النص
              </button>
            </form>
            {quickText && (
              <div className="mt-3 space-y-2">
                <button
                  type="button"
                  onClick={() => navigator.clipboard.writeText(quickText)}
                  className="inline-flex items-center gap-1 rounded-lg bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-200"
                >
                  <Copy className="h-3.5 w-3.5" /> نسخ
                </button>
                <textarea
                  readOnly
                  rows={5}
                  value={quickText}
                  className="w-full rounded-xl border border-slate-200 bg-slate-50 p-3 text-xs text-slate-700"
                />
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};

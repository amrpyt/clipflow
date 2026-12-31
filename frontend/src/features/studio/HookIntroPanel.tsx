import React, { useRef, useState } from "react";
import {
  RiAddLine,
  RiClipboardLine,
  RiCloseLine,
  RiDeleteBinLine,
  RiExternalLinkLine,
  RiFlashlightLine,
  RiMagicLine,
  RiMusic2Line,
  RiPlayFill,
  RiUpload2Line,
} from "@remixicon/react";
import { api } from "@/shared/api";
import { AiLaunchButtons } from "@/shared/ui/AiLaunchButtons";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Divider } from "@/shared/ui/base/divider/divider";
import { Input } from "@/shared/ui/base/input/input";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { Switch } from "@/shared/ui/base/switch/switch";
import { SwitchCard } from "@/shared/ui/base/switch/switch-card";
import { Textarea } from "@/shared/ui/base/textarea/textarea";
import {
  buildHookClipPreviewApiUrl,
  buildYouTubeHookPreviewUrl,
  buildYouTubeWatchAtUrl,
  parseYouTubeVideoId,
} from "@/shared/lib/hookPreview";
import { detectSilencePresetId, SILENCE_PRESET_CONFIGS } from "@/shared/lib/silencePresets";
import {
  fmtTime,
  type CornerPosition,
  type HookBackgroundAudioConfig,
  type HookBackgroundAudioPreset,
  type HookIntroConfig,
  type HookTransition,
  type HookVisualFilter,
  type TranscriptSegment,
} from "@/shared/types";
import { cx } from "@/shared/lib/cx";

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
 * Progressive-disclosure Hook Intro Builder using BoardUI SwitchCard, FormSelect, Input, Textarea & Button.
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
  const [uploadingAudio, setUploadingAudio] = useState(false);
  const [customAudioName, setCustomAudioName] = useState<string | null>(null);
  const audioFileRef = useRef<HTMLInputElement | null>(null);
  const bgAudio: HookBackgroundAudioConfig = config.backgroundAudio ?? {
    preset: "none",
    volume: 0.24,
    assetId: null,
  };

  async function handleUploadCustomAudio(file: File) {
    setUploadingAudio(true);
    try {
      const asset = await api.uploadAsset("audio", file);
      setCustomAudioName(asset.name);
      onChange({
        ...config,
        backgroundAudio: { ...bgAudio, preset: "custom", assetId: asset.id },
      });
      onNotify(`تم رفع موسيقى التشويق "${asset.name}".`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر رفع الملف الصوتي.");
    } finally {
      setUploadingAudio(false);
    }
  }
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
      const { moments } = await api.parseHooks(aiPasteText.trim(), clipStartSec, clipEndSec);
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

  return (
    <div className="space-y-3">
      <SwitchCard
        icon={RiFlashlightLine}
        size="sm"
        data-testid="hook-intro-toggle"
        isSelected={config.enabled}
        onChange={(enabled) => onChange({ ...config, enabled })}
        title={
          <span className="inline-flex flex-wrap items-center gap-2">
            <span>انترو هوك (تشاهدون في هذا الفيديو)</span>
            {config.enabled && config.moments.length > 0 && (
              <Chip variant="caption" color="purple">
                {config.moments.length} لقطات
              </Chip>
            )}
          </span>
        }
        description="فلتر سينمائي + شارة عنوان + انتقال سريع لأقوى اللقطات."
      />

      {config.enabled && (
        <div className="space-y-4 rounded-2xl border border-border-button-default bg-background-secondary-default p-4">
          {/* Step 1: AI Hook Extractor */}
          <div className="space-y-2">
            <span className="block text-caption-1-semibold text-text-secondary">
              1. استخرج أقوى لقطات الهوك من هذا المقطع:
            </span>
            <div className="flex flex-wrap items-center gap-2">
              <AiLaunchButtons
                compact
                label="نسخ برومبت الهوك"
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
              <Button
                type="button"
                variant="secondary"
                size="small"
                leadingIcon={RiMagicLine}
                disabled={suggesting}
                onClick={handleAutoSuggest}
              >
                {suggesting ? "جاري التحليل…" : "اقتراح تلقائي"}
              </Button>
            </div>
          </div>

          {/* Step 2: Paste AI reply */}
          <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
            <Textarea
              label="2. الصق رد الذكاء الاصطناعي هنا"
              rows={2}
              resize="none"
              data-testid="hook-ai-paste-input"
              value={aiPasteText}
              onChange={(val) => setAiPasteText(val)}
              onPaste={(e) => {
                const pasted = e.clipboardData.getData("text");
                if (pasted && /\d{1,2}:\d{2}/.test(pasted)) {
                  const token = ++pasteTokenRef.current;
                  const scope = scopeRef.current;
                  setTimeout(async () => {
                    try {
                      const { moments } = await api.parseHooks(
                        pasted.trim(),
                        clipStartSec,
                        clipEndSec,
                      );
                      if (
                        moments.length > 0 &&
                        scopeRef.current === scope &&
                        pasteTokenRef.current === token
                      ) {
                        onChange({ ...configRef.current, enabled: true, moments });
                        setAiPasteText("");
                        onNotify(`تم تطبيق ${moments.length} لقطات هوك من داخل نطاق المقطع.`);
                      }
                    } catch {
                      // user can click تطبيق manually
                    }
                  }, 50);
                }
              }}
              placeholder={"HOOK: 03:12 - 03:17 | لحظة الاعتراف\nHOOK: 08:45 - 08:50 | الرد القاضي"}
              className="min-w-0 flex-1 font-mono"
            />
            <Button
              type="button"
              variant="primary"
              size="medium"
              leadingIcon={RiClipboardLine}
              data-testid="hook-ai-parse-btn"
              disabled={parsing || !aiPasteText.trim()}
              onClick={handleParseAiReply}
            >
              تطبيق
            </Button>
          </div>

          {fullSrc && (
            <section className="space-y-2.5 rounded-xl border border-border-button-default bg-background-primary-default p-3.5">
              <div className="flex flex-wrap items-center gap-3">
                <Button
                  type="button"
                  variant="primary"
                  size="small"
                  leadingIcon={RiPlayFill}
                  data-testid="full-hook-preview"
                  disabled={tooLong}
                  onClick={() => {
                    setPreviewMomentIndex(null);
                    setPreviewError(null);
                    setPreviewLoading(fullPreview !== fullSrc);
                    setFullPreview(fullPreview === fullSrc ? null : fullSrc);
                  }}
                >
                  {fullPreview === fullSrc ? "إغلاق المعاينة" : "معاينة الهوك كاملًا بالصوت"}
                </Button>
                <span className="text-caption-1-regular text-text-secondary" role="status">
                  {tooLong
                    ? "حد المعاينة ٣٢ لقطة وخمس دقائق إجمالًا"
                    : fullPreview === fullSrc && previewLoading
                      ? "جاري تجهيز الهوك فقط…"
                      : "كل اللقطات بترتيبها الزمني ثم أول ثانيتين من المقطع بدون القالب"}
                </span>
              </div>
              {fullPreview === fullSrc && !tooLong && (
                <video
                  key={fullSrc}
                  src={fullSrc}
                  autoPlay
                  controls
                  playsInline
                  aria-label="معاينة الهوك كاملًا بالصوت"
                  className="max-h-96 w-full rounded-lg bg-black"
                  onLoadedData={() => setPreviewLoading(false)}
                  onError={() => {
                    setPreviewLoading(false);
                    setFullPreview(null);
                    onNotify("تعذّر تجهيز الهوك كاملًا. تحقق من المصدر وأوقات اللقطات ثم أعد المحاولة.");
                  }}
                />
              )}
            </section>
          )}

          {/* Active Hook Moments */}
          <div className="space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-caption-1-semibold text-text-secondary">
                لقطات الانترو ({config.moments.length}):
              </span>
              <Button
                type="button"
                variant="secondary"
                size="xs"
                leadingIcon={RiAddLine}
                onClick={addManualMoment}
              >
                إضافة لقطة يدوياً
              </Button>
            </div>

            {config.moments.length > 0 && (
              <div className="space-y-2.5">
                {config.moments.map((m, idx) => {
                  const durSec = Math.max(0.5, m.endSec - m.startSec);
                  const isPreviewing = previewMomentIndex === idx;
                  const winStart = Math.max(rangeStart, Math.floor((m.startSec - 15) * 10) / 10);
                  const winEnd = Math.min(rangeEnd, Math.ceil((m.endSec + 15) * 10) / 10);
                  const startMax = Math.max(winStart, Math.min(winEnd, m.endSec) - 0.5);
                  const endMin = Math.min(winEnd, m.startSec + 0.5);

                  return (
                    <div
                      key={idx}
                      className={cx(
                        "space-y-2.5 rounded-xl border p-3 transition-colors",
                        isPreviewing
                          ? "border-accent-500 bg-background-primary-default shadow-xs"
                          : "border-border-button-default bg-background-primary-default",
                      )}
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        <Chip variant="caption" color="purple" className="font-mono tabular-nums">
                          #{idx + 1}
                        </Chip>
                        <Input
                          size="small"
                          aria-label={`وصف لقطة الهوك ${idx + 1}`}
                          value={m.label}
                          onChange={(label) => updateMoment(idx, { label })}
                          placeholder="وصف اللقطة"
                          className="min-w-[150px] flex-1"
                        />
                        <Chip variant="caption" color="neutral" className="font-mono tabular-nums">
                          {durSec.toFixed(1)} ث
                        </Chip>
                        {(localFilePath || (videoUrl && parseYouTubeVideoId(videoUrl))) && (
                          <Button
                            type="button"
                            variant={isPreviewing ? "primary" : "secondary"}
                            size="xs"
                            leadingIcon={RiPlayFill}
                            data-testid={`hook-preview-${idx}`}
                            onClick={() => (isPreviewing ? setPreviewMomentIndex(null) : openPreview(idx))}
                          >
                            {isPreviewing ? "إخفاء المعاينة" : "معاينة"}
                          </Button>
                        )}
                        <Button
                          type="button"
                          variant="ghost"
                          size="xs"
                          iconOnly
                          leadingIcon={RiDeleteBinLine}
                          aria-label={`حذف لقطة الهوك ${idx + 1}`}
                          onClick={() => {
                            onChange({ ...config, moments: config.moments.filter((_, i) => i !== idx) });
                            if (previewMomentIndex === idx) setPreviewMomentIndex(null);
                            else if (previewMomentIndex !== null && previewMomentIndex > idx) {
                              setPreviewMomentIndex(previewMomentIndex - 1);
                            }
                          }}
                        />
                      </div>

                      <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                        <div className="rounded-lg border border-separator-border bg-background-secondary-default p-2.5">
                          <div className="mb-1.5 flex items-center justify-between gap-1">
                            <span className="text-caption-1-semibold text-text-secondary">البداية</span>
                            <div dir="ltr" className="inline-flex items-center gap-1">
                              <Button
                                type="button"
                                variant="secondary"
                                size="xs"
                                onClick={() => updateMoment(idx, { startSec: m.startSec - 1 })}
                              >
                                -1s
                              </Button>
                              <span className="min-w-[64px] text-center font-mono text-caption-1-semibold text-text-primary tabular-nums">
                                {fmtTime(m.startSec)}
                              </span>
                              <Button
                                type="button"
                                variant="secondary"
                                size="xs"
                                onClick={() => updateMoment(idx, { startSec: m.startSec + 1 })}
                              >
                                +1s
                              </Button>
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

                        <div className="rounded-lg border border-separator-border bg-background-secondary-default p-2.5">
                          <div className="mb-1.5 flex items-center justify-between gap-1">
                            <span className="text-caption-1-semibold text-text-secondary">النهاية</span>
                            <div dir="ltr" className="inline-flex items-center gap-1">
                              <Button
                                type="button"
                                variant="secondary"
                                size="xs"
                                onClick={() => updateMoment(idx, { endSec: m.endSec - 1 })}
                              >
                                -1s
                              </Button>
                              <span className="min-w-[64px] text-center font-mono text-caption-1-semibold text-text-primary tabular-nums">
                                {fmtTime(m.endSec)}
                              </span>
                              <Button
                                type="button"
                                variant="secondary"
                                size="xs"
                                onClick={() => updateMoment(idx, { endSec: m.endSec + 1 })}
                              >
                                +1s
                              </Button>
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
            <section
              data-testid="hook-preview-panel"
              className="space-y-2.5 rounded-2xl border border-border-button-default bg-background-primary-default p-3.5 shadow-xs"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <Chip variant="caption" color="purple" className="font-mono tabular-nums">
                    #{previewMomentIndex! + 1}
                  </Chip>
                  <span className="text-body-2-semibold text-text-primary">
                    معاينة اللقطة —{" "}
                    <span dir="ltr" className="font-mono tabular-nums">
                      {fmtTime(previewMoment.startSec)} → {fmtTime(previewMoment.endSec)}
                    </span>
                  </span>
                </div>
                <div className="flex items-center gap-1.5">
                  <Button
                    type="button"
                    variant={previewMode === "native" && !rendered ? "primary" : "secondary"}
                    size="xs"
                    data-testid="hook-preview-mode-native"
                    onClick={() => {
                      setRendered(null);
                      setPreviewMode("native");
                      setPreviewLoading(previewMode !== "native" || !!rendered);
                      setPreviewError(null);
                    }}
                  >
                    الأصل بالصوت
                  </Button>
                  <Button
                    type="button"
                    variant={previewMode === "youtube" ? "primary" : "secondary"}
                    size="xs"
                    hidden={!youtubePreviewSrc}
                    data-testid="hook-preview-mode-youtube"
                    onClick={() => {
                      setPreviewMode("youtube");
                      setPreviewLoading(false);
                      setPreviewError(null);
                    }}
                  >
                    مشغّل يوتيوب
                  </Button>
                  {youtubeWatchUrl && (
                    <a
                      href={youtubeWatchUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex h-7 items-center gap-1 rounded-lg border border-border-button-default bg-background-primary-default px-2 text-caption-1-medium text-text-secondary hover:bg-background-secondary-default hover:text-text-primary"
                    >
                      <RiExternalLinkLine className="size-3.5" aria-hidden />
                      يوتيوب
                    </a>
                  )}
                  <Button
                    type="button"
                    variant="ghost"
                    size="xs"
                    iconOnly
                    leadingIcon={RiCloseLine}
                    aria-label="إغلاق المعاينة"
                    onClick={() => setPreviewMomentIndex(null)}
                  />
                </div>
              </div>

              {editedSrc && (
                <div className="flex flex-wrap items-center gap-2 text-caption-1-regular text-text-secondary">
                  <Button
                    type="button"
                    variant="primary"
                    size="xs"
                    disabled={previewMode === "native" && rendered === editedSrc && !previewError}
                    onClick={() => openPreview(previewMomentIndex!, editedSrc)}
                  >
                    معاينة التعديلات بالصوت
                  </Button>
                  <span role="status">
                    {rendered && rendered !== editedSrc && previewMode === "native"
                      ? "تغيّرت الإعدادات. اضغط لتحديث المعاينة."
                      : "لقطة واحدة حتى ٣٠ ثانية ثم بداية المقطع بدون القالب"}
                  </span>
                </div>
              )}

              <div className="relative aspect-video overflow-hidden rounded-xl bg-black">
                {previewMode === "native" && nativePreviewSrc ? (
                  <>
                    {previewLoading && !previewError && (
                      <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 bg-black/90 text-white">
                        <Spinner size="md" />
                        <span className="text-caption-1-semibold">
                          جاري تجهيز معاينة الـ{" "}
                          {Math.max(1, Math.round(previewMoment.endSec - previewMoment.startSec))}{" "}
                          ثوانٍ بالصوت…
                        </span>
                      </div>
                    )}
                    {previewError && (
                      <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 bg-black/95 p-4 text-center text-white">
                        <p className="text-caption-1-semibold text-status-rose-text">{previewError}</p>
                        <div className="flex items-center gap-2">
                          <Button
                            type="button"
                            variant="primary"
                            size="xs"
                            onClick={() => openPreview(previewMomentIndex!, rendered)}
                          >
                            إعادة المحاولة
                          </Button>
                          {youtubeWatchUrl && (
                            <a
                              href={youtubeWatchUrl}
                              target="_blank"
                              rel="noreferrer"
                              className="inline-flex h-7 items-center rounded-lg border border-white/25 px-3 text-caption-1-semibold text-white hover:bg-white/10"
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
              <p className="text-caption-1-regular text-text-tertiary">
                تسحب المعاينة الجزء المحدد فقط بالصوت دون تنزيل الفيديو كاملاً.
              </p>
            </section>
          )}

          <Divider />

          {/* Clean 2x3 Style Grid with BoardUI FormSelect (zero wrapping/collisions!) */}
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
            <Input
              label="نص الشارة"
              value={config.badgeText}
              onChange={(badgeText) => onChange({ ...config, badgeText })}
            />

            <FormSelect
              label="مكان الشارة"
              value={config.badgePosition}
              onChange={(val) => onChange({ ...config, badgePosition: val as CornerPosition })}
              options={[
                { value: "topRight", label: "أعلى اليمين" },
                { value: "topLeft", label: "أعلى اليسار" },
                { value: "bottomRight", label: "أسفل اليمين" },
                { value: "bottomLeft", label: "أسفل اليسار" },
              ]}
            />

            <FormSelect
              label="فلتر الهوك"
              value={config.visualFilter}
              onChange={(val) => onChange({ ...config, visualFilter: val as HookVisualFilter })}
              options={[
                { value: "cinematicContrast", label: "سينمائي احترافي (Teal & Orange)" },
                { value: "monochrome", label: "وثائقي أبيض وأسود + Grain" },
                { value: "dramaticNoir", label: "تشويق درامي غامق" },
                { value: "warmHighlight", label: "ذهبي سينمائي دافئ" },
                { value: "none", label: "ألوان القالب الأصلية" },
              ]}
            />

            <FormSelect
              label="حركة الانتقال"
              value={config.transition}
              onChange={(val) => onChange({ ...config, transition: val as HookTransition })}
              options={[
                { value: "whiteFlash", label: "فلاش أبيض + ووش" },
                { value: "glitch", label: "جليتش RGB سريع + ووش" },
                { value: "smoothLeft", label: "سحب جانبي + ووش" },
                { value: "lightPulse", label: "ومضة ضوئية + ووش" },
                { value: "fastDipToBlack", label: "تعتيم درامي + ووش" },
                { value: "crossfade", label: "تلاشي ناعم" },
              ]}
            />

            <FormSelect
              label="قص السكتات داخل الهوك"
              data-testid="hook-silence-mode"
              value={hookSilenceMode}
              onChange={(val) => {
                const mode = val as keyof typeof SILENCE_PRESET_CONFIGS;
                onChange({ ...config, silence: { ...SILENCE_PRESET_CONFIGS[mode] } });
              }}
              options={[
                { value: "off", label: "بدون قص" },
                { value: "auto", label: "تلقائي (متوازن)" },
                { value: "fast", label: "سريع (قص أكثر)" },
              ]}
            />

            <div className="flex items-end">
              <div className="flex h-9 w-full items-center rounded-2lg border border-border-button-default bg-background-primary-default px-3">
                <Switch
                  size="sm"
                  isSelected={config.openingImpact ?? false}
                  onChange={(openingImpact) => onChange({ ...config, openingImpact })}
                >
                  <span className="text-caption-1-semibold text-text-primary">
                    ضربة صوتية في البداية
                  </span>
                </Switch>
              </div>
            </div>
          </div>

          <Divider />

          {/* Tension Background Audio Bed for the full duration of the Hook */}
          <div className="space-y-3 rounded-xl border border-separator-border bg-background-primary-default p-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-caption-1-semibold text-text-primary">
                <RiMusic2Line className="size-4 text-accent-600" aria-hidden />
                <span>موسيقى التشويق الخلفية (طوال مدة الهوك)</span>
              </div>
              <span className="text-[11px] text-text-secondary">
                تخفت تلقائياً أثناء كلام المتحدث (Auto-Ducking)
              </span>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <FormSelect
                label="نوع الصوت الخلفي"
                data-testid="hook-bg-audio-preset"
                value={bgAudio.preset}
                onChange={(val) => {
                  const preset = val as HookBackgroundAudioPreset;
                  onChange({
                    ...config,
                    backgroundAudio: { ...bgAudio, preset },
                  });
                }}
                options={[
                  { value: "none", label: "بدون موسيقى خلفية" },
                  { value: "clockTick", label: "دقات ساعة متصاعدة" },
                  { value: "heartbeat", label: "دقات قلب متوترة" },
                  { value: "suspenseDrone", label: "همهمة تشويق سينمائية" },
                  { value: "tensionPulse", label: "إيقاع تشويق مدمج (ساعة + نبض)" },
                  { value: "custom", label: "ملف صوتي مخصص من جهازك" },
                ]}
              />

              {bgAudio.preset !== "none" && (
                <div className="flex flex-col justify-end gap-1.5">
                  <div className="flex items-center justify-between text-caption-1-semibold text-text-secondary">
                    <span>مستوى صوت الخلفية</span>
                    <span dir="ltr" className="font-mono tabular-nums text-text-primary">
                      {Math.round(bgAudio.volume * 100)}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={5}
                    max={45}
                    step={1}
                    data-testid="hook-bg-audio-volume"
                    value={Math.round(bgAudio.volume * 100)}
                    onChange={(e) =>
                      onChange({
                        ...config,
                        backgroundAudio: {
                          ...bgAudio,
                          volume: Number(e.target.value) / 100,
                        },
                      })
                    }
                    className="h-2 w-full cursor-pointer accent-accent-600"
                  />
                </div>
              )}
            </div>

            {bgAudio.preset === "custom" && (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-dashed border-border-button-default bg-background-secondary-default px-3 py-2">
                <span className="truncate text-caption-1-regular text-text-secondary">
                  {customAudioName
                    ? `الملف المختار: ${customAudioName}`
                    : bgAudio.assetId
                      ? "تم ربط ملف صوتي مخصص"
                      : "ارفع ملف MP3 / WAV / M4A ليعمل كخلفية للهوك"}
                </span>
                <input
                  ref={audioFileRef}
                  type="file"
                  accept="audio/mpeg,audio/wav,audio/mp4,audio/ogg,audio/flac,.mp3,.wav,.m4a,.ogg,.flac"
                  className="hidden"
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) void handleUploadCustomAudio(f);
                    e.target.value = "";
                  }}
                />
                <Button
                  type="button"
                  variant="secondary"
                  size="xs"
                  leadingIcon={uploadingAudio ? undefined : RiUpload2Line}
                  disabled={uploadingAudio}
                  onClick={() => audioFileRef.current?.click()}
                >
                  {uploadingAudio && <Spinner size="xs" />}
                  {uploadingAudio ? "جاري الرفع…" : "رفع ملف صوتي"}
                </Button>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
};

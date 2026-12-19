import React, { useEffect, useRef, useState } from "react";
import {
  RiAddLine,
  RiClipboardLine,
  RiCloseLine,
  RiDeleteBinLine,
  RiEqualizerLine,
  RiFileCopyLine,
  RiFileTextLine,
  RiFilmLine,
  RiFolderOpenLine,
  RiHardDrive2Line,
  RiPaletteLine,
  RiPlayFill,
  RiScissorsLine,
  RiEqualizer2Line,
  RiSparkling2Line,
  RiStarFill,
  RiYoutubeLine,
} from "@remixicon/react";
import { api } from "@/api";
import { AiPromptStudio } from "@/components/AiPromptStudio";
import {
  AutoPublishPanel,
  createDefaultAutoPublish,
  type AutoPublishDraft,
} from "@/components/AutoPublishPanel";
import { CookiesRecoveryCard } from "@/components/CookiesRecoveryCard";
import { HookIntroPanel, createDefaultHookIntro } from "@/components/HookIntroPanel";
import { parseYouTubeVideoId } from "@/components/hookPreview";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import { Divider } from "@/components/base/divider/divider";
import { Input } from "@/components/base/input/input";
import { Notification } from "@/components/base/notification/notification";
import { Spinner } from "@/components/base/spinner/spinner";
import { Textarea } from "@/components/base/textarea/textarea";
import { MediaTimeline } from "@/editor/MediaTimeline";
import {
  SILENCE_PRESET_CONFIGS,
  SILENCE_PRESET_OPTIONS,
  type SilencePresetId,
} from "@/editor/silencePresets";
import {
  downloadTextFile,
  isCurrentAnalysis,
  parsePublishTags,
  parseSmartClipLines,
  parseTimeInput,
  resolveBoundTemplateId,
  validateClipRange,
  validateScheduleInput,
} from "@/pages/discoverModel";
import { advanceChannelScheduledMs, applyProfileToDraft } from "@/pages/profileModel";
import {
  fmtClipTime,
  fmtTime,
  type AutomationProfile,
  type ChannelBinding,
  type CompositionDocument,
  type FrameSource,
  type HookIntroConfig,
  type ParsedClipRange,
  type PublicYoutubeAccount,
  type PublishRequest,
  type QualityPreset,
  type TranscriptSegment,
  type VideoMetadata,
} from "@/types";
import { cx } from "@/utils/cx";
import { localizeError } from "@/utils/errorLocalization";
import { singleFlight } from "@/utils/singleFlight";

interface Props {
  onSources: (sources: FrameSource[]) => void;
  onEditFrame: (id: string) => void;
  onOpenTemplateStudio: () => void;
  profiles: AutomationProfile[];
  onOpenProfiles: (editId?: string | null) => void;
  applyProfileSignal?: { profile: AutomationProfile; nonce: number } | null;
  hasLiveDock?: boolean;
  compositions: CompositionDocument[];
  bindings: ChannelBinding[];
  accounts: PublicYoutubeAccount[];
  onConnectYoutube: () => void;
  onNotify: (msg: string) => void;
  onJobsQueued: () => void;
}

interface ClipRow {
  id: string;
  sourceKind: "youtube" | "local";
  url: string;
  localFilePath: string;
  localFileName: string;
  localDurationSec: number;
  localPeaks: number[];
  localPreviewId?: string;
  pickingLocal?: boolean;
  folded?: boolean;
  mode: "range" | "full";
  fromText: string;
  toText: string;
  title: string;
  templateId: string;
  templateSource: "manual" | "auto";
  targetAccountId: string;
  hookIntro: HookIntroConfig;
  autoPublish: AutoPublishDraft;
  analyzing?: boolean;
  meta?: VideoMetadata | null;
  segments?: TranscriptSegment[];
  transcriptError?: string | null;
  transcriptOpen?: boolean;
  fetchingTranscript?: boolean;
  timelineOpen?: boolean;
}

const SELECT_CLS =
  "h-9 w-full rounded-lg border border-border-button-default bg-background-primary-default px-3 text-body-2-medium text-text-primary outline-none transition-colors focus:border-accent-500 focus:ring-2 focus:ring-border-focus-ring";

function makeRow(url = "", defaultTemplateId = "", defaultAccountId = ""): ClipRow {
  return {
    id: `row-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
    sourceKind: "youtube",
    url,
    localFilePath: "",
    localFileName: "",
    localDurationSec: 0,
    localPeaks: [],
    mode: "range",
    fromText: "",
    toText: "",
    title: "",
    templateId: defaultTemplateId,
    templateSource: "auto",
    targetAccountId: defaultAccountId,
    hookIntro: createDefaultHookIntro(),
    autoPublish: createDefaultAutoPublish(),
  };
}

export const DiscoverPage: React.FC<Props> = ({
  compositions,
  bindings,
  accounts,
  profiles,
  onOpenProfiles,
  onOpenTemplateStudio,
  applyProfileSignal,
  hasLiveDock = false,
  onConnectYoutube,
  onNotify,
  onJobsQueued,
  onSources,
  onEditFrame,
}) => {
  const defaultProfile = profiles.find((p) => p.isDefault) ?? null;
  const defaultAccId = defaultProfile?.accountId ?? accounts[0]?.id ?? "";
  const defaultTplId = defaultProfile
    ? defaultProfile.templateId ?? ""
    : accounts[0]
      ? resolveBoundTemplateId(accounts[0], bindings, compositions) ?? ""
      : "";

  const [selectedProfileId, setSelectedProfileId] = useState<string>(defaultProfile?.id ?? "");
  const [dragOverStudio, setDragOverStudio] = useState(false);

  const makeDefaultRow = (url = "", indexOffset = 0, nowMs = Date.now()): ClipRow => {
    const activeProfile =
      profiles.find((p) => p.id === selectedProfileId) ?? defaultProfile;
    if (activeProfile) {
      const applied = applyProfileToDraft(activeProfile, indexOffset, nowMs, accounts[0]?.id ?? "");
      return {
        ...makeRow(url, applied.templateId, applied.targetAccountId),
        ...applied,
      };
    }
    return makeRow(url, defaultTplId, defaultAccId);
  };

  const countChannelScheduledRows = (existingRows: ClipRow[], channelKey: string): number => {
    const fallback = accounts[0]?.id ?? "";
    return existingRows.filter(
      (r) =>
        r.autoPublish.enabled &&
        r.autoPublish.scheduleEnabled &&
        (r.targetAccountId || fallback) === channelKey,
    ).length;
  };

  const [rows, setRows] = useState<ClipRow[]>(() => [makeRow("", defaultTplId, defaultAccId)]);

  useEffect(() => {
    onSources(
      rows.flatMap((row, i) => {
        if (row.sourceKind !== "youtube" || !row.url.trim()) return [];
        const start = row.mode === "full" ? 0 : parseTimeInput(row.fromText);
        const end = row.mode === "full" ? row.meta?.durationSec : parseTimeInput(row.toText);
        if (
          start == null ||
          start < 0 ||
          end === null ||
          (end !== undefined && !validateClipRange(start, end, row.meta?.durationSec || null))
        ) {
          return [];
        }
        return [
          {
            id: row.id,
            title: row.title || row.meta?.title || "مقطع " + (i + 1),
            url: row.url.trim(),
            start,
            end,
            templateId: row.templateId,
          },
        ];
      }),
    );
  }, [rows, onSources]);

  const [quality, setQuality] = useState<QualityPreset>("mp41080");
  const [silenceModeId, setSilenceModeId] = useState<string>("auto");
  const [enqueuing, setEnqueuing] = useState(false);

  const [importOpen, setImportOpen] = useState(false);
  const [importText, setImportText] = useState("");

  const [error, setError] = useState<string | null>(null);
  const [successMsg, setSuccessMsg] = useState<string | null>(null);
  const didInitTplRef = useRef(Boolean(defaultTplId));
  const didInitAccRef = useRef(Boolean(defaultAccId));
  const didInitProfileRef = useRef(Boolean(defaultProfile));
  const lastProfileSignalRef = useRef<number>(0);
  const analysisRequestsRef = useRef(new Map<string, { url: string; token: number }>());
  const nextAnalysisTokenRef = useRef(0);
  const enqueueOnceRef = useRef(singleFlight());
  const pendingEnqueueRef = useRef<{
    signature: string;
    files: (File | null)[];
    requestId: string;
    clips: Parameters<typeof api.enqueueBulk>[0];
  } | null>(null);

  useEffect(() => {
    const applyTpl = !didInitTplRef.current && Boolean(defaultTplId);
    const applyAcc = !didInitAccRef.current && Boolean(defaultAccId);
    if (!applyTpl && !applyAcc) return;
    if (applyTpl) didInitTplRef.current = true;
    if (applyAcc) didInitAccRef.current = true;
    setRows((prev) =>
      prev.map((r) => ({
        ...r,
        templateId: applyTpl && !r.templateId ? defaultTplId : r.templateId,
        targetAccountId: applyAcc && !r.targetAccountId ? defaultAccId : r.targetAccountId,
      })),
    );
  }, [defaultTplId, defaultAccId]);

  useEffect(() => {
    setRows((prev) => {
      let changed = false;
      const next = prev.map((row) => {
        if (row.templateSource === "manual" || !row.targetAccountId) return row;
        const account = accounts.find((a) => a.id === row.targetAccountId);
        const templateId = account ? resolveBoundTemplateId(account, bindings, compositions) ?? "" : "";
        if (row.templateId === templateId) return row;
        changed = true;
        return { ...row, templateId };
      });
      return changed ? next : prev;
    });
  }, [accounts, bindings, compositions]);

  const localizedErr = error ? localizeError(error) : null;

  function applyImportedClips(
    parsed: ParsedClipRange[],
    fallbackUrl: string,
    sharedMeta?: VideoMetadata | null,
    sharedSegments?: TranscriptSegment[],
  ) {
    const nowMs = Date.now();
    const activeProfile = profiles.find((p) => p.id === selectedProfileId) ?? defaultProfile;
    const channelKey = activeProfile?.accountId || accounts[0]?.id || "";
    const withHooks = parsed.filter((c) => (c.hooks?.length ?? 0) > 0).length;

    setRows((prev) => {
      const hasOnlyEmptyFirst =
        prev.length === 1 && !prev[0].url.trim() && !prev[0].localFilePath.trim();
      const baseOffset = hasOnlyEmptyFirst ? 0 : countChannelScheduledRows(prev, channelKey);
      const importedRows: ClipRow[] = parsed.map((c, idx) => {
        const base = makeDefaultRow(c.url || fallbackUrl, baseOffset + idx, nowMs);
        const hooks = c.hooks ?? [];
        const tags = c.tags ?? [];
        return {
          ...base,
          mode: c.startSec === 0 && c.endSec === 0 ? "full" : "range",
          fromText: c.endSec > c.startSec ? fmtClipTime(c.startSec) : "",
          toText: c.endSec > c.startSec ? fmtClipTime(c.endSec) : "",
          title: c.title,
          meta: !c.url && sharedMeta ? sharedMeta : base.meta,
          segments: !c.url && sharedSegments ? sharedSegments : base.segments,
          hookIntro:
            hooks.length > 0
              ? { ...base.hookIntro, enabled: true, moments: hooks }
              : base.hookIntro,
          autoPublish:
            c.description || tags.length > 0
              ? {
                  ...base.autoPublish,
                  description: c.description || base.autoPublish.description,
                  tagsRaw: tags.length > 0 ? tags.join(", ") : base.autoPublish.tagsRaw,
                }
              : base.autoPublish,
        };
      });
      return hasOnlyEmptyFirst ? importedRows : [...prev, ...importedRows];
    });

    onNotify(
      withHooks > 0
        ? `تم إنشاء ${parsed.length} بطاقة جاهزة (${withHooks} بالهوكس).`
        : `تم استيراد ${parsed.length} مقطع كبطاقات جاهزة.`,
    );
  }

  function handleSmartPasteIntoRow(row: ClipRow, e: React.ClipboardEvent<HTMLInputElement>) {
    const pasted = e.clipboardData.getData("text");
    if (!pasted) return;
    const parsed = parseSmartClipLines(pasted);
    if (parsed.length === 0) return;
    e.preventDefault();
    const [first, ...rest] = parsed;
    setRows((prev) => {
      const idx = prev.findIndex((r) => r.id === row.id);
      if (idx === -1) return prev;
      const base = prev[idx];
      const updatedFirst: ClipRow = {
        ...base,
        mode: "range",
        fromText: first.fromText,
        toText: first.toText,
        title: first.title || base.title,
        url: first.url || base.url,
      };
      const extraRows: ClipRow[] = rest.map((item) => ({
        ...makeRow(item.url || base.url, base.templateId, base.targetAccountId),
        sourceKind: base.sourceKind,
        localFilePath: base.localFilePath,
        localFileName: base.localFileName,
        localDurationSec: base.localDurationSec,
        localPeaks: base.localPeaks,
        localPreviewId: base.localPreviewId,
        templateSource: base.templateSource,
        mode: "range",
        fromText: item.fromText,
        toText: item.toText,
        title: item.title,
      }));
      return [...prev.slice(0, idx), updatedFirst, ...extraRows, ...prev.slice(idx + 1)];
    });
    onNotify(
      parsed.length === 1
        ? "تم تصنيف التوقيت والعنوان تلقائياً."
        : `تم تصنيف وإضافة ${parsed.length} مقاطع تلقائياً.`,
    );
  }

  function updateRow(id: string, patch: Partial<ClipRow>) {
    const current = rows.find((row) => row.id === id);
    const sourceChanged = Boolean(
      current &&
        ((patch.url !== undefined && patch.url !== current.url) ||
          (patch.sourceKind !== undefined && patch.sourceKind !== current.sourceKind)),
    );
    if (sourceChanged) {
      analysisRequestsRef.current.delete(id);
    }
    setRows((prev) =>
      prev.map((r) =>
        r.id === id
          ? {
              ...r,
              ...(sourceChanged
                ? {
                    analyzing: false,
                    meta: null,
                    segments: undefined,
                    transcriptError: null,
                    transcriptOpen: false,
                    fetchingTranscript: false,
                    timelineOpen: false,
                    fromText: "",
                    toText: "",
                  }
                : {}),
              ...patch,
            }
          : r,
      ),
    );
  }

  function handleSelectRowChannel(row: ClipRow, accountId: string) {
    const acc = accounts.find((a) => a.id === accountId);
    const patch: Partial<ClipRow> = { targetAccountId: accountId };
    if (row.templateSource === "auto") {
      patch.templateId = acc ? resolveBoundTemplateId(acc, bindings, compositions) ?? "" : "";
    }
    updateRow(row.id, patch);
  }

  useEffect(() => {
    if (didInitProfileRef.current || !defaultProfile) return;
    didInitProfileRef.current = true;
    setSelectedProfileId(defaultProfile.id);
    setQuality(defaultProfile.quality);
    setSilenceModeId(defaultProfile.silencePreset);
    setRows((prev) => {
      if (prev.length !== 1 || prev[0].url.trim() || prev[0].localFilePath.trim()) return prev;
      const applied = applyProfileToDraft(defaultProfile, 0, Date.now(), accounts[0]?.id ?? "");
      return [{ ...prev[0], ...applied }];
    });
  }, [defaultProfile]);

  useEffect(() => {
    if (!applyProfileSignal || applyProfileSignal.nonce === lastProfileSignalRef.current) return;
    lastProfileSignalRef.current = applyProfileSignal.nonce;
    applyProfileToAllRows(applyProfileSignal.profile);
  }, [applyProfileSignal]);

  function applyProfileToAllRows(profile: AutomationProfile) {
    setSelectedProfileId(profile.id);
    setQuality(profile.quality);
    setSilenceModeId(profile.silencePreset);
    const nowMs = Date.now();
    const fallbackAcc = accounts[0]?.id ?? "";
    setRows((prev) =>
      prev.map((r, i) => ({
        ...r,
        ...applyProfileToDraft(profile, i, nowMs, fallbackAcc),
      })),
    );
    onNotify(`تم تطبيق بروفايل «${profile.name}» على كل المقاطع.`);
  }

  function handleStudioDrop(e: React.DragEvent<HTMLDivElement>) {
    e.preventDefault();
    setDragOverStudio(false);
    const droppedText = (
      e.dataTransfer.getData("text/uri-list") ||
      e.dataTransfer.getData("text/plain") ||
      ""
    ).trim();
    if (droppedText) {
      const smart = parseSmartClipLines(droppedText);
      if (smart.length > 0) {
        const nowMs = Date.now();
        const activeProfile = profiles.find((p) => p.id === selectedProfileId) ?? defaultProfile;
        const channelKey = activeProfile?.accountId || accounts[0]?.id || "";
        setRows((prev) => {
          const emptyOnly = prev.length === 1 && !prev[0].url.trim() && !prev[0].localFilePath.trim();
          const baseOffset = emptyOnly ? 0 : countChannelScheduledRows(prev, channelKey);
          const mapped = smart.map((item, idx) => ({
            ...makeDefaultRow(item.url || "", baseOffset + idx, nowMs),
            mode: "range" as const,
            fromText: item.fromText,
            toText: item.toText,
            title: item.title,
          }));
          return emptyOnly ? mapped : [...prev, ...mapped];
        });
        onNotify(`تم استيراد ${smart.length} مقطع من السحب والإفلات.`);
        return;
      }
      if (/^https?:\/\//i.test(droppedText)) {
        const nowMs = Date.now();
        const activeProfile = profiles.find((p) => p.id === selectedProfileId) ?? defaultProfile;
        const channelKey = activeProfile?.accountId || accounts[0]?.id || "";
        setRows((prev) => {
          const emptyIdx = prev.findIndex((r) => r.sourceKind === "youtube" && !r.url.trim());
          if (emptyIdx !== -1) {
            return prev.map((r, i) => (i === emptyIdx ? { ...r, url: droppedText } : r));
          }
          const offset = countChannelScheduledRows(prev, channelKey);
          return [...prev, makeDefaultRow(droppedText, offset, nowMs)];
        });
        onNotify("تمت إضافة الرابط تلقائياً.");
        return;
      }
    }
    if (e.dataTransfer.files && e.dataTransfer.files.length > 0) {
      onNotify("لاختيار ملف فيديو من جهازك بدون نسخ، اختر «ملف من الجهاز ← اختيار فيديو».");
    }
  }

  function addNewVideoRow() {
    const nowMs = Date.now();
    const activeProfile = profiles.find((p) => p.id === selectedProfileId) ?? defaultProfile;
    const channelKey = activeProfile?.accountId || accounts[0]?.id || "";
    setRows((prev) => [...prev, makeDefaultRow("", countChannelScheduledRows(prev, channelKey), nowMs)]);
  }

  function addClipFromSameVideo(source: ClipRow) {
    setRows((prev) => {
      const idx = prev.findIndex((r) => r.id === source.id);
      const clone: ClipRow = {
        ...makeRow(source.url, source.templateId, source.targetAccountId),
        sourceKind: source.sourceKind,
        localFilePath: source.localFilePath,
        localFileName: source.localFileName,
        localDurationSec: source.localDurationSec,
        localPeaks: source.localPeaks,
        localPreviewId: source.localPreviewId,
        templateSource: source.templateSource,
        hookIntro: { ...source.hookIntro, moments: [] },
        autoPublish: { ...source.autoPublish },
        timelineOpen: source.sourceKind === "local" && source.localDurationSec > 0,
        meta: source.meta ?? null,
        segments: source.segments,
      };
      const next = [...prev];
      next.splice(idx + 1, 0, clone);
      return next;
    });
    onNotify("تم فتح بطاقة جديدة من نفس الفيديو. حدد التوقيت الجديد.");
  }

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

  function removeRow(id: string) {
    setRows((prev) => (prev.length <= 1 ? prev : prev.filter((r) => r.id !== id)));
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

  async function handleImportBulkText() {
    if (!importText.trim()) return;
    try {
      const { clips: parsed } = await api.parseBulk(importText.trim());
      if (parsed.length === 0) {
        setError("لم يُعثر على توقيتات أو روابط صالحة في النص الملصوق.");
        return;
      }
      const fallbackUrl =
        rows.find((r) => r.sourceKind === "youtube" && r.url.trim())?.url.trim() ?? "";
      applyImportedClips(parsed, fallbackUrl);
      setImportText("");
      setImportOpen(false);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : "تعذر تحليل النص الملصوق");
    }
  }

  async function handleStartAll() {
    await enqueueOnceRef.current(async () => {
      setEnqueuing(true);
      try {
        setError(null);
        const validClips: {
          url: string;
          localSourcePath?: string | null;
          templateId?: string | null;
          forceNeutral?: boolean;
          targetAccountId?: string | null;
          hookIntro?: HookIntroConfig | null;
          autoPublish?: PublishRequest | null;
          title: string;
          startSec: number;
          endSec: number;
          thumbFile?: File | null;
        }[] = [];

        if (rows.some((row) => row.folded)) {
          setRows((prev) => prev.map((row) => (row.folded ? { ...row, folded: false } : row)));
        }

        for (let i = 0; i < rows.length; i++) {
          const r = rows[i];
          const isLocal = r.sourceKind === "local";
          const url = isLocal ? "" : r.url.trim();
          const localPath = isLocal ? r.localFilePath.trim() : "";
          if (!url && !localPath) continue;

          const baseTitle =
            r.title.trim() ||
            (isLocal ? r.localFileName.replace(/\.[^.]+$/, "") : r.meta?.title) ||
            `مقطع #${i + 1}`;
          const rowTpl = r.templateId || null;
          const forceNeutral = r.templateSource === "manual" && !r.templateId;
          const rowAcc = r.targetAccountId || null;
          const rowHook = r.hookIntro.enabled && r.hookIntro.moments.length > 0 ? r.hookIntro : null;

          let rowAutoPublish: PublishRequest | null = null;
          if (r.autoPublish.enabled) {
            const effectiveAcc = r.targetAccountId || accounts[0]?.id || "";
            if (!effectiveAcc) {
              setError(`في «مقطع #${i + 1}» فعّلت النشر التلقائي بدون ربط قناة يوتيوب. اربط قناتك أولاً.`);
              return;
            }
            const sched = validateScheduleInput(
              r.autoPublish.scheduleEnabled ? "schedule" : "now",
              r.autoPublish.scheduleLocal,
              r.autoPublish.privacyStatus,
            );
            if (!sched.ok) {
              setError(`في «مقطع #${i + 1}» ${sched.error}`);
              return;
            }
            rowAutoPublish = {
              accountId: effectiveAcc,
              title: baseTitle,
              description: r.autoPublish.description,
              tags: parsePublishTags(r.autoPublish.tagsRaw),
              privacyStatus: sched.effectivePrivacy,
              publishAt: sched.publishAtIso ?? null,
              deleteLocalAfterUpload: r.autoPublish.deleteLocalAfterUpload,
              thumbnailAssetId: null,
            };
          }

          if (r.mode === "full") {
            validClips.push({
              url,
              localSourcePath: localPath || null,
              templateId: rowTpl,
              forceNeutral,
              targetAccountId: rowAcc,
              hookIntro: rowHook,
              autoPublish: rowAutoPublish,
              title: baseTitle,
              startSec: 0,
              endSec: 0,
              thumbFile: rowAutoPublish ? r.autoPublish.thumbFile : null,
            });
          } else {
            const s = parseTimeInput(r.fromText);
            const e = parseTimeInput(r.toText);
            if (s === null && e === null) {
              setError(
                `في «مقطع #${i + 1}» اخترت «جزء محدد» بدون كتابة التوقيت. أدخل البداية والنهاية أو اختر «الفيديو كامل».`,
              );
              return;
            } else if (
              s === null ||
              e === null ||
              !validateClipRange(s, e, isLocal ? r.localDurationSec : r.meta?.durationSec || null)
            ) {
              setError(
                `راجع التوقيت في «مقطع #${i + 1}» — اكتب البداية والنهاية بشكل صحيح (مثال: 01:00 إلى 05:30).`,
              );
              return;
            } else {
              const clipTitle =
                r.title.trim() || `${baseTitle.slice(0, 45)} (${fmtClipTime(s)} - ${fmtClipTime(e)})`;
              if (rowAutoPublish) rowAutoPublish.title = clipTitle;
              validClips.push({
                url,
                localSourcePath: localPath || null,
                templateId: rowTpl,
                forceNeutral,
                targetAccountId: rowAcc,
                hookIntro: rowHook,
                autoPublish: rowAutoPublish,
                title: clipTitle,
                startSec: s,
                endSec: e,
                thumbFile: rowAutoPublish ? r.autoPublish.thumbFile : null,
              });
            }
          }
        }

        if (validClips.length === 0) {
          setError("أضف رابط فيديو أو اختر ملفاً من جهازك للبدء.");
          return;
        }

        const silenceOverride =
          SILENCE_PRESET_CONFIGS[silenceModeId as SilencePresetId] ?? SILENCE_PRESET_CONFIGS.auto;

        try {
          const files = validClips.map((clip) => clip.thumbFile ?? null);
          const signature = JSON.stringify({
            clips: validClips.map(({ thumbFile: _, ...clip }) => clip),
            quality,
            silenceOverride,
          });
          let pending = pendingEnqueueRef.current;
          if (
            !pending ||
            pending.signature !== signature ||
            !files.every((file, index) => file === pending?.files[index])
          ) {
            const uploadedClips = [];
            for (const { thumbFile, ...clip } of validClips) {
              if (thumbFile && clip.autoPublish) {
                const uploaded = await api.uploadAsset("thumbnail", thumbFile);
                clip.autoPublish = { ...clip.autoPublish, thumbnailAssetId: uploaded.id };
              }
              uploadedClips.push(clip);
            }
            pending = {
              signature,
              files,
              requestId: crypto.randomUUID(),
              clips: uploadedClips,
            };
            pendingEnqueueRef.current = pending;
          }
          await api.enqueueBulk(pending.clips, quality, null, silenceOverride, pending.requestId);
          for (const clip of pending.clips) {
            if (clip.autoPublish?.publishAt) {
              const scheduledMs = Date.parse(clip.autoPublish.publishAt);
              if (Number.isFinite(scheduledMs)) {
                advanceChannelScheduledMs(clip.autoPublish.accountId, scheduledMs);
              }
            }
          }
          pendingEnqueueRef.current = null;
          setRows([makeDefaultRow("", 0)]);
          onJobsQueued();
        } catch (err) {
          setError(err instanceof Error ? err.message : "تعذر بدء المعالجة");
        }
      } finally {
        setEnqueuing(false);
      }
    });
  }

  const filledCount = rows.filter((r) =>
    r.sourceKind === "local" ? r.localFilePath.trim().length > 0 : r.url.trim().length > 0,
  ).length;

  const selectedProfile = profiles.find((p) => p.id === selectedProfileId) ?? null;

  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        if (!dragOverStudio) setDragOverStudio(true);
      }}
      onDragLeave={(e) => {
        if (e.currentTarget === e.target) setDragOverStudio(false);
      }}
      onDrop={handleStudioDrop}
      className={cx(
        "mx-auto max-w-4xl space-y-5 transition-all",
        hasLiveDock ? "pb-24" : "pb-6",
        dragOverStudio && "rounded-3xl ring-2 ring-accent-500 ring-offset-4",
      )}
    >
      {/* Studio Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-title-1-semibold text-text-primary">استوديو المقاطع والأوتوميشن</h1>
          <p className="text-body-2-regular text-text-secondary">
            اختر بروفايل أوتوميشن جاهزاً أو أضف روابط يوتيوب وملفات جهازك، ثم حدد التوقيت وابدأ.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="secondary"
            size="small"
            leadingIcon={RiPaletteLine}
            data-testid="open-template-studio-btn"
            onClick={onOpenTemplateStudio}
          >
            تصميم القوالب ({compositions.length})
          </Button>
          <Chip variant="bold" color="purple" className="tabular-nums">
            {rows.length} {rows.length === 1 ? "مقطع" : "مقاطع"}
          </Chip>
        </div>
      </div>

      {/* Automation Profile Strip */}
      <section
        data-testid="automation-profile-strip"
        className="flex flex-wrap items-center justify-between gap-2.5 rounded-2xl border border-border-button-default bg-background-primary-default px-4 py-3 shadow-xs"
      >
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1.5 text-caption-1-semibold text-text-secondary">
            <RiEqualizer2Line className="size-4 text-accent-600" aria-hidden />
            بروفايل الأوتوميشن:
          </span>
          {profiles.length === 0 ? (
            <span className="text-caption-1-regular text-text-tertiary">
              أنشئ بروفايلاً لحفظ القناة والقالب والسكتات والنشر التلقائي بضغطة واحدة
            </span>
          ) : (
            profiles.map((p) => {
              const active = selectedProfileId === p.id;
              return (
                <Button
                  key={p.id}
                  type="button"
                  variant={active ? "primary" : "secondary"}
                  size="xs"
                  data-testid={`profile-pill-${p.id}`}
                  onClick={() => applyProfileToAllRows(p)}
                >
                  {p.isDefault && <RiStarFill className="size-3.5 text-status-yellow-text" aria-hidden />}
                  <span>{p.name}</span>
                </Button>
              );
            })
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {selectedProfile && (
            <Button
              type="button"
              variant="secondary"
              size="xs"
              data-testid="apply-profile-all-btn"
              onClick={() => applyProfileToAllRows(selectedProfile)}
            >
              تطبيق على الكل
            </Button>
          )}
          <Button
            type="button"
            variant="primary"
            size="xs"
            leadingIcon={RiAddLine}
            data-testid="new-profile-btn"
            onClick={() => onOpenProfiles(null)}
          >
            {profiles.length > 0 ? "إدارة / جديد" : "بروفايل جديد"}
          </Button>
        </div>
      </section>

      {/* Error / Cookies Recovery */}
      {localizedErr && (
        <div className="space-y-2.5">
          {localizedErr.isBotCheck ? (
            <CookiesRecoveryCard
              onNotify={onNotify}
              actionLabel="متابعة العمل"
              onResolved={() => {
                setError(null);
                setSuccessMsg("تم تفعيل كوكيز يوتيوب. يمكنك المتابعة الآن.");
              }}
            />
          ) : (
            <Notification
              status="error"
              title={localizedErr.friendly}
              dismissible
              onDismiss={() => setError(null)}
            />
          )}
        </div>
      )}

      {successMsg && (
        <Notification
          status="success"
          title={successMsg}
          dismissible
          onDismiss={() => setSuccessMsg(null)}
        />
      )}

      {/* Clip Cards List */}
      <div className="space-y-3.5" data-testid="clip-rows-list">
        {rows.map((row, idx) => {
          const folded = rows.length > 1 && !!row.folded;
          const parsedFrom = parseTimeInput(row.fromText);
          const parsedTo = parseTimeInput(row.toText);
          const durSec =
            parsedFrom !== null && parsedTo !== null && parsedTo > parsedFrom
              ? parsedTo - parsedFrom
              : null;

          return (
            <article
              key={row.id}
              data-testid={`clip-row-${idx}`}
              className="space-y-4 rounded-2xl border border-border-button-default bg-background-primary-default p-5 shadow-xs"
            >
              {/* Card Header */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  <Chip variant="bold" color="purple" className="font-mono tabular-nums">
                    {idx + 1}
                  </Chip>
                  <span className="text-body-medium text-text-primary">مقطع #{idx + 1}</span>
                  {folded && (
                    <span className="max-w-60 truncate text-body-2-medium text-text-secondary" dir="auto">
                      {row.title || row.meta?.title || row.localFileName || row.url || "مقطع جديد"}
                    </span>
                  )}

                  {/* Source Toggle: YouTube vs Local File */}
                  <div
                    className={
                      folded
                        ? "hidden"
                        : "inline-flex rounded-lg bg-segmented-control-background p-0.5"
                    }
                  >
                    <button
                      type="button"
                      data-testid={`row-source-yt-${idx}`}
                      onClick={() => updateRow(row.id, { sourceKind: "youtube" })}
                      className={cx(
                        "inline-flex cursor-pointer items-center gap-1 rounded-md px-2.5 py-1 text-caption-1-semibold transition-colors",
                        row.sourceKind === "youtube"
                          ? "bg-segmented-control-selected-background text-status-rose-text shadow-2xs"
                          : "text-text-secondary hover:text-text-primary",
                      )}
                    >
                      <RiYoutubeLine className="size-3.5" aria-hidden />
                      يوتيوب
                    </button>
                    <button
                      type="button"
                      data-testid={`row-source-local-${idx}`}
                      onClick={() => updateRow(row.id, { sourceKind: "local" })}
                      className={cx(
                        "inline-flex cursor-pointer items-center gap-1 rounded-md px-2.5 py-1 text-caption-1-semibold transition-colors",
                        row.sourceKind === "local"
                          ? "bg-segmented-control-selected-background text-accent-600 shadow-2xs"
                          : "text-text-secondary hover:text-text-primary",
                      )}
                    >
                      <RiHardDrive2Line className="size-3.5" aria-hidden />
                      ملف من الجهاز
                    </button>
                  </div>

                  {durSec !== null && row.mode === "range" && (
                    <Chip variant="caption" color="lime" dir="ltr" className="font-mono tabular-nums">
                      {fmtClipTime(durSec)}
                    </Chip>
                  )}
                </div>

                <div className="flex items-center gap-1.5">
                  {(row.sourceKind === "youtube" ? row.url.trim() : row.localFilePath.trim()) && (
                    <Button
                      type="button"
                      variant="secondary"
                      size="xs"
                      leadingIcon={RiFileCopyLine}
                      data-testid={`same-video-btn-${idx}`}
                      onClick={() => addClipFromSameVideo(row)}
                    >
                      مقطع آخر من نفس الفيديو
                    </Button>
                  )}
                  {rows.length > 1 && (
                    <Button
                      type="button"
                      variant="secondary"
                      size="xs"
                      data-testid={`fold-${idx}`}
                      aria-expanded={!folded}
                      onClick={() => updateRow(row.id, { folded: !folded })}
                    >
                      {folded ? "تعديل المقطع" : "طي المقطع"}
                    </Button>
                  )}
                  {rows.length > 1 && (
                    <Button
                      type="button"
                      variant="ghost"
                      size="xs"
                      iconOnly
                      leadingIcon={RiDeleteBinLine}
                      data-testid={`remove-row-btn-${idx}`}
                      aria-label={`حذف مقطع ${idx + 1}`}
                      title="حذف هذا المقطع"
                      onClick={() => removeRow(row.id)}
                    />
                  )}
                </div>
              </div>

              {folded && (
                <p className="text-caption-1-regular text-text-secondary">
                  {accounts.find((a) => a.id === row.targetAccountId)?.channelTitle || "بدون قناة"} ·{" "}
                  {compositions.find((c) => c.templateId === row.templateId)?.name || "بدون قالب"} ·{" "}
                  {row.autoPublish.enabled ? "نشر تلقائي" : "نشر يدوي"}
                </p>
              )}

              <div hidden={folded} className="space-y-4">
                {/* Source Input: YouTube URL OR Local File */}
                {row.sourceKind === "youtube" ? (
                  <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
                    <div className="flex min-w-0 flex-1 items-center gap-2">
                      <Input
                        type="url"
                        inputDir="ltr"
                        aria-label={`رابط فيديو يوتيوب للمقطع ${idx + 1}`}
                        data-testid={`row-url-${idx}`}
                        value={row.url}
                        onChange={(val) => updateRow(row.id, { url: val })}
                        placeholder="https://www.youtube.com/watch?v=..."
                        className="min-w-0 flex-1 font-mono"
                      />
                      <Button
                        type="button"
                        variant="secondary"
                        size="medium"
                        leadingIcon={RiClipboardLine}
                        onClick={() => pasteIntoRow(row.id)}
                      >
                        لصق
                      </Button>
                    </div>

                    <Button
                      type="button"
                      variant="secondary"
                      size="medium"
                      leadingIcon={row.analyzing ? undefined : RiEqualizerLine}
                      data-testid={`row-timeline-btn-${idx}`}
                      disabled={row.analyzing || !row.url.trim()}
                      onClick={() => openRowTimeline(row)}
                    >
                      {row.analyzing && <Spinner size="xs" />}
                      التايم لاين والترانسكريبت
                    </Button>
                  </div>
                ) : (
                  <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
                    <Button
                      type="button"
                      variant="primary"
                      size="medium"
                      leadingIcon={row.pickingLocal ? undefined : RiFolderOpenLine}
                      data-testid={`pick-local-btn-${idx}`}
                      disabled={row.pickingLocal}
                      onClick={() => handlePickLocalFile(row.id)}
                    >
                      {row.pickingLocal && <Spinner size="xs" className="text-current" />}
                      {row.localFilePath ? "تغيير الفيديو" : "اختيار فيديو من الجهاز"}
                    </Button>
                    {row.localFilePath ? (
                      <div className="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-xl border border-separator-border bg-status-lime-background px-3.5 py-2">
                        <div className="min-w-0">
                          <p className="truncate text-body-2-semibold text-text-primary">
                            {row.localFileName}
                          </p>
                          <p className="text-caption-1-regular text-text-secondary tabular-nums">
                            المدة {fmtTime(row.localDurationSec)} · ملفك الأصلي محمي ولن يُحذف
                          </p>
                        </div>
                        {row.localDurationSec > 0 && (
                          <Button
                            type="button"
                            variant="secondary"
                            size="xs"
                            onClick={() => updateRow(row.id, { timelineOpen: !row.timelineOpen })}
                          >
                            {row.timelineOpen ? "إخفاء التايم لاين" : "عرض التايم لاين"}
                          </Button>
                        )}
                      </div>
                    ) : (
                      <span className="text-caption-1-regular text-text-tertiary">
                        يدعم MP4 وMKV وMOV وWebM مباشرة دون نسخ أو رفع.
                      </span>
                    )}
                  </div>
                )}

                {/* Mode + From / To + Optional Title */}
                <div className="grid gap-3 sm:grid-cols-12">
                  <div className="sm:col-span-4">
                    <span className="mb-1 block text-caption-1-semibold text-text-secondary">
                      نوع القص
                    </span>
                    <div className="grid grid-cols-2 rounded-lg bg-segmented-control-background p-0.5">
                      <button
                        type="button"
                        data-testid={`row-mode-range-${idx}`}
                        onClick={() => updateRow(row.id, { mode: "range" })}
                        className={cx(
                          "inline-flex cursor-pointer items-center justify-center gap-1 rounded-md py-1.5 text-caption-1-semibold transition-colors",
                          row.mode === "range"
                            ? "bg-segmented-control-selected-background text-text-primary shadow-2xs"
                            : "text-text-secondary hover:text-text-primary",
                        )}
                      >
                        <RiScissorsLine className="size-3.5" aria-hidden />
                        جزء محدد
                      </button>
                      <button
                        type="button"
                        data-testid={`row-mode-full-${idx}`}
                        onClick={() => updateRow(row.id, { mode: "full" })}
                        className={cx(
                          "inline-flex cursor-pointer items-center justify-center gap-1 rounded-md py-1.5 text-caption-1-semibold transition-colors",
                          row.mode === "full"
                            ? "bg-segmented-control-selected-background text-text-primary shadow-2xs"
                            : "text-text-secondary hover:text-text-primary",
                        )}
                      >
                        <RiFilmLine className="size-3.5" aria-hidden />
                        الفيديو كامل
                      </button>
                    </div>
                  </div>

                  {row.mode === "range" && (
                    <div className="grid grid-cols-2 gap-2 sm:col-span-4">
                      <Input
                        label="من (البداية)"
                        inputDir="ltr"
                        data-testid={`row-from-${idx}`}
                        value={row.fromText}
                        onChange={(val) => updateRow(row.id, { fromText: val })}
                        onPaste={(e) => handleSmartPasteIntoRow(row, e)}
                        placeholder="00:00"
                        inputClassName="text-center font-mono tabular-nums"
                      />
                      <Input
                        label="إلى (النهاية)"
                        inputDir="ltr"
                        data-testid={`row-to-${idx}`}
                        value={row.toText}
                        onChange={(val) => updateRow(row.id, { toText: val })}
                        onPaste={(e) => handleSmartPasteIntoRow(row, e)}
                        placeholder="10:00"
                        inputClassName="text-center font-mono tabular-nums"
                      />
                    </div>
                  )}

                  <div className={row.mode === "range" ? "sm:col-span-4" : "sm:col-span-8"}>
                    <Input
                      label="عنوان المقطع (اختياري)"
                      data-testid={`row-title-${idx}`}
                      value={row.title}
                      onChange={(val) => updateRow(row.id, { title: val })}
                      onPaste={(e) => handleSmartPasteIntoRow(row, e)}
                      placeholder="العنوان أو الصق سطراً (01:43:27 - 02:00:10 | العنوان)"
                    />
                  </div>
                </div>

                {/* Per-Video Template & Target Channel */}
                <div className="grid gap-3 border-t border-separator-border pt-3 sm:grid-cols-2">
                  <label className="space-y-1 text-caption-1-semibold text-text-secondary">
                    <span>قالب هذا الفيديو</span>
                    <select
                      data-testid={`row-template-${idx}`}
                      value={row.templateId}
                      onChange={(e) =>
                        updateRow(row.id, { templateId: e.target.value, templateSource: "manual" })
                      }
                      className={SELECT_CLS}
                    >
                      <option value="">بدون قالب (قص فقط)</option>
                      {compositions.map((c) => (
                        <option key={c.templateId} value={c.templateId}>
                          {c.name}
                        </option>
                      ))}
                    </select>
                  </label>

                  <div className="space-y-1">
                    <span className="block text-caption-1-semibold text-text-secondary">
                      قناة النشر (اختياري)
                    </span>
                    {accounts.length > 0 ? (
                      <select
                        aria-label="قناة النشر"
                        data-testid={`row-channel-${idx}`}
                        value={row.targetAccountId}
                        onChange={(e) => handleSelectRowChannel(row, e.target.value)}
                        className={SELECT_CLS}
                      >
                        <option value="">تحديد عند النشر</option>
                        {accounts.map((acc) => (
                          <option key={acc.id} value={acc.id}>
                            {acc.channelTitle}
                          </option>
                        ))}
                      </select>
                    ) : (
                      <Button
                        type="button"
                        variant="secondary"
                        size="medium"
                        leadingIcon={RiYoutubeLine}
                        data-testid={`row-connect-channel-${idx}`}
                        onClick={onConnectYoutube}
                        className="w-full"
                      >
                        ربط قناة يوتيوب للنشر المباشر
                      </Button>
                    )}
                  </div>
                </div>

                {/* Local Audio Waveform Timeline */}
                {row.sourceKind === "local" && row.timelineOpen && row.localDurationSec > 0 && (
                  <div className="rounded-2xl border border-separator-border bg-background-secondary-default p-3.5">
                    <MediaTimeline
                      durationSec={row.localDurationSec}
                      startSec={parsedFrom ?? 0}
                      endSec={parsedTo ?? row.localDurationSec}
                      key={row.localFilePath}
                      previewId={row.localPreviewId}
                      peaks={row.localPeaks}
                      onChangeRange={(s, e) =>
                        updateRow(row.id, {
                          mode: "range",
                          fromText: fmtClipTime(s),
                          toText: fmtClipTime(e),
                        })
                      }
                    />
                  </div>
                )}

                {/* YouTube Timeline, Transcript & All-in-One AI Prompt Studio */}
                {row.sourceKind === "youtube" && row.timelineOpen && row.meta && (
                  <div className="space-y-3.5 rounded-2xl border border-separator-border bg-background-secondary-default p-4">
                    <div className="flex items-center justify-between gap-3">
                      <div className="flex min-w-0 items-center gap-3">
                        {row.meta.thumbnailUrl && (
                          <img
                            src={row.meta.thumbnailUrl}
                            alt={row.meta.title}
                            className="h-12 w-20 shrink-0 rounded-lg border border-separator-border object-cover"
                          />
                        )}
                        <div className="min-w-0">
                          <p className="truncate text-body-2-semibold text-text-primary">
                            {row.meta.title}
                          </p>
                          <p className="text-caption-1-regular text-text-secondary tabular-nums">
                            {row.meta.channel} · المدة{" "}
                            {row.meta.durationSec ? fmtClipTime(row.meta.durationSec) : "—"}
                          </p>
                        </div>
                      </div>
                      <Button
                        type="button"
                        variant="ghost"
                        size="xs"
                        iconOnly
                        leadingIcon={RiCloseLine}
                        aria-label="إغلاق التايم لاين"
                        onClick={() => updateRow(row.id, { timelineOpen: false })}
                      />
                    </div>

                    <MediaTimeline
                      durationSec={row.meta.durationSec}
                      startSec={parsedFrom ?? 0}
                      endSec={parsedTo ?? Math.min(row.meta.durationSec, 120)}
                      key={row.url}
                      url={row.url.trim()}
                      live={row.meta.isLive}
                      onPick={() => handlePickLocalFile(row.id, row)}
                      onDuration={(durationSec, isLive) =>
                        updateRow(row.id, {
                          meta: { ...row.meta!, durationSec, isLive },
                          toText:
                            row.toText ||
                            fmtClipTime(Math.min(durationSec, (parsedFrom ?? 0) + 120)),
                        })
                      }
                      onChangeRange={(s, e) =>
                        updateRow(row.id, {
                          mode: "range",
                          fromText: fmtClipTime(s),
                          toText: fmtClipTime(e),
                        })
                      }
                    />

                    {/* Transcript Status & Viewer */}
                    {(row.segments?.length ?? 0) > 0 ? (
                      <div className="space-y-2 rounded-xl border border-separator-border bg-background-primary-default p-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex items-center gap-2">
                            <Chip variant="caption" color="lime" className="tabular-nums">
                              تم جلب الترانسكريبت ({row.segments!.length} جملة)
                            </Chip>
                          </div>
                          <div className="flex items-center gap-1.5">
                            <Button
                              type="button"
                              variant="secondary"
                              size="xs"
                              data-testid={`toggle-transcript-${idx}`}
                              onClick={() =>
                                updateRow(row.id, { transcriptOpen: !row.transcriptOpen })
                              }
                            >
                              {row.transcriptOpen ? "إخفاء النص" : "عرض نص الترانسكريبت"}
                            </Button>
                            <Button
                              type="button"
                              variant="secondary"
                              size="xs"
                              leadingIcon={RiFileTextLine}
                              onClick={async () => {
                                try {
                                  const s = parsedFrom ?? 0;
                                  const e = parsedTo ?? row.meta?.durationSec ?? 0;
                                  const res = await api.exportSrt(row.segments ?? [], s, e);
                                  downloadTextFile(
                                    `clip-${Math.round(s)}-${Math.round(e)}.srt`,
                                    res.srt,
                                    "text/plain;charset=utf-8",
                                  );
                                  onNotify(`تم تنزيل ملف SRT (${res.cueCount} جملة).`);
                                } catch (err) {
                                  setError(
                                    err instanceof Error
                                      ? err.message
                                      : "تعذر تصدير ملف الترجمة SRT",
                                  );
                                }
                              }}
                            >
                              تحميل ترجمة SRT
                            </Button>
                          </div>
                        </div>

                        {row.transcriptOpen && (
                          <div className="max-h-48 space-y-1 overflow-y-auto overscroll-contain rounded-lg border border-separator-border bg-background-secondary-default p-2">
                            {row.segments!.slice(0, 300).map((seg, si) => (
                              <button
                                key={si}
                                type="button"
                                onClick={() =>
                                  updateRow(row.id, {
                                    mode: "range",
                                    fromText: fmtClipTime(seg.startSec),
                                  })
                                }
                                title="اضغط لتحديد هذا التوقيت كبداية للمقطع"
                                className="flex w-full cursor-pointer items-start gap-2 rounded-md px-2 py-1 text-start text-caption-1-regular hover:bg-background-primary-default"
                              >
                                <span
                                  dir="ltr"
                                  className="shrink-0 font-mono text-caption-1-semibold text-accent-600 tabular-nums"
                                >
                                  {fmtTime(seg.startSec)}
                                </span>
                                <span className="text-text-primary">{seg.text}</span>
                              </button>
                            ))}
                            {row.segments!.length > 300 && (
                              <p className="pt-1 text-center text-caption-1-regular text-text-tertiary">
                                تظهر أول 300 جملة في المعاينة (البرومبت وSRT يشملان النص بالكامل).
                              </p>
                            )}
                          </div>
                        )}
                      </div>
                    ) : (
                      <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-separator-border bg-status-yellow-background px-3 py-2.5 text-caption-1-medium text-status-yellow-text">
                        <span>
                          {row.meta?.isLive
                            ? "هذا البث ما زال مباشراً على يوتيوب. انتظر انتهاء البث لتوفر المدة والترانسكريبت."
                            : row.transcriptError
                              ? localizeError(row.transcriptError).friendly
                              : (row.meta?.durationSec ?? 0) <= 1
                                ? "لم تكتمل معالجة البث على يوتيوب بعد. أعد التحليل بعد قليل."
                                : "لا يوجد ترانسكريبت متاح لهذا الفيديو من يوتيوب حالياً."}
                        </span>
                        <div className="flex shrink-0 items-center gap-1.5">
                          {row.meta && row.meta.durationSec === 0 && !row.meta.isLive && (
                            <Button
                              type="button"
                              variant="secondary"
                              size="xs"
                              disabled={row.analyzing}
                              onClick={() => openRowTimeline(row, true)}
                            >
                              إعادة تحليل الفيديو
                            </Button>
                          )}
                          <Button
                            type="button"
                            variant="secondary"
                            size="xs"
                            disabled={row.fetchingTranscript}
                            onClick={() => handleRetryTranscript(row)}
                          >
                            {row.fetchingTranscript && <Spinner size="xs" />}
                            إعادة محاولة جلب الترانسكريبت
                          </Button>
                        </div>
                      </div>
                    )}

                    {/* All-in-One Dynamic AI Prompt Studio (Long/Shorts + Hooks + SEO + DeepSeek/ChatGPT/Gemini) */}
                    <AiPromptStudio
                      videoTitle={row.meta.title}
                      segments={row.segments ?? []}
                      onNotify={onNotify}
                      onImportClips={(clips) =>
                        applyImportedClips(clips, row.url.trim(), row.meta, row.segments)
                      }
                    />
                  </div>
                )}

                {/* Template Preview Strip */}
                {row.sourceKind === "youtube" && row.url.trim() && (
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-separator-border bg-background-secondary-default px-3.5 py-2.5 text-caption-1-semibold">
                    <span className="text-text-primary">
                      {compositions.find((c) => c.templateId === row.templateId)?.name || "بدون قالب"}
                      {row.templateId &&
                        (row.templateSource === "manual" ? " · اختيار يدوي" : " · ربط القناة")}
                      {row.hookIntro.enabled && " · مقدمة"}
                      {row.autoPublish.enabled && " · نشر تلقائي"}
                    </span>
                    {row.mode === "range" &&
                    (parsedFrom == null ||
                      parsedTo == null ||
                      !validateClipRange(parsedFrom, parsedTo, row.meta?.durationSec || null)) ? (
                      <span className="text-status-rose-text">حدّد بداية ونهاية صحيحة للمعاينة</span>
                    ) : (
                      <Button
                        type="button"
                        variant="secondary"
                        size="xs"
                        data-testid={`edit-frame-${idx}`}
                        onClick={() => onEditFrame(row.id)}
                      >
                        معاينة المقطع في المحرر
                      </Button>
                    )}
                  </div>
                )}

                <div
                  className={
                    row.hookIntro.enabled || row.autoPublish.enabled
                      ? "grid gap-3"
                      : "grid items-start gap-3 lg:grid-cols-2"
                  }
                >
                  <HookIntroPanel
                    config={row.hookIntro}
                    videoTitle={row.title || row.meta?.title || row.localFileName || `مقطع #${idx + 1}`}
                    videoUrl={row.sourceKind === "youtube" ? row.url : undefined}
                    localFilePath={row.sourceKind === "local" ? row.localFilePath : undefined}
                    clipStartSec={row.mode === "range" ? parsedFrom ?? 0 : 0}
                    clipEndSec={
                      row.mode === "range"
                        ? parsedTo ??
                          (row.sourceKind === "local"
                            ? row.localDurationSec
                            : row.meta?.durationSec ?? 0)
                        : row.sourceKind === "local"
                          ? row.localDurationSec
                          : row.meta?.durationSec ?? 0
                    }
                    segments={row.segments ?? []}
                    onChange={(nextHook) => updateRow(row.id, { hookIntro: nextHook })}
                    onNotify={onNotify}
                  />

                  <AutoPublishPanel
                    draft={row.autoPublish}
                    accounts={accounts}
                    selectedAccountId={row.targetAccountId}
                    onSelectAccount={(accId) => handleSelectRowChannel(row, accId)}
                    onConnectYoutube={onConnectYoutube}
                    onChange={(nextAp) => updateRow(row.id, { autoPublish: nextAp })}
                  />
                </div>
              </div>
            </article>
          );
        })}
      </div>

      {/* Add Another Clip + Quick Bulk Paste */}
      <div className="grid gap-3 sm:grid-cols-2">
        <Button
          type="button"
          variant="secondary"
          size="medium"
          leadingIcon={RiAddLine}
          data-testid="add-another-row-btn"
          onClick={addNewVideoRow}
          className="h-11 w-full"
        >
          إضافة فيديو أو مقطع آخر
        </Button>

        <Button
          type="button"
          variant={importOpen ? "primary" : "secondary"}
          size="medium"
          leadingIcon={RiSparkling2Line}
          data-testid="toggle-import-bulk-btn"
          onClick={() => setImportOpen((v) => !v)}
          className="h-11 w-full"
        >
          لصق توقيتات وهوكس جاهزة (DeepSeek / ChatGPT / Gemini)
        </Button>
      </div>

      {importOpen && (
        <div className="space-y-3 rounded-2xl border border-border-button-default bg-background-primary-default p-4 shadow-xs">
          <Textarea
            label="الصق سطراً واحداً أو بلوك كامل من DeepSeek / ChatGPT / Gemini (يشمل الهوكس والوصف تلقائياً)"
            rows={4}
            dir="auto"
            value={importText}
            onChange={(val) => setImportText(val)}
            placeholder={
              "مثال:\n=== CLIP 1 ===\nCLIP: 01:43:27 - 02:00:10 | عنوان المقطع\nHOOK: 01:45:10 - 01:45:16 | لحظة قوية"
            }
          />
          <Divider />
          <div className="flex justify-end gap-2">
            <Button type="button" variant="secondary" size="small" onClick={() => setImportOpen(false)}>
              إلغاء
            </Button>
            <Button type="button" variant="primary" size="small" onClick={handleImportBulkText}>
              تحويل لبطاقات
            </Button>
          </div>
        </div>
      )}

      {/* Bottom Action Bar */}
      <section className="grid gap-3 rounded-2xl border border-border-button-default bg-background-primary-default p-5 shadow-xs sm:grid-cols-3">
        <label className="space-y-1 text-caption-1-semibold text-text-secondary">
          <span>الجودة</span>
          <select
            value={quality}
            onChange={(e) => setQuality(e.target.value as QualityPreset)}
            className={SELECT_CLS}
          >
            <option value="mp41080">عالية 1080p (موصى به)</option>
            <option value="mp4720">متوسطة 720p (سريعة)</option>
            <option value="mp4480">خفيفة 480p</option>
          </select>
        </label>

        <label className="space-y-1 text-caption-1-semibold text-text-secondary">
          <span>قص السكتات</span>
          <select
            data-testid="silence-mode-select"
            value={silenceModeId}
            onChange={(e) => setSilenceModeId(e.target.value)}
            className={SELECT_CLS}
          >
            {SILENCE_PRESET_OPTIONS.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </select>
        </label>

        <div className="flex items-end">
          <Button
            type="button"
            variant="primary"
            size="medium"
            leadingIcon={enqueuing ? undefined : RiPlayFill}
            data-testid="start-bulk-btn"
            onClick={handleStartAll}
            disabled={enqueuing || filledCount === 0}
            className="h-10 w-full"
          >
            {enqueuing && <Spinner size="xs" className="text-current" />}
            ابدأ التحميل والتجهيز {filledCount > 0 ? `(${filledCount})` : ""}
          </Button>
        </div>
      </section>
    </div>
  );
};

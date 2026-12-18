import React, { useEffect, useRef, useState } from "react";
import {
  ClipboardPaste,
  CopyPlus,
  FileText,
  Film,
  FolderOpen,
  HardDrive,
  Loader2,
  Palette,
  Play,
  Plus,
  Scissors,
  Sliders,
  SlidersHorizontal,
  Sparkles,
  Star,
  Trash2,
  X,
  Youtube,
} from "lucide-react";
import { api } from "../api";
import { AiLaunchButtons } from "../components/AiLaunchButtons";
import {
  AutoPublishPanel,
  createDefaultAutoPublish,
  type AutoPublishDraft,
} from "../components/AutoPublishPanel";
import { CookiesRecoveryCard } from "../components/CookiesRecoveryCard";
import { HookIntroPanel, createDefaultHookIntro } from "../components/HookIntroPanel";
import { MediaTimeline } from "../editor/MediaTimeline";
import { parseYouTubeVideoId } from "../components/hookPreview";
import { SILENCE_PRESET_CONFIGS, SILENCE_PRESET_OPTIONS, type SilencePresetId } from "../editor/silencePresets";
import {
  fmtTime,
  fmtClipTime,
  type AutomationProfile,
  type ChannelBinding,
  type CompositionDocument,
  type FrameSource,
  type HookIntroConfig,
  type PublicYoutubeAccount,
  type PublishRequest,
  type QualityPreset,
  type TranscriptSegment,
  type VideoMetadata,
} from "../types";
import { localizeError } from "../utils/errorLocalization";
import {
  advanceChannelScheduledMs,
  applyProfileToDraft,
} from "./profileModel";
import {
  downloadTextFile,
  isCurrentAnalysis,
  parsePublishTags,
  parseSmartClipLines,
  parseTimeInput,
  resolveBoundTemplateId,
  validateClipRange,
  validateScheduleInput,
} from "./discoverModel";
import { singleFlight } from "../utils/singleFlight";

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
  /** Optional analyzed metadata/transcript attached to this card when user opens Timeline. */
  analyzing?: boolean;
  meta?: VideoMetadata | null;
  segments?: TranscriptSegment[];
  transcriptError?: string | null;
  transcriptOpen?: boolean;
  fetchingTranscript?: boolean;
  timelineOpen?: boolean;
}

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
      (r) => r.autoPublish.enabled && r.autoPublish.scheduleEnabled && (r.targetAccountId || fallback) === channelKey,
    ).length;
  };

  const [rows, setRows] = useState<ClipRow[]>(() => [makeRow("", defaultTplId, defaultAccId)]);
  useEffect(() => {
    onSources(rows.flatMap((row, i) => {
      if (row.sourceKind !== "youtube" || !row.url.trim()) return [];
      const start = row.mode === "full" ? 0 : parseTimeInput(row.fromText);
      const end = row.mode === "full" ? row.meta?.durationSec : parseTimeInput(row.toText);
      if (start == null || start < 0 || end === null || (end !== undefined && !validateClipRange(start, end, row.meta?.durationSec || null))) return [];
      return [{ id: row.id, title: row.title || row.meta?.title || "مقطع " + (i + 1),
        url: row.url.trim(), start, end, templateId: row.templateId }];
    }));
  }, [rows, onSources]);
  const [quality, setQuality] = useState<QualityPreset>("mp41080");
  const [silenceModeId, setSilenceModeId] = useState<string>("auto");
  const [enqueuing, setEnqueuing] = useState(false);

  // Secondary quiet modal: Paste ready timestamps from ChatGPT / Gemini
  const [importOpen, setImportOpen] = useState(false);
  const [importText, setImportText] = useState("");

  // Friendly error + 1-click YouTube cookies recovery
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

  // Fill initial card defaults ONCE when compositions/accounts load asynchronously (never overwrite explicit user choice!)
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

  // Asynchronous binding/account loads should resolve automatic rows to the
  // saved channel policy, without ever overriding an explicit manual choice.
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
        ? "تم تصنيف التوقيت والعنوان تلقائياً ✓"
        : `تم تصنيف وإضافة ${parsed.length} مقاطع تلقائياً ✓`,
    );
  }

  function updateRow(id: string, patch: Partial<ClipRow>) {
    const current = rows.find((row) => row.id === id);
    const sourceChanged = Boolean(current && (
      (patch.url !== undefined && patch.url !== current.url)
      || (patch.sourceKind !== undefined && patch.sourceKind !== current.sourceKind)
    ));
    if (sourceChanged) {
      analysisRequestsRef.current.delete(id);
    }
    setRows((prev) => prev.map((r) => (r.id === id ? {
      ...r,
      // A pending analysis belongs to the previous URL/source. Reset its disabled
      // state immediately, even if that HTTP response never returns.
      ...(sourceChanged ? {
        analyzing: false, meta: null, segments: undefined, transcriptError: null, transcriptOpen: false, fetchingTranscript: false, timelineOpen: false,
        fromText: "", toText: "",
      } : {}),
      ...patch,
    } : r)));
  }

  function handleSelectRowChannel(row: ClipRow, accountId: string) {
    const acc = accounts.find((a) => a.id === accountId);
    const patch: Partial<ClipRow> = { targetAccountId: accountId };
    if (row.templateSource === "auto") {
      patch.templateId = acc ? resolveBoundTemplateId(acc, bindings, compositions) ?? "" : "";
    }
    updateRow(row.id, patch);
  }

  // Apply default AutomationProfile ONCE when profiles load asynchronously on an untouched first card.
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

  // Apply profile triggered from the slide-over AutomationProfileDrawer.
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
    onNotify(`تم تطبيق بروفايل «${profile.name}» على كل المقاطع ✓`);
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
        onNotify(`تم استيراد ${smart.length} مقطع من السحب والإفلات ✓`);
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
        onNotify("تم إضافة الرابط تلقائياً ✓");
        return;
      }
    }
    if (e.dataTransfer.files && e.dataTransfer.files.length > 0) {
      onNotify("لاختيار ملف فيديو من جهازك بدون نسخ، اضغط «ملف من الجهاز ← اختيار فيديو».");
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
    onNotify("تم فتح خانة جديدة بنفس الفيديو — اكتب التوقيت الجديد بس!");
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
      const keep = previous?.mode === "range" && start != null && end != null && validateClipRange(start, end, dur);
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
      onNotify(`تم اختيار "${info.fileName}" واستخراج التايم لاين الصوتي!`);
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
      onNotify("تعذر قراءة الحافظة — اضغط Ctrl+V للصق الرابط.");
    }
  }

  async function openRowTimeline(row: ClipRow, forceRetry = false) {
    if (!row.url.trim()) {
      setError("الصق رابط الفيديو الأول عشان نفتح التايم لاين بتاعه.");
      return;
    }
    const isFallbackMeta = !!(row.meta && row.meta.durationSec === 0 && !row.meta.isLive && row.transcriptError);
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
      const res = await api.analyzeVideo(requestUrl).catch(error => {
        const msg = error instanceof Error ? error.message : "تعذر جلب بيانات الفيديو";
        if (localizeError(msg).isBotCheck) throw error;
        const videoId = parseYouTubeVideoId(requestUrl);
        if (!videoId) throw error;
        return {metadata:{url:requestUrl, videoId, durationSec:0, title:"YouTube", channel:"", thumbnailUrl:null, streamUrl:null}, transcript:[], transcriptError: msg};
      });
      if (analysisRequestsRef.current.get(row.id) !== request) return;
      const defaultEnd = res.metadata.durationSec > 0
        ? Math.min(res.metadata.durationSec, 120) : 0;
      setRows((prev) => prev.map((current) =>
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
      ));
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
        transcriptError: segs.length > 0 ? null : "لا يوجد ترانسكريبت متاح لهذا الفيديو على يوتيوب بعد.",
        transcriptOpen: segs.length > 0,
      });
      if (segs.length > 0) {
        onNotify(`تم جلب الترانسكريبت بنجاح (${segs.length} جملة) ✓`);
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
        setError("لم يتم التعرف على توقيتات أو روابط في النص الملصوق.");
        return;
      }
      const fallbackUrl = rows.find((r) => r.sourceKind === "youtube" && r.url.trim())?.url.trim() ?? "";
      const nowMs = Date.now();
      const activeProfile = profiles.find((p) => p.id === selectedProfileId) ?? defaultProfile;
      const channelKey = activeProfile?.accountId || accounts[0]?.id || "";
      setRows((prev) => {
        const hasOnlyEmptyFirst =
          prev.length === 1 && !prev[0].url.trim() && !prev[0].localFilePath.trim();
        const baseOffset = hasOnlyEmptyFirst ? 0 : countChannelScheduledRows(prev, channelKey);
        const importedRows: ClipRow[] = parsed.map((c, idx) => ({
          ...makeDefaultRow(c.url || fallbackUrl, baseOffset + idx, nowMs),
          mode: c.startSec === 0 && c.endSec === 0 ? "full" : "range",
          fromText: c.endSec > c.startSec ? fmtClipTime(c.startSec) : "",
          toText: c.endSec > c.startSec ? fmtClipTime(c.endSec) : "",
          title: c.title,
        }));
        return hasOnlyEmptyFirst ? importedRows : [...prev, ...importedRows];
      });
      setImportText("");
      setImportOpen(false);
      setError(null);
      onNotify(`تم استيراد ${parsed.length} مقطع كبطاقات جاهزة!`);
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

    if (rows.some(row => row.folded)) {
      setRows(prev => prev.map(row => row.folded ? { ...row, folded: false } : row));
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
          setError(`في «مقطع #${i + 1}» فعّلت النشر التلقائي بدون ربط قناة يوتيوب — اربط قناتك أولاً.`);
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
            `في «مقطع #${i + 1}» اخترت «جزء محدد» بدون كتابة التوقيت — اكتب من/إلى أو اختر «الفيديو كامل».`,
          );
          return;
        } else if (s === null || e === null
          || !validateClipRange(s, e, isLocal ? r.localDurationSec : r.meta?.durationSec || null)) {
          setError(`راجع التوقيت في «مقطع #${i + 1}» — اكتب البداية والنهاية بشكل صحيح (مثال: 01:00 إلى 05:30).`);
          return;
        } else {
          const clipTitle = r.title.trim() || `${baseTitle.slice(0, 45)} (${fmtClipTime(s)} - ${fmtClipTime(e)})`;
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
      setError("أضف رابط فيديو أو اختر ملف من جهازك عشان نبدأ.");
      return;
    }

    const silenceOverride = SILENCE_PRESET_CONFIGS[silenceModeId as SilencePresetId] ?? SILENCE_PRESET_CONFIGS.auto;

    try {
      const files = validClips.map((clip) => clip.thumbFile ?? null);
      const signature = JSON.stringify({
        clips: validClips.map(({ thumbFile: _, ...clip }) => clip),
        quality,
        silenceOverride,
      });
      let pending = pendingEnqueueRef.current;
      if (!pending || pending.signature !== signature
        || !files.every((file, index) => file === pending?.files[index])) {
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
      // Advance per-channel dailySlot cursor ONLY for clips actually enqueued with a schedule.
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
      className={`mx-auto max-w-4xl space-y-5 transition ${hasLiveDock ? "pb-24" : "pb-6"} ${
        dragOverStudio ? "rounded-3xl ring-2 ring-violet-400 ring-offset-4" : ""
      }`}
    >
      {/* Friendly Studio Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-extrabold text-slate-900">استوديو المقاطع والأوتوميشن</h1>
          <p className="text-xs text-slate-500">
            اختر بروفايل أوتوميشن جاهز أو أضف روابط يوتيوب / ملفات جهازك، وحدد التوقيت وابدأ فوراً.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            data-testid="open-template-studio-btn"
            onClick={onOpenTemplateStudio}
            className="inline-flex items-center gap-1.5 rounded-full border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-bold text-slate-700 shadow-xs transition hover:border-violet-300 hover:bg-violet-50 hover:text-violet-700"
          >
            <Palette className="h-3.5 w-3.5 text-violet-600" />
            تصميم القوالب ({compositions.length})
          </button>
          <span className="rounded-full bg-violet-50 px-3 py-1 text-xs font-bold text-violet-700">
            {rows.length} {rows.length === 1 ? "مقطع" : "مقاطع"}
          </span>
        </div>
      </div>

      {/* Automation Profile Strip */}
      <section
        data-testid="automation-profile-strip"
        className="flex flex-wrap items-center justify-between gap-2.5 rounded-2xl border border-slate-200/90 bg-white px-4 py-3 shadow-xs"
      >
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1.5 text-xs font-extrabold text-slate-700">
            <Sliders className="h-3.5 w-3.5 text-violet-600" />
            بروفايل الأوتوميشن:
          </span>
          {profiles.length === 0 ? (
            <span className="text-xs text-slate-400">
              أنشئ بروفايل لحفظ (القناة + القالب + السكتات + النشر التلقائي) بضغطة واحدة
            </span>
          ) : (
            profiles.map((p) => {
              const active = selectedProfileId === p.id;
              return (
                <button
                  key={p.id}
                  type="button"
                  data-testid={`profile-pill-${p.id}`}
                  onClick={() => applyProfileToAllRows(p)}
                  className={`inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-bold transition ${
                    active
                      ? "border-violet-500 bg-violet-600 text-white shadow-xs"
                      : "border-slate-200 bg-slate-50 text-slate-700 hover:border-violet-300 hover:bg-violet-50 hover:text-violet-700"
                  }`}
                >
                  {p.isDefault && (
                    <Star
                      className={`h-3 w-3 ${
                        active ? "fill-amber-300 text-amber-200" : "fill-amber-400 text-amber-500"
                      }`}
                    />
                  )}
                  <span>{p.name}</span>
                </button>
              );
            })
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {selectedProfile && (
            <button
              type="button"
              data-testid="apply-profile-all-btn"
              onClick={() => applyProfileToAllRows(selectedProfile)}
              className="rounded-xl border border-violet-200 bg-violet-50 px-2.5 py-1.5 text-[11px] font-bold text-violet-700 hover:bg-violet-100"
            >
              تطبيق على الكل
            </button>
          )}
          <button
            type="button"
            data-testid="new-profile-btn"
            onClick={() => onOpenProfiles(null)}
            className="inline-flex items-center gap-1 rounded-xl bg-slate-900 px-3 py-1.5 text-[11px] font-bold text-white hover:bg-slate-800"
          >
            <Plus className="h-3.5 w-3.5" />
            {profiles.length > 0 ? "إدارة / جديد" : "بروفايل جديد"}
          </button>
        </div>
      </section>

      {/* Error / Cookies Recovery Banner */}
      {localizedErr && (
        <div className="space-y-2.5">
          {localizedErr.isBotCheck ? (
            <CookiesRecoveryCard
              onNotify={onNotify}
              actionLabel="متابعة العمل"
              onResolved={() => {
                setError(null);
                setSuccessMsg("تم تفعيل يوتيوب بنجاح! يمكنك المتابعة الآن.");
              }}
            />
          ) : (
            <div className="rounded-2xl border border-rose-200 bg-rose-50 px-4 py-3 text-xs font-medium text-rose-800">
              {localizedErr.friendly}
            </div>
          )}
        </div>
      )}

      {successMsg && (
        <div className="rounded-2xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-xs font-medium text-emerald-800">
          {successMsg}
        </div>
      )}

      {/* Clip Cards List */}
      <div className="space-y-3" data-testid="clip-rows-list">
        {rows.map((row, idx) => {
          const folded = rows.length > 1 && !!row.folded;
          const parsedFrom = parseTimeInput(row.fromText);
          const parsedTo = parseTimeInput(row.toText);
          const durSec =
            parsedFrom !== null && parsedTo !== null && parsedTo > parsedFrom
              ? parsedTo - parsedFrom
              : null;

          return (
            <div
              key={row.id}
              data-testid={`clip-row-${idx}`}
              className="space-y-3.5 rounded-3xl border border-slate-200 bg-white p-5 shadow-sm transition hover:border-slate-300"
            >
              {/* Card Header */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="inline-flex h-7 w-7 items-center justify-center rounded-xl bg-violet-100 text-xs font-extrabold text-violet-700">
                    {idx + 1}
                  </span>
                  <span className="text-sm font-bold text-slate-900">مقطع #{idx + 1}</span>
                  {folded && <span className="max-w-60 truncate text-sm font-semibold text-slate-700" dir="auto">
                    {row.title || row.meta?.title || row.localFileName || row.url || "مقطع جديد"}
                  </span>}
                  {/* Source switch: YouTube vs Local File */}
                  <div className={folded ? "hidden" : "inline-flex rounded-xl border border-slate-200 bg-slate-100/80 p-0.5"}>
                    <button
                      type="button"
                      data-testid={`row-source-yt-${idx}`}
                      onClick={() => updateRow(row.id, { sourceKind: "youtube" })}
                      className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-bold transition ${
                        row.sourceKind === "youtube"
                          ? "bg-white text-red-600 shadow-sm"
                          : "text-slate-500 hover:text-slate-900"
                      }`}
                    >
                      <Youtube className="h-3 w-3" />
                      يوتيوب
                    </button>
                    <button
                      type="button"
                      data-testid={`row-source-local-${idx}`}
                      onClick={() => updateRow(row.id, { sourceKind: "local" })}
                      className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-bold transition ${
                        row.sourceKind === "local"
                          ? "bg-white text-violet-700 shadow-sm"
                          : "text-slate-500 hover:text-slate-900"
                      }`}
                    >
                      <HardDrive className="h-3 w-3" />
                      ملف من الجهاز
                    </button>
                  </div>
                  {durSec !== null && row.mode === "range" && (
                    <span
                      dir="ltr"
                      className="rounded-full bg-emerald-50 px-2.5 py-0.5 font-mono text-[11px] font-bold text-emerald-700"
                    >
                  {fmtClipTime(durSec)}
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1.5">
                  {(row.sourceKind === "youtube" ? row.url.trim() : row.localFilePath.trim()) && (
                    <button
                      type="button"
                      data-testid={`same-video-btn-${idx}`}
                      onClick={() => addClipFromSameVideo(row)}
                      className="inline-flex items-center gap-1 rounded-xl border border-violet-200 bg-violet-50 px-2.5 py-1.5 text-[11px] font-bold text-violet-700 transition hover:bg-violet-100"
                    >
                      <CopyPlus className="h-3.5 w-3.5" />
                      مقطع تاني من نفس الفيديو
                    </button>
                  )}
                  {rows.length > 1 && (
                    <button type="button" data-testid={`fold-${idx}`} aria-expanded={!folded}
                      onClick={() => updateRow(row.id, { folded: !folded })}
                      className="rounded-lg bg-slate-100 px-3 py-2 text-xs font-semibold text-slate-700">
                      {folded ? "تعديل المقطع" : "طي المقطع"}
                    </button>
                  )}
                  {rows.length > 1 && (
                    <button
                      type="button"
                      data-testid={`remove-row-btn-${idx}`}
                      onClick={() => removeRow(row.id)}
                      title="حذف هذا المقطع"
                      className="rounded-xl p-1.5 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600"
                    >
                      <Trash2 className="h-4 w-4" />
                    </button>
                  )}
                </div>
              </div>

              {folded && <p className="text-xs text-slate-600">
                {accounts.find(a => a.id === row.targetAccountId)?.channelTitle || "بدون قناة"} · {compositions.find(c => c.templateId === row.templateId)?.name || "بدون قالب"} · {row.autoPublish.enabled ? "نشر تلقائي" : "نشر يدوي"}
              </p>}
              <div hidden={folded} className="space-y-3.5">
              {/* Source Input: YouTube URL OR Local File Picker */}
              {row.sourceKind === "youtube" ? (
                <div className="flex flex-col gap-2 sm:flex-row">
                  <div className="relative flex flex-1 items-center">
                    <input
                      type="url"
                      dir="ltr"
                      data-testid={`row-url-${idx}`}
                      value={row.url}
                      onChange={(e) =>
                        updateRow(row.id, { url: e.target.value })
                      }
                      placeholder="https://www.youtube.com/watch?v=..."
                      className="w-full rounded-2xl border border-slate-300 bg-slate-50/70 py-2.5 pr-4 pl-20 text-left font-mono text-xs text-slate-900 placeholder:text-slate-400 focus:border-violet-500 focus:bg-white focus:outline-none"
                    />
                    <button
                      type="button"
                      onClick={() => pasteIntoRow(row.id)}
                      className="absolute left-2 inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-600 hover:bg-slate-100"
                    >
                      <ClipboardPaste className="h-3 w-3" />
                      لصق
                    </button>
                  </div>

                  <button
                    type="button"
                    data-testid={`row-timeline-btn-${idx}`}
                    disabled={row.analyzing || !row.url.trim()}
                    onClick={() => openRowTimeline(row)}
                    className="inline-flex shrink-0 items-center justify-center gap-1.5 rounded-2xl border border-slate-200 bg-slate-50 px-3.5 py-2.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-100 disabled:opacity-40"
                  >
                    {row.analyzing ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin text-violet-600" />
                    ) : (
                      <SlidersHorizontal className="h-3.5 w-3.5 text-violet-600" />
                    )}
                    التايم لاين والترانسكريبت
                  </button>
                </div>
              ) : (
                <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
                  <button
                    type="button"
                    data-testid={`pick-local-btn-${idx}`}
                    disabled={row.pickingLocal}
                    onClick={() => handlePickLocalFile(row.id)}
                    className="inline-flex shrink-0 items-center justify-center gap-2 rounded-2xl bg-slate-900 px-4 py-2.5 text-xs font-bold text-white shadow-sm transition hover:bg-slate-800 disabled:opacity-50"
                  >
                    {row.pickingLocal ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <FolderOpen className="h-4 w-4" />
                    )}
                    {row.localFilePath ? "تغيير الفيديو" : "اختيار فيديو من الجهاز"}
                  </button>
                  {row.localFilePath ? (
                    <div className="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-2xl border border-emerald-200 bg-emerald-50/70 px-3.5 py-2">
                      <div className="min-w-0">
                        <p className="truncate text-xs font-bold text-emerald-950">{row.localFileName}</p>
                        <p className="text-[11px] text-emerald-700">
                          المدة {fmtTime(row.localDurationSec)} • ملفك الأصلي محمي ولن يُمسح
                        </p>
                      </div>
                      {row.localDurationSec > 0 && (
                        <button
                          type="button"
                          onClick={() => updateRow(row.id, { timelineOpen: !row.timelineOpen })}
                          className="shrink-0 rounded-xl border border-emerald-300 bg-white px-2.5 py-1 text-[11px] font-bold text-emerald-800 hover:bg-emerald-50"
                        >
                          {row.timelineOpen ? "إخفاء التايم لاين" : "عرض التايم لاين"}
                        </button>
                      )}
                    </div>
                  ) : (
                    <span className="text-xs text-slate-500">
                      يدعم MP4 / MKV / MOV / WebM — بيفتح فوراً بدون نسخ ولا رفع!
                    </span>
                  )}
                </div>
              )}

              {/* Mode + From / To + Optional Title */}
              <div className="grid gap-3 sm:grid-cols-12">
                <div className="sm:col-span-4">
                  <label className="mb-1 block text-[11px] font-semibold text-slate-500">نوع التحميل</label>
                  <div className="grid grid-cols-2 rounded-xl border border-slate-200 bg-slate-100/80 p-0.5">
                    <button
                      type="button"
                      data-testid={`row-mode-range-${idx}`}
                      onClick={() => updateRow(row.id, { mode: "range" })}
                      className={`inline-flex items-center justify-center gap-1 rounded-lg py-1.5 text-xs font-bold transition ${
                        row.mode === "range"
                          ? "bg-white text-violet-700 shadow-sm"
                          : "text-slate-600 hover:text-slate-900"
                      }`}
                    >
                      <Scissors className="h-3 w-3" />
                      جزء محدد
                    </button>
                    <button
                      type="button"
                      data-testid={`row-mode-full-${idx}`}
                      onClick={() => updateRow(row.id, { mode: "full" })}
                      className={`inline-flex items-center justify-center gap-1 rounded-lg py-1.5 text-xs font-bold transition ${
                        row.mode === "full"
                          ? "bg-white text-violet-700 shadow-sm"
                          : "text-slate-600 hover:text-slate-900"
                      }`}
                    >
                      <Film className="h-3 w-3" />
                      الفيديو كامل
                    </button>
                  </div>
                </div>

                {row.mode === "range" && (
                  <div className="grid grid-cols-2 gap-2 sm:col-span-4">
                    <div>
                      <label className="mb-1 block text-[11px] font-semibold text-slate-500">من (البداية)</label>
                      <input
                        type="text"
                        dir="ltr"
                        data-testid={`row-from-${idx}`}
                        value={row.fromText}
                        onChange={(e) => updateRow(row.id, { fromText: e.target.value })}
                        onPaste={(e) => handleSmartPasteIntoRow(row, e)}
                        placeholder="00:00"
                        className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-center font-mono text-xs font-bold text-slate-900 focus:border-violet-500 focus:outline-none"
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-[11px] font-semibold text-slate-500">إلى (النهاية)</label>
                      <input
                        type="text"
                        dir="ltr"
                        data-testid={`row-to-${idx}`}
                        value={row.toText}
                        onChange={(e) => updateRow(row.id, { toText: e.target.value })}
                        onPaste={(e) => handleSmartPasteIntoRow(row, e)}
                        placeholder="10:00"
                        className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-center font-mono text-xs font-bold text-slate-900 focus:border-violet-500 focus:outline-none"
                      />
                    </div>
                  </div>
                )}

                <div className={row.mode === "range" ? "sm:col-span-4" : "sm:col-span-8"}>
                  <label className="mb-1 block text-[11px] font-semibold text-slate-500">
                    عنوان المقطع (اختياري)
                  </label>
                  <input
                    type="text"
                    data-testid={`row-title-${idx}`}
                    value={row.title}
                    onChange={(e) => updateRow(row.id, { title: e.target.value })}
                    onPaste={(e) => handleSmartPasteIntoRow(row, e)}
                    placeholder="العنوان — أو الصق سطر جاهز (01:43:27 - 02:00:10 | العنوان)"
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs text-slate-900 placeholder:text-slate-400 focus:border-violet-500 focus:outline-none"
                  />
                </div>
              </div>

              {/* Per-Video Template & Target YouTube Channel */}
              <div className="grid gap-3 border-t border-slate-100 pt-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-[11px] font-semibold text-slate-500">
                    قالب هذا الفيديو
                  </label>
                  <select
                    data-testid={`row-template-${idx}`}
                    value={row.templateId}
                    onChange={(e) => updateRow(row.id, { templateId: e.target.value, templateSource: "manual" })}
                    className="w-full rounded-xl border border-slate-200 bg-slate-50/70 px-3 py-2 text-xs font-semibold text-slate-800 focus:border-violet-500 focus:bg-white focus:outline-none"
                  >
                    <option value="">بدون قالب (قص فقط)</option>
                    {compositions.map((c) => (
                      <option key={c.templateId} value={c.templateId}>
                        {c.name}
                      </option>
                    ))}
                  </select>
                </div>

                <div>
                  <label className="mb-1 block text-[11px] font-semibold text-slate-500">
                    قناة النشر (اختياري)
                  </label>
                  {accounts.length > 0 ? (
                    <select
                      data-testid={`row-channel-${idx}`}
                      value={row.targetAccountId}
                      onChange={(e) => handleSelectRowChannel(row, e.target.value)}
                      className="w-full rounded-xl border border-slate-200 bg-slate-50/70 px-3 py-2 text-xs font-semibold text-slate-800 focus:border-violet-500 focus:bg-white focus:outline-none"
                    >
                      <option value="">تحديد عند النشر</option>
                      {accounts.map((acc) => (
                        <option key={acc.id} value={acc.id}>
                          {acc.channelTitle}
                        </option>
                      ))}
                    </select>
                  ) : (
                    <button
                      type="button"
                      data-testid={`row-connect-channel-${idx}`}
                      onClick={onConnectYoutube}
                      className="inline-flex w-full items-center justify-center gap-1.5 rounded-xl border border-dashed border-slate-300 bg-slate-50 px-3 py-2 text-xs font-semibold text-slate-600 hover:border-red-300 hover:bg-red-50/50 hover:text-red-700"
                    >
                      <Youtube className="h-3.5 w-3.5 text-red-600" />
                      ربط قناة يوتيوب للنشر المباشر
                    </button>
                  )}
                </div>
              </div>

              {/* Real FFmpeg Audio Waveform Timeline for Local Video */}
              {row.sourceKind === "local" && row.timelineOpen && row.localDurationSec > 0 && (
                <div className="space-y-2 rounded-2xl border border-slate-200 bg-slate-50/70 p-3.5">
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

              {/* Optional Interactive Timeline & Transcript Drawer (YouTube) */}
              {row.sourceKind === "youtube" && row.timelineOpen && row.meta && (
                <div className="space-y-3 rounded-2xl border border-slate-200 bg-slate-50/70 p-3.5">
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex min-w-0 items-center gap-3">
                      {row.meta.thumbnailUrl && (
                        <img
                          src={row.meta.thumbnailUrl}
                          alt={row.meta.title}
                          className="h-12 w-20 shrink-0 rounded-lg border border-slate-200 object-cover"
                        />
                      )}
                      <div className="min-w-0">
                        <p className="truncate text-xs font-bold text-slate-900">{row.meta.title}</p>
                        <p className="text-[11px] text-slate-500">
                          {row.meta.channel} • المدة {row.meta.durationSec ? fmtClipTime(row.meta.durationSec) : "—"}
                        </p>
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => updateRow(row.id, { timelineOpen: false })}
                      className="rounded-lg p-1 text-slate-400 hover:bg-white hover:text-slate-700"
                    >
                      <X className="h-4 w-4" />
                    </button>
                  </div>

                  {row.meta && (
                    <MediaTimeline
                      durationSec={row.meta.durationSec}
                      startSec={parsedFrom ?? 0}
                      endSec={parsedTo ?? Math.min(row.meta.durationSec, 120)}
                      key={row.url}
                      url={row.url.trim()}
                      live={row.meta.isLive}
                      onPick={() => handlePickLocalFile(row.id, row)}
                      onDuration={(durationSec, isLive) => updateRow(row.id, {
                        meta: {...row.meta!, durationSec, isLive},
                        toText: row.toText || fmtClipTime(Math.min(durationSec, (parsedFrom ?? 0)+120)),
                      })}
                      onChangeRange={(s, e) =>
                        updateRow(row.id, {
                          mode: "range",
                          fromText: fmtClipTime(s),
                          toText: fmtClipTime(e),
                        })
                      }
                    />
                  )}

                  {/* Transcript Status & Scrollable Viewer / Retry */}
                  {(row.segments?.length ?? 0) > 0 ? (
                    <div className="space-y-2 rounded-xl border border-emerald-200 bg-emerald-50/50 p-2.5">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-[11px] font-bold text-emerald-800">
                          ✓ تم جلب الترانسكريبت ({row.segments!.length} جملة)
                        </span>
                        <button
                          type="button"
                          data-testid={`toggle-transcript-${idx}`}
                          onClick={() => updateRow(row.id, { transcriptOpen: !row.transcriptOpen })}
                          className="rounded-lg border border-emerald-300 bg-white px-2.5 py-1 text-[11px] font-bold text-emerald-700 hover:bg-emerald-50"
                        >
                          {row.transcriptOpen ? "إخفاء النص" : "عرض نص الترانسكريبت"}
                        </button>
                      </div>
                      {row.transcriptOpen && (
                        <div className="max-h-48 space-y-1 overflow-y-auto rounded-lg border border-emerald-100 bg-white p-2 text-xs">
                          {row.segments!.slice(0, 300).map((seg, si) => (
                            <button
                              key={si}
                              type="button"
                              onClick={() => updateRow(row.id, { mode: "range", fromText: fmtClipTime(seg.startSec) })}
                              title="اضغط لتحديد هذا التوقيت كبداية للمقطع"
                              className="flex w-full items-start gap-2 rounded-md px-1.5 py-1 text-right hover:bg-violet-50"
                            >
                              <span dir="ltr" className="shrink-0 font-mono text-[10px] font-bold text-violet-600">
                                {fmtTime(seg.startSec)}
                              </span>
                              <span className="text-slate-700">{seg.text}</span>
                            </button>
                          ))}
                          {row.segments!.length > 300 && (
                            <p className="pt-1 text-center text-[10px] text-slate-400">
                              يظهر أول 300 جملة في المعاينة (النسخ وChatGPT وSRT يشملون الترانسكريبت بالكامل).
                            </p>
                          )}
                        </div>
                      )}
                    </div>
                  ) : (
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-200 bg-amber-50/70 px-3 py-2 text-[11px] text-amber-900">
                      <span>
                        {row.meta?.isLive
                          ? "هذا البث ما زال مباشراً على يوتيوب — انتظر انتهاء البث لتوفر المدة والترانسكريبت."
                          : row.transcriptError
                            ? localizeError(row.transcriptError).friendly
                            : (row.meta?.durationSec ?? 0) <= 1
                              ? "لم تكتمل معالجة البث على يوتيوب بعد — جرّب إعادة التحليل بعد قليل."
                              : "لا يوجد ترانسكريبت متاح لهذا الفيديو من يوتيوب حالياً."}
                      </span>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {row.meta && row.meta.durationSec === 0 && !row.meta.isLive && (
                          <button
                            type="button"
                            disabled={row.analyzing}
                            onClick={() => openRowTimeline(row, true)}
                            className="inline-flex items-center gap-1 rounded-lg border border-violet-300 bg-white px-2.5 py-1 text-[11px] font-bold text-violet-700 hover:bg-violet-50 disabled:opacity-50"
                          >
                            إعادة تحليل الفيديو
                          </button>
                        )}
                        <button
                          type="button"
                          disabled={row.fetchingTranscript}
                          onClick={() => handleRetryTranscript(row)}
                          className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-amber-300 bg-white px-2.5 py-1 text-[11px] font-bold text-amber-800 hover:bg-amber-100 disabled:opacity-50"
                        >
                          {row.fetchingTranscript && <Loader2 className="h-3 w-3 animate-spin" />}
                          إعادة محاولة جلب الترانسكريبت
                        </button>
                      </div>
                    </div>
                  )}

                  <div className="flex flex-wrap items-center gap-2">
                    <AiLaunchButtons
                      compact
                      onNotify={onNotify}
                      getPrompt={async () => {
                        const { prompt } = await api.buildClipPrompt(
                          row.meta!.title,
                          "أقوى المقاطع والمكالمات التي تجيب مشاهدات عالية",
                          row.segments ?? [],
                        );
                        return prompt;
                      }}
                    />
                    {(row.segments?.length ?? 0) > 0 && (
                      <button
                        type="button"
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
                            onNotify(`تم تحميل ملف SRT (${res.cueCount} جملة)`);
                          } catch (err) {
                            setError(err instanceof Error ? err.message : "تعذر تصدير ملف الترجمة SRT");
                          }
                        }}
                        className="inline-flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100"
                      >
                        <FileText className="h-3.5 w-3.5" />
                        تحميل ترجمة SRT
                      </button>
                    )}
                  </div>
                </div>
              )}

              {row.sourceKind === "youtube" && row.url.trim() && (
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl bg-violet-50 px-3 py-2 text-xs">
                  <span className="font-semibold text-violet-950">
                    {compositions.find(c => c.templateId === row.templateId)?.name || "بدون قالب"}
                    {row.templateId && (row.templateSource === "manual" ? " · اختيار يدوي" : " · ربط القناة")}
                    {row.hookIntro.enabled && " · مقدمة"}
                    {row.autoPublish.enabled && " · نشر تلقائي"}
                  </span>
                  {row.mode === "range" && (parsedFrom == null || parsedTo == null || !validateClipRange(parsedFrom, parsedTo, row.meta?.durationSec || null)) ?
                    <span className="text-rose-700">حدّد بداية ونهاية صحيحة للمعاينة</span> :
                    <button type="button" data-testid={`edit-frame-${idx}`} onClick={() => onEditFrame(row.id)}
                      className="rounded-lg border border-violet-200 bg-white px-3 py-2 font-bold text-violet-800 hover:bg-violet-100">
                      معاينة المقطع في المحرر
                    </button>}
                </div>
              )}
              <div className={row.hookIntro.enabled || row.autoPublish.enabled ? "grid gap-3" : "grid items-start gap-2 lg:grid-cols-2"}>
              {/* Dynamic Hook Intro Builder ("تشاهدون في هذا الفيديو...") */}
              <HookIntroPanel
                config={row.hookIntro}
                videoTitle={row.title || row.meta?.title || row.localFileName || `مقطع #${idx + 1}`}
                videoUrl={row.sourceKind === "youtube" ? row.url : undefined}
                localFilePath={row.sourceKind === "local" ? row.localFilePath : undefined}
                clipStartSec={row.mode === "range" ? (parsedFrom ?? 0) : 0}
                clipEndSec={
                  row.mode === "range"
                    ? (parsedTo ?? (row.sourceKind === "local" ? row.localDurationSec : row.meta?.durationSec ?? 0))
                    : (row.sourceKind === "local" ? row.localDurationSec : row.meta?.durationSec ?? 0)
                }
                segments={row.segments ?? []}
                onChange={(nextHook) => updateRow(row.id, { hookIntro: nextHook })}
                onNotify={onNotify}
              />

              {/* Per-Video Auto-Publish Toggle & Settings */}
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
            </div>
          );
        })}
      </div>

      {/* Add Another Video / Clip + Prominent Bulk Paste Buttons */}
      <div className="grid gap-2.5 sm:grid-cols-2">
        <button
          type="button"
          data-testid="add-another-row-btn"
          onClick={addNewVideoRow}
          className="flex w-full items-center justify-center gap-2 rounded-2xl border-2 border-dashed border-slate-300 bg-white/80 py-3.5 text-sm font-bold text-slate-600 transition hover:border-violet-400 hover:bg-violet-50/50 hover:text-violet-700"
        >
          <Plus className="h-4 w-4" />
          إضافة فيديو أو مقطع آخر
        </button>

        <button
          type="button"
          data-testid="toggle-import-bulk-btn"
          onClick={() => setImportOpen((v) => !v)}
          className={`flex w-full items-center justify-center gap-2 rounded-2xl border-2 border-dashed py-3.5 text-sm font-bold transition ${
            importOpen
              ? "border-violet-500 bg-violet-50 text-violet-700"
              : "border-violet-200 bg-violet-50/40 text-violet-700 hover:border-violet-400 hover:bg-violet-50"
          }`}
        >
          <Sparkles className="h-4 w-4" />
          لصق توقيتات وعناوين جاهزة (ChatGPT / Gemini)
        </button>
      </div>

      {importOpen && (
        <div className="space-y-2.5 rounded-2xl border border-violet-200 bg-white p-4 text-right shadow-sm">
          <p className="text-xs font-semibold text-slate-600">
            الصق سطر واحد أو قائمة سطور بالشكل التالي، وسيتم تصنيف البداية والنهاية والعنوان تلقائياً:
          </p>
          <textarea
            rows={4}
            dir="auto"
            value={importText}
            onChange={(e) => setImportText(e.target.value)}
            placeholder={"مثال:\n01:43:27 - 02:00:10 | هل أمر النبي بشرب بول الإبل؟ متصلة بالألمانية تسأل والشيخ يرد\n10:15 - 24:30 | أقوى مكالمة"}
            className="w-full rounded-xl border border-slate-300 bg-slate-50 p-3 font-mono text-xs text-slate-900 focus:border-violet-500 focus:bg-white focus:outline-none"
          />
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setImportOpen(false)}
              className="rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-50"
            >
              إلغاء
            </button>
            <button
              type="button"
              onClick={handleImportBulkText}
              className="rounded-xl bg-violet-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-violet-700"
            >
              تحويل لبطاقات
            </button>
          </div>
        </div>
      )}

      {/* Clean Bottom Action Bar (Quality + Silence Cut + Single Primary Start CTA) */}
      <section className="grid gap-3 rounded-3xl border border-slate-200 bg-white p-5 shadow-sm sm:grid-cols-3">
        <div>
          <label className="mb-1 block text-xs font-semibold text-slate-600">الجودة</label>
          <select
            value={quality}
            onChange={(e) => setQuality(e.target.value as QualityPreset)}
            className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2.5 text-xs font-semibold text-slate-900"
          >
            <option value="mp41080">عالية 1080p (موصى به)</option>
            <option value="mp4720">متوسطة 720p (سريعة)</option>
            <option value="mp4480">خفيفة 480p</option>
          </select>
        </div>

        <div>
          <label className="mb-1 block text-xs font-semibold text-slate-600">قص السكتات</label>
          <select
            data-testid="silence-mode-select"
            value={silenceModeId}
            onChange={(e) => setSilenceModeId(e.target.value)}
            className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2.5 text-xs font-semibold text-slate-900"
          >
            {SILENCE_PRESET_OPTIONS.map((m) => (
              <option key={m.id} value={m.id}>
                {m.label}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-end">
          <button
            type="button"
            data-testid="start-bulk-btn"
            onClick={handleStartAll}
            disabled={enqueuing || filledCount === 0}
            className="inline-flex w-full items-center justify-center gap-2 rounded-2xl bg-violet-600 px-5 py-2.5 text-sm font-bold text-white shadow-sm transition hover:bg-violet-700 disabled:opacity-40"
          >
            {enqueuing ? <Loader2 className="h-4 w-4 animate-spin" /> : <Play className="h-4 w-4" />}
            ابدأ التحميل والتجهيز {filledCount > 0 ? `(${filledCount})` : ""}
          </button>
        </div>
      </section>
    </div>
  );
};

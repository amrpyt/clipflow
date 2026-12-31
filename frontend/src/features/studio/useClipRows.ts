import { api } from "@/shared/api";
import { parseTimeInput, resolveBoundTemplateId, validateClipRange } from "./discoverModel";
import { applyProfileToDraft } from "./profileModel";
import { loadStudioDraft, saveStudioDraft } from "./studioDraft";
import type {
  AutomationProfile,
  ChannelBinding,
  CompositionDocument,
  FrameSource,
  PublicYoutubeAccount,
  QualityPreset,
} from "@/shared/types";
import { useEffect, useRef, useState } from "react";
import { makeRow, type ClipRow } from "./clipRow";

/** The clip cards and the choices around them: profile, quality, silence. Saved as a draft. */
export function useClipRows({
  compositions,
  bindings,
  accounts,
  profiles,
  applyProfileSignal,
  onSources,
  onNotify,
  setError,
}: {
  compositions: CompositionDocument[];
  bindings: ChannelBinding[];
  accounts: PublicYoutubeAccount[];
  profiles: AutomationProfile[];
  applyProfileSignal?: { profile: AutomationProfile; nonce: number } | null;
  onSources: (sources: FrameSource[]) => void;
  onNotify: (msg: string) => void;
  setError: (error: string | null) => void;
}) {
  const defaultProfile = profiles.find((p) => p.isDefault) ?? null;
  const defaultAccId = defaultProfile?.accountId ?? accounts[0]?.id ?? "";
  const defaultTplId = defaultProfile
    ? defaultProfile.templateId ?? ""
    : accounts[0]
      ? resolveBoundTemplateId(accounts[0], bindings, compositions) ?? ""
      : "";

  // Cards the user had not sent yet, from before a reload, update or crash.
  const [restored] = useState(() => loadStudioDraft<ClipRow, QualityPreset>());
  const [selectedProfileId, setSelectedProfileId] = useState<string>(
    restored?.selectedProfileId ?? defaultProfile?.id ?? "",
  );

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

  const [rows, setRows] = useState<ClipRow[]>(
    () => restored?.rows ?? [makeRow("", defaultTplId, defaultAccId)],
  );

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

  const [quality, setQuality] = useState<QualityPreset>(restored?.quality ?? "mp41080");
  const [silenceModeId, setSilenceModeId] = useState<string>(restored?.silenceModeId ?? "auto");
  useEffect(() => {
    saveStudioDraft({ rows, quality, silenceModeId, selectedProfileId });
  }, [rows, quality, silenceModeId, selectedProfileId]);
  // Defaults must never overwrite restored choices.
  const didInitTplRef = useRef(Boolean(restored || defaultTplId));
  const didInitAccRef = useRef(Boolean(restored || defaultAccId));
  const didInitProfileRef = useRef(Boolean(restored || defaultProfile));
  const lastProfileSignalRef = useRef<number>(0);
  const analysisRequestsRef = useRef(new Map<string, { url: string; token: number }>());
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

  // The server forgets picked files when it restarts, so register restored ones again.
  useEffect(() => {
    restored?.rows.forEach((row) => {
      if (row.sourceKind !== "local" || !row.localFilePath) return;
      api
        .inspectLocalVideo(row.localFilePath)
        .then((info) => updateRestoredLocal(row.id, { localPreviewId: info.previewId }))
        .catch((err) => setError(err instanceof Error ? err.message : "تعذر فتح الملف المحلي"));
    });
  }, []);

  function updateRestoredLocal(id: string, patch: Partial<ClipRow>) {
    setRows((prev) => prev.map((row) => (row.id === id ? { ...row, ...patch } : row)));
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

  function removeRow(id: string) {
    setRows((prev) => (prev.length <= 1 ? prev : prev.filter((r) => r.id !== id)));
  }

  return {
    rows,
    setRows,
    quality,
    setQuality,
    silenceModeId,
    setSilenceModeId,
    selectedProfileId,
    defaultProfile,
    analysisRequestsRef,
    makeDefaultRow,
    countChannelScheduledRows,
    updateRow,
    handleSelectRowChannel,
    applyProfileToAllRows,
    addNewVideoRow,
    addClipFromSameVideo,
    removeRow,
  };
}

export type ClipRows = ReturnType<typeof useClipRows>;

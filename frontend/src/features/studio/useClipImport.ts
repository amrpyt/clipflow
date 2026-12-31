import { api } from "@/shared/api";
import { parseSmartClipLines } from "./discoverModel";
import {
  fmtClipTime,
  type AutomationProfile,
  type ParsedClipRange,
  type PublicYoutubeAccount,
  type TranscriptSegment,
  type VideoMetadata,
} from "@/shared/types";
import React, { useState } from "react";
import { makeRow, type ClipRow } from "./clipRow";
import type { ClipRows } from "./useClipRows";

/** Every way of turning pasted or dropped text into cards. */
export function useClipImport({
  cards,
  accounts,
  profiles,
  onNotify,
  setError,
}: {
  cards: ClipRows;
  accounts: PublicYoutubeAccount[];
  profiles: AutomationProfile[];
  onNotify: (msg: string) => void;
  setError: (error: string | null) => void;
}) {
  const {
    rows,
    setRows,
    selectedProfileId,
    defaultProfile,
    makeDefaultRow,
    countChannelScheduledRows,
  } = cards;
  const [dragOverStudio, setDragOverStudio] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [importText, setImportText] = useState("");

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
        downloadOnly: base.downloadOnly,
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

  return {
    dragOverStudio,
    setDragOverStudio,
    importOpen,
    setImportOpen,
    importText,
    setImportText,
    applyImportedClips,
    handleSmartPasteIntoRow,
    handleStudioDrop,
    handleImportBulkText,
  };
}

export type ClipImport = ReturnType<typeof useClipImport>;

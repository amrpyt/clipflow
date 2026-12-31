import { parseSmartClipLines } from "./discoverModel";
import {
  type AutomationProfile,
  type PublicYoutubeAccount,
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
}: {
  cards: ClipRows;
  accounts: PublicYoutubeAccount[];
  profiles: AutomationProfile[];
  onNotify: (msg: string) => void;
}) {
  const {
    setRows,
    selectedProfileId,
    defaultProfile,
    makeDefaultRow,
    countChannelScheduledRows,
  } = cards;
  const [dragOverStudio, setDragOverStudio] = useState(false);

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

  return {
    dragOverStudio,
    setDragOverStudio,
    handleSmartPasteIntoRow,
    handleStudioDrop,
  };
}

export type ClipImport = ReturnType<typeof useClipImport>;

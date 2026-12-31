import { api } from "@/shared/api";
import { SILENCE_PRESET_CONFIGS, type SilencePresetId } from "@/shared/lib/silencePresets";
import { advanceChannelScheduledMs } from "./profileModel";
import type { CompositionDocument, PublicYoutubeAccount, QualityPreset } from "@/shared/types";
import { singleFlight } from "@/shared/lib/singleFlight";
import React, { useRef, useState } from "react";
import type { ClipRow } from "./clipRow";
import { buildClipRequests } from "./buildClipRequests";

/** "Start" button: validate, upload thumbnails once, then send everything as one request. */
export function useEnqueue({
  rows,
  setRows,
  accounts,
  compositions,
  quality,
  silenceModeId,
  makeDefaultRow,
  setError,
  onJobsQueued,
}: {
  rows: ClipRow[];
  setRows: React.Dispatch<React.SetStateAction<ClipRow[]>>;
  accounts: PublicYoutubeAccount[];
  compositions: CompositionDocument[];
  quality: QualityPreset;
  silenceModeId: string;
  makeDefaultRow: (url?: string, indexOffset?: number) => ClipRow;
  setError: (error: string | null) => void;
  onJobsQueued: () => void;
}) {
  const [enqueuing, setEnqueuing] = useState(false);
  const enqueueOnceRef = useRef(singleFlight());
  const pendingEnqueueRef = useRef<{
    signature: string;
    files: (File | null)[];
    requestId: string;
    clips: Parameters<typeof api.enqueueBulk>[0];
  } | null>(null);

  async function handleStartAll() {
    await enqueueOnceRef.current(async () => {
      setEnqueuing(true);
      try {
        setError(null);
        if (rows.some((row) => row.folded)) {
          setRows((prev) => prev.map((row) => (row.folded ? { ...row, folded: false } : row)));
        }
        const built = buildClipRequests(rows, accounts, compositions);
        if ("error" in built) {
          setError(built.error);
          return;
        }
        const validClips = built.clips;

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

  return { enqueuing, handleStartAll };
}

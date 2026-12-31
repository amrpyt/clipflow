import { RiCloseLine } from "@remixicon/react";
import { AiPromptStudio } from "@/features/studio/AiPromptStudio";
import { Button } from "@/shared/ui/base/buttons/button";
import { MediaTimeline } from "@/features/studio/MediaTimeline";
import { fmtClipTime } from "@/shared/types";
import type { ClipPartProps } from "./clipContext";
import { TranscriptPanel } from "./TranscriptPanel";

/** Waveform for local files; player, transcript and AI prompts for YouTube. */
export function ClipTimeline({ row, idx, parsedFrom, parsedTo, studio }: ClipPartProps) {
  const { updateRow, handlePickLocalFile, applyImportedClips, onNotify } = studio;
  return (
    <>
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

          <TranscriptPanel
            row={row}
            idx={idx}
            parsedFrom={parsedFrom}
            parsedTo={parsedTo}
            studio={studio}
          />

          {/* All-in-One Dynamic AI Prompt Studio */}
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
    </>
  );
}

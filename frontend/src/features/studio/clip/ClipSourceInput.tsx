import { useEffect, useRef } from "react";
import { RiClipboardLine, RiEqualizerLine, RiFolderOpenLine } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { fmtTime } from "@/shared/types";
import type { ClipPartProps } from "./clipContext";

/** YouTube link box, or the local file picker. */
export function ClipSourceInput({ row, idx, studio }: ClipPartProps) {
  const { updateRow, pasteIntoRow, openRowTimeline, handlePickLocalFile } = studio;

  // A complete link shows the video and its timeline without another click.
  // Each link is tried once, so a failed lookup does not repeat.
  const asked = useRef("");
  useEffect(() => {
    const url = row.url.trim();
    if (row.sourceKind !== "youtube" || row.meta || row.analyzing || asked.current === url) return;
    if (!/(youtu\.be\/|[?&]v=|\/live\/|\/shorts\/)[\w-]{11}/.test(url)) return;
    asked.current = url;
    openRowTimeline(row);
  }, [row.url, row.sourceKind, row.meta, row.analyzing]);
  return (
    <>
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

          {!(row.meta && row.timelineOpen) && row.url.trim() && (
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
              {row.analyzing ? "جاري التحميل…" : "اعرض الفيديو"}
            </Button>
          )}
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
            <span className="text-caption-1-regular text-text-secondary">
              يدعم MP4 وMKV وMOV وWebM مباشرة دون نسخ أو رفع.
            </span>
          )}
        </div>
      )}
    </>
  );
}

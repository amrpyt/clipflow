import { RiDeleteBinLine, RiFileCopyLine, RiHardDrive2Line, RiYoutubeLine } from "@remixicon/react";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@/shared/ui/base/segmented-control/segmented-control";
import { fmtClipTime } from "@/shared/types";
import type { ClipPartProps } from "./clipContext";

/** Number, source switch and card actions. */
export function ClipHeader({ row, idx, parsedFrom, parsedTo, studio }: ClipPartProps) {
  const { updateRow, removeRow, addClipFromSameVideo, rowCount } = studio;
  const folded = rowCount > 1 && !!row.folded;
  const durSec =
    parsedFrom !== null && parsedTo !== null && parsedTo > parsedFrom ? parsedTo - parsedFrom : null;
  return (
    <>
      {/* Card Header */}
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex flex-wrap items-center gap-2.5">
          <Chip variant="bold" color="purple" className="font-mono tabular-nums">
            {idx + 1}
          </Chip>
          <span className="text-body-medium text-text-primary">مقطع #{idx + 1}</span>
          {folded && (
            <span className="max-w-60 truncate text-body-2-medium text-text-secondary" dir="auto">
              {row.title || row.meta?.title || row.localFileName || row.url || "مقطع جديد"}
            </span>
          )}

          {!folded && (
            <SegmentedControl
              aria-label={`مصدر المقطع ${idx + 1}`}
              selectedKeys={[row.sourceKind]}
              onSelectionChange={(keys) => {
                const next = [...(keys as Set<string>)][0] as "youtube" | "local" | undefined;
                if (next) updateRow(row.id, { sourceKind: next });
              }}
            >
              <SegmentedControlItem id="youtube" data-testid={`row-source-yt-${idx}`}>
                <span className="inline-flex items-center gap-1.5 text-caption-1-semibold">
                  <RiYoutubeLine className="size-3.5 text-status-rose-text" aria-hidden />
                  يوتيوب
                </span>
              </SegmentedControlItem>
              <SegmentedControlItem id="local" data-testid={`row-source-local-${idx}`}>
                <span className="inline-flex items-center gap-1.5 text-caption-1-semibold">
                  <RiHardDrive2Line className="size-3.5 text-accent-600" aria-hidden />
                  ملف من الجهاز
                </span>
              </SegmentedControlItem>
            </SegmentedControl>
          )}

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
          {rowCount > 1 && (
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
          {rowCount > 1 && (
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
    </>
  );
}

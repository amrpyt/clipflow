import { RiAddLine, RiDeleteBinLine, RiPlayFill } from "@remixicon/react";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { parseYouTubeVideoId } from "@/shared/lib/hookPreview";
import { fmtTime, type HookIntroConfig } from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import type { HookMoments } from "./useHookMoments";
import type { HookPreview } from "./useHookPreview";

interface Props {
  config: HookIntroConfig;
  hooks: HookMoments;
  preview: HookPreview;
  rangeStart: number;
  rangeEnd: number;
  videoUrl?: string;
  localFilePath?: string;
  onChange: (next: HookIntroConfig) => void;
}

export function HookMomentList({
  config,
  hooks,
  preview,
  rangeStart,
  rangeEnd,
  videoUrl,
  localFilePath,
  onChange,
}: Props) {
  const { updateMoment, addManualMoment } = hooks;
  const { previewMomentIndex, setPreviewMomentIndex, openPreview } = preview;

  return (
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
  );
}

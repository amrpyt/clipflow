import { RiCropLine, RiRestartLine } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import type { LayerSpec } from "@/shared/types";
import { clamp, clampCrop, computeAspectCrop, getCroppedAspect } from "@/features/editor/geometry";

interface Props {
  selectedLayer: LayerSpec | null;
  frameAspect: number;
  cropMode: boolean;
  onToggleCropMode?: (active: boolean) => void;
  onUpdateLayer: (layerId: string, patch: Partial<LayerSpec>) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
}

/** Crop presets and values for the selected layer. */
export function CropTab({
  selectedLayer,
  frameAspect,
  cropMode,
  onToggleCropMode,
  onUpdateLayer,
  onBeginInteraction,
  onCommitInteraction,
}: Props) {
  const rangeGesture = {
    onPointerDown: onBeginInteraction,
    onPointerUp: onCommitInteraction,
    onPointerCancel: onCommitInteraction,
    onFocus: onBeginInteraction,
    onBlur: onCommitInteraction,
  };

  return (
    <div className="flex flex-col gap-3">
      {selectedLayer?.kind === "sourceVideo" ? (() => {
        const c = clampCrop(selectedLayer.crop);
        const keepW = Math.max(0.05, 1 - c.left - c.right);
        const keepH = Math.max(0.05, 1 - c.top - c.bottom);
        const croppedAspect = getCroppedAspect(c, frameAspect);
        return (
          <>
            {onToggleCropMode && (
              <Button
                type="button"
                variant={cropMode ? "primary" : "secondary"}
                size="small"
                data-testid="inspector-crop-mode-btn"
                disabled={selectedLayer.locked}
                leadingIcon={RiCropLine}
                onClick={() => onToggleCropMode(!cropMode)}
              >
                {cropMode ? "إنهاء أداة القص التفاعلية" : "تعديل القص على الشاشة"}
              </Button>
            )}

            <div className="flex items-center justify-between rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2 text-caption-1-medium">
              <span className="text-text-secondary">الجزء الظاهر</span>
              <span dir="ltr" className="font-mono font-semibold text-text-primary tabular-nums">
                {Math.round(keepW * 100)}% × {Math.round(keepH * 100)}% ({croppedAspect.toFixed(2)}:1)
              </span>
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="text-caption-1-semibold text-text-primary">مقاسات سريعة</div>
              <div className="grid grid-cols-4 gap-1" dir="ltr">
                {(
                  [
                    { id: "16-9", label: "16:9", crop: computeAspectCrop(frameAspect, 16 / 9) },
                    { id: "4-3", label: "4:3", crop: computeAspectCrop(frameAspect, 4 / 3) },
                    { id: "1-1", label: "1:1", crop: computeAspectCrop(frameAspect, 1) },
                    { id: "9-16", label: "9:16", crop: computeAspectCrop(frameAspect, 9 / 16) },
                  ] as const
                ).map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    data-testid={`crop-preset-${preset.id}`}
                    disabled={selectedLayer.locked}
                    onClick={() => onUpdateLayer(selectedLayer.id, { crop: preset.crop })}
                    className="cursor-pointer rounded-lg border border-border-button-default bg-background-secondary-default py-1 font-mono text-[14px] font-semibold text-text-primary transition-colors hover:bg-background-primary-hover disabled:opacity-50"
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
              <div className="grid grid-cols-3 gap-1">
                <button
                  type="button"
                  data-testid="crop-preset-half-right"
                  disabled={selectedLayer.locked}
                  onClick={() =>
                    onUpdateLayer(selectedLayer.id, {
                      crop: { left: 0.5, top: 0, right: 0, bottom: 0 },
                    })
                  }
                  className="cursor-pointer rounded-lg border border-border-button-default bg-background-secondary-default py-1 text-[14px] font-semibold text-text-secondary transition-colors hover:bg-background-primary-hover hover:text-text-primary disabled:opacity-50"
                >
                  نصف يمين
                </button>
                <button
                  type="button"
                  data-testid="crop-preset-half-left"
                  disabled={selectedLayer.locked}
                  onClick={() =>
                    onUpdateLayer(selectedLayer.id, {
                      crop: { left: 0, top: 0, right: 0.5, bottom: 0 },
                    })
                  }
                  className="cursor-pointer rounded-lg border border-border-button-default bg-background-secondary-default py-1 text-[14px] font-semibold text-text-secondary transition-colors hover:bg-background-primary-hover hover:text-text-primary disabled:opacity-50"
                >
                  نصف يسار
                </button>
                <button
                  type="button"
                  data-testid="crop-preset-reset"
                  disabled={selectedLayer.locked}
                  onClick={() =>
                    onUpdateLayer(selectedLayer.id, {
                      crop: { left: 0, top: 0, right: 0, bottom: 0 },
                    })
                  }
                  className="inline-flex cursor-pointer items-center justify-center gap-1 rounded-lg border border-border-button-default bg-background-primary-default py-1 text-[14px] font-semibold text-text-secondary transition-colors hover:bg-background-primary-hover hover:text-text-primary disabled:opacity-50"
                >
                  <RiRestartLine className="size-3" aria-hidden />
                  إعادة ضبط
                </button>
              </div>
            </div>

            {(["left", "right", "top", "bottom"] as const).map((side) => {
              const labels = {
                left: "قص يسار",
                right: "قص يمين",
                top: "قص أعلى",
                bottom: "قص أسفل",
              };
              const pct = Math.round(selectedLayer.crop[side] * 100);
              return (
                <div key={side} className="flex flex-col gap-1">
                  <div className="flex justify-between text-caption-1-semibold text-text-primary">
                    <span>{labels[side]}</span>
                    <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
                      {pct}%
                    </span>
                  </div>
                  <input
                    type="range"
                    dir="ltr"
                    {...rangeGesture}
                    data-testid={`crop-${side}-slider`}
                    min={0}
                    max={90}
                    step={1}
                    disabled={selectedLayer.locked}
                    value={pct}
                    onChange={(e) => {
                      const raw = Number(e.target.value) / 100;
                      const opposite =
                        side === "left"
                          ? "right"
                          : side === "right"
                            ? "left"
                            : side === "top"
                              ? "bottom"
                              : "top";
                      const capped = clamp(raw, 0, Math.max(0, 0.95 - selectedLayer.crop[opposite]));
                      onUpdateLayer(selectedLayer.id, {
                        crop: clampCrop({ ...selectedLayer.crop, [side]: capped }),
                      });
                    }}
                    className="w-full accent-accent-600"
                  />
                </div>
              );
            })}
          </>
        );
      })() : (
        <div className="rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3 text-center text-caption-1-regular text-text-secondary">
          القص متاح لطبقة «الفيديو الأساسي». اخترها من قائمة الطبقات.
        </div>
      )}
    </div>

  );
}

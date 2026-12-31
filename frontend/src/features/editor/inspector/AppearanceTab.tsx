import { useRef } from "react";
import { RiUpload2Line } from "@remixicon/react";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Button } from "@/shared/ui/base/buttons/button";
import type { CanvasSpec, CompositionDocument, LayerSpec, MediaAsset } from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import { clamp, opacityToPct, pctToOpacity } from "@/features/editor/geometry";

const FIT_OPTIONS = [
  { value: "contain", label: "احتواء كامل" },
  { value: "cover", label: "ملء الإطار" },
  { value: "fill", label: "تمديد" },
] as const;

const RADIUS_PRESETS_PX = [0, 16, 32, 48, 64] as const;

interface Props {
  doc: CompositionDocument;
  selectedLayer: LayerSpec | null;
  onUpdateLayer: (layerId: string, patch: Partial<LayerSpec>) => void;
  onUpdateCanvas: (patch: Partial<CanvasSpec>) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
  onUploadBackground: (file: File) => void;
  onUploadVideoBackground: (file: File) => void;
  assets: MediaAsset[];
}

/** Opacity, fit, corners, background and canvas. */
export function AppearanceTab({
  doc,
  selectedLayer,
  onUpdateLayer,
  onUpdateCanvas,
  onBeginInteraction,
  onCommitInteraction,
  onUploadBackground,
  onUploadVideoBackground,
  assets,
}: Props) {
  const bgUploadRef = useRef<HTMLInputElement | null>(null);
  const bgVideoUploadRef = useRef<HTMLInputElement | null>(null);
  const bgAssets = assets.filter((a) => a.kind === "background");
  const bgVideoAssets = assets.filter((a) => a.kind === "video");
  const rangeGesture = {
    onPointerDown: onBeginInteraction,
    onPointerUp: onCommitInteraction,
    onPointerCancel: onCommitInteraction,
    onFocus: onBeginInteraction,
    onBlur: onCommitInteraction,
  };
  const textGesture = { onFocus: onBeginInteraction, onBlur: onCommitInteraction };
  const minCanvasDim = Math.max(1, Math.min(doc.canvas.width, doc.canvas.height));

  return (
    <div className="flex flex-col gap-3.5">
      {selectedLayer ? (
        <div className="flex flex-col gap-2.5 rounded-xl border border-separator-border bg-background-secondary-default p-3">
          <div className="flex items-center justify-between gap-2">
            <label className="whitespace-nowrap text-caption-1-semibold text-text-primary">
              الشفافية
            </label>
            <div className="flex items-center gap-1" dir="ltr">
              <input
                type="number"
                {...textGesture}
                data-testid="opacity-input"
                min={0}
                max={100}
                step={1}
                disabled={selectedLayer.locked}
                value={opacityToPct(selectedLayer.opacity)}
                onChange={(e) => {
                  if (e.target.value.trim() === "") return;
                  const pct = Number(e.target.value);
                  if (Number.isFinite(pct)) {
                    onUpdateLayer(selectedLayer.id, { opacity: pctToOpacity(pct) });
                  }
                }}
                className="h-7 w-16 rounded-lg border border-border-button-default bg-background-primary-default px-2 text-center font-mono text-caption-1-semibold text-text-primary tabular-nums outline-none focus:border-accent-500"
              />
              <span className="text-caption-1-medium text-text-tertiary">%</span>
            </div>
          </div>

          <input
            type="range"
            dir="ltr"
            {...rangeGesture}
            data-testid="opacity-slider"
            min={0}
            max={100}
            step={1}
            disabled={selectedLayer.locked}
            value={opacityToPct(selectedLayer.opacity)}
            onChange={(e) =>
              onUpdateLayer(selectedLayer.id, {
                opacity: pctToOpacity(Number(e.target.value)),
              })
            }
            className="w-full accent-accent-600"
          />

          <div className="grid grid-cols-5 gap-1" dir="ltr">
            {[0, 25, 50, 75, 100].map((p) => {
              const active = opacityToPct(selectedLayer.opacity) === p;
              return (
                <button
                  key={p}
                  type="button"
                  data-testid={`opacity-preset-${p}`}
                  disabled={selectedLayer.locked}
                  onClick={() =>
                    onUpdateLayer(selectedLayer.id, { opacity: pctToOpacity(p) })
                  }
                  className={cx(
                    "cursor-pointer rounded-lg border py-1 font-mono text-[11px] font-semibold tabular-nums transition-colors disabled:opacity-50",
                    active
                      ? "border-accent-500 bg-accent-600 text-white"
                      : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover hover:text-text-primary",
                  )}
                >
                  {p}%
                </button>
              );
            })}
          </div>
        </div>
      ) : (
        <div className="rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3 text-center text-caption-1-regular text-text-secondary">
          اختر طبقة من القائمة أو الكانفس لتعديل شفافيتها.
        </div>
      )}

      {selectedLayer?.kind === "sourceVideo" && (() => {
        const radiusPx = Math.round(selectedLayer.cornerRadius * minCanvasDim);
        const currentFit = selectedLayer.transform.fit || "contain";
        return (
          <>
            <div className="flex flex-col gap-2 rounded-xl border border-separator-border bg-background-secondary-default p-3">
              <div className="text-caption-1-semibold text-text-primary">طريقة ملاءمة الفيديو</div>
              <div className="grid grid-cols-3 gap-1">
                {FIT_OPTIONS.map((opt) => {
                  const active = currentFit === opt.value;
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      data-testid={`fit-mode-${opt.value}`}
                      disabled={selectedLayer.locked}
                      onClick={() =>
                        onUpdateLayer(selectedLayer.id, {
                          transform: { ...selectedLayer.transform, fit: opt.value },
                        })
                      }
                      className={cx(
                        "cursor-pointer rounded-lg border px-1.5 py-1.5 text-[11px] font-semibold transition-colors disabled:opacity-50",
                        active
                          ? "border-accent-500 bg-accent-600 text-white"
                          : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover hover:text-text-primary",
                      )}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
              <p className="text-[11px] leading-relaxed text-text-tertiary">
                {currentFit === "contain"
                  ? "يلتف القص والزوايا حول الفيديو مباشرة بدون أي حواف سوداء."
                  : currentFit === "cover"
                    ? "يملأ الإطار بالكامل مع اقتصاص الأطراف الزائدة للحفاظ على النسبة."
                    : "يمدّد الفيديو ليطابق عرض وارتفاع الإطار تماماً."}
              </p>
            </div>

            <div className="flex flex-col gap-2 rounded-xl border border-separator-border bg-background-secondary-default p-3">
              <div className="flex items-center justify-between text-caption-1-semibold text-text-primary">
                <span>استدارة الزوايا</span>
                <span dir="ltr" className="font-mono text-[11px] tabular-nums text-text-secondary">
                  {radiusPx}px · {(selectedLayer.cornerRadius * 100).toFixed(1)}%
                </span>
              </div>
              <input
                type="range"
                dir="ltr"
                {...rangeGesture}
                data-testid="corner-radius-slider"
                min={0}
                max={25}
                step={0.5}
                disabled={selectedLayer.locked}
                value={Number((selectedLayer.cornerRadius * 100).toFixed(1))}
                onChange={(e) =>
                  onUpdateLayer(selectedLayer.id, {
                    cornerRadius: clamp(Number(e.target.value) / 100, 0, 0.5),
                  })
                }
                className="w-full accent-accent-600"
              />
              <div className="grid grid-cols-5 gap-1" dir="ltr">
                {RADIUS_PRESETS_PX.map((px) => {
                  const active = Math.abs(radiusPx - px) <= 1;
                  return (
                    <button
                      key={px}
                      type="button"
                      data-testid={`corner-radius-preset-${px}`}
                      disabled={selectedLayer.locked}
                      onClick={() =>
                        onUpdateLayer(selectedLayer.id, {
                          cornerRadius: clamp(px / minCanvasDim, 0, 0.5),
                        })
                      }
                      className={cx(
                        "cursor-pointer rounded-lg border py-1 font-mono text-[11px] font-semibold tabular-nums transition-colors disabled:opacity-50",
                        active
                          ? "border-accent-500 bg-accent-600 text-white"
                          : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover hover:text-text-primary",
                      )}
                    >
                      {px}
                    </button>
                  );
                })}
              </div>
            </div>
          </>
        );
      })()}

      <div className="flex flex-col gap-2.5 rounded-xl border border-separator-border bg-background-secondary-default p-3">
        <div className="text-caption-1-semibold text-text-primary">خلفية الفيديو</div>
        <div className="grid grid-cols-2 gap-1.5">
          {(
            [
              { kind: "solid", label: "لون ثابت" },
              { kind: "blurredSource", label: "فيديو مموه" },
              { kind: "image", label: "صورة" },
              { kind: "video", label: "فيديو خلفية" },
            ] as const
          ).map((opt) => {
            const active = doc.canvas.background.kind === opt.kind;
            return (
              <button
                key={opt.kind}
                type="button"
                onClick={() => {
                  if (opt.kind === "solid") {
                    onUpdateCanvas({ background: { kind: "solid", color: "#101018" } });
                  } else if (opt.kind === "blurredSource") {
                    onUpdateCanvas({ background: { kind: "blurredSource", sigma: 24 } });
                  } else if (opt.kind === "image") {
                    if (bgAssets[0]) {
                      onUpdateCanvas({ background: { kind: "image", assetId: bgAssets[0].id } });
                    } else {
                      bgUploadRef.current?.click();
                    }
                  } else if (bgVideoAssets[0]) {
                    onUpdateCanvas({ background: { kind: "video", assetId: bgVideoAssets[0].id } });
                  } else {
                    bgVideoUploadRef.current?.click();
                  }
                }}
                className={cx(
                  "cursor-pointer rounded-lg border py-1.5 text-caption-1-semibold transition-colors",
                  active
                    ? "border-accent-500 bg-accent-600 text-white"
                    : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover hover:text-text-primary",
                )}
              >
                {opt.label}
              </button>
            );
          })}
        </div>

        {doc.canvas.background.kind === "solid" && (
          <div className="flex items-center justify-between pt-1">
            <span className="text-caption-1-medium text-text-secondary">اللون</span>
            <input
              type="color"
              {...textGesture}
              value={doc.canvas.background.color}
              onChange={(e) =>
                onUpdateCanvas({ background: { kind: "solid", color: e.target.value } })
              }
              className="h-8 w-16 cursor-pointer rounded-lg border border-border-button-default bg-background-primary-default p-0.5"
            />
          </div>
        )}

        {doc.canvas.background.kind === "blurredSource" && (
          <div className="flex flex-col gap-1 pt-1">
            <div className="flex justify-between text-caption-1-medium text-text-secondary">
              <span>درجة التمويه</span>
              <span dir="ltr" className="font-mono tabular-nums">
                {Math.round(doc.canvas.background.sigma)}
              </span>
            </div>
            <input
              type="range"
              {...rangeGesture}
              min={4}
              max={50}
              value={doc.canvas.background.sigma}
              onChange={(e) =>
                onUpdateCanvas({
                  background: { kind: "blurredSource", sigma: Number(e.target.value) },
                })
              }
              className="w-full accent-accent-600"
            />
          </div>
        )}

        {doc.canvas.background.kind === "video" && bgVideoAssets.length > 0 && (
          <div className="pt-1">
            <FormSelect
              label="فيديو الخلفية المختار (يتكرر بدون صوت)"
              size="sm"
              value={doc.canvas.background.assetId}
              onChange={(assetId) =>
                onUpdateCanvas({ background: { kind: "video", assetId } })
              }
              options={bgVideoAssets.map((a) => ({ value: a.id, label: a.name }))}
            />
          </div>
        )}

        <div className="mt-1 grid grid-cols-2 gap-1.5">
          <Button
            type="button"
            variant="secondary"
            size="xs"
            leadingIcon={RiUpload2Line}
            onClick={() => bgUploadRef.current?.click()}
          >
            رفع صورة
          </Button>
          <Button
            type="button"
            variant="secondary"
            size="xs"
            data-testid="upload-bg-video-btn"
            leadingIcon={RiUpload2Line}
            onClick={() => bgVideoUploadRef.current?.click()}
          >
            رفع فيديو خلفية
          </Button>
        </div>
        <input
          ref={bgUploadRef}
          type="file"
          accept="image/png,image/jpeg,image/webp"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) onUploadBackground(f);
            e.target.value = "";
          }}
        />
        <input
          ref={bgVideoUploadRef}
          type="file"
          accept="video/mp4,video/webm,video/quicktime,.mp4,.webm,.mov"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) onUploadVideoBackground(f);
            e.target.value = "";
          }}
        />
      </div>
    </div>

  );
}

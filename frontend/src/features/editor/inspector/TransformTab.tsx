import { RiFlipHorizontalLine, RiFlipVerticalLine, RiFullscreenLine } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import type { LayerSpec } from "@/shared/types";
import { clamp } from "@/features/editor/geometry";

const QUICK_CORNERS = [
  { label: "أعلى اليمين", x: 0.88, y: 0.12 },
  { label: "أعلى اليسار", x: 0.12, y: 0.12 },
  { label: "المنتصف", x: 0.5, y: 0.5 },
  { label: "أسفل اليمين", x: 0.88, y: 0.88 },
  { label: "أسفل اليسار", x: 0.12, y: 0.88 },
];

interface Props {
  selectedLayer: LayerSpec | null;
  onUpdateLayer: (layerId: string, patch: Partial<LayerSpec>) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
}

/** Position, size and quick placement of the selected layer. */
export function TransformTab({
  selectedLayer,
  onUpdateLayer,
  onBeginInteraction,
  onCommitInteraction,
}: Props) {
  return (
    <div className="flex flex-col gap-3">
      {selectedLayer ? (
        <>
          <div className="grid grid-cols-2 gap-2" dir="ltr">
            <Input
              label="X (%)"
              type="number"
              size="small"
              dir="ltr"
              isDisabled={selectedLayer.locked}
              onFocus={onBeginInteraction}
              onBlur={onCommitInteraction}
              value={String(Math.round(selectedLayer.transform.x * 100))}
              onChange={(val) => {
                if (val.trim() === "") return;
                const v = Number(val);
                if (!Number.isFinite(v)) return;
                onUpdateLayer(selectedLayer.id, {
                  transform: { ...selectedLayer.transform, x: clamp(v / 100, -0.5, 1.5) },
                });
              }}
              inputClassName="font-mono tabular-nums"
            />
            <Input
              label="Y (%)"
              type="number"
              size="small"
              dir="ltr"
              isDisabled={selectedLayer.locked}
              onFocus={onBeginInteraction}
              onBlur={onCommitInteraction}
              value={String(Math.round(selectedLayer.transform.y * 100))}
              onChange={(val) => {
                if (val.trim() === "") return;
                const v = Number(val);
                if (!Number.isFinite(v)) return;
                onUpdateLayer(selectedLayer.id, {
                  transform: { ...selectedLayer.transform, y: clamp(v / 100, -0.5, 1.5) },
                });
              }}
              inputClassName="font-mono tabular-nums"
            />
            <Input
              label="Width (%)"
              type="number"
              size="small"
              dir="ltr"
              isDisabled={selectedLayer.locked}
              onFocus={onBeginInteraction}
              onBlur={onCommitInteraction}
              value={String(Math.round(selectedLayer.transform.width * 100))}
              onChange={(val) => {
                if (val.trim() === "") return;
                const raw = Number(val);
                if (!Number.isFinite(raw)) return;
                const w = clamp(raw / 100, 0.03, 1.6);
                const oldW = Math.max(0.01, selectedLayer.transform.width);
                onUpdateLayer(selectedLayer.id, {
                  transform: {
                    ...selectedLayer.transform,
                    width: w,
                    height:
                      selectedLayer.transform.height != null
                        ? clamp(selectedLayer.transform.height * (w / oldW), 0.03, 1.6)
                        : null,
                  },
                });
              }}
              inputClassName="font-mono tabular-nums"
            />
            <Input
              label="Height (%)"
              type="number"
              size="small"
              dir="ltr"
              data-testid="layer-height-input"
              isDisabled={selectedLayer.locked}
              placeholder="تلقائي"
              onFocus={onBeginInteraction}
              onBlur={onCommitInteraction}
              value={
                selectedLayer.transform.height != null
                  ? String(Math.round(selectedLayer.transform.height * 100))
                  : ""
              }
              onChange={(val) => {
                if (val.trim() === "") {
                  onUpdateLayer(selectedLayer.id, {
                    transform: { ...selectedLayer.transform, height: null },
                  });
                  return;
                }
                const raw = Number(val);
                if (!Number.isFinite(raw)) return;
                onUpdateLayer(selectedLayer.id, {
                  transform: {
                    ...selectedLayer.transform,
                    height: clamp(raw / 100, 0.03, 1.6),
                  },
                });
              }}
              inputClassName="font-mono tabular-nums"
            />
            <Input
              label="Rotation (°)"
              type="number"
              size="small"
              dir="ltr"
              isDisabled={selectedLayer.locked}
              onFocus={onBeginInteraction}
              onBlur={onCommitInteraction}
              value={String(Math.round(selectedLayer.transform.rotationDeg))}
              onChange={(val) => {
                if (val.trim() === "") return;
                const v = Number(val);
                if (!Number.isFinite(v)) return;
                onUpdateLayer(selectedLayer.id, {
                  transform: { ...selectedLayer.transform, rotationDeg: clamp(v, -180, 180) },
                });
              }}
              inputClassName="font-mono tabular-nums"
            />
            {selectedLayer.transform.height != null && (
              <div className="flex items-end">
                <Button
                  type="button"
                  variant="secondary"
                  size="small"
                  disabled={selectedLayer.locked}
                  className="w-full"
                  onClick={() =>
                    onUpdateLayer(selectedLayer.id, {
                      transform: { ...selectedLayer.transform, height: null },
                    })
                  }
                >
                  ارتفاع تلقائي
                </Button>
              </div>
            )}
          </div>

          <div className="grid grid-cols-3 gap-1.5">
            <Button
              type="button"
              variant={selectedLayer.transform.flipH ? "primary" : "secondary"}
              size="xs"
              data-testid="flip-h-btn"
              disabled={selectedLayer.locked}
              leadingIcon={RiFlipHorizontalLine}
              onClick={() =>
                onUpdateLayer(selectedLayer.id, {
                  transform: {
                    ...selectedLayer.transform,
                    flipH: !selectedLayer.transform.flipH,
                  },
                })
              }
            >
              قلب أفقي
            </Button>
            <Button
              type="button"
              variant={selectedLayer.transform.flipV ? "primary" : "secondary"}
              size="xs"
              data-testid="flip-v-btn"
              disabled={selectedLayer.locked}
              leadingIcon={RiFlipVerticalLine}
              onClick={() =>
                onUpdateLayer(selectedLayer.id, {
                  transform: {
                    ...selectedLayer.transform,
                    flipV: !selectedLayer.transform.flipV,
                  },
                })
              }
            >
              قلب رأسي
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="xs"
              data-testid="fit-canvas-btn"
              disabled={selectedLayer.locked}
              leadingIcon={RiFullscreenLine}
              onClick={() =>
                onUpdateLayer(selectedLayer.id, {
                  transform: {
                    ...selectedLayer.transform,
                    x: 0.5,
                    y: 0.5,
                    width: 1,
                    height: null,
                    anchorX: 0.5,
                    anchorY: 0.5,
                    rotationDeg: 0,
                  },
                })
              }
            >
              ملء الشاشة
            </Button>
          </div>

          <div className="flex flex-wrap gap-1.5">
            {QUICK_CORNERS.map((c) => (
              <Button
                key={c.label}
                type="button"
                variant="secondary"
                size="xs"
                disabled={selectedLayer.locked}
                onClick={() =>
                  onUpdateLayer(selectedLayer.id, {
                    transform: {
                      ...selectedLayer.transform,
                      x: c.x,
                      y: c.y,
                      anchorX: 0.5,
                      anchorY: 0.5,
                    },
                  })
                }
              >
                {c.label}
              </Button>
            ))}
          </div>
        </>
      ) : (
        <div className="rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3 text-center text-caption-1-regular text-text-secondary">
          اختر طبقة لتعديل موضعها.
        </div>
      )}
    </div>

  );
}

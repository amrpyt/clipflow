import React, { useEffect, useRef, useState } from "react";
import { RiEyeLine, RiGridLine, RiZoomInLine, RiZoomOutLine } from "@remixicon/react";
import { api } from "@/api";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import type { CompositionDocument, LayerSpec } from "@/types";
import { cx } from "@/utils/cx";
import {
  canvasToViewport,
  clamp,
  snapToGuides,
  viewportDeltaToNormalized,
} from "./geometry";

interface Props {
  doc: CompositionDocument;
  selectedLayerId: string | null;
  frameUrl?: string | null;
  authoritativePreviewUrl: string | null;
  showAuthoritative: boolean;
  onToggleAuthoritative: (show: boolean) => void;
  onSelectLayer: (id: string | null) => void;
  onBeginInteraction: () => void;
  onUpdateLayerTransient: (layerId: string, patch: Partial<LayerSpec>) => void;
  onCommitInteraction: () => void;
}

// Match the renderer's order: crop the source first, then fit it inside the layer.
function frameBox(layer: Extract<LayerSpec, { kind: "sourceVideo" }>, aspect: number, width: number, height: number) {
  const { crop, transform } = layer;
  if (transform.fit === "fill") return { width, height };
  const ratio = (aspect * (1 - crop.left - crop.right)) / (1 - crop.top - crop.bottom);
  const fitWidth = (ratio > width / height) !== (transform.fit === "cover");
  return fitWidth ? { width, height: width / ratio } : { width: height * ratio, height };
}

type DragMode = "move" | "resize";

export const EditorCanvas: React.FC<Props> = ({
  doc,
  selectedLayerId,
  frameUrl,
  authoritativePreviewUrl,
  showAuthoritative,
  onToggleAuthoritative,
  onSelectLayer,
  onBeginInteraction,
  onUpdateLayerTransient,
  onCommitInteraction,
}) => {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const [stageSize, setStageSize] = useState({ width: 640, height: 360 });
  const [zoom, setZoom] = useState(1);
  const [showGuides, setShowGuides] = useState(true);
  const [activeGuides, setActiveGuides] = useState<{ x: number[]; y: number[] }>({ x: [], y: [] });
  const [frameAspect, setFrameAspect] = useState(16 / 9);
  const [assetAspects, setAssetAspects] = useState<Record<string, number>>({});

  const dragRef = useRef<{
    mode: DragMode;
    layer: LayerSpec;
    startClientX: number;
    startClientY: number;
  } | null>(null);

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect && rect.width > 0 && rect.height > 0) {
        setStageSize({ width: rect.width, height: rect.height });
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [showAuthoritative, authoritativePreviewUrl]);

  function handlePointerDown(e: React.PointerEvent, layer: LayerSpec, mode: DragMode) {
    e.stopPropagation();
    onSelectLayer(layer.id);
    if (layer.locked) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    onBeginInteraction();
    dragRef.current = {
      mode,
      layer,
      startClientX: e.clientX,
      startClientY: e.clientY,
    };
  }

  function handlePointerMove(e: React.PointerEvent) {
    const d = dragRef.current;
    if (!d) return;
    const safeZoom = Math.max(0.1, zoom);
    const dxPx = (e.clientX - d.startClientX) / safeZoom;
    const dyPx = (e.clientY - d.startClientY) / safeZoom;
    const { dx, dy } = viewportDeltaToNormalized(dxPx, dyPx, stageSize.width, stageSize.height);

    if (d.mode === "move") {
      const rawX = clamp(d.layer.transform.x + dx, -0.2, 1.2);
      const rawY = clamp(d.layer.transform.y + dy, -0.2, 1.2);
      const snapped = snapToGuides(rawX, rawY, 0.015);
      setActiveGuides({ x: snapped.guidesX, y: snapped.guidesY });
      onUpdateLayerTransient(d.layer.id, {
        transform: { ...d.layer.transform, x: snapped.x, y: snapped.y },
      });
    } else {
      const nextWidth = clamp(d.layer.transform.width + dx, 0.03, 1.6);
      const nextHeight =
        d.layer.transform.height != null
          ? clamp(
              d.layer.transform.height * (nextWidth / Math.max(0.01, d.layer.transform.width)),
              0.03,
              1.6,
            )
          : null;
      onUpdateLayerTransient(d.layer.id, {
        transform: { ...d.layer.transform, width: nextWidth, height: nextHeight },
      });
    }
  }

  function handlePointerUp() {
    if (!dragRef.current) return;
    dragRef.current = null;
    setActiveGuides({ x: [], y: [] });
    onCommitInteraction();
  }

  const aspectRatio = `${doc.canvas.width} / ${doc.canvas.height}`;
  const bg = doc.canvas.background;

  return (
    <section className="flex flex-col gap-3 rounded-2xl border border-border-button-default bg-background-primary-default p-3.5 shadow-xs">
      {/* Stage header: Live vs Authoritative toggle + editor-only zoom */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1 rounded-xl border border-separator-border bg-background-secondary-default p-0.5">
          <button
            type="button"
            data-testid="view-live-btn"
            onClick={() => onToggleAuthoritative(false)}
            className={cx(
              "cursor-pointer rounded-lg px-2.5 py-1 text-caption-1-semibold transition-colors",
              !showAuthoritative
                ? "bg-background-primary-default text-text-primary shadow-xs"
                : "text-text-secondary hover:text-text-primary",
            )}
          >
            المحرر التفاعلي
          </button>
          <button
            type="button"
            data-testid="view-ffmpeg-btn"
            disabled={!authoritativePreviewUrl}
            onClick={() => onToggleAuthoritative(true)}
            className={cx(
              "inline-flex cursor-pointer items-center gap-1 rounded-lg px-2.5 py-1 text-caption-1-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-40",
              showAuthoritative
                ? "bg-background-primary-default text-accent-600 shadow-xs"
                : "text-text-secondary hover:text-text-primary",
            )}
          >
            <RiEyeLine className="size-3.5" aria-hidden />
            النتيجة النهائية
          </button>
        </div>

        <div className="flex items-center gap-1.5" dir="ltr">
          <Button
            type="button"
            variant={showGuides ? "primary" : "secondary"}
            size="xs"
            iconOnly
            aria-label="خطوط الأمان"
            title="خطوط المنطقة الآمنة"
            leadingIcon={RiGridLine}
            onClick={() => setShowGuides((v) => !v)}
          />
          <Button
            type="button"
            variant="secondary"
            size="xs"
            iconOnly
            aria-label="تصغير"
            title="تصغير"
            leadingIcon={RiZoomOutLine}
            onClick={() => setZoom((z) => clamp(Number((z - 0.15).toFixed(2)), 0.5, 1.5))}
          />
          <span className="w-11 text-center font-mono text-caption-1-semibold text-text-secondary tabular-nums">
            {Math.round(zoom * 100)}%
          </span>
          <Button
            type="button"
            variant="secondary"
            size="xs"
            iconOnly
            aria-label="تكبير"
            title="تكبير"
            leadingIcon={RiZoomInLine}
            onClick={() => setZoom((z) => clamp(Number((z + 0.15).toFixed(2)), 0.5, 1.5))}
          />
          <Chip variant="caption" color="soft" className="ms-1 font-mono tabular-nums">
            {doc.canvas.width}×{doc.canvas.height}
          </Chip>
        </div>
      </div>

      {/* Stage viewport */}
      <div
        className="relative flex min-h-[380px] items-center justify-center overflow-auto rounded-xl border border-separator-border bg-background-secondary-default p-4"
        onClick={() => onSelectLayer(null)}
      >
        {showAuthoritative && authoritativePreviewUrl ? (
          <img
            data-testid="authoritative-preview-img"
            src={authoritativePreviewUrl}
            alt="FFmpeg Preview"
            style={{ transform: `scale(${zoom})`, transformOrigin: "center" }}
            className="max-h-[460px] max-w-full rounded-lg border border-border-button-default shadow-md"
          />
        ) : (
          <div
            ref={stageRef}
            data-testid="editor-canvas-stage"
            style={{
              aspectRatio,
              width: doc.canvas.height > doc.canvas.width ? "auto" : "100%",
              height: doc.canvas.height > doc.canvas.width ? "440px" : "auto",
              maxWidth: "100%",
              maxHeight: "460px",
              transform: `scale(${zoom})`,
              transformOrigin: "center",
              backgroundColor: bg.kind === "solid" ? bg.color : "#101018",
            }}
            className="relative overflow-hidden rounded-lg shadow-lg ring-1 ring-border-button-default select-none"
          >
            {/* Background image, looping video, or blurred source */}
            {bg.kind === "image" && (
              <img
                src={api.assetFileUrl(bg.assetId)}
                alt="Background"
                className="pointer-events-none absolute inset-0 h-full w-full object-cover"
              />
            )}
            {bg.kind === "video" && (
              <video
                key={bg.assetId}
                src={api.assetFileUrl(bg.assetId)}
                autoPlay
                loop
                muted
                playsInline
                className="pointer-events-none absolute inset-0 h-full w-full object-cover"
              />
            )}
            {bg.kind === "blurredSource" && (
              <div
                className="pointer-events-none absolute inset-0"
                style={{
                  background: frameUrl
                    ? `center / cover url("${frameUrl}")`
                    : "radial-gradient(circle at 30% 30%, #3b4f8c, #18203c 65%, #0e1222)",
                  filter: `blur(${Math.min(24, bg.sigma / 2)}px)`,
                }}
              />
            )}

            {/* Safe-area guides */}
            {showGuides && (
              <div className="pointer-events-none absolute inset-[5%] rounded border border-dashed border-white/25" />
            )}

            {/* Active snap guide lines */}
            {activeGuides.x.map((gx) => (
              <div
                key={`gx-${gx}`}
                style={{ left: `${gx * 100}%` }}
                className="pointer-events-none absolute top-0 bottom-0 z-30 w-px bg-emerald-400"
              />
            ))}
            {activeGuides.y.map((gy) => (
              <div
                key={`gy-${gy}`}
                style={{ top: `${gy * 100}%` }}
                className="pointer-events-none absolute right-0 left-0 z-30 h-px bg-emerald-400"
              />
            ))}

            {/* Layers in paint order */}
            {doc.layers.map((layer, idx) => {
              if (!layer.visible) return null;
              const isSelected = layer.id === selectedLayerId;
              const fallbackAspect =
                layer.kind === "image"
                  ? assetAspects[layer.assetId] ?? 1
                  : doc.canvas.width / Math.max(1, doc.canvas.height);
              const rect = canvasToViewport(
                layer.transform,
                doc.canvas.width,
                doc.canvas.height,
                stageSize.width,
                stageSize.height,
                fallbackAspect,
              );
              const rot = layer.transform.rotationDeg;
              const sx = layer.transform.flipH ? -1 : 1;
              const sy = layer.transform.flipV ? -1 : 1;

              return (
                <div
                  key={layer.id}
                  data-testid={`canvas-layer-${layer.id}`}
                  onPointerDown={(e) => handlePointerDown(e, layer, "move")}
                  onPointerMove={handlePointerMove}
                  onPointerUp={handlePointerUp}
                  onPointerCancel={handlePointerUp}
                  style={{
                    left: `${rect.left}px`,
                    top: `${rect.top}px`,
                    width: `${rect.width}px`,
                    height: `${rect.height}px`,
                    zIndex: idx + 1,
                    transform: `rotate(${rot}deg) scale(${sx}, ${sy})`,
                  }}
                  className={cx(
                    "absolute",
                    layer.locked ? "cursor-not-allowed" : "cursor-move",
                    isSelected && "ring-2 ring-accent-500",
                  )}
                >
                  {layer.kind === "sourceVideo" ? (
                    <div
                      style={{
                        opacity: layer.opacity,
                        borderRadius: `${
                          layer.cornerRadius * Math.min(stageSize.width, stageSize.height)
                        }px`,
                        clipPath: frameUrl
                          ? undefined
                          : `inset(${layer.crop.top * 100}% ${layer.crop.right * 100}% ${
                              layer.crop.bottom * 100
                            }% ${layer.crop.left * 100}%)`,
                        background: frameUrl
                          ? "#000"
                          : "linear-gradient(135deg, #25365e 0%, #37568a 50%, #4b739c 100%)",
                      }}
                      className="flex h-full w-full items-center justify-center overflow-hidden text-white/80 shadow-inner"
                    >
                      {frameUrl ? (
                        <div
                          className="relative shrink-0 overflow-hidden"
                          style={frameBox(layer, frameAspect, rect.width, rect.height)}
                        >
                          <img
                            data-testid="source-frame"
                            alt="لقطة من الفيديو"
                            draggable={false}
                            onLoad={(e) =>
                              setFrameAspect(
                                e.currentTarget.naturalWidth / e.currentTarget.naturalHeight,
                              )
                            }
                            src={frameUrl}
                            className="pointer-events-none absolute max-w-none"
                            style={{
                              width: `${100 / (1 - layer.crop.left - layer.crop.right)}%`,
                              height: `${100 / (1 - layer.crop.top - layer.crop.bottom)}%`,
                              transform: `translate(${-100 * layer.crop.left}%, ${-100 * layer.crop.top}%)`,
                              top: 0,
                              left: 0,
                            }}
                          />
                        </div>
                      ) : (
                        <span className="rounded-full bg-black/35 px-3 py-1 text-caption-1-medium backdrop-blur-sm">
                          صورة تجريبية
                        </span>
                      )}
                    </div>
                  ) : (
                    <img
                      src={api.assetFileUrl(layer.assetId)}
                      alt="Logo"
                      draggable={false}
                      onLoad={(e) => {
                        const img = e.currentTarget;
                        if (img.naturalWidth > 0 && img.naturalHeight > 0) {
                          const ar = img.naturalWidth / img.naturalHeight;
                          setAssetAspects((prev) =>
                            prev[layer.assetId] === ar ? prev : { ...prev, [layer.assetId]: ar },
                          );
                        }
                      }}
                      style={{ opacity: layer.opacity }}
                      className="pointer-events-none h-full w-full object-contain"
                    />
                  )}

                  {/* Resize handle (bottom-right) */}
                  {isSelected && !layer.locked && (
                    <div
                      data-testid={`resize-handle-${layer.id}`}
                      onPointerDown={(e) => handlePointerDown(e, layer, "resize")}
                      onPointerMove={handlePointerMove}
                      onPointerUp={handlePointerUp}
                      onPointerCancel={handlePointerUp}
                      className="absolute -right-1.5 -bottom-1.5 size-3.5 cursor-nwse-resize rounded-full border-2 border-white bg-accent-600 shadow"
                    />
                  )}
                </div>
              );
            })}

            {/* Style-only caption preview; timed cues are burned into exports by the renderer. */}
            {doc.captions?.enabled && (
              <div
                data-testid="canvas-caption-preview"
                dir={doc.captions.rtl ? "rtl" : "ltr"}
                style={{
                  top: `${clamp(doc.captions.positionY, 0.1, 0.94) * 100}%`,
                  transform: "translate(-50%, -50%)",
                  fontSize: `${Math.max(
                    12,
                    Math.round((doc.captions.fontSize / doc.canvas.height) * stageSize.height),
                  )}px`,
                  color: doc.captions.textColor,
                  backgroundColor: (() => {
                    const raw = (doc.captions.bgColor || "#000000").trim();
                    const hex = raw.replace(/^#/, "");
                    const full =
                      hex.length === 3
                        ? hex
                            .split("")
                            .map((c) => c + c)
                            .join("")
                        : hex.slice(0, 6);
                    const safeHex = /^[0-9a-fA-F]{6}$/.test(full) ? full : "000000";
                    const alphaHex = Math.round(clamp(doc.captions.bgOpacity, 0, 1) * 255)
                      .toString(16)
                      .padStart(2, "0");
                    return `#${safeHex}${alphaHex}`;
                  })(),
                }}
                className="pointer-events-none absolute left-1/2 z-40 max-w-[86%] rounded-lg px-3 py-1 text-center font-bold shadow-sm"
              >
                {doc.captions.cues?.find((cue) => cue.text.trim())?.text ||
                  doc.captions.sampleText?.trim() ||
                  "معاينة شكل الترجمة"}
              </div>
            )}
          </div>
        )}
      </div>
    </section>
  );
};

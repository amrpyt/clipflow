import React, { useEffect, useRef, useState } from "react";
import {
  RiCheckLine,
  RiCropLine,
  RiEyeLine,
  RiGridLine,
  RiRestartLine,
  RiZoomInLine,
  RiZoomOutLine,
} from "@remixicon/react";
import { api } from "@/shared/api";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import type { CompositionDocument, CropRect, LayerSpec, SourceVideoLayer } from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import {
  canvasToViewport,
  clamp,
  clampCrop,
  computeSourceVideoLayout,
  getCroppedAspect,
  mapLocalPointToImageUv,
  pointInRotatedRect,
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
  cropMode?: boolean;
  onChangeCropMode?: (active: boolean) => void;
  onFrameAspectChange?: (aspect: number) => void;
}

type ResizeCorner = "nw" | "ne" | "sw" | "se";
type DragMode = "move" | "resize";
type CropHandle = "n" | "s" | "e" | "w" | "nw" | "ne" | "sw" | "se" | "pan";

const RESIZE_CORNERS: { id: ResizeCorner; sx: -1 | 1; sy: -1 | 1; pos: string; cursor: string }[] = [
  { id: "nw", sx: -1, sy: -1, pos: "-top-1.5 -left-1.5", cursor: "cursor-nwse-resize" },
  { id: "ne", sx: 1, sy: -1, pos: "-top-1.5 -right-1.5", cursor: "cursor-nesw-resize" },
  { id: "sw", sx: -1, sy: 1, pos: "-bottom-1.5 -left-1.5", cursor: "cursor-nesw-resize" },
  { id: "se", sx: 1, sy: 1, pos: "-bottom-1.5 -right-1.5", cursor: "cursor-nwse-resize" },
];

function formatAspectLabel(aspect: number): string {
  const presets: [number, string][] = [
    [16 / 9, "16:9"],
    [4 / 3, "4:3"],
    [1, "1:1"],
    [4 / 5, "4:5"],
    [9 / 16, "9:16"],
    [21 / 9, "21:9"],
  ];
  for (const [ratio, label] of presets) {
    if (Math.abs(aspect - ratio) < 0.04) return label;
  }
  return `${aspect.toFixed(2)}:1`;
}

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
  cropMode = false,
  onChangeCropMode,
  onFrameAspectChange,
}) => {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const cropStageRef = useRef<HTMLDivElement | null>(null);
  const [stageSize, setStageSize] = useState({ width: 640, height: 360 });
  const [zoom, setZoom] = useState(1);
  const [showGuides, setShowGuides] = useState(true);
  const [activeGuides, setActiveGuides] = useState<{ x: number[]; y: number[] }>({ x: [], y: [] });
  const [frameAspect, setFrameAspect] = useState(16 / 9);
  const [assetAspects, setAssetAspects] = useState<Record<string, number>>({});
  const alphaCacheRef = useRef<
    Record<string, { w: number; h: number; data: Uint8ClampedArray }>
  >({});

  const dragRef = useRef<{
    mode: DragMode;
    layer: LayerSpec;
    corner?: ResizeCorner;
    visW: number;
    visH: number;
    startClientX: number;
    startClientY: number;
  } | null>(null);

  const cropDragRef = useRef<{
    handle: CropHandle;
    layerId: string;
    startCrop: CropRect;
    startClientX: number;
    startClientY: number;
    width: number;
    height: number;
  } | null>(null);

  const selectedLayer = doc.layers.find((l) => l.id === selectedLayerId) ?? null;
  const selectedSource: SourceVideoLayer | null =
    selectedLayer?.kind === "sourceVideo" ? selectedLayer : null;
  const cropActive = Boolean(
    cropMode && selectedSource && !selectedSource.locked && !showAuthoritative,
  );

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
  }, [showAuthoritative, authoritativePreviewUrl, cropActive]);

  useEffect(() => {
    if (!cropActive || !onChangeCropMode) return;
    function onKey(e: KeyboardEvent) {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA") return;
      if (e.key === "Escape" || e.key === "Enter") {
        e.preventDefault();
        onChangeCropMode?.(false);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [cropActive, onChangeCropMode]);

  function recordFrameAspect(img: HTMLImageElement) {
    if (img.naturalWidth > 0 && img.naturalHeight > 0) {
      const ar = img.naturalWidth / img.naturalHeight;
      setFrameAspect(ar);
      onFrameAspectChange?.(ar);
    }
  }

  /** Cache a compact alpha map for PNG overlays so transparent center holes click straight through. */
  function sampleImageAlpha(assetId: string, img: HTMLImageElement) {
    if (img.naturalWidth <= 0 || img.naturalHeight <= 0) return;
    if (alphaCacheRef.current[assetId]) return;
    try {
      const maxDim = 256;
      const scale = Math.min(1, maxDim / Math.max(img.naturalWidth, img.naturalHeight));
      const w = Math.max(1, Math.round(img.naturalWidth * scale));
      const h = Math.max(1, Math.round(img.naturalHeight * scale));
      const canvas = document.createElement("canvas");
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) return;
      ctx.drawImage(img, 0, 0, w, h);
      const data = ctx.getImageData(0, 0, w, h).data;
      alphaCacheRef.current[assetId] = { w, h, data };
    } catch {
      // Fall back to bounding-box hit-testing if canvas sampling is unavailable.
    }
  }

  function isImageOpaqueAt(assetId: string, u: number, v: number): boolean {
    const entry = alphaCacheRef.current[assetId];
    if (!entry) return true;
    const cx = Math.min(entry.w - 1, Math.max(0, Math.round(u * (entry.w - 1))));
    const cy = Math.min(entry.h - 1, Math.max(0, Math.round(v * (entry.h - 1))));
    // Small +-1px radius makes thin ornate PNG borders easy to grab while keeping hollow centers click-through.
    for (let dy = -1; dy <= 1; dy++) {
      const y = cy + dy;
      if (y < 0 || y >= entry.h) continue;
      for (let dx = -1; dx <= 1; dx++) {
        const x = cx + dx;
        if (x < 0 || x >= entry.w) continue;
        if (entry.data[(y * entry.w + x) * 4 + 3] > 20) {
          return true;
        }
      }
    }
    return false;
  }

  function computeLayerRenderInfo(layer: LayerSpec) {
    const isSource = layer.kind === "sourceVideo";
    const fallbackAspect =
      layer.kind === "image"
        ? assetAspects[layer.assetId] ?? 1
        : getCroppedAspect(layer.crop, frameAspect);
    const rect = canvasToViewport(
      layer.transform,
      doc.canvas.width,
      doc.canvas.height,
      stageSize.width,
      stageSize.height,
      fallbackAspect,
    );
    const sourceLayout = isSource
      ? computeSourceVideoLayout(
          layer.crop,
          layer.transform.fit,
          frameAspect,
          rect.width,
          rect.height,
        )
      : null;
    const drawRect = sourceLayout
      ? {
          left: rect.left + sourceLayout.visibleRect.left,
          top: rect.top + sourceLayout.visibleRect.top,
          width: sourceLayout.visibleRect.width,
          height: sourceLayout.visibleRect.height,
        }
      : rect;
    return { isSource, rect, sourceLayout, drawRect };
  }

  /**
   * Hit-test visible, unlocked layers top-to-bottom. Transparent PNG pixels pass clicks straight
   * through to underlying layers (e.g. a full-canvas frame overlay never blocks the video below).
   */
  function hitTestStage(clientX: number, clientY: number) {
    const el = stageRef.current;
    if (!el) return null;
    const bounds = el.getBoundingClientRect();
    if (bounds.width <= 0 || bounds.height <= 0) return null;
    const stageX = ((clientX - bounds.left) / bounds.width) * stageSize.width;
    const stageY = ((clientY - bounds.top) / bounds.height) * stageSize.height;

    for (let i = doc.layers.length - 1; i >= 0; i--) {
      const layer = doc.layers[i];
      if (!layer.visible || layer.locked) continue;
      const info = computeLayerRenderInfo(layer);
      const local = pointInRotatedRect(stageX, stageY, info.drawRect, layer.transform.rotationDeg);
      if (!local) continue;
      if (layer.kind === "image") {
        const uv = mapLocalPointToImageUv(
          local.x,
          local.y,
          info.drawRect.width,
          info.drawRect.height,
          assetAspects[layer.assetId] ?? 1,
          layer.transform.flipH,
          layer.transform.flipV,
        );
        if (!uv) continue;
        if (!isImageOpaqueAt(layer.assetId, uv.u, uv.v)) continue;
      }
      return { layer, drawRect: info.drawRect };
    }
    return null;
  }

  function handleStagePointerDown(e: React.PointerEvent<HTMLDivElement>) {
    e.stopPropagation();
    const hit = hitTestStage(e.clientX, e.clientY);
    if (!hit) {
      onSelectLayer(null);
      return;
    }
    handlePointerDown(e, hit.layer, "move", hit.drawRect.width, hit.drawRect.height);
  }

  function handleStagePointerMove(e: React.PointerEvent<HTMLDivElement>) {
    if (dragRef.current) {
      handlePointerMove(e);
      return;
    }
    const el = stageRef.current;
    if (!el) return;
    const hit = hitTestStage(e.clientX, e.clientY);
    el.style.cursor = hit ? "move" : "default";
  }

  function handleStageDoubleClick(e: React.MouseEvent<HTMLDivElement>) {
    if (!onChangeCropMode) return;
    const hit = hitTestStage(e.clientX, e.clientY);
    if (hit && hit.layer.kind === "sourceVideo" && !hit.layer.locked) {
      e.stopPropagation();
      onSelectLayer(hit.layer.id);
      onChangeCropMode(true);
    }
  }

  function handlePointerDown(
    e: React.PointerEvent,
    layer: LayerSpec,
    mode: DragMode,
    visW: number,
    visH: number,
    corner?: ResizeCorner,
  ) {
    e.stopPropagation();
    onSelectLayer(layer.id);
    if (layer.locked) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    onBeginInteraction();
    dragRef.current = {
      mode,
      layer,
      corner,
      visW: Math.max(12, visW),
      visH: Math.max(12, visH),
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
      return;
    }

    const cornerDef = RESIZE_CORNERS.find((c) => c.id === (d.corner ?? "se"))!;
    const rad = (-d.layer.transform.rotationDeg * Math.PI) / 180;
    const cos = Math.cos(rad);
    const sin = Math.sin(rad);
    const localDx = dxPx * cos - dyPx * sin;
    const localDy = dxPx * sin + dyPx * cos;
    const rx = (cornerDef.sx * localDx) / d.visW;
    const ry = (cornerDef.sy * localDy) / d.visH;
    // Center-anchored uniform resize feels predictable when framing a video inside a template.
    const factor = clamp(1 + (Math.abs(rx) >= Math.abs(ry) ? rx * 2 : ry * 2), 0.1, 8);
    const nextWidth = clamp(d.layer.transform.width * factor, 0.03, 1.6);
    const appliedScale = nextWidth / Math.max(0.01, d.layer.transform.width);
    const nextHeight =
      d.layer.transform.height != null
        ? clamp(d.layer.transform.height * appliedScale, 0.03, 1.6)
        : null;
    onUpdateLayerTransient(d.layer.id, {
      transform: { ...d.layer.transform, width: nextWidth, height: nextHeight },
    });
  }

  function handlePointerUp() {
    if (!dragRef.current) return;
    dragRef.current = null;
    setActiveGuides({ x: [], y: [] });
    onCommitInteraction();
  }

  function handleCropPointerDown(e: React.PointerEvent, handle: CropHandle) {
    if (!selectedSource || !cropStageRef.current) return;
    e.stopPropagation();
    const bounds = cropStageRef.current.getBoundingClientRect();
    if (bounds.width <= 0 || bounds.height <= 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    onBeginInteraction();
    cropDragRef.current = {
      handle,
      layerId: selectedSource.id,
      startCrop: { ...selectedSource.crop },
      startClientX: e.clientX,
      startClientY: e.clientY,
      width: bounds.width,
      height: bounds.height,
    };
  }

  function handleCropPointerMove(e: React.PointerEvent) {
    const d = cropDragRef.current;
    if (!d) return;
    const dx = (e.clientX - d.startClientX) / d.width;
    const dy = (e.clientY - d.startClientY) / d.height;
    const s = d.startCrop;
    const minKeep = 0.05;

    let next: CropRect;
    if (d.handle === "pan") {
      const keepW = Math.max(minKeep, 1 - s.left - s.right);
      const keepH = Math.max(minKeep, 1 - s.top - s.bottom);
      const left = clamp(s.left + dx, 0, Math.max(0, 1 - keepW));
      const top = clamp(s.top + dy, 0, Math.max(0, 1 - keepH));
      next = { left, right: Math.max(0, 1 - keepW - left), top, bottom: Math.max(0, 1 - keepH - top) };
    } else {
      let { left, right, top, bottom } = s;
      if (d.handle.includes("w")) left = clamp(s.left + dx, 0, 1 - s.right - minKeep);
      if (d.handle.includes("e")) right = clamp(s.right - dx, 0, 1 - s.left - minKeep);
      if (d.handle.includes("n")) top = clamp(s.top + dy, 0, 1 - s.bottom - minKeep);
      if (d.handle.includes("s")) bottom = clamp(s.bottom - dy, 0, 1 - s.top - minKeep);
      next = clampCrop({ left, right, top, bottom });
    }
    onUpdateLayerTransient(d.layerId, { crop: next });
  }

  function handleCropPointerUp() {
    if (!cropDragRef.current) return;
    cropDragRef.current = null;
    onCommitInteraction();
  }

  const aspectRatio = `${doc.canvas.width} / ${doc.canvas.height}`;
  const bg = doc.canvas.background;
  const stageMinDim = Math.min(stageSize.width, stageSize.height);

  return (
    <section className="flex flex-col gap-3 rounded-2xl border border-border-button-default bg-background-primary-default p-3.5 shadow-xs">
      {/* Stage header: Live vs Authoritative toggle + Crop tool + editor-only zoom */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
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
              onClick={() => {
                onChangeCropMode?.(false);
                onToggleAuthoritative(true);
              }}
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

          {selectedSource && !selectedSource.locked && !showAuthoritative && onChangeCropMode && (
            <Button
              type="button"
              variant={cropActive ? "primary" : "secondary"}
              size="xs"
              data-testid="toggle-crop-mode-btn"
              leadingIcon={cropActive ? RiCheckLine : RiCropLine}
              onClick={() => onChangeCropMode(!cropActive)}
            >
              {cropActive ? "تم القص" : "أداة القص"}
            </Button>
          )}
        </div>

        <div className="flex items-center gap-1.5" dir="ltr">
          {!cropActive && (
            <>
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
            </>
          )}
          <Chip variant="caption" color="soft" className="ms-1 font-mono tabular-nums">
            {doc.canvas.width}×{doc.canvas.height}
          </Chip>
        </div>
      </div>

      {/* Stage viewport */}
      <div
        className="relative flex min-h-[380px] flex-col items-center justify-center gap-3 overflow-auto rounded-xl border border-separator-border bg-background-secondary-default p-4"
        onClick={() => {
          if (!cropActive) onSelectLayer(null);
        }}
      >
        {showAuthoritative && authoritativePreviewUrl ? (
          <img
            data-testid="authoritative-preview-img"
            src={authoritativePreviewUrl}
            alt="النتيجة النهائية من المحرك"
            style={{ transform: `scale(${zoom})`, transformOrigin: "center" }}
            className="max-h-[max(360px,calc(100vh-400px))] max-w-full rounded-lg border border-border-button-default shadow-md"
          />
        ) : cropActive && selectedSource ? (
          (() => {
            const c = clampCrop(selectedSource.crop);
            const keepW = Math.max(0.05, 1 - c.left - c.right);
            const keepH = Math.max(0.05, 1 - c.top - c.bottom);
            const croppedAspect = getCroppedAspect(c, frameAspect);
            const radiusRatio = clamp(selectedSource.cornerRadius, 0, 0.5);
            const previewRadius = `${Math.min(48, Math.round(radiusRatio * 360))}px`;
            return (
              <div className="flex w-full flex-col items-center gap-3" onClick={(e) => e.stopPropagation()}>
                <div
                  ref={cropStageRef}
                  data-testid="crop-editor-stage"
                  style={{
                    aspectRatio: String(clamp(frameAspect, 0.25, 4)),
                    width: frameAspect < 1 ? "auto" : "100%",
                    height: frameAspect < 1 ? "380px" : "auto",
                    maxWidth: "100%",
                    maxHeight: "max(360px, calc(100vh - 400px))",
                  }}
                  className="relative rounded-lg shadow-lg ring-1 ring-border-button-default select-none touch-none"
                >
                  {/* Inner clipped frame holds media + 4 scrims so crop handles at 0% are never cut in half. */}
                  <div className="pointer-events-none absolute inset-0 overflow-hidden rounded-lg bg-slate-950">
                    {frameUrl ? (
                      <img
                        src={frameUrl}
                        alt="الإطار الأصلي للقص"
                        draggable={false}
                        onLoad={(e) => recordFrameAspect(e.currentTarget)}
                        className="h-full w-full object-fill"
                      />
                    ) : (
                      <div
                        className="flex h-full w-full items-center justify-center text-white/60"
                        style={{
                          background:
                            "repeating-linear-gradient(45deg, #1b2847, #1b2847 18px, #23335a 18px, #23335a 36px)",
                        }}
                      >
                        <span className="rounded-full bg-black/50 px-3 py-1 text-caption-1-medium backdrop-blur-sm">
                          اسحب الحواف لضبط القص — حمّل لقطة لرؤية الصورة الحقيقية
                        </span>
                      </div>
                    )}

                    {/* 4 outer scrims leaving the active crop window completely crisp */}
                    <div
                      className="absolute top-0 right-0 left-0 bg-black/60"
                      style={{ height: `${c.top * 100}%` }}
                    />
                    <div
                      className="absolute right-0 bottom-0 left-0 bg-black/60"
                      style={{ height: `${c.bottom * 100}%` }}
                    />
                    <div
                      className="absolute left-0 bg-black/60"
                      style={{
                        top: `${c.top * 100}%`,
                        bottom: `${c.bottom * 100}%`,
                        width: `${c.left * 100}%`,
                      }}
                    />
                    <div
                      className="absolute right-0 bg-black/60"
                      style={{
                        top: `${c.top * 100}%`,
                        bottom: `${c.bottom * 100}%`,
                        width: `${c.right * 100}%`,
                      }}
                    />
                  </div>

                  {/* Active interactive crop window */}
                  <div
                    data-testid="crop-window"
                    onPointerDown={(e) => handleCropPointerDown(e, "pan")}
                    onPointerMove={handleCropPointerMove}
                    onPointerUp={handleCropPointerUp}
                    onPointerCancel={handleCropPointerUp}
                    style={{
                      left: `${c.left * 100}%`,
                      top: `${c.top * 100}%`,
                      width: `${keepW * 100}%`,
                      height: `${keepH * 100}%`,
                      borderRadius: previewRadius,
                    }}
                    className="absolute z-10 cursor-move ring-2 ring-accent-500 shadow-[0_0_0_1px_rgba(255,255,255,0.85)]"
                  >
                    {/* Rule-of-thirds guides */}
                    <div className="pointer-events-none absolute inset-0 overflow-hidden" style={{ borderRadius: previewRadius }}>
                      <div className="absolute inset-y-0 left-1/3 w-px bg-white/30" />
                      <div className="absolute inset-y-0 left-2/3 w-px bg-white/30" />
                      <div className="absolute inset-x-0 top-1/3 h-px bg-white/30" />
                      <div className="absolute inset-x-0 top-2/3 h-px bg-white/30" />
                    </div>

                    {/* Live readout pill */}
                    <div
                      dir="ltr"
                      className="pointer-events-none absolute top-2.5 left-1/2 -translate-x-1/2 whitespace-nowrap rounded-md bg-black/75 px-2 py-0.5 font-mono text-[14px] font-semibold text-white tabular-nums backdrop-blur-xs"
                    >
                      {Math.round(keepW * 100)}% × {Math.round(keepH * 100)}% · {formatAspectLabel(croppedAspect)}
                    </div>

                    {/* 4 draggable edges */}
                    {(
                      [
                        { h: "n", testId: "top", cls: "-top-1.5 inset-x-4 h-3 cursor-ns-resize flex items-center justify-center", bar: "h-1 w-10" },
                        { h: "s", testId: "bottom", cls: "-bottom-1.5 inset-x-4 h-3 cursor-ns-resize flex items-center justify-center", bar: "h-1 w-10" },
                        { h: "w", testId: "left", cls: "-left-1.5 inset-y-4 w-3 cursor-ew-resize flex items-center justify-center", bar: "w-1 h-10" },
                        { h: "e", testId: "right", cls: "-right-1.5 inset-y-4 w-3 cursor-ew-resize flex items-center justify-center", bar: "w-1 h-10" },
                      ] as const
                    ).map((edge) => (
                      <div
                        key={edge.h}
                        data-testid={`crop-handle-${edge.testId}`}
                        onPointerDown={(e) => handleCropPointerDown(e, edge.h)}
                        onPointerMove={handleCropPointerMove}
                        onPointerUp={handleCropPointerUp}
                        onPointerCancel={handleCropPointerUp}
                        className={cx("absolute", edge.cls)}
                      >
                        <div className={cx("rounded-full bg-white shadow ring-1 ring-accent-600", edge.bar)} />
                      </div>
                    ))}

                    {/* 4 draggable corners */}
                    {(
                      [
                        { h: "nw", cls: "-top-2 -left-2 cursor-nwse-resize" },
                        { h: "ne", cls: "-top-2 -right-2 cursor-nesw-resize" },
                        { h: "sw", cls: "-bottom-2 -left-2 cursor-nesw-resize" },
                        { h: "se", cls: "-bottom-2 -right-2 cursor-nwse-resize" },
                      ] as const
                    ).map((corner) => (
                      <div
                        key={corner.h}
                        onPointerDown={(e) => handleCropPointerDown(e, corner.h)}
                        onPointerMove={handleCropPointerMove}
                        onPointerUp={handleCropPointerUp}
                        onPointerCancel={handleCropPointerUp}
                        className={cx(
                          "absolute size-4 rounded-full border-2 border-white bg-accent-600 shadow",
                          corner.cls,
                        )}
                      />
                    ))}
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-center gap-2">
                  <span className="text-caption-1-regular text-text-secondary">
                    اسحب الحواف أو الزوايا للقص، أو اسحب المنتصف للتحريك.
                  </span>
                  <Button
                    type="button"
                    variant="secondary"
                    size="xs"
                    data-testid="crop-reset-btn"
                    leadingIcon={RiRestartLine}
                    onClick={() => {
                      onBeginInteraction();
                      onUpdateLayerTransient(selectedSource.id, {
                        crop: { left: 0, top: 0, right: 0, bottom: 0 },
                      });
                      onCommitInteraction();
                    }}
                  >
                    إعادة ضبط
                  </Button>
                  <Button
                    type="button"
                    variant="primary"
                    size="xs"
                    data-testid="crop-done-btn"
                    leadingIcon={RiCheckLine}
                    onClick={() => onChangeCropMode?.(false)}
                  >
                    تم
                  </Button>
                </div>
              </div>
            );
          })()
        ) : (
          <div
            ref={stageRef}
            data-testid="editor-canvas-stage"
            onClick={(e) => e.stopPropagation()}
            onPointerDown={handleStagePointerDown}
            onPointerMove={handleStagePointerMove}
            onPointerUp={handlePointerUp}
            onPointerCancel={handlePointerUp}
            onDoubleClick={handleStageDoubleClick}
            style={{
              aspectRatio,
              width: doc.canvas.height > doc.canvas.width ? "auto" : "100%",
              height: doc.canvas.height > doc.canvas.width ? "440px" : "auto",
              maxWidth: "100%",
              maxHeight: "max(360px, calc(100vh - 400px))",
              transform: `scale(${zoom})`,
              transformOrigin: "center",
              backgroundColor: bg.kind === "solid" ? bg.color : "#101018",
            }}
            className="relative overflow-hidden rounded-lg shadow-lg ring-1 ring-border-button-default select-none touch-none"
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

            {/* Paint layers in exact z-order; centralized stage hit-testing skips transparent PNG pixels. */}
            {doc.layers.map((layer, idx) => {
              if (!layer.visible) return null;
              const { isSource, sourceLayout, drawRect } = computeLayerRenderInfo(layer);
              const rot = layer.transform.rotationDeg;
              const sx = layer.transform.flipH ? -1 : 1;
              const sy = layer.transform.flipV ? -1 : 1;
              const radiusPx =
                layer.kind === "sourceVideo"
                  ? Math.min(
                      drawRect.width * 0.5,
                      drawRect.height * 0.5,
                      layer.cornerRadius * stageMinDim,
                    )
                  : 0;
              const croppedPct =
                layer.kind === "sourceVideo"
                  ? layer.crop.left + layer.crop.right + layer.crop.top + layer.crop.bottom > 0.005
                  : false;

              return (
                <div
                  key={layer.id}
                  data-testid={`canvas-layer-${layer.id}`}
                  style={{
                    left: `${drawRect.left}px`,
                    top: `${drawRect.top}px`,
                    width: `${drawRect.width}px`,
                    height: `${drawRect.height}px`,
                    zIndex: idx + 1,
                    transform: `rotate(${rot}deg)`,
                    borderRadius: isSource ? `${radiusPx}px` : undefined,
                  }}
                  className="pointer-events-none absolute"
                >
                  {/* Visual content clipped tightly to the visible frame (zero black letterbox bars). */}
                  <div
                    style={{
                      opacity: layer.opacity,
                      borderRadius: isSource ? `${radiusPx}px` : undefined,
                      transform: sx === -1 || sy === -1 ? `scale(${sx}, ${sy})` : undefined,
                    }}
                    className={cx(
                      "relative h-full w-full",
                      isSource && "overflow-hidden shadow-md",
                    )}
                  >
                    {isSource && sourceLayout ? (
                      frameUrl ? (
                        <img
                          data-testid="source-frame"
                          alt="لقطة من الفيديو"
                          draggable={false}
                          onLoad={(e) => recordFrameAspect(e.currentTarget)}
                          src={frameUrl}
                          className="pointer-events-none absolute max-w-none"
                          style={{
                            left: `${sourceLayout.mediaRect.left}px`,
                            top: `${sourceLayout.mediaRect.top}px`,
                            width: `${sourceLayout.mediaRect.width}px`,
                            height: `${sourceLayout.mediaRect.height}px`,
                          }}
                        />
                      ) : (
                        <div
                          className="flex h-full w-full flex-col items-center justify-center gap-1 text-white/85"
                          style={{
                            background:
                              "linear-gradient(135deg, #25365e 0%, #37568a 50%, #4b739c 100%)",
                          }}
                        >
                          <span className="rounded-full bg-black/35 px-3 py-1 text-caption-1-medium backdrop-blur-sm">
                            صورة تجريبية
                          </span>
                          {croppedPct && (
                            <span
                              dir="ltr"
                              className="rounded-full bg-black/30 px-2 py-0.5 font-mono text-[14px] tabular-nums"
                            >
                              {formatAspectLabel(sourceLayout.croppedAspect)}
                            </span>
                          )}
                        </div>
                      )
                    ) : (
                      layer.kind === "image" && (
                        <img
                          src={api.assetFileUrl(layer.assetId)}
                          alt="شعار"
                          draggable={false}
                          ref={(img) => {
                            if (img && img.complete && img.naturalWidth > 0) {
                              sampleImageAlpha(layer.assetId, img);
                            }
                          }}
                          onLoad={(e) => {
                            const img = e.currentTarget;
                            if (img.naturalWidth > 0 && img.naturalHeight > 0) {
                              const ar = img.naturalWidth / img.naturalHeight;
                              setAssetAspects((prev) =>
                                prev[layer.assetId] === ar ? prev : { ...prev, [layer.assetId]: ar },
                              );
                              sampleImageAlpha(layer.assetId, img);
                            }
                          }}
                          className="pointer-events-none h-full w-full object-contain"
                        />
                      )
                    )}
                  </div>
                </div>
              );
            })}

            {/* Selection ring & corner resize handles rendered ABOVE all layers so overlay PNGs never block them. */}
            {selectedLayer && selectedLayer.visible && (() => {
              const { isSource, drawRect } = computeLayerRenderInfo(selectedLayer);
              const radiusPx =
                selectedLayer.kind === "sourceVideo"
                  ? Math.min(
                      drawRect.width * 0.5,
                      drawRect.height * 0.5,
                      selectedLayer.cornerRadius * stageMinDim,
                    )
                  : 0;
              return (
                <div
                  style={{
                    left: `${drawRect.left}px`,
                    top: `${drawRect.top}px`,
                    width: `${drawRect.width}px`,
                    height: `${drawRect.height}px`,
                    transform: `rotate(${selectedLayer.transform.rotationDeg}deg)`,
                    borderRadius: isSource ? `${radiusPx}px` : undefined,
                  }}
                  className="pointer-events-none absolute z-50 ring-2 ring-accent-500"
                >
                  {!selectedLayer.locked &&
                    RESIZE_CORNERS.map((c) => (
                      <div
                        key={c.id}
                        data-testid={
                          c.id === "se"
                            ? `resize-handle-${selectedLayer.id}`
                            : `resize-handle-${c.id}-${selectedLayer.id}`
                        }
                        onPointerDown={(e) =>
                          handlePointerDown(
                            e,
                            selectedLayer,
                            "resize",
                            drawRect.width,
                            drawRect.height,
                            c.id,
                          )
                        }
                        onPointerMove={handlePointerMove}
                        onPointerUp={handlePointerUp}
                        onPointerCancel={handlePointerUp}
                        className={cx(
                          "pointer-events-auto absolute size-3.5 rounded-full border-2 border-white bg-accent-600 shadow transition-transform hover:scale-125",
                          c.pos,
                          c.cursor,
                        )}
                      />
                    ))}
                </div>
              );
            })()}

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
                            .map((ch) => ch + ch)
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

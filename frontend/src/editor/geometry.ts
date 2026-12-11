import type { CropRect, LayerTransform } from "../types";

export interface PixelRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface SnapResult {
  x: number;
  y: number;
  guidesX: number[];
  guidesY: number[];
}

export const SAFE_GUIDE_POINTS = [0.05, 0.5, 0.95] as const;

export function clamp(v: number, min: number, max: number): number {
  if (!Number.isFinite(v)) return min;
  return Math.min(max, Math.max(min, v));
}

/** Exact 0-100% -> 0.0..1.0 conversion; 0% stays 0.0 (never clamped upward). */
export function pctToOpacity(pct: number): number {
  return Math.round(clamp(pct, 0, 100)) / 100;
}

/** Exact 0.0..1.0 -> 0..100 integer percentage. */
export function opacityToPct(opacity: number): number {
  return Math.round(clamp(opacity, 0, 1) * 100);
}

/** Compute layer bounding box in canvas pixels respecting anchorX/anchorY. */
export function layerRectInCanvas(
  t: Pick<LayerTransform, "x" | "y" | "width" | "height" | "anchorX" | "anchorY">,
  canvasW: number,
  canvasH: number,
  fallbackAspect = 16 / 9,
): PixelRect {
  const w = Math.max(8, canvasW * clamp(t.width, 0.01, 2.0));
  const h =
    t.height != null && t.height > 0
      ? Math.max(8, canvasH * clamp(t.height, 0.01, 2.0))
      : Math.max(8, w / Math.max(0.05, fallbackAspect));
  const left = canvasW * t.x - w * t.anchorX;
  const top = canvasH * t.y - h * t.anchorY;
  return { left, top, width: w, height: h };
}

/** Map a normalized layer transform into rendered viewport pixels. */
export function canvasToViewport(
  t: Pick<LayerTransform, "x" | "y" | "width" | "height" | "anchorX" | "anchorY">,
  canvasW: number,
  canvasH: number,
  viewportW: number,
  viewportH: number,
  fallbackAspect = 16 / 9,
): PixelRect {
  const c = layerRectInCanvas(t, canvasW, canvasH, fallbackAspect);
  const sx = viewportW / Math.max(1, canvasW);
  const sy = viewportH / Math.max(1, canvasH);
  return {
    left: c.left * sx,
    top: c.top * sy,
    width: c.width * sx,
    height: c.height * sy,
  };
}

/** Convert pointer drag delta in viewport pixels into normalized canvas delta. */
export function viewportDeltaToNormalized(
  dxPx: number,
  dyPx: number,
  viewportW: number,
  viewportH: number,
): { dx: number; dy: number } {
  return {
    dx: dxPx / Math.max(1, viewportW),
    dy: dyPx / Math.max(1, viewportH),
  };
}

/** Clamp source crop so remaining visible region is always >= 5% on each axis. */
export function clampCrop(crop: CropRect): CropRect {
  let left = clamp(crop.left, 0, 0.95);
  let right = clamp(crop.right, 0, 0.95);
  if (left + right > 0.95) {
    const excess = left + right - 0.95;
    right = Math.max(0, right - excess);
    if (left + right > 0.95) left = Math.max(0, 0.95 - right);
  }
  let top = clamp(crop.top, 0, 0.95);
  let bottom = clamp(crop.bottom, 0, 0.95);
  if (top + bottom > 0.95) {
    const excess = top + bottom - 0.95;
    bottom = Math.max(0, bottom - excess);
    if (top + bottom > 0.95) top = Math.max(0, 0.95 - bottom);
  }
  return { left, top, right, bottom };
}

/** Snap normalized anchor position to center / safe-area guides within threshold. */
export function snapToGuides(x: number, y: number, threshold = 0.015): SnapResult {
  let outX = x;
  let outY = y;
  const guidesX: number[] = [];
  const guidesY: number[] = [];

  for (const g of SAFE_GUIDE_POINTS) {
    if (Math.abs(x - g) <= threshold) {
      outX = g;
      guidesX.push(g);
      break;
    }
  }
  for (const g of SAFE_GUIDE_POINTS) {
    if (Math.abs(y - g) <= threshold) {
      outY = g;
      guidesY.push(g);
      break;
    }
  }
  return { x: outX, y: outY, guidesX, guidesY };
}

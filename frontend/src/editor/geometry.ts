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

export interface SourceVideoLayout {
  /** Tight visible frame inside layer box coordinates (0..boxW, 0..boxH). */
  visibleRect: PixelRect;
  /** Uncropped media rectangle inside visibleRect coordinates (0..visibleRect.width, ...). */
  mediaRect: PixelRect;
  /** Cropped source aspect ratio `(srcAspect * keepW) / keepH`. */
  croppedAspect: number;
}

export function getCroppedAspect(crop: CropRect, srcAspect: number): number {
  const c = clampCrop(crop);
  const keepW = clamp(1 - c.left - c.right, 0.05, 1);
  const keepH = clamp(1 - c.top - c.bottom, 0.05, 1);
  return clamp((clamp(srcAspect, 0.05, 20) * keepW) / keepH, 0.05, 20);
}

/**
 * Compute exact visible frame & uncropped media geometry for a `sourceVideo` layer.
 * Mirrors backend `compute_source_frame_dims`: crop first, then fit tightly inside
 * `(boxW, boxH)` with ZERO black letterbox padding in `"contain"` mode so rounded
 * corners and selection rings always wrap the actual visible video edges.
 */
export function computeSourceVideoLayout(
  crop: CropRect,
  fit: string,
  srcAspect: number,
  boxW: number,
  boxH: number,
): SourceVideoLayout {
  const c = clampCrop(crop);
  const keepW = clamp(1 - c.left - c.right, 0.05, 1);
  const keepH = clamp(1 - c.top - c.bottom, 0.05, 1);
  const safeW = Math.max(1, boxW);
  const safeH = Math.max(1, boxH);
  const croppedAspect = getCroppedAspect(c, srcAspect);

  if (fit === "fill") {
    const mediaW = safeW / keepW;
    const mediaH = safeH / keepH;
    return {
      visibleRect: { left: 0, top: 0, width: safeW, height: safeH },
      mediaRect: {
        left: -c.left * mediaW,
        top: -c.top * mediaH,
        width: mediaW,
        height: mediaH,
      },
      croppedAspect,
    };
  }

  const boxAspect = safeW / safeH;

  if (fit === "cover") {
    const croppedW = croppedAspect > boxAspect ? safeH * croppedAspect : safeW;
    const croppedH = croppedAspect > boxAspect ? safeH : safeW / croppedAspect;
    const croppedLeft = (safeW - croppedW) * 0.5;
    const croppedTop = (safeH - croppedH) * 0.5;
    const mediaW = croppedW / keepW;
    const mediaH = croppedH / keepH;
    return {
      visibleRect: { left: 0, top: 0, width: safeW, height: safeH },
      mediaRect: {
        left: croppedLeft - c.left * mediaW,
        top: croppedTop - c.top * mediaH,
        width: mediaW,
        height: mediaH,
      },
      croppedAspect,
    };
  }

  // "contain": tight visible frame centered inside layer box, ZERO letterbox padding.
  const vw = croppedAspect > boxAspect ? safeW : safeH * croppedAspect;
  const vh = croppedAspect > boxAspect ? safeW / croppedAspect : safeH;
  const mediaW = vw / keepW;
  const mediaH = vh / keepH;
  return {
    visibleRect: {
      left: (safeW - vw) * 0.5,
      top: (safeH - vh) * 0.5,
      width: vw,
      height: vh,
    },
    mediaRect: {
      left: -c.left * mediaW,
      top: -c.top * mediaH,
      width: mediaW,
      height: mediaH,
    },
    croppedAspect,
  };
}

/** Symmetrically crop an uncropped source of `srcAspect` to match `targetAspect`. */
export function computeAspectCrop(srcAspect: number, targetAspect: number): CropRect {
  const src = clamp(srcAspect, 0.05, 20);
  const tgt = clamp(targetAspect, 0.05, 20);
  if (Math.abs(src - tgt) < 0.005) {
    return { left: 0, top: 0, right: 0, bottom: 0 };
  }
  if (src > tgt) {
    const keepW = clamp(tgt / src, 0.05, 1);
    const side = (1 - keepW) * 0.5;
    return clampCrop({ left: side, top: 0, right: side, bottom: 0 });
  }
  const keepH = clamp(src / tgt, 0.05, 1);
  const side = (1 - keepH) * 0.5;
  return clampCrop({ left: 0, top: side, right: 0, bottom: side });
}

/**
 * Convert a point in viewport/stage coordinates into a rotated rect's local unrotated space
 * (`0..rect.width`, `0..rect.height`). Returns `null` if the point lies outside the rect.
 */
export function pointInRotatedRect(
  px: number,
  py: number,
  rect: PixelRect,
  rotationDeg = 0,
): { x: number; y: number } | null {
  const cx = rect.left + rect.width * 0.5;
  const cy = rect.top + rect.height * 0.5;
  const dx = px - cx;
  const dy = py - cy;
  const rad = (-rotationDeg * Math.PI) / 180;
  const cos = Math.cos(rad);
  const sin = Math.sin(rad);
  const lx = dx * cos - dy * sin + rect.width * 0.5;
  const ly = dx * sin + dy * cos + rect.height * 0.5;
  if (lx < 0 || ly < 0 || lx > rect.width || ly > rect.height) {
    return null;
  }
  return { x: lx, y: ly };
}

/**
 * Compute the rendered image sub-rect for CSS `object-contain` inside `(boxW, boxH)`.
 */
export function getContainedImageRect(
  boxW: number,
  boxH: number,
  naturalAspect: number,
): PixelRect {
  const safeW = Math.max(1, boxW);
  const safeH = Math.max(1, boxH);
  const ar = clamp(naturalAspect, 0.05, 20);
  const boxAspect = safeW / safeH;
  if (ar > boxAspect) {
    const h = safeW / ar;
    return { left: 0, top: (safeH - h) * 0.5, width: safeW, height: h };
  }
  const w = safeH * ar;
  return { left: (safeW - w) * 0.5, top: 0, width: w, height: safeH };
}

/**
 * Map a point in a layer's unrotated local rect space to normalized `[0..1]` image UV coords,
 * accounting for `object-contain` letterboxing and horizontal/vertical flip.
 * Returns `null` if the point lands in empty padding outside the rendered image.
 */
export function mapLocalPointToImageUv(
  localX: number,
  localY: number,
  boxW: number,
  boxH: number,
  naturalAspect: number,
  flipH: boolean,
  flipV: boolean,
): { u: number; v: number } | null {
  const drawn = getContainedImageRect(boxW, boxH, naturalAspect);
  const rx = localX - drawn.left;
  const ry = localY - drawn.top;
  if (rx < 0 || ry < 0 || rx > drawn.width || ry > drawn.height) {
    return null;
  }
  const rawU = clamp(rx / Math.max(1, drawn.width), 0, 1);
  const rawV = clamp(ry / Math.max(1, drawn.height), 0, 1);
  return {
    u: flipH ? 1 - rawU : rawU,
    v: flipV ? 1 - rawV : rawV,
  };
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

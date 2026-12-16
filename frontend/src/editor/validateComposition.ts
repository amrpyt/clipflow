import type { CompositionDocument } from "../types";
import { validCaptionCueSet } from "./captionCues";

type RecordValue = Record<string, unknown>;
const record = (value: unknown): value is RecordValue =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const finite = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const numberIn = (value: unknown, min: number, max: number): value is number =>
  finite(value) && value >= min && value <= max;
const string = (value: unknown): value is string => typeof value === "string";
const bool = (value: unknown): value is boolean => typeof value === "boolean";

function validTransform(value: unknown): boolean {
  if (!record(value)) return false;
  return numberIn(value.x, -2, 2) && numberIn(value.y, -2, 2)
    && numberIn(value.width, 0.01, 2) && (value.height == null || numberIn(value.height, 0.01, 2))
    && numberIn(value.anchorX, 0, 1) && numberIn(value.anchorY, 0, 1)
    && numberIn(value.rotationDeg, -360, 360)
    && bool(value.flipH) && bool(value.flipV)
    && ["contain", "cover", "fill"].includes(String(value.fit));
}

function validLayer(value: unknown): boolean {
  if (!record(value) || !string(value.id) || !value.id.trim()
    || !bool(value.visible) || !bool(value.locked)
    || !numberIn(value.opacity, 0, 1) || !validTransform(value.transform)) return false;
  if (value.kind === "image") return string(value.assetId) && !!value.assetId.trim();
  if (value.kind !== "sourceVideo" || !record(value.crop) || !numberIn(value.cornerRadius, 0, 0.5)) return false;
  const { crop } = value;
  if (!["left", "right", "top", "bottom"].every((side) => numberIn(crop[side], 0, 0.95))) return false;
  return Number(crop.left) + Number(crop.right) < 0.95
    && Number(crop.top) + Number(crop.bottom) < 0.95;
}

/** Validate imported or locally saved JSON before any React component sees it. */
export function validateImportedComposition(input: unknown): CompositionDocument {
  if (!record(input) || input.schemaVersion !== 2 || !string(input.name)
    || !string(input.templateId) || !string(input.revisionId)
    || !string(input.createdAt) || !record(input.canvas)
    || !record(input.audioPolicy) || !record(input.silence)
    || !record(input.exportPolicy) || !Array.isArray(input.layers)) {
    throw new Error("ملف القالب غير مكتمل أو غير متوافق مع الإصدار 2.");
  }
  const canvas = input.canvas;
  const background = canvas.background;
  if (!Number.isInteger(canvas.width) || !Number.isInteger(canvas.height)
    || !numberIn(canvas.width, 2, 16384) || !numberIn(canvas.height, 2, 16384)
    || Number(canvas.width) % 2 !== 0 || Number(canvas.height) % 2 !== 0
    || !["source", "fixed"].includes(String(canvas.fpsMode)) || !record(background)) {
    throw new Error("مقاسات أو بيانات لوحة الفيديو غير صحيحة.");
  }
  if (background.kind === "solid" ? !string(background.color)
    : (background.kind === "image" || background.kind === "video") ? !string(background.assetId) || !background.assetId.trim()
    : background.kind === "blurredSource" ? !numberIn(background.sigma, 0, 200) : true) {
    throw new Error("بيانات خلفية الفيديو غير صحيحة.");
  }
  if (!["solid", "image", "video", "blurredSource"].includes(String(background.kind))) {
    throw new Error("نوع خلفية الفيديو غير مدعوم.");
  }
  if (canvas.fpsMode === "fixed" && (!record(canvas.fixedFps)
    || !numberIn(canvas.fixedFps.num, 1, 240000)
    || !numberIn(canvas.fixedFps.den, 1, 100000))) {
    throw new Error("إعداد معدل الإطارات غير صحيح.");
  }
  if (input.layers.filter((layer) => record(layer) && layer.kind === "sourceVideo").length !== 1
    || !input.layers.every(validLayer)
    || new Set(input.layers.map((layer: RecordValue) => layer.id)).size !== input.layers.length) {
    throw new Error("طبقات القالب غير صحيحة.");
  }
  const audio = input.audioPolicy;
  if (!bool(audio.normalize) || !bool(audio.mute) || !numberIn(audio.gainDb, -60, 60)) {
    throw new Error("إعدادات الصوت غير صحيحة.");
  }
  const silence = input.silence;
  if (!bool(silence.enabled) || !numberIn(silence.thresholdDb, -100, 0)
    || !numberIn(silence.marginBefore, 0, 60) || !numberIn(silence.marginAfter, 0, 60)
    || !numberIn(silence.minCut, 0, 60) || !numberIn(silence.minClip, 0, 60)) {
    throw new Error("إعدادات قص السكتات غير صحيحة.");
  }
  const exportPolicy = input.exportPolicy;
  if (exportPolicy.codec !== "h264"
    || !["canvas", "source"].includes(String(exportPolicy.resolutionMode))
    || !["fast", "balanced", "high"].includes(String(exportPolicy.qualityMode))
    || !bool(exportPolicy.allowUpscale)) {
    throw new Error("إعدادات التصدير غير صحيحة.");
  }
  if (input.captions != null) {
    const cap = input.captions;
    if (!record(cap) || !bool(cap.enabled) || !numberIn(cap.fontSize, 1, 1000)
      || !string(cap.textColor) || !string(cap.bgColor)
      || !numberIn(cap.bgOpacity, 0, 1) || !numberIn(cap.positionY, 0, 1)
      || !numberIn(cap.maxCharsPerLine, 1, 200) || !bool(cap.rtl) || !string(cap.sampleText)) {
      throw new Error("إعدادات الترجمة غير صحيحة.");
    }
    if (cap.cues != null && !validCaptionCueSet(cap.cues)) {
      throw new Error("مقاطع الترجمة أو توقيتها غير صحيحة.");
    }
  }
  return input as unknown as CompositionDocument;
}

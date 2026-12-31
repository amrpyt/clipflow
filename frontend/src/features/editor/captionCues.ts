import type { CaptionCue, CaptionStyle } from "@/shared/types";

export const MAX_CAPTION_CUES = 10_000;
export const MAX_CAPTION_TEXT_BYTES = 4_096;
export const MAX_CAPTION_TIME_US = 24 * 60 * 60 * 1_000_000;

export const DEFAULT_CAPTION_STYLE: CaptionStyle = {
  enabled: false,
  fontSize: 46,
  textColor: "#FFFFFF",
  bgColor: "#0F1018",
  bgOpacity: 0.72,
  positionY: 0.84,
  maxCharsPerLine: 34,
  rtl: true,
  sampleText: "معاينة شكل الترجمة",
  cues: [],
};

/** Display standard SRT-style timecode, always with millisecond precision. */
export function formatCaptionTime(us: number): string {
  const totalUs = Math.floor(Math.max(0, us));
  const fractionUs = totalUs % 1_000_000;
  const totalSec = Math.floor(totalUs / 1_000_000);
  const sec = totalSec % 60;
  const totalMin = Math.floor(totalSec / 60);
  const min = totalMin % 60;
  const hours = Math.floor(totalMin / 60);
  const pad = (value: number, width = 2) => String(value).padStart(width, "0");
  const precision = fractionUs % 1_000 === 0 ? 3 : 6;
  return `${pad(hours)}:${pad(min)}:${pad(sec)},${pad(fractionUs, 6).slice(0, precision)}`;
}

/** Parse seconds, MM:SS.mmm, or HH:MM:SS,mmm into exact integer microseconds. */
export function parseCaptionTime(value: string): number | null {
  const input = value.trim();
  if (!input) return null;
  const parts = input.split(":");
  if (parts.length < 1 || parts.length > 3) return null;
  const secondsMatch = parts[parts.length - 1].match(/^(\d{1,2})(?:[,.](\d{1,6}))?$/);
  if (!secondsMatch) return null;
  const seconds = Number(secondsMatch[1]);
  if (seconds >= 60 && parts.length > 1) return null;
  const fraction = Number((secondsMatch[2] ?? "").padEnd(6, "0"));
  let minutes = 0;
  let hours = 0;
  if (parts.length === 2) {
    if (!/^\d+$/.test(parts[0])) return null;
    minutes = Number(parts[0]);
  } else if (parts.length === 3) {
    if (!/^\d+$/.test(parts[0]) || !/^\d{1,2}$/.test(parts[1])) return null;
    hours = Number(parts[0]);
    minutes = Number(parts[1]);
    if (minutes >= 60) return null;
  }
  const totalUs = ((hours * 60 + minutes) * 60 + seconds) * 1_000_000 + fraction;
  return Number.isSafeInteger(totalUs) && totalUs <= MAX_CAPTION_TIME_US ? totalUs : null;
}

function parseSrtTimestamp(value: string): number | null {
  if (!/^\d{2,}:\d{2}:\d{2}[,.]\d{3}$/.test(value.trim())) return null;
  return parseCaptionTime(value.trim());
}

/** Parse user-provided SRT. No speech recognition or transcript generation occurs here. */
export function parseSrt(text: string): CaptionCue[] {
  const normalized = text.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").trim();
  if (!normalized) throw new Error("ملف الترجمة فارغ.");
  const blocks = normalized.split(/\n\s*\n/);
  if (blocks.length > MAX_CAPTION_CUES) throw new Error(`الحد الأقصى ${MAX_CAPTION_CUES.toLocaleString("en-US")} مقطع ترجمة.`);
  const cues: CaptionCue[] = [];
  for (const [index, block] of blocks.entries()) {
    const lines = block.split("\n").map((line) => line.trimEnd());
    const timeLineIndex = /^\s*\d+\s*$/.test(lines[0] ?? "") ? 1 : 0;
    const timing = lines[timeLineIndex]?.match(/^\s*(\d{2,}:\d{2}:\d{2}[,.]\d{3})\s*-->\s*(\d{2,}:\d{2}:\d{2}[,.]\d{3})(?:\s+.*)?$/);
    const textLines = lines.slice(timeLineIndex + 1).join("\n").trim();
    const startUs = timing ? parseSrtTimestamp(timing[1]) : null;
    const endUs = timing ? parseSrtTimestamp(timing[2]) : null;
    if (startUs == null || endUs == null || endUs <= startUs || !textLines) {
      throw new Error(`بيانات مقطع الترجمة رقم ${index + 1} غير صحيحة.`);
    }
    const cue = { startUs, endUs, text: textLines };
    if (!validCaptionCue(cue)) {
      throw new Error(`نص مقطع الترجمة رقم ${index + 1} أطول من المسموح.`);
    }
    cues.push(cue);
  }
  return sortCaptionCues(cues);
}

/** Stable chronological order; overlapping cues are intentionally retained. */
export function sortCaptionCues(cues: CaptionCue[]): CaptionCue[] {
  return cues.map((cue, index) => ({ cue, index }))
    .sort((a, b) => a.cue.startUs - b.cue.startUs || a.cue.endUs - b.cue.endUs || a.index - b.index)
    .map(({ cue }) => cue);
}

export function captionTextWithinLimits(text: string): boolean {
  return !Array.from(text).some((char) => {
      const code = char.codePointAt(0) ?? 0;
      return (code < 32 && code !== 9 && code !== 10 && code !== 13) || (code >= 127 && code <= 159);
    })
    && new TextEncoder().encode(text).length <= MAX_CAPTION_TEXT_BYTES;
}

export function validCaptionCue(cue: unknown): cue is CaptionCue {
  if (typeof cue !== "object" || cue === null || Array.isArray(cue)) return false;
  const value = cue as Record<string, unknown>;
  return Number.isSafeInteger(value.startUs) && Number(value.startUs) >= 0
    && Number.isSafeInteger(value.endUs) && Number(value.endUs) > Number(value.startUs)
    && Number(value.endUs) <= MAX_CAPTION_TIME_US
    && typeof value.text === "string" && value.text.trim().length > 0
    && captionTextWithinLimits(value.text);
}

export function validCaptionCueSet(cues: unknown): cues is CaptionCue[] {
  return Array.isArray(cues) && cues.length <= MAX_CAPTION_CUES && cues.every(validCaptionCue);
}

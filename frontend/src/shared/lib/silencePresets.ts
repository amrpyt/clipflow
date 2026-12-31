import type { SilenceConfig } from "@/shared/types";

export type SilencePresetId = "auto" | "fast" | "off";

/** One policy source for clip creation, hook intro, and the editor inspector. */
export const SILENCE_PRESET_CONFIGS: Record<SilencePresetId, SilenceConfig> = {
  auto: { enabled: true, thresholdDb: -32, marginBefore: 0.15, marginAfter: 0.15, minCut: 0.25, minClip: 0.2 },
  fast: { enabled: true, thresholdDb: -24, marginBefore: 0.06, marginAfter: 0.1, minCut: 0.15, minClip: 0.08 },
  off: { enabled: false, thresholdDb: -32, marginBefore: 0.15, marginAfter: 0.15, minCut: 0.25, minClip: 0.2 },
};

export const SILENCE_PRESET_OPTIONS: { id: SilencePresetId; label: string; desc: string }[] = [
  { id: "auto", label: "تلقائي (موصى به)", desc: "قص طبيعي ومتوازن" },
  { id: "fast", label: "سريع (ريتم عالي)", desc: "يشيل كل السكتات الصغيرة" },
  { id: "off", label: "بدون قص", desc: "اترك الصوت كما هو" },
];

export function detectSilencePresetId(s: SilenceConfig): SilencePresetId {
  if (!s.enabled) return "off";
  const midpointDb = (SILENCE_PRESET_CONFIGS.auto.thresholdDb + SILENCE_PRESET_CONFIGS.fast.thresholdDb) / 2;
  return s.thresholdDb >= midpointDb ? "fast" : "auto";
}

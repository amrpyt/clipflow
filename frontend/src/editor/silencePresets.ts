import type { SilenceConfig } from "../types";

/** One policy source for clip creation and the editor inspector. */
export const SILENCE_PRESET_CONFIGS: Record<"auto" | "fast" | "off", SilenceConfig> = {
  auto: { enabled: true, thresholdDb: -32, marginBefore: 0.15, marginAfter: 0.15, minCut: 0.25, minClip: 0.2 },
  fast: { enabled: true, thresholdDb: -24, marginBefore: 0.06, marginAfter: 0.1, minCut: 0.15, minClip: 0.08 },
  off: { enabled: false, thresholdDb: -32, marginBefore: 0.15, marginAfter: 0.15, minCut: 0.25, minClip: 0.2 },
};

import { SILENCE_PRESET_CONFIGS } from "@/shared/lib/silencePresets";
import type { HookIntroConfig } from "@/shared/types";

export function createDefaultHookIntro(): HookIntroConfig {
  return {
    enabled: false,
    moments: [],
    badgeText: "تشاهدون في هذه الحلقة 🔥",
    badgePosition: "topRight",
    visualFilter: "monochrome",
    transition: "glitch",
    openingImpact: true,
    silence: { ...SILENCE_PRESET_CONFIGS.off },
    snapToSpeech: true,
  };
}

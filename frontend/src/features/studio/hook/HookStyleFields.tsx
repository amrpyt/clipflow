import { FormSelect } from "@/shared/ui/FormSelect";
import { Input } from "@/shared/ui/base/input/input";
import { Switch } from "@/shared/ui/base/switch/switch";
import { detectSilencePresetId, SILENCE_PRESET_CONFIGS } from "@/shared/lib/silencePresets";
import type {
  CornerPosition,
  HookIntroConfig,
  HookTransition,
  HookVisualFilter,
} from "@/shared/types";

interface Props {
  config: HookIntroConfig;
  onChange: (next: HookIntroConfig) => void;
}

/** Badge, filter, transition, dead-air removal and opening hit. */
export function HookStyleFields({ config, onChange }: Props) {
  const hookSilence = config.silence ?? SILENCE_PRESET_CONFIGS.off;
  const hookSilenceMode = detectSilencePresetId(hookSilence);

  return (
    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
      <Input
        label="نص الشارة"
        value={config.badgeText}
        onChange={(badgeText) => onChange({ ...config, badgeText })}
      />

      <FormSelect
        label="مكان الشارة"
        value={config.badgePosition}
        onChange={(val) => onChange({ ...config, badgePosition: val as CornerPosition })}
        options={[
          { value: "topRight", label: "أعلى اليمين" },
          { value: "topLeft", label: "أعلى اليسار" },
          { value: "bottomRight", label: "أسفل اليمين" },
          { value: "bottomLeft", label: "أسفل اليسار" },
        ]}
      />

      <FormSelect
        label="فلتر الهوك"
        value={config.visualFilter}
        onChange={(val) => onChange({ ...config, visualFilter: val as HookVisualFilter })}
        options={[
          { value: "cinematicContrast", label: "سينمائي احترافي (Teal & Orange)" },
          { value: "monochrome", label: "وثائقي أبيض وأسود + Grain" },
          { value: "dramaticNoir", label: "تشويق درامي غامق" },
          { value: "warmHighlight", label: "ذهبي سينمائي دافئ" },
          { value: "none", label: "ألوان القالب الأصلية" },
        ]}
      />

      <FormSelect
        label="حركة الانتقال"
        value={config.transition}
        onChange={(val) => onChange({ ...config, transition: val as HookTransition })}
        options={[
          { value: "whiteFlash", label: "فلاش أبيض + ووش" },
          { value: "zoomIn", label: "زووم للداخل + ووش" },
          { value: "blur", label: "تمويه سريع + ووش" },
          { value: "slideUp", label: "سحب لفوق + ووش" },
          { value: "glitch", label: "جليتش RGB سريع + ووش" },
          { value: "smoothLeft", label: "سحب جانبي + ووش" },
          { value: "lightPulse", label: "ومضة ضوئية + ووش" },
          { value: "fastDipToBlack", label: "تعتيم درامي + ووش" },
          { value: "crossfade", label: "تلاشي ناعم" },
        ]}
      />

      <FormSelect
        label="قص السكتات داخل الهوك"
        data-testid="hook-silence-mode"
        value={hookSilenceMode}
        onChange={(val) => {
          const mode = val as keyof typeof SILENCE_PRESET_CONFIGS;
          onChange({ ...config, silence: { ...SILENCE_PRESET_CONFIGS[mode] } });
        }}
        options={[
          { value: "off", label: "بدون قص" },
          { value: "auto", label: "تلقائي (متوازن)" },
          { value: "fast", label: "سريع (قص أكثر)" },
        ]}
      />

      <div className="flex items-end">
        <div className="flex h-9 w-full items-center rounded-2lg border border-border-button-default bg-background-primary-default px-3">
          <Switch
            size="sm"
            isSelected={config.openingImpact ?? false}
            onChange={(openingImpact) => onChange({ ...config, openingImpact })}
          >
            <span className="text-caption-1-semibold text-text-primary">
              ضربة صوتية في البداية
            </span>
          </Switch>
        </div>
      </div>

      <div className="flex items-end">
        <div className="flex h-9 w-full items-center rounded-2lg border border-border-button-default bg-background-primary-default px-3">
          <Switch
            size="sm"
            data-testid="hook-snap-to-speech"
            isSelected={config.snapToSpeech ?? true}
            onChange={(snapToSpeech) => onChange({ ...config, snapToSpeech })}
          >
            <span className="text-caption-1-semibold text-text-primary">ما يقطعش الكلام</span>
          </Switch>
        </div>
      </div>
    </div>
  );
}

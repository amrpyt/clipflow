import { RiMusic2Line, RiUpload2Line } from "@remixicon/react";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Button } from "@/shared/ui/base/buttons/button";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import type { HookBackgroundAudioPreset, HookIntroConfig } from "@/shared/types";
import type { HookAudio } from "./useHookAudio";

interface Props {
  config: HookIntroConfig;
  audio: HookAudio;
  onChange: (next: HookIntroConfig) => void;
}

export function HookAudioFields({ config, audio, onChange }: Props) {
  const { bgAudio, uploadingAudio, customAudioName, audioFileRef, handleUploadCustomAudio } = audio;

  return (
    <div className="space-y-3 rounded-xl border border-separator-border bg-background-primary-default p-3.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-caption-1-semibold text-text-primary">
          <RiMusic2Line className="size-4 text-accent-600" aria-hidden />
          <span>موسيقى التشويق الخلفية (طوال مدة الهوك)</span>
        </div>
        <span className="text-[11px] text-text-secondary">
          تخفت تلقائياً أثناء كلام المتحدث (Auto-Ducking)
        </span>
      </div>

      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <FormSelect
          label="نوع الصوت الخلفي"
          data-testid="hook-bg-audio-preset"
          value={bgAudio.preset}
          onChange={(val) => {
            const preset = val as HookBackgroundAudioPreset;
            onChange({
              ...config,
              backgroundAudio: { ...bgAudio, preset },
            });
          }}
          options={[
            { value: "none", label: "بدون موسيقى خلفية" },
            { value: "clockTick", label: "دقات ساعة متصاعدة" },
            { value: "heartbeat", label: "دقات قلب متوترة" },
            { value: "suspenseDrone", label: "همهمة تشويق سينمائية" },
            { value: "tensionPulse", label: "إيقاع تشويق مدمج (ساعة + نبض)" },
            { value: "custom", label: "ملف صوتي مخصص من جهازك" },
          ]}
        />

        {bgAudio.preset !== "none" && (
          <div className="flex flex-col justify-end gap-1.5">
            <div className="flex items-center justify-between text-caption-1-semibold text-text-secondary">
              <span>مستوى صوت الخلفية</span>
              <span dir="ltr" className="font-mono tabular-nums text-text-primary">
                {Math.round(bgAudio.volume * 100)}%
              </span>
            </div>
            <input
              type="range"
              min={5}
              max={45}
              step={1}
              data-testid="hook-bg-audio-volume"
              value={Math.round(bgAudio.volume * 100)}
              onChange={(e) =>
                onChange({
                  ...config,
                  backgroundAudio: {
                    ...bgAudio,
                    volume: Number(e.target.value) / 100,
                  },
                })
              }
              className="h-2 w-full cursor-pointer accent-accent-600"
            />
          </div>
        )}
      </div>

      {bgAudio.preset === "custom" && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-dashed border-border-button-default bg-background-secondary-default px-3 py-2">
          <span className="truncate text-caption-1-regular text-text-secondary">
            {customAudioName
              ? `الملف المختار: ${customAudioName}`
              : bgAudio.assetId
                ? "تم ربط ملف صوتي مخصص"
                : "ارفع ملف MP3 / WAV / M4A ليعمل كخلفية للهوك"}
          </span>
          <input
            ref={audioFileRef}
            type="file"
            accept="audio/mpeg,audio/wav,audio/mp4,audio/ogg,audio/flac,.mp3,.wav,.m4a,.ogg,.flac"
            className="hidden"
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void handleUploadCustomAudio(f);
              e.target.value = "";
            }}
          />
          <Button
            type="button"
            variant="secondary"
            size="xs"
            leadingIcon={uploadingAudio ? undefined : RiUpload2Line}
            disabled={uploadingAudio}
            onClick={() => audioFileRef.current?.click()}
          >
            {uploadingAudio && <Spinner size="xs" />}
            {uploadingAudio ? "جاري الرفع…" : "رفع ملف صوتي"}
          </Button>
        </div>
      )}
    </div>
  );
}

import { useRef, useState } from "react";
import { api } from "@/shared/api";
import type { HookBackgroundAudioConfig, HookIntroConfig } from "@/shared/types";

interface Options {
  config: HookIntroConfig;
  onChange: (next: HookIntroConfig) => void;
  onNotify: (msg: string) => void;
}

/** The background bed under the hook, including an uploaded custom track. */
export function useHookAudio({ config, onChange, onNotify }: Options) {
  const [uploadingAudio, setUploadingAudio] = useState(false);
  const [customAudioName, setCustomAudioName] = useState<string | null>(null);
  const audioFileRef = useRef<HTMLInputElement | null>(null);
  const bgAudio: HookBackgroundAudioConfig = config.backgroundAudio ?? {
    preset: "none",
    volume: 0.24,
    assetId: null,
  };

  async function handleUploadCustomAudio(file: File) {
    setUploadingAudio(true);
    try {
      const asset = await api.uploadAsset("audio", file);
      setCustomAudioName(asset.name);
      onChange({
        ...config,
        backgroundAudio: { ...bgAudio, preset: "custom", assetId: asset.id },
      });
      onNotify(`تم رفع موسيقى التشويق "${asset.name}".`);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر رفع الملف الصوتي.");
    } finally {
      setUploadingAudio(false);
    }
  }
  return { bgAudio, uploadingAudio, customAudioName, audioFileRef, handleUploadCustomAudio };
}

export type HookAudio = ReturnType<typeof useHookAudio>;

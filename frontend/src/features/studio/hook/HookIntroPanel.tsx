import React from "react";
import { RiFlashlightLine } from "@remixicon/react";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Divider } from "@/shared/ui/base/divider/divider";
import { SwitchCard } from "@/shared/ui/base/switch/switch-card";
import type { HookIntroConfig, TranscriptSegment } from "@/shared/types";
import { useHookAudio } from "./useHookAudio";
import { useHookPreview } from "./useHookPreview";
import { useHookMoments } from "./useHookMoments";
import { HookExtractor } from "./HookExtractor";
import { FullHookPreview } from "./FullHookPreview";
import { HookMomentList } from "./HookMomentList";
import { HookMomentPreview } from "./HookMomentPreview";
import { HookStyleFields } from "./HookStyleFields";
import { HookAudioFields } from "./HookAudioFields";

interface Props {
  config: HookIntroConfig;
  videoTitle: string;
  videoUrl?: string;
  localFilePath?: string;
  clipStartSec: number;
  clipEndSec: number;
  segments: TranscriptSegment[];
  onChange: (next: HookIntroConfig) => void;
  onNotify: (msg: string) => void;
}

/**
 * Progressive-disclosure Hook Intro Builder using BoardUI SwitchCard, FormSelect, Input, Textarea & Button.
 */
export const HookIntroPanel: React.FC<Props> = ({
  config,
  videoTitle,
  videoUrl,
  localFilePath,
  clipStartSec,
  clipEndSec,
  segments,
  onChange,
  onNotify,
}) => {
  const rangeStart = Math.max(0, Number.isFinite(clipStartSec) ? clipStartSec : 0);
  const inferredEnd = Math.max(
    rangeStart + 60,
    ...segments.map((segment) => segment.endSec),
    ...config.moments.map((moment) => moment.endSec),
  );
  const rangeEnd = clipEndSec > rangeStart ? clipEndSec : inferredEnd;
  const audio = useHookAudio({ config, onChange, onNotify });
  const preview = useHookPreview({ config, videoUrl, localFilePath, rangeStart });
  const hooks = useHookMoments({
    config,
    videoUrl,
    clipStartSec,
    clipEndSec,
    rangeStart,
    rangeEnd,
    segments,
    onChange,
    onNotify,
  });

  return (
    <div className="space-y-3">
      <SwitchCard
        icon={RiFlashlightLine}
        size="sm"
        data-testid="hook-intro-toggle"
        isSelected={config.enabled}
        onChange={(enabled) => onChange({ ...config, enabled })}
        title={
          <span className="inline-flex flex-wrap items-center gap-2">
            <span>انترو هوك (تشاهدون في هذا الفيديو)</span>
            {config.enabled && config.moments.length > 0 && (
              <Chip variant="caption" color="purple">
                {config.moments.length} لقطات
              </Chip>
            )}
          </span>
        }
        description="فلتر سينمائي + شارة عنوان + انتقال سريع لأقوى اللقطات."
      />

      {config.enabled && (
        <div className="space-y-4 rounded-2xl border border-border-button-default bg-background-secondary-default p-4">
          <HookExtractor
            hooks={hooks}
            videoTitle={videoTitle}
            clipStartSec={clipStartSec}
            clipEndSec={clipEndSec}
            onNotify={onNotify}
          />

          <FullHookPreview preview={preview} onNotify={onNotify} />

          <HookMomentList
            config={config}
            hooks={hooks}
            preview={preview}
            rangeStart={rangeStart}
            rangeEnd={rangeEnd}
            videoUrl={videoUrl}
            localFilePath={localFilePath}
            onChange={onChange}
          />

          <HookMomentPreview preview={preview} />

          <Divider />

          <details>
            <summary className="cursor-pointer text-body-medium text-text-secondary">
              إعدادات متقدمة
            </summary>
            <div className="mt-3 space-y-4">
              <HookStyleFields config={config} onChange={onChange} />

          <Divider />

          <HookAudioFields config={config} audio={audio} onChange={onChange} />
            </div>
          </details>
        </div>
      )}
    </div>
  );
};

import React, { useState } from "react";
import {
  RiClosedCaptioningLine,
  RiCropLine,
  RiDragMove2Line,
  RiEqualizerLine,
  RiVolumeUpLine,
} from "@remixicon/react";
import type {
  AudioPolicy,
  CanvasSpec,
  CaptionStyle,
  CompositionDocument,
  LayerSpec,
  MediaAsset,
  SilenceConfig,
} from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import { AppearanceTab } from "@/features/editor/inspector/AppearanceTab";
import { TransformTab } from "@/features/editor/inspector/TransformTab";
import { CropTab } from "@/features/editor/inspector/CropTab";
import { AudioTab } from "@/features/editor/inspector/AudioTab";
import { CaptionsTab } from "@/features/editor/inspector/CaptionsTab";

export type InspectorTabId = "transform" | "appearance" | "crop" | "audio" | "captions";

interface Props {
  doc: CompositionDocument;
  selectedLayer: LayerSpec | null;
  assets: MediaAsset[];
  activeTab?: InspectorTabId;
  onTabChange?: (tab: InspectorTabId) => void;
  frameAspect?: number;
  cropMode?: boolean;
  onToggleCropMode?: (active: boolean) => void;
  onUpdateLayer: (layerId: string, patch: Partial<LayerSpec>) => void;
  onUpdateCanvas: (patch: Partial<CanvasSpec>) => void;
  onUpdateAudio: (patch: Partial<AudioPolicy>) => void;
  onUpdateSilence: (patch: Partial<SilenceConfig>) => void;
  onUpdateCaptions: (patch: Partial<CaptionStyle>) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
  onUploadBackground: (file: File) => void;
  onUploadVideoBackground: (file: File) => void;
}

export const Inspector: React.FC<Props> = ({
  doc,
  selectedLayer,
  assets,
  activeTab,
  onTabChange,
  frameAspect = 16 / 9,
  cropMode = false,
  onToggleCropMode,
  onUpdateLayer,
  onUpdateCanvas,
  onUpdateAudio,
  onUpdateSilence,
  onUpdateCaptions,
  onBeginInteraction,
  onCommitInteraction,
  onUploadBackground,
  onUploadVideoBackground,
}) => {
  const [localTab, setLocalTab] = useState<InspectorTabId>("appearance");
  const tab = activeTab ?? localTab;
  const setTab = (next: InspectorTabId) => {
    setLocalTab(next);
    onTabChange?.(next);
  };

  return (
    <aside className="flex flex-col gap-3 rounded-2xl border border-border-button-default bg-background-primary-default p-3.5 shadow-xs">
      <div className="grid grid-cols-5 gap-1 rounded-xl border border-separator-border bg-background-secondary-default p-1">
        {(
          [
            { id: "appearance", label: "المظهر", icon: RiEqualizerLine },
            { id: "transform", label: "الموضع", icon: RiDragMove2Line },
            { id: "crop", label: "القص", icon: RiCropLine },
            { id: "captions", label: "الترجمة", icon: RiClosedCaptioningLine },
            { id: "audio", label: "الصوت", icon: RiVolumeUpLine },
          ] as const
        ).map((t) => {
          const Icon = t.icon;
          const active = tab === t.id;
          return (
            <button
              key={t.id}
              type="button"
              data-testid={`inspector-tab-${t.id}`}
              onClick={() => setTab(t.id)}
              className={cx(
                "flex cursor-pointer flex-col items-center gap-0.5 rounded-lg py-1.5 text-[14px] font-semibold transition-colors",
                active
                  ? "bg-background-primary-default text-accent-600 shadow-xs"
                  : "text-text-secondary hover:text-text-primary",
              )}
            >
              <Icon className="size-3.5" aria-hidden />
              {t.label}
            </button>
          );
        })}
      </div>

      {tab === "appearance" && (
        <AppearanceTab
          doc={doc}
          selectedLayer={selectedLayer}
          onUpdateLayer={onUpdateLayer}
          onUpdateCanvas={onUpdateCanvas}
          onBeginInteraction={onBeginInteraction}
          onCommitInteraction={onCommitInteraction}
          onUploadBackground={onUploadBackground}
          onUploadVideoBackground={onUploadVideoBackground}
          assets={assets}
        />
      )}

      {tab === "transform" && (
        <TransformTab
          selectedLayer={selectedLayer}
          onUpdateLayer={onUpdateLayer}
          onBeginInteraction={onBeginInteraction}
          onCommitInteraction={onCommitInteraction}
        />
      )}

      {tab === "crop" && (
        <CropTab
          selectedLayer={selectedLayer}
          frameAspect={frameAspect}
          cropMode={cropMode}
          onToggleCropMode={onToggleCropMode}
          onUpdateLayer={onUpdateLayer}
          onBeginInteraction={onBeginInteraction}
          onCommitInteraction={onCommitInteraction}
        />
      )}

      {tab === "audio" && (
        <AudioTab
          doc={doc}
          onUpdateAudio={onUpdateAudio}
          onUpdateSilence={onUpdateSilence}
          onBeginInteraction={onBeginInteraction}
          onCommitInteraction={onCommitInteraction}
        />
      )}

      {tab === "captions" && (
        <CaptionsTab
          doc={doc}
          onUpdateCaptions={onUpdateCaptions}
          onBeginInteraction={onBeginInteraction}
          onCommitInteraction={onCommitInteraction}
        />
      )}
    </aside>
  );
};

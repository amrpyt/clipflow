import React, { useRef, useState } from "react";
import {
  RiClosedCaptioningLine,
  RiCropLine,
  RiDragMove2Line,
  RiEqualizerLine,
  RiUpload2Line,
  RiVolumeUpLine,
} from "@remixicon/react";
import { FormSelect } from "@/components/FormSelect";
import { Button } from "@/components/base/buttons/button";
import { Input } from "@/components/base/input/input";
import { Switch } from "@/components/base/switch/switch";
import type {
  AudioPolicy,
  CanvasSpec,
  CaptionStyle,
  CompositionDocument,
  LayerSpec,
  MediaAsset,
  SilenceConfig,
} from "@/types";
import { cx } from "@/utils/cx";
import { DEFAULT_CAPTION_STYLE } from "./captionCues";
import { clamp, opacityToPct, pctToOpacity } from "./geometry";
import { detectSilencePresetId, SILENCE_PRESET_CONFIGS, SILENCE_PRESET_OPTIONS } from "./silencePresets";
import { CaptionCueEditor } from "./CaptionCueEditor";

type TabId = "transform" | "appearance" | "crop" | "audio" | "captions";

const QUICK_CORNERS = [
  { label: "أعلى اليمين", x: 0.88, y: 0.12 },
  { label: "أعلى اليسار", x: 0.12, y: 0.12 },
  { label: "المنتصف", x: 0.5, y: 0.5 },
  { label: "أسفل اليمين", x: 0.88, y: 0.88 },
  { label: "أسفل اليسار", x: 0.12, y: 0.88 },
];

interface Props {
  doc: CompositionDocument;
  selectedLayer: LayerSpec | null;
  assets: MediaAsset[];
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
  const [tab, setTab] = useState<TabId>("appearance");
  const bgUploadRef = useRef<HTMLInputElement | null>(null);
  const bgVideoUploadRef = useRef<HTMLInputElement | null>(null);
  const bgAssets = assets.filter((a) => a.kind === "background");
  const bgVideoAssets = assets.filter((a) => a.kind === "video");

  const rangeGesture = {
    onPointerDown: onBeginInteraction,
    onPointerUp: onCommitInteraction,
    onPointerCancel: onCommitInteraction,
    onFocus: onBeginInteraction,
    onBlur: onCommitInteraction,
  };
  const textGesture = { onFocus: onBeginInteraction, onBlur: onCommitInteraction };

  const activeSilenceId = detectSilencePresetId(doc.silence);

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
                "flex cursor-pointer flex-col items-center gap-0.5 rounded-lg py-1.5 text-[11px] font-semibold transition-colors",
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
        <div className="flex flex-col gap-3.5">
          {selectedLayer ? (
            <div className="flex flex-col gap-2.5 rounded-xl border border-separator-border bg-background-secondary-default p-3">
              <div className="flex items-center justify-between gap-2">
                <label className="text-caption-1-semibold text-text-primary whitespace-nowrap">
                  الشفافية
                </label>
                <div className="flex items-center gap-1" dir="ltr">
                  <input
                    type="number"
                    {...textGesture}
                    data-testid="opacity-input"
                    min={0}
                    max={100}
                    step={1}
                    disabled={selectedLayer.locked}
                    value={opacityToPct(selectedLayer.opacity)}
                    onChange={(e) => {
                      if (e.target.value.trim() === "") return;
                      const pct = Number(e.target.value);
                      if (Number.isFinite(pct)) {
                        onUpdateLayer(selectedLayer.id, { opacity: pctToOpacity(pct) });
                      }
                    }}
                    className="h-7 w-16 rounded-lg border border-border-button-default bg-background-primary-default px-2 text-center font-mono text-caption-1-semibold text-text-primary tabular-nums outline-none focus:border-accent-500"
                  />
                  <span className="text-caption-1-medium text-text-tertiary">%</span>
                </div>
              </div>

              <input
                type="range"
                {...rangeGesture}
                data-testid="opacity-slider"
                min={0}
                max={100}
                step={1}
                disabled={selectedLayer.locked}
                value={opacityToPct(selectedLayer.opacity)}
                onChange={(e) =>
                  onUpdateLayer(selectedLayer.id, {
                    opacity: pctToOpacity(Number(e.target.value)),
                  })
                }
                className="w-full accent-accent-600"
              />

              <div className="grid grid-cols-5 gap-1" dir="ltr">
                {[0, 25, 50, 75, 100].map((p) => {
                  const active = opacityToPct(selectedLayer.opacity) === p;
                  return (
                    <button
                      key={p}
                      type="button"
                      data-testid={`opacity-preset-${p}`}
                      disabled={selectedLayer.locked}
                      onClick={() =>
                        onUpdateLayer(selectedLayer.id, { opacity: pctToOpacity(p) })
                      }
                      className={cx(
                        "cursor-pointer rounded-lg border py-1 font-mono text-[11px] font-semibold tabular-nums transition-colors disabled:opacity-50",
                        active
                          ? "border-accent-500 bg-accent-600 text-white"
                          : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover hover:text-text-primary",
                      )}
                    >
                      {p}%
                    </button>
                  );
                })}
              </div>
            </div>
          ) : (
            <div className="rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3 text-center text-caption-1-regular text-text-secondary">
              اختر طبقة من القائمة أو الكانفس لتعديل شفافيتها.
            </div>
          )}

          {selectedLayer?.kind === "sourceVideo" && (
            <div className="flex flex-col gap-1.5 rounded-xl border border-separator-border bg-background-secondary-default p-3">
              <div className="flex items-center justify-between text-caption-1-semibold text-text-primary">
                <span>استدارة الزوايا</span>
                <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
                  {Math.round(selectedLayer.cornerRadius * 100)}%
                </span>
              </div>
              <input
                type="range"
                {...rangeGesture}
                min={0}
                max={15}
                step={0.5}
                disabled={selectedLayer.locked}
                value={Number((selectedLayer.cornerRadius * 100).toFixed(1))}
                onChange={(e) =>
                  onUpdateLayer(selectedLayer.id, {
                    cornerRadius: clamp(Number(e.target.value) / 100, 0, 0.5),
                  })
                }
                className="w-full accent-accent-600"
              />
            </div>
          )}

          <div className="flex flex-col gap-2.5 rounded-xl border border-separator-border bg-background-secondary-default p-3">
            <div className="text-caption-1-semibold text-text-primary">خلفية الفيديو</div>
            <div className="grid grid-cols-2 gap-1.5">
              {(
                [
                  { kind: "solid", label: "لون ثابت" },
                  { kind: "blurredSource", label: "فيديو مموه" },
                  { kind: "image", label: "صورة" },
                  { kind: "video", label: "فيديو خلفية" },
                ] as const
              ).map((opt) => {
                const active = doc.canvas.background.kind === opt.kind;
                return (
                  <button
                    key={opt.kind}
                    type="button"
                    onClick={() => {
                      if (opt.kind === "solid") {
                        onUpdateCanvas({ background: { kind: "solid", color: "#101018" } });
                      } else if (opt.kind === "blurredSource") {
                        onUpdateCanvas({ background: { kind: "blurredSource", sigma: 24 } });
                      } else if (opt.kind === "image") {
                        if (bgAssets[0]) {
                          onUpdateCanvas({ background: { kind: "image", assetId: bgAssets[0].id } });
                        } else {
                          bgUploadRef.current?.click();
                        }
                      } else if (bgVideoAssets[0]) {
                        onUpdateCanvas({ background: { kind: "video", assetId: bgVideoAssets[0].id } });
                      } else {
                        bgVideoUploadRef.current?.click();
                      }
                    }}
                    className={cx(
                      "cursor-pointer rounded-lg border py-1.5 text-caption-1-semibold transition-colors",
                      active
                        ? "border-accent-500 bg-accent-600 text-white"
                        : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover hover:text-text-primary",
                    )}
                  >
                    {opt.label}
                  </button>
                );
              })}
            </div>

            {doc.canvas.background.kind === "solid" && (
              <div className="flex items-center justify-between pt-1">
                <span className="text-caption-1-medium text-text-secondary">اللون</span>
                <input
                  type="color"
                  {...textGesture}
                  value={doc.canvas.background.color}
                  onChange={(e) =>
                    onUpdateCanvas({ background: { kind: "solid", color: e.target.value } })
                  }
                  className="h-8 w-16 cursor-pointer rounded-lg border border-border-button-default bg-background-primary-default p-0.5"
                />
              </div>
            )}

            {doc.canvas.background.kind === "blurredSource" && (
              <div className="flex flex-col gap-1 pt-1">
                <div className="flex justify-between text-caption-1-medium text-text-secondary">
                  <span>درجة التمويه</span>
                  <span dir="ltr" className="font-mono tabular-nums">
                    {Math.round(doc.canvas.background.sigma)}
                  </span>
                </div>
                <input
                  type="range"
                  {...rangeGesture}
                  min={4}
                  max={50}
                  value={doc.canvas.background.sigma}
                  onChange={(e) =>
                    onUpdateCanvas({
                      background: { kind: "blurredSource", sigma: Number(e.target.value) },
                    })
                  }
                  className="w-full accent-accent-600"
                />
              </div>
            )}

            {doc.canvas.background.kind === "video" && bgVideoAssets.length > 0 && (
              <div className="pt-1">
                <FormSelect
                  label="فيديو الخلفية المختار (يتكرر بدون صوت)"
                  size="sm"
                  value={doc.canvas.background.assetId}
                  onChange={(assetId) =>
                    onUpdateCanvas({ background: { kind: "video", assetId } })
                  }
                  options={bgVideoAssets.map((a) => ({ value: a.id, label: a.name }))}
                />
              </div>
            )}

            <div className="mt-1 grid grid-cols-2 gap-1.5">
              <Button
                type="button"
                variant="secondary"
                size="xs"
                leadingIcon={RiUpload2Line}
                onClick={() => bgUploadRef.current?.click()}
              >
                رفع صورة
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="xs"
                data-testid="upload-bg-video-btn"
                leadingIcon={RiUpload2Line}
                onClick={() => bgVideoUploadRef.current?.click()}
              >
                رفع فيديو خلفية
              </Button>
            </div>
            <input
              ref={bgUploadRef}
              type="file"
              accept="image/png,image/jpeg,image/webp"
              className="hidden"
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) onUploadBackground(f);
                e.target.value = "";
              }}
            />
            <input
              ref={bgVideoUploadRef}
              type="file"
              accept="video/mp4,video/webm,video/quicktime,.mp4,.webm,.mov"
              className="hidden"
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) onUploadVideoBackground(f);
                e.target.value = "";
              }}
            />
          </div>
        </div>
      )}

      {tab === "transform" && (
        <div className="flex flex-col gap-3">
          {selectedLayer ? (
            <>
              <div className="grid grid-cols-2 gap-2" dir="ltr">
                <Input
                  label="X (%)"
                  type="number"
                  size="small"
                  dir="ltr"
                  isDisabled={selectedLayer.locked}
                  onFocus={onBeginInteraction}
                  onBlur={onCommitInteraction}
                  value={String(Math.round(selectedLayer.transform.x * 100))}
                  onChange={(val) => {
                    if (val.trim() === "") return;
                    const v = Number(val);
                    if (!Number.isFinite(v)) return;
                    onUpdateLayer(selectedLayer.id, {
                      transform: { ...selectedLayer.transform, x: clamp(v / 100, -0.5, 1.5) },
                    });
                  }}
                  inputClassName="font-mono tabular-nums"
                />
                <Input
                  label="Y (%)"
                  type="number"
                  size="small"
                  dir="ltr"
                  isDisabled={selectedLayer.locked}
                  onFocus={onBeginInteraction}
                  onBlur={onCommitInteraction}
                  value={String(Math.round(selectedLayer.transform.y * 100))}
                  onChange={(val) => {
                    if (val.trim() === "") return;
                    const v = Number(val);
                    if (!Number.isFinite(v)) return;
                    onUpdateLayer(selectedLayer.id, {
                      transform: { ...selectedLayer.transform, y: clamp(v / 100, -0.5, 1.5) },
                    });
                  }}
                  inputClassName="font-mono tabular-nums"
                />
                <Input
                  label="Width (%)"
                  type="number"
                  size="small"
                  dir="ltr"
                  isDisabled={selectedLayer.locked}
                  onFocus={onBeginInteraction}
                  onBlur={onCommitInteraction}
                  value={String(Math.round(selectedLayer.transform.width * 100))}
                  onChange={(val) => {
                    if (val.trim() === "") return;
                    const raw = Number(val);
                    if (!Number.isFinite(raw)) return;
                    const w = clamp(raw / 100, 0.03, 1.6);
                    const oldW = Math.max(0.01, selectedLayer.transform.width);
                    onUpdateLayer(selectedLayer.id, {
                      transform: {
                        ...selectedLayer.transform,
                        width: w,
                        height:
                          selectedLayer.transform.height != null
                            ? clamp(selectedLayer.transform.height * (w / oldW), 0.03, 1.6)
                            : null,
                      },
                    });
                  }}
                  inputClassName="font-mono tabular-nums"
                />
                <Input
                  label="Rotation (°)"
                  type="number"
                  size="small"
                  dir="ltr"
                  isDisabled={selectedLayer.locked}
                  onFocus={onBeginInteraction}
                  onBlur={onCommitInteraction}
                  value={String(Math.round(selectedLayer.transform.rotationDeg))}
                  onChange={(val) => {
                    if (val.trim() === "") return;
                    const v = Number(val);
                    if (!Number.isFinite(v)) return;
                    onUpdateLayer(selectedLayer.id, {
                      transform: { ...selectedLayer.transform, rotationDeg: clamp(v, -180, 180) },
                    });
                  }}
                  inputClassName="font-mono tabular-nums"
                />
              </div>

              <div className="flex flex-wrap gap-1.5">
                {QUICK_CORNERS.map((c) => (
                  <Button
                    key={c.label}
                    type="button"
                    variant="secondary"
                    size="xs"
                    disabled={selectedLayer.locked}
                    onClick={() =>
                      onUpdateLayer(selectedLayer.id, {
                        transform: {
                          ...selectedLayer.transform,
                          x: c.x,
                          y: c.y,
                          anchorX: 0.5,
                          anchorY: 0.5,
                        },
                      })
                    }
                  >
                    {c.label}
                  </Button>
                ))}
              </div>
            </>
          ) : (
            <div className="rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3 text-center text-caption-1-regular text-text-secondary">
              اختر طبقة لتعديل موضعها.
            </div>
          )}
        </div>
      )}

      {tab === "crop" && (
        <div className="flex flex-col gap-3">
          {selectedLayer?.kind === "sourceVideo" ? (
            (["left", "right", "top", "bottom"] as const).map((side) => {
              const labels = {
                left: "قص يسار",
                right: "قص يمين",
                top: "قص أعلى",
                bottom: "قص أسفل",
              };
              const pct = Math.round(selectedLayer.crop[side] * 100);
              return (
                <div key={side} className="flex flex-col gap-1">
                  <div className="flex justify-between text-caption-1-semibold text-text-primary">
                    <span>{labels[side]}</span>
                    <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
                      {pct}%
                    </span>
                  </div>
                  <input
                    type="range"
                    {...rangeGesture}
                    data-testid={`crop-${side}-slider`}
                    min={0}
                    max={45}
                    step={1}
                    disabled={selectedLayer.locked}
                    value={pct}
                    onChange={(e) =>
                      onUpdateLayer(selectedLayer.id, {
                        crop: { ...selectedLayer.crop, [side]: Number(e.target.value) / 100 },
                      })
                    }
                    className="w-full accent-accent-600"
                  />
                </div>
              );
            })
          ) : (
            <div className="rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3 text-center text-caption-1-regular text-text-secondary">
              القص متاح لطبقة «الفيديو الأساسي». اخترها من قائمة الطبقات.
            </div>
          )}
        </div>
      )}

      {tab === "audio" && (
        <div className="flex flex-col gap-3">
          <div className="flex flex-col gap-1.5">
            <div className="text-caption-1-semibold text-text-primary">قص السكتات تلقائياً</div>
            <div className="grid grid-cols-3 gap-1">
              {SILENCE_PRESET_OPTIONS.map((p) => {
                const active = activeSilenceId === p.id;
                return (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => onUpdateSilence(SILENCE_PRESET_CONFIGS[p.id])}
                    className={cx(
                      "cursor-pointer rounded-lg border px-2 py-1.5 text-[11px] font-semibold transition-colors",
                      active
                        ? "border-accent-500 bg-accent-600 text-white"
                        : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover",
                    )}
                  >
                    {p.label}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2.5">
            <Switch
              size="sm"
              isSelected={doc.audioPolicy.normalize}
              onChange={(checked) => onUpdateAudio({ normalize: checked })}
              className="w-full justify-between"
            >
              <span className="text-caption-1-semibold text-text-primary">
                توحيد مستوى الصوت (dynaudnorm)
              </span>
            </Switch>
          </div>

          <div className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2.5">
            <Switch
              size="sm"
              isSelected={doc.audioPolicy.mute}
              onChange={(checked) => onUpdateAudio({ mute: checked })}
              className="w-full justify-between"
            >
              <span className="text-caption-1-semibold text-text-primary">كتم الصوت (Mute)</span>
            </Switch>
          </div>

          <div className="flex flex-col gap-1">
            <div className="flex justify-between text-caption-1-semibold text-text-primary">
              <span>تضخيم الصوت (Gain)</span>
              <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
                {doc.audioPolicy.gainDb > 0 ? `+${doc.audioPolicy.gainDb}` : doc.audioPolicy.gainDb} dB
              </span>
            </div>
            <input
              type="range"
              {...rangeGesture}
              min={-18}
              max={18}
              step={1}
              value={doc.audioPolicy.gainDb}
              onChange={(e) => onUpdateAudio({ gainDb: Number(e.target.value) })}
              className="w-full accent-accent-600"
            />
          </div>
        </div>
      )}

      {tab === "captions" && (() => {
        const cap: CaptionStyle = doc.captions ?? { ...DEFAULT_CAPTION_STYLE, cues: [] };
        return (
          <div className="flex flex-col gap-3">
            <div className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2.5">
              <Switch
                size="sm"
                data-testid="captions-enabled-toggle"
                isSelected={cap.enabled}
                onChange={(checked) => onUpdateCaptions({ enabled: checked })}
                className="w-full justify-between"
              >
                <span className="text-caption-1-semibold text-text-primary">
                  حرق الترجمة داخل الفيديو
                </span>
              </Switch>
            </div>

            <Input
              label="نص تجريبي لمعاينة الشكل فقط"
              size="small"
              data-testid="caption-sample-input"
              onFocus={onBeginInteraction}
              onBlur={onCommitInteraction}
              value={cap.sampleText}
              onChange={(val) => onUpdateCaptions({ sampleText: val })}
              placeholder="مثال لشكل الخط والخلفية..."
            />

            <div className="flex flex-col gap-1">
              <div className="flex justify-between text-caption-1-semibold text-text-primary">
                <span>حجم الخط</span>
                <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
                  {cap.fontSize}px
                </span>
              </div>
              <input
                type="range"
                {...rangeGesture}
                min={24}
                max={76}
                step={2}
                value={cap.fontSize}
                onChange={(e) => onUpdateCaptions({ fontSize: Number(e.target.value) })}
                className="w-full accent-accent-600"
              />
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex justify-between text-caption-1-semibold text-text-primary">
                <span>الموضع الرأسي</span>
                <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
                  {Math.round(cap.positionY * 100)}%
                </span>
              </div>
              <input
                type="range"
                {...rangeGesture}
                min={15}
                max={92}
                step={1}
                value={Math.round(cap.positionY * 100)}
                onChange={(e) => onUpdateCaptions({ positionY: Number(e.target.value) / 100 })}
                className="w-full accent-accent-600"
              />
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex justify-between text-caption-1-semibold text-text-primary">
                <span>شفافية خلفية الترجمة</span>
                <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
                  {opacityToPct(cap.bgOpacity)}%
                </span>
              </div>
              <input
                type="range"
                {...rangeGesture}
                min={0}
                max={100}
                step={5}
                value={opacityToPct(cap.bgOpacity)}
                onChange={(e) => onUpdateCaptions({ bgOpacity: pctToOpacity(Number(e.target.value)) })}
                className="w-full accent-accent-600"
              />
            </div>

            <div className="grid grid-cols-2 gap-2">
              <label className="flex items-center justify-between rounded-xl border border-separator-border bg-background-secondary-default px-2.5 py-1.5 text-caption-1-semibold text-text-primary">
                <span>لون النص</span>
                <input
                  type="color"
                  {...textGesture}
                  value={cap.textColor}
                  onChange={(e) => onUpdateCaptions({ textColor: e.target.value })}
                  className="h-6 w-8 cursor-pointer rounded border border-border-button-default bg-background-primary-default"
                />
              </label>
              <label className="flex items-center justify-between rounded-xl border border-separator-border bg-background-secondary-default px-2.5 py-1.5 text-caption-1-semibold text-text-primary">
                <span>لون الخلفية</span>
                <input
                  type="color"
                  {...textGesture}
                  value={cap.bgColor}
                  onChange={(e) => onUpdateCaptions({ bgColor: e.target.value })}
                  className="h-6 w-8 cursor-pointer rounded border border-border-button-default bg-background-primary-default"
                />
              </label>
            </div>

            <CaptionCueEditor
              cues={cap.cues ?? []}
              onChange={(cues) => onUpdateCaptions({ cues })}
            />
          </div>
        );
      })()}
    </aside>
  );
};

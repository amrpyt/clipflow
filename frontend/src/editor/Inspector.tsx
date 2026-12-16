import React, { useRef, useState } from "react";
import { Crop, Move, Sliders, Subtitles, Upload, Volume2 } from "lucide-react";
import type {
  AudioPolicy,
  CanvasSpec,
  CaptionStyle,
  CompositionDocument,
  LayerSpec,
  MediaAsset,
  SilenceConfig,
} from "../types";
import { clamp, opacityToPct, pctToOpacity } from "./geometry";
import { SILENCE_PRESET_CONFIGS } from "./silencePresets";
import { CaptionCueEditor } from "./CaptionCueEditor";

type TabId = "transform" | "appearance" | "crop" | "audio" | "captions";

const SILENCE_PRESETS: { id: string; label: string; cfg: SilenceConfig }[] = [
  {
    id: "auto",
    label: "تلقائي (موصى به)",
    cfg: SILENCE_PRESET_CONFIGS.auto,
  },
  {
    id: "fast",
    label: "سريع (قص قوي)",
    cfg: SILENCE_PRESET_CONFIGS.fast,
  },
  {
    id: "off",
    label: "بدون قص",
    cfg: SILENCE_PRESET_CONFIGS.off,
  },
];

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
  // Slider gestures and focused numeric/text edits should undo as one action.
  const rangeGesture = {
    onPointerDown: onBeginInteraction,
    onPointerUp: onCommitInteraction,
    onPointerCancel: onCommitInteraction,
    onFocus: onBeginInteraction,
    onBlur: onCommitInteraction,
  };
  const textGesture = { onFocus: onBeginInteraction, onBlur: onCommitInteraction };

  const activeSilenceId = !doc.silence.enabled
    ? "off"
    : doc.silence.thresholdDb >= -25
      ? "fast"
      : "auto";

  return (
    <aside className="flex flex-col gap-3 rounded-2xl border border-slate-200 bg-white p-3.5 shadow-sm">
      {/* Contextual tabs */}
      <div className="grid grid-cols-5 gap-1 rounded-xl bg-slate-100 p-1">
        {(
          [
            { id: "appearance", label: "المظهر", icon: Sliders },
            { id: "transform", label: "الموضع", icon: Move },
            { id: "crop", label: "القص", icon: Crop },
            { id: "captions", label: "الترجمة", icon: Subtitles },
            { id: "audio", label: "الصوت", icon: Volume2 },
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
              className={`flex flex-col items-center gap-0.5 rounded-lg py-1.5 text-[11px] font-semibold transition ${
                active ? "bg-white text-indigo-700 shadow-sm" : "text-slate-600 hover:text-slate-900"
              }`}
            >
              <Icon className="h-3.5 w-3.5" />
              {t.label}
            </button>
          );
        })}
      </div>

      {/* APPEARANCE TAB: Exact 0-100% Opacity + Corner Radius + Background */}
      {tab === "appearance" && (
        <div className="flex flex-col gap-4">
          {selectedLayer ? (
            <div className="flex flex-col gap-2 rounded-xl border border-slate-200 bg-slate-50/70 p-3">
              <div className="flex items-center justify-between">
                <label className="text-xs font-bold text-slate-800 whitespace-nowrap">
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
                    className="w-16 rounded-lg border border-slate-200 bg-white px-2 py-1 text-center text-xs font-bold text-slate-900 outline-none focus:border-indigo-500"
                  />
                  <span className="text-xs font-semibold text-slate-500">%</span>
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
                className="w-full accent-indigo-600"
              />

              <div className="grid grid-cols-5 gap-1" dir="ltr">
                {[0, 25, 50, 75, 100].map((p) => (
                  <button
                    key={p}
                    type="button"
                    data-testid={`opacity-preset-${p}`}
                    disabled={selectedLayer.locked}
                    onClick={() =>
                      onUpdateLayer(selectedLayer.id, { opacity: pctToOpacity(p) })
                    }
                    className={`rounded-lg border py-1 text-[11px] font-semibold transition ${
                      opacityToPct(selectedLayer.opacity) === p
                        ? "border-indigo-500 bg-indigo-50 text-indigo-700"
                        : "border-slate-200 bg-white text-slate-600 hover:bg-slate-50"
                    }`}
                  >
                    {p}%
                  </button>
                ))}
              </div>
            </div>
          ) : (
            <div className="rounded-xl border border-dashed border-slate-200 p-3 text-center text-xs text-slate-500">
              اختر طبقة من القائمة أو الكانفس لتعديل شفافيتها.
            </div>
          )}

          {selectedLayer?.kind === "sourceVideo" && (
            <div className="flex flex-col gap-1.5 rounded-xl border border-slate-200 bg-slate-50/70 p-3">
              <div className="flex items-center justify-between text-xs font-semibold text-slate-800">
                <span>استدارة الزوايا</span>
                <span dir="ltr">{Math.round(selectedLayer.cornerRadius * 100)}%</span>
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
                className="w-full accent-indigo-600"
              />
            </div>
          )}

          {/* Canvas background */}
          <div className="flex flex-col gap-2 rounded-xl border border-slate-200 bg-slate-50/70 p-3">
            <div className="text-xs font-bold text-slate-800">خلفية الفيديو</div>
            <div className="grid grid-cols-2 gap-1">
              {(
                [
                  { kind: "solid", label: "لون ثابت" },
                  { kind: "blurredSource", label: "فيديو مموه" },
                  { kind: "image", label: "صورة" },
                  { kind: "video", label: "فيديو خلفية" },
                ] as const
              ).map((opt) => (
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
                  className={`rounded-lg border py-1.5 text-xs font-semibold ${
                    doc.canvas.background.kind === opt.kind
                      ? "border-indigo-500 bg-indigo-50 text-indigo-700"
                      : "border-slate-200 bg-white text-slate-600"
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>

            {doc.canvas.background.kind === "solid" && (
              <div className="flex items-center justify-between pt-1">
                <span className="text-xs text-slate-600">اللون</span>
                <input
                  type="color"
                  {...textGesture}
                  value={doc.canvas.background.color}
                  onChange={(e) =>
                    onUpdateCanvas({ background: { kind: "solid", color: e.target.value } })
                  }
                  className="h-8 w-16 cursor-pointer rounded border border-slate-200"
                />
              </div>
            )}

            {doc.canvas.background.kind === "blurredSource" && (
              <div className="flex flex-col gap-1 pt-1">
                <div className="flex justify-between text-xs text-slate-600">
                  <span>درجة التمويه</span>
                  <span dir="ltr">{Math.round(doc.canvas.background.sigma)}</span>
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
                  className="w-full accent-indigo-600"
                />
              </div>
            )}

            {doc.canvas.background.kind === "video" && bgVideoAssets.length > 0 && (
              <div className="flex flex-col gap-1 pt-1">
                <span className="text-[11px] font-semibold text-slate-600">فيديو الخلفية المختار (يتكرر تلقائياً بدون صوت)</span>
                <select
                  value={doc.canvas.background.assetId}
                  onChange={(e) =>
                    onUpdateCanvas({ background: { kind: "video", assetId: e.target.value } })
                  }
                  className="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
                >
                  {bgVideoAssets.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                    </option>
                  ))}
                </select>
              </div>
            )}

            <div className="mt-1 grid grid-cols-2 gap-1.5">
              <button
                type="button"
                onClick={() => bgUploadRef.current?.click()}
                className="inline-flex items-center justify-center gap-1 rounded-lg border border-slate-200 bg-white py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-50"
              >
                <Upload className="h-3.5 w-3.5" />
                رفع صورة
              </button>
              <button
                type="button"
                data-testid="upload-bg-video-btn"
                onClick={() => bgVideoUploadRef.current?.click()}
                className="inline-flex items-center justify-center gap-1 rounded-lg border border-indigo-200 bg-indigo-50/70 py-1.5 text-xs font-semibold text-indigo-700 hover:bg-indigo-100"
              >
                <Upload className="h-3.5 w-3.5" />
                رفع فيديو خلفية
              </button>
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

      {/* TRANSFORM TAB */}
      {tab === "transform" && (
        <div className="flex flex-col gap-3">
          {selectedLayer ? (
            <>
              <div className="grid grid-cols-2 gap-2" dir="ltr">
                <label className="flex flex-col gap-1 text-xs font-medium text-slate-700">
                  X (%)
                  <input
                    type="number"
                    {...textGesture}
                    disabled={selectedLayer.locked}
                    value={Math.round(selectedLayer.transform.x * 100)}
                    onChange={(e) => {
                      if (e.target.value.trim() === "") return;
                      const v = Number(e.target.value);
                      if (!Number.isFinite(v)) return;
                      onUpdateLayer(selectedLayer.id, {
                        transform: {
                          ...selectedLayer.transform,
                          x: clamp(v / 100, -0.5, 1.5),
                        },
                      });
                    }}
                    className="rounded-lg border border-slate-200 px-2 py-1 text-xs font-semibold"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium text-slate-700">
                  Y (%)
                  <input
                    type="number"
                    {...textGesture}
                    disabled={selectedLayer.locked}
                    value={Math.round(selectedLayer.transform.y * 100)}
                    onChange={(e) => {
                      if (e.target.value.trim() === "") return;
                      const v = Number(e.target.value);
                      if (!Number.isFinite(v)) return;
                      onUpdateLayer(selectedLayer.id, {
                        transform: {
                          ...selectedLayer.transform,
                          y: clamp(v / 100, -0.5, 1.5),
                        },
                      });
                    }}
                    className="rounded-lg border border-slate-200 px-2 py-1 text-xs font-semibold"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium text-slate-700">
                  Width (%)
                  <input
                    type="number"
                    {...textGesture}
                    disabled={selectedLayer.locked}
                    value={Math.round(selectedLayer.transform.width * 100)}
                    onChange={(e) => {
                      if (e.target.value.trim() === "") return;
                      const raw = Number(e.target.value);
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
                    className="rounded-lg border border-slate-200 px-2 py-1 text-xs font-semibold"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium text-slate-700">
                  Rotation (°)
                  <input
                    type="number"
                    {...textGesture}
                    disabled={selectedLayer.locked}
                    value={Math.round(selectedLayer.transform.rotationDeg)}
                    onChange={(e) => {
                      if (e.target.value.trim() === "") return;
                      const v = Number(e.target.value);
                      if (!Number.isFinite(v)) return;
                      onUpdateLayer(selectedLayer.id, {
                        transform: {
                          ...selectedLayer.transform,
                          rotationDeg: clamp(v, -180, 180),
                        },
                      });
                    }}
                    className="rounded-lg border border-slate-200 px-2 py-1 text-xs font-semibold"
                  />
                </label>
              </div>

              <div className="flex flex-wrap gap-1.5">
                {QUICK_CORNERS.map((c) => (
                  <button
                    key={c.label}
                    type="button"
                    disabled={selectedLayer.locked}
                    onClick={() =>
                      onUpdateLayer(selectedLayer.id, {
                        transform: { ...selectedLayer.transform, x: c.x, y: c.y, anchorX: 0.5, anchorY: 0.5 },
                      })
                    }
                    className="rounded-lg border border-slate-200 bg-slate-50 px-2 py-1 text-[11px] font-medium text-slate-700 hover:bg-indigo-50 hover:text-indigo-700"
                  >
                    {c.label}
                  </button>
                ))}
              </div>
            </>
          ) : (
            <div className="text-center text-xs text-slate-500">اختر طبقة لتعديل موضعها.</div>
          )}
        </div>
      )}

      {/* CROP TAB */}
      {tab === "crop" && (
        <div className="flex flex-col gap-3">
          {selectedLayer?.kind === "sourceVideo" ? (
            (["left", "right", "top", "bottom"] as const).map((side) => {
              const labels = { left: "قص يسار", right: "قص يمين", top: "قص أعلى", bottom: "قص أسفل" };
              const pct = Math.round(selectedLayer.crop[side] * 100);
              return (
                <div key={side} className="flex flex-col gap-1">
                  <div className="flex justify-between text-xs font-semibold text-slate-700">
                    <span>{labels[side]}</span>
                    <span dir="ltr">{pct}%</span>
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
                    className="w-full accent-indigo-600"
                  />
                </div>
              );
            })
          ) : (
            <div className="rounded-xl border border-dashed border-slate-200 p-3 text-center text-xs text-slate-500">
              القص متاح لطبقة «الفيديو الأساسي». اخترها من قائمة الطبقات.
            </div>
          )}
        </div>
      )}

      {/* AUDIO & SILENCE TAB */}
      {tab === "audio" && (
        <div className="flex flex-col gap-3">
          <div className="flex flex-col gap-1.5">
            <div className="text-xs font-bold text-slate-800">قص السكتات تلقائياً</div>
            <div className="grid grid-cols-3 gap-1">
              {SILENCE_PRESETS.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => onUpdateSilence(p.cfg)}
                  className={`rounded-lg border px-2 py-1.5 text-[11px] font-semibold ${
                    activeSilenceId === p.id
                      ? "border-indigo-500 bg-indigo-50 text-indigo-700"
                      : "border-slate-200 bg-white text-slate-600"
                  }`}
                >
                  {p.label}
                </button>
              ))}
            </div>
          </div>

          <label className="flex items-center justify-between rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs font-semibold text-slate-800">
            <span>توحيد مستوى الصوت (dynaudnorm)</span>
            <input
              type="checkbox"
              checked={doc.audioPolicy.normalize}
              onChange={(e) => onUpdateAudio({ normalize: e.target.checked })}
              className="h-4 w-4 accent-indigo-600"
            />
          </label>

          <label className="flex items-center justify-between rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs font-semibold text-slate-800">
            <span>كتم الصوت (Mute)</span>
            <input
              type="checkbox"
              checked={doc.audioPolicy.mute}
              onChange={(e) => onUpdateAudio({ mute: e.target.checked })}
              className="h-4 w-4 accent-indigo-600"
            />
          </label>

          <div className="flex flex-col gap-1">
            <div className="flex justify-between text-xs font-semibold text-slate-700">
              <span>تضخيم الصوت (Gain)</span>
              <span dir="ltr">{doc.audioPolicy.gainDb > 0 ? `+${doc.audioPolicy.gainDb}` : doc.audioPolicy.gainDb} dB</span>
            </div>
            <input
              type="range"
              {...rangeGesture}
              min={-18}
              max={18}
              step={1}
              value={doc.audioPolicy.gainDb}
              onChange={(e) => onUpdateAudio({ gainDb: Number(e.target.value) })}
              className="w-full accent-indigo-600"
            />
          </div>
        </div>
      )}

      {/* CAPTIONS TAB: timed, user-supplied captions and production burn-in style */}
      {tab === "captions" && (() => {
        const cap: CaptionStyle = doc.captions ?? {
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
        return (
          <div className="flex flex-col gap-3">
            <label className="flex items-center justify-between rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs font-bold text-slate-800">
              <span>حرق الترجمة داخل الفيديو</span>
              <input
                type="checkbox"
                data-testid="captions-enabled-toggle"
                checked={cap.enabled}
                onChange={(e) => onUpdateCaptions({ enabled: e.target.checked })}
                className="h-4 w-4 accent-indigo-600"
              />
            </label>

            <label className="flex flex-col gap-1 text-xs font-semibold text-slate-700">
              <span>نص تجريبي لمعاينة الشكل فقط</span>
              <input
                type="text"
                {...textGesture}
                data-testid="caption-sample-input"
                value={cap.sampleText}
                onChange={(e) => onUpdateCaptions({ sampleText: e.target.value })}
                placeholder="مثال لشكل الخط والخلفية..."
                className="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-900 outline-none focus:border-indigo-500"
              />
            </label>

            <div className="flex flex-col gap-1">
              <div className="flex justify-between text-xs font-semibold text-slate-700">
                <span>حجم الخط</span>
                <span dir="ltr">{cap.fontSize}px</span>
              </div>
              <input
                type="range"
                {...rangeGesture}
                min={24}
                max={76}
                step={2}
                value={cap.fontSize}
                onChange={(e) => onUpdateCaptions({ fontSize: Number(e.target.value) })}
                className="w-full accent-indigo-600"
              />
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex justify-between text-xs font-semibold text-slate-700">
                <span>الموضع الرأسي</span>
                <span dir="ltr">{Math.round(cap.positionY * 100)}%</span>
              </div>
              <input
                type="range"
                {...rangeGesture}
                min={15}
                max={92}
                step={1}
                value={Math.round(cap.positionY * 100)}
                onChange={(e) => onUpdateCaptions({ positionY: Number(e.target.value) / 100 })}
                className="w-full accent-indigo-600"
              />
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex justify-between text-xs font-semibold text-slate-700">
                <span>شفافية خلفية الترجمة</span>
                <span dir="ltr">{opacityToPct(cap.bgOpacity)}%</span>
              </div>
              <input
                type="range"
                {...rangeGesture}
                min={0}
                max={100}
                step={5}
                value={opacityToPct(cap.bgOpacity)}
                onChange={(e) => onUpdateCaptions({ bgOpacity: pctToOpacity(Number(e.target.value)) })}
                className="w-full accent-indigo-600"
              />
            </div>

            <div className="grid grid-cols-2 gap-2">
              <label className="flex items-center justify-between rounded-xl border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-semibold text-slate-700">
                <span>لون النص</span>
                <input
                  type="color"
                  {...textGesture}
                  value={cap.textColor}
                  onChange={(e) => onUpdateCaptions({ textColor: e.target.value })}
                  className="h-6 w-8 cursor-pointer rounded border border-slate-200"
                />
              </label>
              <label className="flex items-center justify-between rounded-xl border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-semibold text-slate-700">
                <span>لون الخلفية</span>
                <input
                  type="color"
                  {...textGesture}
                  value={cap.bgColor}
                  onChange={(e) => onUpdateCaptions({ bgColor: e.target.value })}
                  className="h-6 w-8 cursor-pointer rounded border border-slate-200"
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

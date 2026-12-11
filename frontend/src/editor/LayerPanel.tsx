import React, { useRef } from "react";
import {
  ArrowDown,
  ArrowUp,
  Copy,
  Eye,
  EyeOff,
  Film,
  Image as ImageIcon,
  Layers,
  Lock,
  Plus,
  Trash2,
  Unlock,
  Upload,
} from "lucide-react";
import { api } from "../api";
import type { LayerSpec, MediaAsset } from "../types";
import { opacityToPct } from "./geometry";

interface Props {
  layers: LayerSpec[];
  selectedLayerId: string | null;
  assets: MediaAsset[];
  uploading: boolean;
  onSelectLayer: (id: string) => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLocked: (id: string, locked: boolean) => void;
  onReorderLayer: (id: string, direction: "up" | "down") => void;
  onDuplicateLayer: (id: string) => void;
  onDeleteLayer: (id: string) => void;
  onAddImageAsset: (assetId: string) => void;
  onUploadAsset: (kind: "logo" | "background", file: File) => void;
}

export const LayerPanel: React.FC<Props> = ({
  layers,
  selectedLayerId,
  assets,
  uploading,
  onSelectLayer,
  onToggleVisible,
  onToggleLocked,
  onReorderLayer,
  onDuplicateLayer,
  onDeleteLayer,
  onAddImageAsset,
  onUploadAsset,
}) => {
  const logoUploadRef = useRef<HTMLInputElement | null>(null);
  const logoAssets = assets.filter((a) => a.kind === "logo");

  // Display top-most paint layer first in the UI stack
  const displayLayers = [...layers].reverse();

  return (
    <aside className="flex flex-col gap-3 rounded-2xl border border-slate-200 bg-white p-3.5 shadow-sm">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-1.5 text-sm font-bold text-slate-900">
          <Layers className="h-4 w-4 text-indigo-600" />
          الطبقات ({layers.length})
        </div>
        <button
          type="button"
          data-testid="upload-logo-btn"
          disabled={uploading}
          onClick={() => logoUploadRef.current?.click()}
          className="inline-flex items-center gap-1 rounded-xl bg-indigo-50 px-2.5 py-1 text-xs font-semibold text-indigo-700 hover:bg-indigo-100 disabled:opacity-50"
        >
          <Upload className="h-3.5 w-3.5" />
          رفع لوجو
        </button>
        <input
          ref={logoUploadRef}
          data-testid="upload-logo-input"
          type="file"
          accept="image/png,image/jpeg,image/webp"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) onUploadAsset("logo", f);
            e.target.value = "";
          }}
        />
      </div>

      <div className="flex flex-col gap-1.5" data-testid="layer-list">
        {displayLayers.map((layer) => {
          const isSelected = layer.id === selectedLayerId;
          const isSource = layer.kind === "sourceVideo";
          const asset =
            layer.kind === "image" ? assets.find((a) => a.id === layer.assetId) : undefined;
          const pct = opacityToPct(layer.opacity);

          return (
            <div
              key={layer.id}
              data-testid={`layer-item-${layer.id}`}
              onClick={() => onSelectLayer(layer.id)}
              className={`group flex cursor-pointer flex-col gap-1.5 rounded-xl border px-2.5 py-2 transition ${
                isSelected
                  ? "border-indigo-500 bg-indigo-50/70 ring-1 ring-indigo-200"
                  : "border-slate-200 bg-slate-50/60 hover:bg-slate-50"
              }`}
            >
              <div className="flex min-w-0 items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2">
                  {isSource ? (
                    <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-slate-900 text-white">
                      <Film className="h-3.5 w-3.5" />
                    </div>
                  ) : asset ? (
                    <img
                      src={api.assetFileUrl(asset.id)}
                      alt={asset.name}
                      className="h-7 w-7 shrink-0 rounded-lg border border-slate-200 bg-[repeating-conic-gradient(#e2e8f0_0%_25%,#ffffff_0%_50%)] bg-[length:8px_8px] object-contain p-0.5"
                    />
                  ) : (
                    <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-indigo-100 text-indigo-700">
                      <ImageIcon className="h-3.5 w-3.5" />
                    </div>
                  )}
                  <div className="min-w-0 truncate text-xs font-semibold text-slate-900">
                    {isSource ? "الفيديو الأساسي" : asset?.name ?? "لوجو PNG"}
                  </div>
                </div>
                <span
                  dir="ltr"
                  className="shrink-0 rounded-md bg-white/90 px-1.5 py-0.5 text-[10px] font-bold text-slate-600 ring-1 ring-slate-200"
                >
                  {pct}%
                </span>
              </div>

              <div
                className="flex items-center justify-end gap-0.5 border-t border-slate-200/60 pt-1"
                onClick={(e) => e.stopPropagation()}
              >
                <button
                  type="button"
                  title="تحريك للأعلى"
                  onClick={() => onReorderLayer(layer.id, "up")}
                  className="rounded p-1 text-slate-500 hover:bg-white hover:text-slate-800"
                >
                  <ArrowUp className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  title="تحريك للأسفل"
                  onClick={() => onReorderLayer(layer.id, "down")}
                  className="rounded p-1 text-slate-500 hover:bg-white hover:text-slate-800"
                >
                  <ArrowDown className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  title={layer.visible ? "إخفاء" : "إظهار"}
                  onClick={() => onToggleVisible(layer.id, !layer.visible)}
                  className="rounded p-1 text-slate-500 hover:bg-white hover:text-slate-800"
                >
                  {layer.visible ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
                </button>
                <button
                  type="button"
                  title={layer.locked ? "فك القفل" : "قفل الطبقة"}
                  onClick={() => onToggleLocked(layer.id, !layer.locked)}
                  className={`rounded p-1 hover:bg-white ${
                    layer.locked ? "text-amber-600" : "text-slate-500 hover:text-slate-800"
                  }`}
                >
                  {layer.locked ? <Lock className="h-3.5 w-3.5" /> : <Unlock className="h-3.5 w-3.5" />}
                </button>
                {!isSource && (
                  <>
                    <button
                      type="button"
                      title="نسخ الطبقة"
                      onClick={() => onDuplicateLayer(layer.id)}
                      className="rounded p-1 text-slate-500 hover:bg-white hover:text-slate-800"
                    >
                      <Copy className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      title="حذف الطبقة"
                      onClick={() => onDeleteLayer(layer.id)}
                      className="rounded p-1 text-rose-500 hover:bg-rose-50"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {/* Library of uploaded logos for quick add */}
      {logoAssets.length > 0 && (
        <div className="border-t border-slate-100 pt-3">
          <div className="mb-2 text-xs font-semibold text-slate-600">مكتبة اللوجوهات (اضغط للإضافة)</div>
          <div className="grid grid-cols-3 gap-1.5">
            {logoAssets.map((a) => (
              <button
                key={a.id}
                type="button"
                data-testid={`add-asset-${a.id}`}
                onClick={() => onAddImageAsset(a.id)}
                title={`إضافة ${a.name}`}
                className="group relative flex flex-col items-center gap-1 rounded-xl border border-slate-200 bg-slate-50 p-1.5 hover:border-indigo-400 hover:bg-indigo-50/40"
              >
                <img
                  src={api.assetFileUrl(a.id)}
                  alt={a.name}
                  className="h-8 w-full object-contain"
                />
                <span className="flex items-center gap-0.5 truncate text-[10px] font-medium text-slate-700">
                  <Plus className="h-2.5 w-2.5" />
                  إضافة
                </span>
              </button>
            ))}
          </div>
        </div>
      )}
    </aside>
  );
};

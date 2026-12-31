import React, { useRef } from "react";
import {
  RiAddLine,
  RiArrowDownLine,
  RiArrowUpLine,
  RiDeleteBinLine,
  RiEyeLine,
  RiEyeOffLine,
  RiFileCopyLine,
  RiFilmLine,
  RiImageLine,
  RiLockLine,
  RiLockUnlockLine,
  RiStackLine,
  RiUpload2Line,
} from "@remixicon/react";
import { api } from "@/shared/api";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import type { LayerSpec, MediaAsset } from "@/shared/types";
import { cx } from "@/shared/lib/cx";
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
    <aside className="flex flex-col gap-3 rounded-2xl border border-border-button-default bg-background-primary-default p-3.5 shadow-xs">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-body-2-semibold text-text-primary">
          <RiStackLine className="size-4 text-accent-600" aria-hidden />
          <span>الطبقات ({layers.length})</span>
        </div>
        <Button
          type="button"
          variant="secondary"
          size="xs"
          data-testid="upload-logo-btn"
          disabled={uploading}
          leadingIcon={RiUpload2Line}
          onClick={() => logoUploadRef.current?.click()}
        >
          رفع لوجو
        </Button>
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
              className={cx(
                "group flex cursor-pointer flex-col gap-1.5 rounded-xl border px-2.5 py-2 transition-colors",
                isSelected
                  ? "border-accent-500 bg-accent-50/50 dark:bg-accent-950/30"
                  : "border-border-button-default bg-background-secondary-default hover:bg-background-primary-hover",
              )}
            >
              <div className="flex min-w-0 items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2">
                  {isSource ? (
                    <div className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-accent-600 text-white">
                      <RiFilmLine className="size-3.5" aria-hidden />
                    </div>
                  ) : asset ? (
                    <img
                      src={api.assetFileUrl(asset.id)}
                      alt={asset.name}
                      className="size-7 shrink-0 rounded-lg border border-border-button-default bg-background-primary-default object-contain p-0.5"
                    />
                  ) : (
                    <div className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-status-purple-background text-status-purple-text">
                      <RiImageLine className="size-3.5" aria-hidden />
                    </div>
                  )}
                  <div className="min-w-0 truncate text-caption-1-semibold text-text-primary">
                    {isSource ? "الفيديو الأساسي" : asset?.name ?? "لوجو PNG"}
                  </div>
                </div>
                <Chip variant="caption" color="soft" dir="ltr" className="font-mono tabular-nums">
                  {pct}%
                </Chip>
              </div>

              <div
                className="flex items-center justify-end gap-0.5 border-t border-separator-border pt-1"
                onClick={(e) => e.stopPropagation()}
              >
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  iconOnly
                  aria-label="تحريك للأعلى"
                  title="تحريك للأعلى"
                  leadingIcon={RiArrowUpLine}
                  onClick={() => onReorderLayer(layer.id, "up")}
                />
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  iconOnly
                  aria-label="تحريك للأسفل"
                  title="تحريك للأسفل"
                  leadingIcon={RiArrowDownLine}
                  onClick={() => onReorderLayer(layer.id, "down")}
                />
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  iconOnly
                  aria-label={layer.visible ? "إخفاء" : "إظهار"}
                  title={layer.visible ? "إخفاء" : "إظهار"}
                  leadingIcon={layer.visible ? RiEyeLine : RiEyeOffLine}
                  onClick={() => onToggleVisible(layer.id, !layer.visible)}
                />
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  iconOnly
                  aria-label={layer.locked ? "فك القفل" : "قفل الطبقة"}
                  title={layer.locked ? "فك القفل" : "قفل الطبقة"}
                  leadingIcon={layer.locked ? RiLockLine : RiLockUnlockLine}
                  onClick={() => onToggleLocked(layer.id, !layer.locked)}
                  className={layer.locked ? "text-status-yellow-text" : undefined}
                />
                {!isSource && (
                  <>
                    <Button
                      type="button"
                      variant="ghost"
                      size="xs"
                      iconOnly
                      aria-label="نسخ الطبقة"
                      title="نسخ الطبقة"
                      leadingIcon={RiFileCopyLine}
                      onClick={() => onDuplicateLayer(layer.id)}
                    />
                    <Button
                      type="button"
                      variant="ghost"
                      size="xs"
                      iconOnly
                      aria-label="حذف الطبقة"
                      title="حذف الطبقة"
                      leadingIcon={RiDeleteBinLine}
                      onClick={() => onDeleteLayer(layer.id)}
                      className="text-status-rose-text hover:bg-status-rose-background"
                    />
                  </>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {/* Library of uploaded logos for quick add */}
      {logoAssets.length > 0 && (
        <div className="border-t border-separator-border pt-3">
          <div className="mb-2 text-caption-1-semibold text-text-secondary">
            مكتبة اللوجوهات (اضغط للإضافة)
          </div>
          <div className="grid grid-cols-3 gap-1.5">
            {logoAssets.map((a) => (
              <button
                key={a.id}
                type="button"
                data-testid={`add-asset-${a.id}`}
                onClick={() => onAddImageAsset(a.id)}
                title={`إضافة ${a.name}`}
                className="group relative flex cursor-pointer flex-col items-center gap-1 rounded-xl border border-border-button-default bg-background-secondary-default p-1.5 transition-colors hover:border-accent-500 hover:bg-background-primary-hover"
              >
                <img
                  src={api.assetFileUrl(a.id)}
                  alt={a.name}
                  className="h-8 w-full object-contain"
                />
                <span className="flex items-center gap-0.5 truncate text-[14px] font-medium text-text-secondary">
                  <RiAddLine className="size-3" aria-hidden />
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

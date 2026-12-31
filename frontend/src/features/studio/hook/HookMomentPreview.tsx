import { RiCloseLine, RiExternalLinkLine } from "@remixicon/react";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { fmtTime } from "@/shared/types";
import type { HookPreview } from "./useHookPreview";

/** Player for a single moment: the source with sound, the edited render, or YouTube. */
export function HookMomentPreview({ preview }: { preview: HookPreview }) {
  const {
    previewMomentIndex,
    setPreviewMomentIndex,
    previewMoment,
    rendered,
    setRendered,
    previewMode,
    setPreviewMode,
    previewLoading,
    setPreviewLoading,
    previewError,
    setPreviewError,
    previewAttempt,
    editedSrc,
    nativePreviewSrc,
    youtubePreviewSrc,
    youtubeWatchUrl,
    openPreview,
  } = preview;
  if (!previewMoment || !(nativePreviewSrc || youtubePreviewSrc)) return null;

  return (
    <section
      data-testid="hook-preview-panel"
      className="space-y-2.5 rounded-2xl border border-border-button-default bg-background-primary-default p-3.5 shadow-xs"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Chip variant="caption" color="purple" className="font-mono tabular-nums">
            #{previewMomentIndex! + 1}
          </Chip>
          <span className="text-body-2-semibold text-text-primary">
            معاينة اللقطة —{" "}
            <span dir="ltr" className="font-mono tabular-nums">
              {fmtTime(previewMoment.startSec)} → {fmtTime(previewMoment.endSec)}
            </span>
          </span>
        </div>
        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            variant={previewMode === "native" && !rendered ? "primary" : "secondary"}
            size="xs"
            data-testid="hook-preview-mode-native"
            onClick={() => {
              setRendered(null);
              setPreviewMode("native");
              setPreviewLoading(previewMode !== "native" || !!rendered);
              setPreviewError(null);
            }}
          >
            الأصل بالصوت
          </Button>
          <Button
            type="button"
            variant={previewMode === "youtube" ? "primary" : "secondary"}
            size="xs"
            hidden={!youtubePreviewSrc}
            data-testid="hook-preview-mode-youtube"
            onClick={() => {
              setPreviewMode("youtube");
              setPreviewLoading(false);
              setPreviewError(null);
            }}
          >
            مشغّل يوتيوب
          </Button>
          {youtubeWatchUrl && (
            <a
              href={youtubeWatchUrl}
              target="_blank"
              rel="noreferrer"
              className="inline-flex h-7 items-center gap-1 rounded-lg border border-border-button-default bg-background-primary-default px-2 text-caption-1-medium text-text-secondary hover:bg-background-secondary-default hover:text-text-primary"
            >
              <RiExternalLinkLine className="size-3.5" aria-hidden />
              يوتيوب
            </a>
          )}
          <Button
            type="button"
            variant="ghost"
            size="xs"
            iconOnly
            leadingIcon={RiCloseLine}
            aria-label="إغلاق المعاينة"
            onClick={() => setPreviewMomentIndex(null)}
          />
        </div>
      </div>

      {editedSrc && (
        <div className="flex flex-wrap items-center gap-2 text-caption-1-regular text-text-secondary">
          <Button
            type="button"
            variant="primary"
            size="xs"
            disabled={previewMode === "native" && rendered === editedSrc && !previewError}
            onClick={() => openPreview(previewMomentIndex!, editedSrc)}
          >
            معاينة التعديلات بالصوت
          </Button>
          <span role="status">
            {rendered && rendered !== editedSrc && previewMode === "native"
              ? "تغيّرت الإعدادات. اضغط لتحديث المعاينة."
              : "لقطة واحدة حتى ٣٠ ثانية ثم بداية المقطع بدون القالب"}
          </span>
        </div>
      )}

      <div className="relative aspect-video overflow-hidden rounded-xl bg-black">
        {previewMode === "native" && nativePreviewSrc ? (
          <>
            {previewLoading && !previewError && (
              <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 bg-black/90 text-white">
                <Spinner size="md" />
                <span className="text-caption-1-semibold">
                  جاري تجهيز معاينة الـ{" "}
                  {Math.max(1, Math.round(previewMoment.endSec - previewMoment.startSec))}{" "}
                  ثوانٍ بالصوت…
                </span>
              </div>
            )}
            {previewError && (
              <div className="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 bg-black/95 p-4 text-center text-white">
                <p className="text-caption-1-semibold text-status-rose-text">{previewError}</p>
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant="primary"
                    size="xs"
                    onClick={() => openPreview(previewMomentIndex!, rendered)}
                  >
                    إعادة المحاولة
                  </Button>
                  {youtubeWatchUrl && (
                    <a
                      href={youtubeWatchUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex h-7 items-center rounded-lg border border-white/25 px-3 text-caption-1-semibold text-white hover:bg-white/10"
                    >
                      فتح على يوتيوب
                    </a>
                  )}
                </div>
              </div>
            )}
            <video
              key={`${nativePreviewSrc}#${previewAttempt}`}
              data-testid="hook-preview-video"
              src={nativePreviewSrc}
              controls
              loop={!!rendered}
              autoPlay
              playsInline
              onLoadedData={() => {
                setPreviewLoading(false);
                setPreviewError(null);
              }}
              onError={() => {
                setPreviewLoading(false);
                setPreviewError("تعذر تجهيز المعاينة. تحقق من المصدر وأعد المحاولة.");
              }}
              className="h-full w-full object-contain"
            />
          </>
        ) : (
          youtubePreviewSrc && (
            <iframe
              key={youtubePreviewSrc}
              data-testid="hook-preview-player"
              src={youtubePreviewSrc}
              title={`معاينة لقطة الهوك ${previewMomentIndex! + 1}`}
              allow="autoplay; encrypted-media; picture-in-picture; web-share"
              referrerPolicy="strict-origin-when-cross-origin"
              allowFullScreen
              className="h-full w-full border-0"
            />
          )
        )}
      </div>
      <p className="text-caption-1-regular text-text-tertiary">
        تسحب المعاينة الجزء المحدد فقط بالصوت دون تنزيل الفيديو كاملاً.
      </p>
    </section>

  );
}

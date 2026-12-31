import { RiPlayFill } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import type { HookPreview } from "./useHookPreview";

export function FullHookPreview({ preview, onNotify }: { preview: HookPreview; onNotify: (msg: string) => void }) {
  const {
    setPreviewMomentIndex,
    setPreviewError,
    previewLoading,
    setPreviewLoading,
    fullPreview,
    setFullPreview,
    fullSrc,
    tooLong,
  } = preview;
  if (!fullSrc) return null;

  return (
    <section className="space-y-2.5 rounded-xl border border-border-button-default bg-background-primary-default p-3.5">
      <div className="flex flex-wrap items-center gap-3">
        <Button
          type="button"
          variant="primary"
          size="small"
          leadingIcon={RiPlayFill}
          data-testid="full-hook-preview"
          disabled={tooLong}
          onClick={() => {
            setPreviewMomentIndex(null);
            setPreviewError(null);
            setPreviewLoading(fullPreview !== fullSrc);
            setFullPreview(fullPreview === fullSrc ? null : fullSrc);
          }}
        >
          {fullPreview === fullSrc ? "إغلاق المعاينة" : "معاينة الهوك كاملًا بالصوت"}
        </Button>
        <span className="text-caption-1-regular text-text-secondary" role="status">
          {tooLong
            ? "حد المعاينة ٣٢ لقطة وخمس دقائق إجمالًا"
            : fullPreview === fullSrc && previewLoading
              ? "جاري تجهيز الهوك فقط…"
              : "كل اللقطات بترتيبها الزمني ثم أول ثانيتين من المقطع بدون القالب"}
        </span>
      </div>
      {fullPreview === fullSrc && !tooLong && (
        <video
          key={fullSrc}
          src={fullSrc}
          autoPlay
          controls
          playsInline
          aria-label="معاينة الهوك كاملًا بالصوت"
          className="max-h-96 w-full rounded-lg bg-black"
          onLoadedData={() => setPreviewLoading(false)}
          onError={() => {
            setPreviewLoading(false);
            setFullPreview(null);
            onNotify("تعذّر تجهيز الهوك كاملًا. تحقق من المصدر وأوقات اللقطات ثم أعد المحاولة.");
          }}
        />
      )}
    </section>

  );
}

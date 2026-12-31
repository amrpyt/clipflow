import { RiPlayFill } from "@remixicon/react";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Button } from "@/shared/ui/base/buttons/button";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { SILENCE_PRESET_OPTIONS } from "@/shared/lib/silencePresets";
import type { QualityPreset } from "@/shared/types";

/** The Start button, with quality and silence cutting folded under it. */
export function StartBar({
  quality,
  setQuality,
  silenceModeId,
  setSilenceModeId,
  enqueuing,
  filledCount,
  onStart,
}: {
  quality: QualityPreset;
  setQuality: (quality: QualityPreset) => void;
  silenceModeId: string;
  setSilenceModeId: (id: string) => void;
  enqueuing: boolean;
  filledCount: number;
  onStart: () => void;
}) {
  return (
    <>
      {/* Bottom Action Bar — BoardUI FormSelect + Primary CTA */}
      <section className="sticky bottom-2 z-20 space-y-1 rounded-2xl border border-border-button-default bg-background-primary-default p-2.5 shadow-xs">
          <Button
            type="button"
            variant="primary"
            size="medium"
            leadingIcon={enqueuing ? undefined : RiPlayFill}
            data-testid="start-bulk-btn"
            onClick={onStart}
            disabled={enqueuing || filledCount === 0}
            className="h-11 w-full"
          >
            {enqueuing && <Spinner size="xs" className="text-current" />}
            ابدأ {filledCount > 0 ? `(${filledCount})` : ""}
          </Button>
        {filledCount === 0 && (
          <p className="text-body-2-medium text-text-secondary">
            الصق رابط فيديو أو اختار ملف من جهازك، وبعدها الزرار يشتغل.
          </p>
        )}
        <details>
          <summary className="cursor-pointer text-body-2-medium text-text-secondary">
            الجودة وقص السكتات
          </summary>
          <div className="mt-3 grid gap-3 sm:grid-cols-2">
        <FormSelect
          label="الجودة"
          value={quality}
          onChange={(val) => setQuality(val as QualityPreset)}
          options={[
            { value: "mp41080", label: "عالية 1080p (موصى به)" },
            { value: "mp4720", label: "متوسطة 720p (سريعة)" },
            { value: "mp4480", label: "خفيفة 480p" },
          ]}
        />

        <FormSelect
          label="قص السكتات"
          data-testid="silence-mode-select"
          value={silenceModeId}
          onChange={setSilenceModeId}
          options={SILENCE_PRESET_OPTIONS.map((m) => ({ value: m.id, label: m.label }))}
        />

          </div>
        </details>
      </section>
    </>
  );
}

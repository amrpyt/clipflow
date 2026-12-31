import React, { useEffect, useRef, useState } from "react";
import { RiAddLine, RiDeleteBinLine, RiFileUploadLine } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { Notification } from "@/shared/ui/base/notification/notification";
import { Textarea } from "@/shared/ui/base/textarea/textarea";
import type { CaptionCue } from "@/shared/types";
import {
  formatCaptionTime,
  captionTextWithinLimits,
  MAX_CAPTION_CUES,
  MAX_CAPTION_TEXT_BYTES,
  MAX_CAPTION_TIME_US,
  parseCaptionTime,
  parseSrt,
} from "./captionCues";

interface Props {
  cues: CaptionCue[];
  onChange: (cues: CaptionCue[]) => void;
}

interface CueRowProps {
  cue: CaptionCue;
  index: number;
  onUpdate: (patch: Partial<CaptionCue>) => void;
  onRemove: () => void;
}

const CueRow: React.FC<CueRowProps> = ({ cue, index, onUpdate, onRemove }) => {
  const [startText, setStartText] = useState(() => formatCaptionTime(cue.startUs));
  const [endText, setEndText] = useState(() => formatCaptionTime(cue.endUs));
  const [timeError, setTimeError] = useState<string | null>(null);
  const [textError, setTextError] = useState<string | null>(null);

  useEffect(() => {
    setStartText(formatCaptionTime(cue.startUs));
    setEndText(formatCaptionTime(cue.endUs));
    setTimeError(null);
    setTextError(null);
  }, [cue.startUs, cue.endUs]);

  function commitTime(kind: "start" | "end") {
    const startUs = kind === "start" ? parseCaptionTime(startText) : cue.startUs;
    const endUs = kind === "end" ? parseCaptionTime(endText) : cue.endUs;
    if (startUs == null || endUs == null || endUs <= startUs) {
      setStartText(formatCaptionTime(cue.startUs));
      setEndText(formatCaptionTime(cue.endUs));
      setTimeError("راجع التوقيت: النهاية يجب أن تكون بعد البداية.");
      return;
    }
    setTimeError(null);
    onUpdate(kind === "start" ? { startUs } : { endUs });
  }

  function updateText(text: string) {
    if (!captionTextWithinLimits(text)) {
      setTextError(`نص المقطع لا يمكن أن يتجاوز ${MAX_CAPTION_TEXT_BYTES.toLocaleString("en-US")} بايت.`);
      return;
    }
    setTextError(null);
    onUpdate({ text });
  }

  return (
    <article
      className="space-y-2 rounded-xl border border-border-button-default bg-background-primary-default p-2.5"
      data-testid={`caption-cue-${index}`}
    >
      <div className="flex items-center justify-between gap-2">
        <span className="text-caption-1-semibold text-text-secondary">المقطع {index + 1}</span>
        <Button
          type="button"
          variant="ghost"
          size="xs"
          iconOnly
          data-testid={`caption-cue-delete-${index}`}
          onClick={onRemove}
          aria-label={`حذف مقطع الترجمة ${index + 1}`}
          leadingIcon={RiDeleteBinLine}
          className="text-status-rose-text hover:bg-status-rose-background"
        />
      </div>
      <div className="grid grid-cols-2 gap-2" dir="rtl">
        <Input
          label="البداية"
          size="small"
          dir="ltr"
          data-testid={`caption-cue-start-${index}`}
          value={startText}
          isInvalid={!!timeError}
          onChange={(val) => {
            setStartText(val);
            setTimeError(null);
          }}
          onBlur={() => commitTime("start")}
          placeholder="00:00:00,000"
          inputClassName="text-center font-mono text-[11px] tabular-nums"
        />
        <Input
          label="النهاية"
          size="small"
          dir="ltr"
          data-testid={`caption-cue-end-${index}`}
          value={endText}
          isInvalid={!!timeError}
          onChange={(val) => {
            setEndText(val);
            setTimeError(null);
          }}
          onBlur={() => commitTime("end")}
          placeholder="00:00:02,000"
          inputClassName="text-center font-mono text-[11px] tabular-nums"
        />
      </div>
      {timeError && (
        <p role="alert" className="text-[11px] text-status-rose-text">
          {timeError}
        </p>
      )}
      <Textarea
        label="نص الترجمة"
        data-testid={`caption-cue-text-${index}`}
        value={cue.text}
        onChange={updateText}
        rows={2}
        resize="none"
        maxLength={4096}
        placeholder="اكتب نص المقطع بنفسك..."
      />
      {!cue.text.trim() && (
        <p className="text-[11px] text-status-yellow-text">
          اكتب نص المقطع قبل حفظ القالب، أو احذف المقطع.
        </p>
      )}
      {textError && (
        <p role="alert" className="text-[11px] text-status-rose-text">
          {textError}
        </p>
      )}
    </article>
  );
};

export const CaptionCueEditor: React.FC<Props> = ({ cues, onChange }) => {
  const fileRef = useRef<HTMLInputElement | null>(null);
  const [error, setError] = useState<string | null>(null);

  function updateCue(index: number, patch: Partial<CaptionCue>) {
    const next = cues.map((cue, i) => (i === index ? { ...cue, ...patch } : cue));
    onChange(next);
  }

  function addCue() {
    if (cues.length >= MAX_CAPTION_CUES) {
      setError(`وصلت للحد الأقصى (${MAX_CAPTION_CUES.toLocaleString("en-US")} مقطع).`);
      return;
    }
    const lastEnd = cues.reduce((max, cue) => Math.max(max, cue.endUs), 0);
    const startUs = Math.min(lastEnd, MAX_CAPTION_TIME_US - 2_000_000);
    onChange([...cues, { startUs, endUs: startUs + 2_000_000, text: "" }]);
    setError(null);
  }

  async function importSrt(file?: File) {
    if (!file) return;
    setError(null);
    try {
      if (file.size > 10 * 1024 * 1024) throw new Error("حجم ملف الترجمة أكبر من 10 ميجابايت.");
      const imported = parseSrt(await file.text());
      if (cues.length && !window.confirm("استبدال مقاطع الترجمة الحالية بالمحتوى المستورد؟")) return;
      onChange(imported);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "تعذر قراءة ملف الترجمة.");
    } finally {
      if (fileRef.current) fileRef.current.value = "";
    }
  }

  return (
    <section
      className="flex flex-col gap-2.5 border-t border-separator-border pt-3"
      data-testid="caption-cue-editor"
    >
      <div className="flex items-center justify-between gap-2">
        <div>
          <p className="text-caption-1-semibold text-text-primary">مقاطع الترجمة بتوقيتها</p>
          <p className="mt-0.5 text-[11px] text-text-secondary tabular-nums">
            {cues.length.toLocaleString("en-US")} مقطع محفوظ في القالب
          </p>
        </div>
        <Button
          type="button"
          variant="secondary"
          size="xs"
          data-testid="caption-add-cue"
          leadingIcon={RiAddLine}
          onClick={addCue}
        >
          إضافة مقطع
        </Button>
      </div>

      <input
        ref={fileRef}
        type="file"
        accept=".srt,application/x-subrip,text/plain"
        data-testid="caption-srt-file"
        className="hidden"
        onChange={(event) => void importSrt(event.target.files?.[0])}
      />
      <Button
        type="button"
        variant="secondary"
        size="small"
        data-testid="caption-import-srt"
        leadingIcon={RiFileUploadLine}
        onClick={() => fileRef.current?.click()}
        className="w-full border-dashed"
      >
        استيراد ملف ترجمة (SRT)
      </Button>

      <Notification
        status="information"
        dismissible={false}
        title="ترجمة يدوية أو من ملف SRT"
        description="اكتب المقاطع بنفسك أو استورد ملف ترجمة جاهز. لا يتم إنشاء النص تلقائيًا أو تحويل الكلام إلى كتابة. التوقيت محسوب من بداية الفيديو الأصلي."
      />

      {error && (
        <p role="alert" className="text-caption-1-medium text-status-rose-text">
          {error}
        </p>
      )}

      {cues.length === 0 ? (
        <div className="space-y-2">
          <p className="rounded-xl bg-background-secondary-default px-3 py-2 text-[11px] leading-5 text-text-secondary">
            نص المعاينة بالأعلى للتنسيق فقط؛ لن يظهر في الفيديو النهائي ما لم تضف مقاطع بتوقيت ونص.
          </p>
          <p className="rounded-xl border border-dashed border-border-button-default px-3 py-4 text-center text-caption-1-regular text-text-secondary">
            لا توجد مقاطع ترجمة بعد. أضف مقطعاً أو استورد ملف SRT.
          </p>
        </div>
      ) : (
        <div className="flex max-h-[440px] flex-col gap-2 overflow-y-auto" data-testid="caption-cue-list">
          {cues.map((cue, index) => (
            <CueRow
              key={index}
              cue={cue}
              index={index}
              onUpdate={(patch) => updateCue(index, patch)}
              onRemove={() => onChange(cues.filter((_, i) => i !== index))}
            />
          ))}
        </div>
      )}
    </section>
  );
};

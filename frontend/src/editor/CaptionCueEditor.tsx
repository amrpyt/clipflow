import React, { useEffect, useRef, useState } from "react";
import { FileUp, Plus, Trash2 } from "lucide-react";
import type { CaptionCue } from "../types";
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
      setTimeError("راجع التوقيت: النهاية لازم تكون بعد البداية.");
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
    <article className="rounded-xl border border-slate-200 bg-white p-2.5" data-testid={`caption-cue-${index}`}>
      <div className="mb-2 flex items-center justify-between gap-2">
        <span className="text-[11px] font-bold text-slate-500">المقطع {index + 1}</span>
        <button
          type="button"
          data-testid={`caption-cue-delete-${index}`}
          onClick={onRemove}
          aria-label={`حذف مقطع الترجمة ${index + 1}`}
          className="rounded-lg p-1.5 text-rose-600 hover:bg-rose-50"
        >
          <Trash2 className="h-3.5 w-3.5" />
        </button>
      </div>
      <div className="grid grid-cols-2 gap-2" dir="rtl">
        <label className="flex min-w-0 flex-col gap-1 text-[10px] font-semibold text-slate-600">
          البداية
          <input
            type="text"
            dir="ltr"
            data-testid={`caption-cue-start-${index}`}
            value={startText}
            aria-invalid={!!timeError}
            onChange={(event) => { setStartText(event.target.value); setTimeError(null); }}
            onBlur={() => commitTime("start")}
            placeholder="00:00:00,000"
            className="w-full rounded-lg border border-slate-200 bg-slate-50 px-2 py-1.5 text-center font-mono text-[11px] text-slate-900 outline-none focus:border-indigo-500"
          />
        </label>
        <label className="flex min-w-0 flex-col gap-1 text-[10px] font-semibold text-slate-600">
          النهاية
          <input
            type="text"
            dir="ltr"
            data-testid={`caption-cue-end-${index}`}
            value={endText}
            aria-invalid={!!timeError}
            onChange={(event) => { setEndText(event.target.value); setTimeError(null); }}
            onBlur={() => commitTime("end")}
            placeholder="00:00:02,000"
            className="w-full rounded-lg border border-slate-200 bg-slate-50 px-2 py-1.5 text-center font-mono text-[11px] text-slate-900 outline-none focus:border-indigo-500"
          />
        </label>
      </div>
      {timeError && <p role="alert" className="mt-1 text-[10px] text-rose-600">{timeError}</p>}
      <label className="mt-2 flex flex-col gap-1 text-[10px] font-semibold text-slate-600">
        نص الترجمة
        <textarea
          data-testid={`caption-cue-text-${index}`}
          value={cue.text}
          onChange={(event) => updateText(event.target.value)}
          rows={2}
          maxLength={4096}
          placeholder="اكتب نص المقطع بنفسك..."
          className="w-full resize-y rounded-lg border border-slate-200 bg-white px-2.5 py-2 text-xs font-medium text-slate-900 outline-none focus:border-indigo-500"
        />
      </label>
      {!cue.text.trim() && <p className="mt-1 text-[10px] text-amber-700">اكتب نص المقطع قبل حفظ القالب، أو احذف المقطع.</p>}
      {textError && <p role="alert" className="mt-1 text-[10px] text-rose-600">{textError}</p>}
    </article>
  );
};

export const CaptionCueEditor: React.FC<Props> = ({ cues, onChange }) => {
  const fileRef = useRef<HTMLInputElement | null>(null);
  const [error, setError] = useState<string | null>(null);

  function updateCue(index: number, patch: Partial<CaptionCue>) {
    const next = cues.map((cue, i) => i === index ? { ...cue, ...patch } : cue);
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
    <section className="flex flex-col gap-2.5 border-t border-slate-200 pt-3" data-testid="caption-cue-editor">
      <div className="flex items-center justify-between gap-2">
        <div>
          <p className="text-xs font-bold text-slate-800">مقاطع الترجمة بتوقيتها</p>
          <p className="mt-0.5 text-[10px] text-slate-500">{cues.length.toLocaleString("en-US")} مقطع محفوظ في القالب</p>
        </div>
        <button
          type="button"
          data-testid="caption-add-cue"
          onClick={addCue}
          className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-indigo-50 px-2.5 py-2 text-[10px] font-bold text-indigo-700 hover:bg-indigo-100"
        >
          <Plus className="h-3.5 w-3.5" /> إضافة مقطع
        </button>
      </div>

      <input
        ref={fileRef}
        type="file"
        accept=".srt,application/x-subrip,text/plain"
        data-testid="caption-srt-file"
        className="hidden"
        onChange={(event) => void importSrt(event.target.files?.[0])}
      />
      <button
        type="button"
        data-testid="caption-import-srt"
        onClick={() => fileRef.current?.click()}
        className="inline-flex w-full items-center justify-center gap-2 rounded-xl border border-dashed border-indigo-300 bg-indigo-50/60 px-3 py-2.5 text-xs font-bold text-indigo-700 hover:bg-indigo-50"
      >
        <FileUp className="h-4 w-4" /> استيراد ملف ترجمة (SRT)
      </button>
      <p className="rounded-lg bg-amber-50 px-2.5 py-2 text-[10px] leading-5 text-amber-900">
        اكتب المقاطع بنفسك أو استورد ملف ترجمة جاهز. لا يتم إنشاء النص تلقائيًا أو تحويل الكلام إلى كتابة. التوقيت محسوب من بداية الفيديو الأصلي.
      </p>
      {error && <p role="alert" className="text-[11px] text-rose-600">{error}</p>}
      {cues.length === 0 && (
        <p className="rounded-lg bg-slate-50 px-2.5 py-2 text-[10px] leading-5 text-slate-600">
          نص المعاينة بالأعلى للتنسيق فقط؛ لن يظهر في الفيديو النهائي ما لم تضف مقاطع بتوقيت ونص.
        </p>
      )}
      {cues.length === 0 ? (
        <p className="rounded-xl border border-dashed border-slate-200 px-3 py-4 text-center text-[11px] text-slate-500">
          مفيش مقاطع ترجمة لسه. أضف مقطع أو استورد ملف SRT.
        </p>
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

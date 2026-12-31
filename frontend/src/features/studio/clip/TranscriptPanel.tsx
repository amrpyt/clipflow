import { RiFileTextLine } from "@remixicon/react";
import { api } from "@/shared/api";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { downloadTextFile } from "@/shared/lib/download";
import { fmtClipTime, fmtTime } from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";
import type { ClipPartProps } from "./clipContext";

/** Transcript viewer, SRT export and retry. */
export function TranscriptPanel({ row, idx, parsedFrom, parsedTo, studio }: ClipPartProps) {
  const { updateRow, openRowTimeline, handleRetryTranscript, onNotify, setError } = studio;
  return (
    <>
      {/* Transcript Status & Viewer */}
      {(row.segments?.length ?? 0) > 0 ? (
        <div className="space-y-2 rounded-xl border border-separator-border bg-background-primary-default p-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <Chip variant="caption" color="lime" className="tabular-nums">
              تم جلب الترانسكريبت ({row.segments!.length} جملة)
            </Chip>
            <div className="flex items-center gap-1.5">
              <Button
                type="button"
                variant="secondary"
                size="xs"
                data-testid={`toggle-transcript-${idx}`}
                onClick={() =>
                  updateRow(row.id, { transcriptOpen: !row.transcriptOpen })
                }
              >
                {row.transcriptOpen ? "إخفاء النص" : "عرض نص الترانسكريبت"}
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="xs"
                leadingIcon={RiFileTextLine}
                onClick={async () => {
                  try {
                    const s = parsedFrom ?? 0;
                    const e = parsedTo ?? row.meta?.durationSec ?? 0;
                    const res = await api.exportSrt(row.segments ?? [], s, e);
                    downloadTextFile(
                      `clip-${Math.round(s)}-${Math.round(e)}.srt`,
                      res.srt,
                      "text/plain;charset=utf-8",
                    );
                    onNotify(`تم تنزيل ملف SRT (${res.cueCount} جملة).`);
                  } catch (err) {
                    setError(
                      err instanceof Error
                        ? err.message
                        : "تعذر تصدير ملف الترجمة SRT",
                    );
                  }
                }}
              >
                تحميل ترجمة SRT
              </Button>
            </div>
          </div>

          {row.transcriptOpen && (
            <div className="max-h-48 space-y-1 overflow-y-auto overscroll-contain rounded-lg border border-separator-border bg-background-secondary-default p-2">
              {row.segments!.slice(0, 300).map((seg, si) => (
                <button
                  key={si}
                  type="button"
                  onClick={() =>
                    updateRow(row.id, {
                      mode: "range",
                      fromText: fmtClipTime(seg.startSec),
                    })
                  }
                  title="اضغط لتحديد هذا التوقيت كبداية للمقطع"
                  className="flex w-full cursor-pointer items-start gap-2 rounded-md px-2 py-1 text-start text-caption-1-regular hover:bg-background-primary-default"
                >
                  <span
                    dir="ltr"
                    className="shrink-0 font-mono text-caption-1-semibold text-accent-600 tabular-nums"
                  >
                    {fmtTime(seg.startSec)}
                  </span>
                  <span className="text-text-primary">{seg.text}</span>
                </button>
              ))}
              {row.segments!.length > 300 && (
                <p className="pt-1 text-center text-caption-1-regular text-text-tertiary">
                  تظهر أول 300 جملة في المعاينة (البرومبت وSRT يشملان النص بالكامل).
                </p>
              )}
            </div>
          )}
        </div>
      ) : (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-separator-border bg-status-yellow-background px-3 py-2.5 text-caption-1-medium text-status-yellow-text">
          <span>
            {row.meta?.isLive
              ? "هذا البث ما زال مباشراً على يوتيوب. انتظر انتهاء البث لتوفر المدة والترانسكريبت."
              : row.transcriptError
                ? localizeError(row.transcriptError).friendly
                : (row.meta?.durationSec ?? 0) <= 1
                  ? "لم تكتمل معالجة البث على يوتيوب بعد. أعد التحليل بعد قليل."
                  : "لا يوجد ترانسكريبت متاح لهذا الفيديو من يوتيوب حالياً."}
          </span>
          <div className="flex shrink-0 items-center gap-1.5">
            {row.meta && row.meta.durationSec === 0 && !row.meta.isLive && (
              <Button
                type="button"
                variant="secondary"
                size="xs"
                disabled={row.analyzing}
                onClick={() => openRowTimeline(row, true)}
              >
                إعادة تحليل الفيديو
              </Button>
            )}
            <Button
              type="button"
              variant="secondary"
              size="xs"
              disabled={row.fetchingTranscript}
              onClick={() => handleRetryTranscript(row)}
            >
              {row.fetchingTranscript && <Spinner size="xs" />}
              إعادة محاولة جلب الترانسكريبت
            </Button>
          </div>
        </div>
      )}
    </>
  );
}

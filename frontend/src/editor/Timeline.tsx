import React, { useMemo, useRef } from "react";
import { fmtClipTime, fmtTime, type TranscriptSegment } from "../types";
import { clamp } from "./geometry";

export interface SilenceSpan {
  startSec: number;
  endSec: number;
}

/** Build approximate speech-activity peaks from transcript segments when raw audio isn't downloaded yet. */
export function peaksFromTranscript(
  segments: TranscriptSegment[],
  durationSec: number,
  bins = 120,
): number[] {
  const dur = Math.max(1, durationSec);
  const out = new Array<number>(bins).fill(0.12);
  for (const seg of segments) {
    const a = Math.floor((clamp(seg.startSec / dur, 0, 1)) * (bins - 1));
    const b = Math.ceil((clamp(seg.endSec / dur, 0, 1)) * (bins - 1));
    const energy = clamp(0.45 + (seg.text.trim().length / 70) * 0.55, 0.35, 1.0);
    for (let i = a; i <= b && i < bins; i++) {
      // Deterministic subtle variation so waveform reads naturally
      const jitter = 0.85 + ((i * 37) % 15) / 100;
      out[i] = Math.max(out[i], clamp(energy * jitter, 0.15, 1.0));
    }
  }
  return out;
}

interface Props {
  durationSec: number;
  startSec: number;
  endSec: number;
  peaks: number[];
  silenceSpans?: SilenceSpan[];
  onChangeRange: (startSec: number, endSec: number) => void;
}

export const Timeline: React.FC<Props> = ({
  durationSec,
  startSec,
  endSec,
  peaks,
  silenceSpans = [],
  onChangeRange,
}) => {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const dragKindRef = useRef<"start" | "end" | null>(null);
  const justDraggedRef = useRef(false);

  const safeDur = Math.max(1, durationSec);
  // Backend accepts subsecond clips. Never inflate the user's 0..0.75s cut
  // into a 1s selection just because the graphical handles step by seconds.
  const minCutSec = 0.001;
  const clampedStart = clamp(startSec, 0, safeDur);
  const clampedEnd = clamp(Math.max(endSec, clampedStart + minCutSec), 0, safeDur);
  const startPct = (clampedStart / safeDur) * 100;
  const endPct = (clampedEnd / safeDur) * 100;

  const ticks = useMemo(() => {
    const count = 6;
    return Array.from({ length: count + 1 }, (_, i) => (safeDur * i) / count);
  }, [safeDur]);

  function clientXToSec(clientX: number): number {
    const rect = trackRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0) return 0;
    const ratio = clamp((clientX - rect.left) / rect.width, 0, 1);
    return Math.round(ratio * safeDur);
  }

  function handlePointerDown(e: React.PointerEvent, kind: "start" | "end") {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragKindRef.current = kind;
    justDraggedRef.current = true;
  }

  function handlePointerMove(e: React.PointerEvent) {
    if (!dragKindRef.current) return;
    const sec = clientXToSec(e.clientX);
    if (dragKindRef.current === "start") {
      onChangeRange(Math.min(sec, clampedEnd - minCutSec), clampedEnd);
    } else {
      onChangeRange(clampedStart, Math.max(sec, clampedStart + minCutSec));
    }
  }

  function handlePointerUp(e?: React.PointerEvent) {
    e?.stopPropagation();
    dragKindRef.current = null;
    window.setTimeout(() => {
      justDraggedRef.current = false;
    }, 60);
  }

  return (
    <div
      data-testid="interactive-timeline"
      dir="ltr"
      className="flex flex-col gap-2 rounded-2xl border border-slate-200 bg-slate-50/80 p-3.5"
    >
      {/* Chronological readout */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex items-center gap-3 font-mono font-semibold text-slate-700">
          <span className="rounded-lg bg-white px-2 py-0.5 ring-1 ring-slate-200">
            IN: <span className="text-indigo-700">{fmtClipTime(clampedStart)}</span>
          </span>
          <span className="rounded-lg bg-white px-2 py-0.5 ring-1 ring-slate-200">
            OUT: <span className="text-indigo-700">{fmtClipTime(clampedEnd)}</span>
          </span>
          <span className="text-slate-500">
            المدة: {fmtClipTime(clampedEnd - clampedStart)}
          </span>
        </div>
        <div className="text-[11px] font-medium text-slate-500">
          اسحب المقبضين لتحديد بداية ونهاية الكليب بدقة
        </div>
      </div>

      {/* Waveform + Trim Track (always LTR chronological) */}
      <div
        ref={trackRef}
        onClick={(e) => {
          if (justDraggedRef.current) return;
          const sec = clientXToSec(e.clientX);
          const distStart = Math.abs(sec - clampedStart);
          const distEnd = Math.abs(sec - clampedEnd);
          if (distStart <= distEnd) {
            onChangeRange(Math.min(sec, clampedEnd - minCutSec), clampedEnd);
          } else {
            onChangeRange(clampedStart, Math.max(sec, clampedStart + minCutSec));
          }
        }}
        className="relative h-20 w-full cursor-pointer overflow-hidden rounded-xl border border-slate-200 bg-white px-1 py-2 select-none"
      >
        {/* Waveform bars */}
        <div className="flex h-full w-full items-center gap-[1.5px]">
          {peaks.map((p, idx) => {
            const pct = (idx / Math.max(1, peaks.length)) * 100;
            const inRange = pct >= startPct && pct <= endPct;
            const hPct = Math.max(12, Math.round(clamp(p, 0, 1) * 100));
            return (
              <div
                key={idx}
                style={{ height: `${hPct}%` }}
                className={`flex-1 rounded-full transition-colors ${
                  inRange ? "bg-indigo-500" : "bg-slate-200"
                }`}
              />
            );
          })}
        </div>

        {/* Silence overlay spans */}
        {silenceSpans.map((sp, i) => {
          const left = clamp((sp.startSec / safeDur) * 100, 0, 100);
          const width = clamp(((sp.endSec - sp.startSec) / safeDur) * 100, 0, 100 - left);
          return (
            <div
              key={i}
              style={{ left: `${left}%`, width: `${width}%` }}
              className="pointer-events-none absolute top-0 bottom-0 bg-rose-400/25"
              title="سكتة سيتم قصها"
            />
          );
        })}

        {/* Selected region highlight */}
        <div
          style={{ left: `${startPct}%`, width: `${Math.max(0.5, endPct - startPct)}%` }}
          className="pointer-events-none absolute top-0 bottom-0 border-y-2 border-indigo-500 bg-indigo-500/10"
        />

        {/* Start (IN) draggable handle */}
        <div
          role="slider"
          tabIndex={0}
          aria-label="Start trim handle"
          aria-valuemin={0}
          aria-valuemax={safeDur}
          aria-valuenow={clampedStart}
          data-testid="timeline-handle-start"
          style={{ left: `clamp(0px, calc(${startPct}% - 7px), calc(100% - 14px))` }}
          onClick={(e) => e.stopPropagation()}
          onPointerDown={(e) => handlePointerDown(e, "start")}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerUp}
          onKeyDown={(e) => {
            const step = e.shiftKey ? 10 : 1;
            if (e.key === "ArrowLeft") onChangeRange(Math.max(0, clampedStart - step), clampedEnd);
            if (e.key === "ArrowRight") onChangeRange(Math.min(clampedEnd - minCutSec, clampedStart + step), clampedEnd);
          }}
          className="absolute top-0 bottom-0 z-20 flex w-3.5 cursor-ew-resize items-center justify-center rounded-l-md bg-indigo-600 shadow"
        >
          <span className="h-6 w-0.5 rounded-full bg-white" />
        </div>

        {/* End (OUT) draggable handle */}
        <div
          role="slider"
          tabIndex={0}
          aria-label="End trim handle"
          aria-valuemin={0}
          aria-valuemax={safeDur}
          aria-valuenow={clampedEnd}
          data-testid="timeline-handle-end"
          style={{ left: `clamp(0px, calc(${endPct}% - 7px), calc(100% - 14px))` }}
          onClick={(e) => e.stopPropagation()}
          onPointerDown={(e) => handlePointerDown(e, "end")}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerUp}
          onKeyDown={(e) => {
            const step = e.shiftKey ? 10 : 1;
            if (e.key === "ArrowLeft") onChangeRange(clampedStart, Math.max(clampedStart + minCutSec, clampedEnd - step));
            if (e.key === "ArrowRight") onChangeRange(clampedStart, Math.min(safeDur, clampedEnd + step));
          }}
          className="absolute top-0 bottom-0 z-20 flex w-3.5 cursor-ew-resize items-center justify-center rounded-r-md bg-indigo-600 shadow"
        >
          <span className="h-6 w-0.5 rounded-full bg-white" />
        </div>
      </div>

      {/* Time ruler ticks */}
      <div className="flex justify-between font-mono text-[10px] text-slate-400">
        {ticks.map((t, i) => (
          <span key={i}>{fmtTime(t)}</span>
        ))}
      </div>
    </div>
  );
};

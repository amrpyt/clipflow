import React from "react";
import { ArrowLeft, CheckCircle2, Loader2, Zap } from "lucide-react";
import type { BulkJob } from "../types";
import { formatQueueProgress, isActiveJobStage } from "../utils/jobProgress";

interface Props {
  jobs: BulkJob[];
  onOpenProduction: () => void;
}

/**
 * Slim persistent production dock displayed at the bottom of the Studio workspace
 * whenever jobs are actively running or ready to preview/publish.
 */
export const LiveProductionDock: React.FC<Props> = ({ jobs, onOpenProduction }) => {
  const activeJobs = jobs.filter((j) => isActiveJobStage(j.stage));
  const readyCount = jobs.filter((j) => j.stage === "ready").length;

  if (activeJobs.length === 0 && readyCount === 0) return null;

  const lead = activeJobs[0] ?? null;
  const leadProg = lead ? formatQueueProgress(lead) : null;

  return (
    <div
      data-testid="live-production-dock"
      className="fixed inset-x-4 bottom-4 z-30 mx-auto max-w-4xl"
    >
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-200/90 bg-slate-900/95 px-4 py-3 text-white shadow-2xl backdrop-blur">
        <div className="flex min-w-0 flex-1 items-center gap-3">
          {lead && leadProg ? (
            <>
              <span className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-violet-500/20 text-violet-300">
                <Loader2 className="h-4 w-4 animate-spin" />
              </span>
              <div className="min-w-0 flex-1 space-y-1">
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  <span className="truncate font-bold text-white">{lead.title}</span>
                  <span className="rounded-full bg-white/10 px-2 py-0.5 text-[10px] font-semibold text-violet-200">
                    {leadProg.cleanStatus || "جاري المعالجة..."}
                  </span>
                  <span dir="ltr" className="font-mono text-[11px] font-bold text-emerald-300">
                    {leadProg.overallPct}%
                  </span>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/15">
                  <div
                    style={{ width: `${Math.max(4, leadProg.overallPct)}%` }}
                    className="h-full rounded-full bg-gradient-to-l from-violet-400 to-emerald-400 transition-all duration-300"
                  />
                </div>
              </div>
            </>
          ) : (
            <div className="flex items-center gap-2.5 text-xs">
              <span className="inline-flex h-8 w-8 items-center justify-center rounded-xl bg-emerald-500/20 text-emerald-300">
                <CheckCircle2 className="h-4 w-4" />
              </span>
              <div>
                <p className="font-bold text-white">
                  {readyCount === 1
                    ? "مقطع واحد جاهز للمعاينة والنشر!"
                    : `${readyCount} مقاطع جاهزة للمعاينة والنشر!`}
                </p>
                <p className="text-[11px] text-slate-300">
                  افتح شاشة الإنتاج للمعاينة أو النشر المباشر على يوتيوب.
                </p>
              </div>
            </div>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {activeJobs.length > 0 && (
            <span className="hidden items-center gap-1 rounded-full bg-violet-500/20 px-2.5 py-1 text-[11px] font-bold text-violet-200 sm:inline-flex">
              <Zap className="h-3 w-3 text-amber-300" />
              {activeJobs.length} قيد الإنتاج
            </span>
          )}
          {readyCount > 0 && activeJobs.length > 0 && (
            <span className="hidden rounded-full bg-emerald-500/20 px-2.5 py-1 text-[11px] font-bold text-emerald-200 sm:inline-flex">
              {readyCount} جاهز
            </span>
          )}
          <button
            type="button"
            data-testid="live-dock-open-production"
            onClick={onOpenProduction}
            className="inline-flex items-center gap-1.5 rounded-xl bg-white px-3.5 py-2 text-xs font-extrabold text-slate-900 shadow-sm transition hover:bg-violet-50"
          >
            <span>فتح الإنتاج</span>
            <ArrowLeft className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
};

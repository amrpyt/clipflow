import React from "react";
import { RiArrowLeftLine, RiCheckboxCircleLine } from "@remixicon/react";
import { Chip } from "@/shared/ui/base/badges/chip";
import { StatusDot } from "@/shared/ui/base/badges/status-dot";
import { Button } from "@/shared/ui/base/buttons/button";
import { ProgressBar } from "@/shared/ui/base/progress/progress";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import type { BulkJob } from "@/shared/types";
import { formatQueueProgress, isActiveJobStage } from "@/shared/lib/jobProgress";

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
    <aside
      aria-label="حالة الإنتاج المباشرة"
      data-testid="live-production-dock"
      className="fixed inset-x-4 bottom-4 z-30 mx-auto max-w-4xl"
    >
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border-button-default bg-background-primary-default/95 px-4 py-3 shadow-xl backdrop-blur">
        <div className="flex min-w-0 flex-1 items-center gap-3">
          {lead && leadProg ? (
            <>
              <span className="inline-flex size-9 shrink-0 items-center justify-center rounded-xl bg-accent-50 text-accent-600">
                <Spinner size="sm" />
              </span>
              <div className="min-w-0 flex-1 space-y-1.5">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="truncate text-body-2-semibold text-text-primary">
                    {lead.title}
                  </span>
                  <Chip variant="caption" color="purple">
                    {leadProg.cleanStatus || "قيد المعالجة"}
                  </Chip>
                  <span
                    dir="ltr"
                    className="font-mono text-caption-1-semibold text-accent-600 tabular-nums"
                  >
                    {leadProg.overallPct}%
                  </span>
                </div>
                <ProgressBar
                  aria-label={lead.title}
                  value={Math.max(4, leadProg.overallPct)}
                  showValueLabel={false}
                  size="sm"
                />
              </div>
            </>
          ) : (
            <div className="flex min-w-0 items-center gap-3">
              <span className="inline-flex size-9 shrink-0 items-center justify-center rounded-xl bg-status-lime-background text-status-lime-text">
                <RiCheckboxCircleLine className="size-5" aria-hidden />
              </span>
              <div className="min-w-0">
                <p className="text-body-2-semibold text-text-primary">
                  {readyCount === 1
                    ? "مقطع واحد جاهز للمعاينة والنشر"
                    : `${readyCount} مقاطع جاهزة للمعاينة والنشر`}
                </p>
                <p className="text-caption-1-regular text-text-tertiary">
                  افتح شاشة الإنتاج للمعاينة أو النشر المباشر على يوتيوب.
                </p>
              </div>
            </div>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {activeJobs.length > 0 && (
            <Chip variant="caption" color="purple" className="hidden gap-1.5 sm:inline-flex">
              <StatusDot color="indigo" />
              <span className="tabular-nums">{activeJobs.length} قيد الإنتاج</span>
            </Chip>
          )}
          {readyCount > 0 && activeJobs.length > 0 && (
            <Chip variant="caption" color="lime" className="hidden gap-1.5 sm:inline-flex">
              <StatusDot color="green" />
              <span className="tabular-nums">{readyCount} جاهز</span>
            </Chip>
          )}
          <Button
            type="button"
            variant="primary"
            size="small"
            trailingIcon={RiArrowLeftLine}
            data-testid="live-dock-open-production"
            onClick={onOpenProduction}
          >
            فتح الإنتاج
          </Button>
        </div>
      </div>
    </aside>
  );
};

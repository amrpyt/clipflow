import React, { useState } from "react";
import {
  RiCheckboxCircleLine,
  RiDeleteBinLine,
  RiFlashlightLine,
  RiSparklingLine,
  RiStackLine,
  RiYoutubeLine,
} from "@remixicon/react";
import { StatCards } from "./stat-cards";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Counter } from "@/shared/ui/base/badges/counter";
import { StatusDot } from "@/shared/ui/base/badges/status-dot";
import { Button } from "@/shared/ui/base/buttons/button";
import { ButtonGroup, ButtonGroupItem } from "@/shared/ui/base/buttons/button-group";
import { Notification } from "@/shared/ui/base/notification/notification";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import type { BulkJob, PublicYoutubeAccount } from "@/shared/types";
import { isActiveJobStage } from "@/shared/lib/jobProgress";
import { useJobActions } from "./useJobActions";
import { usePublishForm } from "./usePublishForm";
import { JobCard } from "./JobCard";
import { FactoryDialog } from "./FactoryDialog";
import { PublishDialog } from "./PublishDialog";
import { PreviewDialog } from "./PreviewDialog";
import { TranscriptDialog } from "./TranscriptDialog";

interface Props {
  jobs: BulkJob[];
  accounts: PublicYoutubeAccount[];
  onNotify: (msg: string) => void;
  onConnectYoutube: () => void;
  onRefresh: () => void;
  onGoToStudio?: () => void;
  loadState: "loading" | "ready" | "error";
}

const PAGE_SIZE = 25;

export const QueuePage: React.FC<Props> = ({
  jobs,
  loadState,
  accounts,
  onNotify,
  onConnectYoutube,
  onRefresh,
  onGoToStudio,
}) => {
  const [page, setPage] = useState(0);
  const [previewJob, setPreviewJob] = useState<BulkJob | null>(null);
  const [factoryJob, setFactoryJob] = useState<BulkJob | null>(null);
  const [filter, setFilter] = useState<"all" | "active" | "ready" | "done" | "failed" | "uploadUncertain">("all");
  const actions = useJobActions(onNotify, onRefresh);
  const {
    error,
    setError,
    clearingFinished,
    transcriptModal,
    setTranscriptModal,
    handleClearFinished,
  } = actions;
  const publishForm = usePublishForm({
    accounts,
    onNotify,
    onRefresh,
    onOpen: () => setError(null),
  });
  const hasActive = jobs.some((j) => isActiveJobStage(j.stage));

  const activeCount = jobs.filter((j) => isActiveJobStage(j.stage)).length;
  const readyCount = jobs.filter((j) => j.stage === "ready").length;
  const doneCount = jobs.filter((j) => j.stage === "done").length;
  const uncertain = jobs.filter((j) => j.stage === "uploadUncertain").length;
  const failedCount = jobs.filter((j) => j.stage === "failed" || j.stage === "cancelled").length;

  const filteredJobs = jobs.filter((j) => {
    if (filter === "active") return isActiveJobStage(j.stage);
    if (filter === "ready") return j.stage === "ready";
    if (filter === "done") return j.stage === "done";
    if (filter === "failed") return j.stage === "failed" || j.stage === "cancelled";
    if (filter === "uploadUncertain") return j.stage === filter;
    return true;
  });

  const last = Math.max(0, Math.ceil(filteredJobs.length / PAGE_SIZE) - 1);
  const current = Math.min(page, last);
  const offset = current * PAGE_SIZE;

  const filterItems: { id: typeof filter; label: string; count: number }[] = [
    { id: "all", label: "الكل", count: jobs.length },
    { id: "active", label: "قيد التنفيذ", count: activeCount },
    { id: "ready", label: "جاهز للنشر", count: readyCount },
    { id: "done", label: "منشور", count: doneCount },
    ...(uncertain || filter === "uploadUncertain"
      ? [{ id: "uploadUncertain" as const, label: "راجع الرفع", count: uncertain }]
      : []),
    { id: "failed", label: "فشل / ملغي", count: failedCount },
  ];

  return (
    <div className="mx-auto max-w-4xl space-y-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-title-1-semibold text-text-primary">
            الإنتاج والنشر ({jobs.length})
          </h2>
          <p className="text-body-2-regular text-text-secondary">
            تابع التحميل وقص السكتات وانترو الهوك والرندر والنشر لحظة بلحظة.
          </p>
        </div>
        <div className="flex items-center gap-2">
          {hasActive && (
            <Chip variant="bold" color="purple" className="gap-1.5">
              <StatusDot color="indigo" />
              قيد التشغيل المباشر
            </Chip>
          )}
          {(doneCount > 0 || failedCount > 0) && (
            <Button
              type="button"
              variant="secondary"
              size="small"
              leadingIcon={RiDeleteBinLine}
              disabled={clearingFinished}
              onClick={handleClearFinished}
            >
              تنظيف المنتهي
            </Button>
          )}
        </div>
      </div>

      {/* BoardUI KPI StatCards */}
      <StatCards
        variant="plain"
        columns={4}
        stats={[
          {
            icon: RiStackLine,
            label: "إجمالي المقاطع",
            value: String(jobs.length),
            delta: jobs.length > 0 ? `${jobs.length} مقطع` : "فارغ",
            deltaColor: "neutral",
          },
          {
            icon: RiFlashlightLine,
            label: "قيد التنفيذ",
            value: String(activeCount),
            delta: activeCount > 0 ? "مباشر الآن" : "لا يوجد",
            deltaColor: activeCount > 0 ? "lime" : "neutral",
          },
          {
            icon: RiCheckboxCircleLine,
            label: "جاهز للنشر",
            value: String(readyCount),
            delta: readyCount > 0 ? "بانتظار النشر" : "لا يوجد",
            deltaColor: readyCount > 0 ? "lime" : "neutral",
          },
          {
            icon: RiYoutubeLine,
            label: "تم النشر",
            value: String(doneCount),
            delta: failedCount > 0 ? `${failedCount} فشل` : doneCount > 0 ? "مكتمل" : "لا يوجد",
            deltaColor: failedCount > 0 ? "rose" : doneCount > 0 ? "lime" : "neutral",
          },
        ]}
      />

      {/* BoardUI ButtonGroup Filter */}
      {jobs.length > 0 && (
        <div className="overflow-x-auto">
          <ButtonGroup size="small" aria-label="تصفية المهام">
            {filterItems.map((item) => (
              <ButtonGroupItem
                key={item.id}
                size="small"
                selected={filter === item.id}
                onClick={() => {
                  setPage(0);
                  setFilter(item.id);
                }}
              >
                <span className="inline-flex items-center gap-1.5">
                  <span>{item.label}</span>
                  <Counter color={filter === item.id ? "primary" : "neutral"} className="tabular-nums">
                    {item.count}
                  </Counter>
                </span>
              </ButtonGroupItem>
            ))}
          </ButtonGroup>
        </div>
      )}

      {error && (
        <Notification
          status="error"
          title={error}
          dismissible
          onDismiss={() => setError(null)}
        />
      )}

      {loadState === "error" && (
        <Notification
          status="error"
          role="alert"
          title={jobs.length ? "تعذر التحديث. يتم عرض آخر بيانات متاحة." : "تعذر تحميل المهام"}
          dismissible={false}
          actions={[{ label: "إعادة تحميل المهام", onClick: onRefresh, variant: "primary" }]}
        />
      )}

      {last > 0 && (
        <nav aria-label="صفحات المهام" className="flex items-center justify-center gap-3 text-body-2-medium">
          <Button
            type="button"
            variant="secondary"
            size="small"
            disabled={!current}
            onClick={() => setPage(current - 1)}
          >
            السابق
          </Button>
          <span className="text-text-secondary tabular-nums">
            {offset + 1} – {Math.min(offset + PAGE_SIZE, filteredJobs.length)} من {filteredJobs.length}
          </span>
          <Button
            type="button"
            variant="secondary"
            size="small"
            disabled={current === last}
            onClick={() => setPage(current + 1)}
          >
            التالي
          </Button>
        </nav>
      )}

      {loadState === "loading" && !jobs.length ? (
        <div role="status" className="flex items-center justify-center gap-2.5 py-12 text-body-2-regular text-text-secondary">
          <Spinner size="sm" />
          <span>جاري تحميل المهام…</span>
        </div>
      ) : loadState === "error" && !jobs.length ? null : filteredJobs.length === 0 ? (
        <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-border-button-default bg-background-secondary-default px-6 py-12 text-center">
          <div className="mb-3 flex size-12 items-center justify-center rounded-2xl bg-background-primary-default text-accent-600 shadow-xs">
            <RiStackLine className="size-6" aria-hidden />
          </div>
          <p className="text-body-medium text-text-primary">
            {jobs.length === 0 ? "لا توجد مقاطع قيد التجهيز حالياً" : "لا توجد مهام في هذا التصنيف"}
          </p>
          <p className="mt-1 max-w-md text-body-2-regular text-text-secondary">
            أضف رابط فيديو أو ملفاً من «الاستوديو» وستتابع التجهيز والرندر والنشر هنا لحظة بلحظة.
          </p>
          {jobs.length === 0 && onGoToStudio && (
            <div className="mt-4">
              <Button
                type="button"
                variant="primary"
                size="medium"
                leadingIcon={RiSparklingLine}
                onClick={onGoToStudio}
              >
                الذهاب إلى الاستوديو
              </Button>
            </div>
          )}
        </div>
      ) : (
        <div className="space-y-4">
          {filteredJobs.slice(offset, offset + PAGE_SIZE).map((job) => (
            <JobCard
              key={job.id}
              job={job}
              accounts={accounts}
              actions={actions}
              onNotify={onNotify}
              onPublish={publishForm.openPublish}
              onPreview={setPreviewJob}
              onFactory={setFactoryJob}
            />
          ))}
        </div>
      )}

      <PublishDialog
        form={publishForm}
        accounts={accounts}
        onConnectYoutube={onConnectYoutube}
      />

      <PreviewDialog job={previewJob} onClose={() => setPreviewJob(null)} />

      <FactoryDialog
        job={factoryJob}
        onClose={() => setFactoryJob(null)}
        onNotify={onNotify}
        onQueued={onRefresh}
      />

      <TranscriptDialog
        transcript={transcriptModal}
        onClose={() => setTranscriptModal(null)}
        onNotify={onNotify}
      />
    </div>
  );
};

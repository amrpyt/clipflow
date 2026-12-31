import { useEffect, useState } from "react";
import {
  RiCheckLine,
  RiCloseCircleLine,
  RiDeleteBinLine,
  RiExternalLinkLine,
  RiFileTextLine,
  RiFlashlightLine,
  RiFolderOpenLine,
  RiPlayCircleLine,
  RiRestartLine,
  RiStackLine,
  RiUploadCloud2Line,
  RiYoutubeLine,
} from "@remixicon/react";
import { api } from "@/shared/api";
import { AiLaunchButtons } from "@/shared/ui/AiLaunchButtons";
import { CookiesRecoveryCard } from "@/shared/ui/CookiesRecoveryCard";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Notification } from "@/shared/ui/base/notification/notification";
import { ProgressTrack } from "@/shared/ui/base/progress/progress";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { fmtTime, type BulkJob, type PublicYoutubeAccount } from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import { localizeError } from "@/shared/lib/errorLocalization";
import { formatQueueProgress, isActiveJobStage } from "@/shared/lib/jobProgress";
import { STAGE_META, PIPELINE_STEPS } from "./jobStages";
import type { useJobActions } from "./useJobActions";

interface Props {
  job: BulkJob;
  accounts: PublicYoutubeAccount[];
  actions: ReturnType<typeof useJobActions>;
  onNotify: (msg: string) => void;
  onPublish: (job: BulkJob) => void;
  onPreview: (job: BulkJob) => void;
  onFactory: (job: BulkJob) => void;
}

function Elapsed({ createdAt }: { createdAt: string }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const elapsed = Math.max(0, Math.floor((now - Date.parse(createdAt)) / 1000));
  return Number.isFinite(elapsed) ? (
    <span dir="ltr" className="font-mono text-caption-1-medium text-text-tertiary tabular-nums">
      {fmtTime(elapsed)}
    </span>
  ) : null;
}

export function JobCard({ job, accounts, actions, onNotify, onPublish, onPreview, onFactory }: Props) {
  const {
    busyJobId,
    transcriptLoadingId,
    handleRetryJob,
    handleCancelJob,
    handleDeleteJob,
    handleResolveUpload,
    handleGetPublishedTranscript,
  } = actions;
  const badge = STAGE_META[job.stage] ?? STAGE_META.queued;
  const prog = formatQueueProgress(job);
  const pct = prog.overallPct;
  const isActive = isActiveJobStage(job.stage);
  const curStep = prog.activeStepIndex;
  const localizedErr =
    job.stage === "failed" ? localizeError(job.error || job.statusMessage) : null;

  return (
    <article
      className={cx(
        "space-y-3 rounded-2xl border bg-background-primary-default p-4 shadow-xs transition-colors",
        isActive ? "border-accent-400" : "border-border-button-default",
      )}
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-1.5">
          <div className="flex flex-wrap items-center gap-2">
            <Chip variant="bold" color={badge.color} className="gap-1.5">
              {isActive && <Spinner size="xs" className="text-current" />}
              {badge.text}
            </Chip>
            <Chip variant="caption" color="soft" dir="ltr" className="font-mono tabular-nums">
              {job.startSec === 0 && job.endSec === 0
                ? "فيديو كامل"
                : `${fmtTime(job.startSec)} → ${fmtTime(job.endSec)}`}
            </Chip>
            {job.autoPublish && (
              <Chip variant="caption" color="lime">
                نشر تلقائي
              </Chip>
            )}
            {isActive && <Elapsed createdAt={job.createdAt} />}
          </div>
          <h3 className="text-body-medium text-text-primary">{job.title}</h3>
          {(job.compositionSnapshot || job.targetAccountId) && (
            <div className="flex flex-wrap items-center gap-1.5">
              {job.targetAccountId &&
                (() => {
                  const acc = accounts.find((a) => a.id === job.targetAccountId);
                  return acc ? (
                    <Chip variant="caption" color="rose" className="gap-1">
                      <RiYoutubeLine className="size-3.5" aria-hidden />
                      {acc.channelTitle}
                    </Chip>
                  ) : null;
                })()}
              {job.compositionSnapshot && (
                <>
                  <Chip variant="caption" color="purple">
                    قالب: {job.compositionSnapshot.name}
                  </Chip>
                  <span
                    dir="ltr"
                    className="font-mono text-caption-1-regular text-text-tertiary tabular-nums"
                  >
                    rev {job.compositionSnapshot.revisionId.slice(0, 8)}
                  </span>
                </>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center gap-2">
          <Chip
            variant="bold"
            color={
              job.stage === "failed"
                ? "rose"
                : job.stage === "ready" || job.stage === "done"
                  ? "lime"
                  : "purple"
            }
            dir="ltr"
            className="px-2.5 py-1 font-mono text-body-medium tabular-nums"
          >
            {pct}%
          </Chip>

          {(job.stage === "failed" || job.stage === "cancelled") && (
            <Button
              type="button"
              variant="primary"
              size="small"
              leadingIcon={RiRestartLine}
              disabled={busyJobId === job.id}
              onClick={() => handleRetryJob(job.id)}
            >
              إعادة المحاولة
            </Button>
          )}

          {isActive && (
            <Button
              type="button"
              variant="secondary"
              size="small"
              iconOnly
              leadingIcon={RiCloseCircleLine}
              disabled={busyJobId === job.id}
              onClick={() => handleCancelJob(job.id)}
              aria-label="إلغاء"
              title="إلغاء المهمة"
            />
          )}

          <Button
            type="button"
            variant="secondary"
            size="small"
            iconOnly
            leadingIcon={RiDeleteBinLine}
            disabled={
              busyJobId === job.id ||
              job.stage === "uploading" ||
              job.stage === "uploadUncertain"
            }
            onClick={() => handleDeleteJob(job.id)}
            aria-label="حذف"
            title="حذف المهمة"
          />
        </div>
      </div>

      {/* Progress Track */}
      <div className="space-y-2">
        <ProgressTrack
          percentage={pct}
          size="lg"
          isIndeterminate={isActive && pct === 0}
          className={
            job.stage === "failed"
              ? "text-status-rose-text"
              : job.stage === "ready" || job.stage === "done"
                ? "text-status-lime-text"
                : "text-accent-600"
          }
        />

        {!!job.warnings?.length && (
          <div
            role="alert"
            className="rounded-xl border border-separator-border bg-status-yellow-background px-3 py-2.5 text-caption-1-medium text-status-yellow-text"
          >
            {job.warnings.map((warning) => (
              <p key={warning}>{warning}</p>
            ))}
          </div>
        )}

        {localizedErr ? (
          <div className="space-y-2.5">
            <Notification
              status="error"
              title={localizedErr.friendly}
              dismissible={false}
            />
            {localizedErr.technical && (
              <details className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2 text-caption-1-regular">
                <summary className="cursor-pointer font-semibold text-text-secondary">
                  التفاصيل التقنية
                </summary>
                <pre
                  dir="ltr"
                  className="mt-1.5 max-h-28 overflow-auto rounded-lg bg-background-primary-default p-2 font-mono text-caption-1-regular whitespace-pre-wrap text-text-secondary"
                >
                  {localizedErr.technical}
                </pre>
              </details>
            )}
            {localizedErr.isBotCheck && (
              <CookiesRecoveryCard
                onNotify={onNotify}
                actionLabel="إعادة تحميل الفيديو"
                onResolved={() => handleRetryJob(job.id)}
              />
            )}
          </div>
        ) : (
          <div className="flex flex-wrap items-center justify-between gap-2 text-caption-1-medium">
            <span className="inline-flex items-center gap-1.5 text-text-secondary">
              {isActive && <RiFlashlightLine className="size-3.5 text-accent-600" aria-hidden />}
              {prog.cleanStatus || badge.text}
            </span>
            {isActive && prog.stagePct !== null && (
              <Chip variant="caption" color="soft" dir="ltr" className="font-mono tabular-nums">
                {badge.text} {prog.stagePct}%
              </Chip>
            )}
          </div>
        )}
      </div>

      {/* 4-Step Pipeline Indicator */}
      {job.stage !== "cancelled" && job.stage !== "failed" && (
        <div className="grid grid-cols-2 gap-1.5 rounded-xl border border-separator-border bg-background-secondary-default p-1.5 sm:grid-cols-4">
          {PIPELINE_STEPS.map((st, idx) => {
            const done = curStep > idx || job.stage === "ready" || job.stage === "done";
            const active = curStep === idx && isActive;
            return (
              <div
                key={st.key}
                className={cx(
                  "flex items-center justify-center gap-1.5 rounded-lg px-2 py-1.5 text-caption-1-semibold transition-colors",
                  done
                    ? "bg-status-lime-background text-status-lime-text"
                    : active
                      ? "bg-accent-600 text-white"
                      : "text-text-tertiary",
                )}
              >
                {done ? (
                  <RiCheckLine className="size-3.5 shrink-0" aria-hidden />
                ) : active ? (
                  <Spinner size="xs" className="text-current" />
                ) : (
                  <st.Icon className="size-3.5 shrink-0" aria-hidden />
                )}
                <span className="truncate">{st.label}</span>
              </div>
            );
          })}
        </div>
      )}

      {job.stage === "uploadUncertain" && (
        <Notification
          status="information"
          title="راجع الفيديوهات في استوديو يوتيوب بالحساب المقصود أولاً"
          description="لن يتم تكرار الرفع أو حذف الملف تلقائياً قبل تأكيدك."
          dismissible={false}
          actions={[
            {
              label: "تم النشر — إدخال معرف الفيديو",
              variant: "secondary",
              onClick: () => handleResolveUpload(job, true),
            },
            {
              label: "تأكدت أنه لم يُنشر",
              variant: "primary",
              onClick: () => handleResolveUpload(job, false),
            },
          ]}
        />
      )}

      {(job.stage === "ready" ||
        job.stage === "done" ||
        job.stage === "uploadUncertain" ||
        job.youtubeUrl) && (
        <div className="flex flex-wrap items-center gap-2 border-t border-separator-border pt-3">
          {(job.stage === "ready" || job.stage === "uploadUncertain" || job.stage === "done") &&
            job.outputFilePath && (
              <>
                <Button
                  type="button"
                  variant="secondary"
                  size="small"
                  leadingIcon={RiPlayCircleLine}
                  onClick={() => onPreview(job)}
                >
                  معاينة الفيديو
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="small"
                  leadingIcon={RiFolderOpenLine}
                  onClick={() =>
                    api.revealJobFile(job.id).catch(() => onNotify("تعذر فتح المجلد"))
                  }
                >
                  فتح المجلد
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="small"
                  leadingIcon={RiStackLine}
                  data-testid={`factory-${job.id}`}
                  onClick={() => onFactory(job)}
                >
                  نسخ بقوالب
                </Button>
              </>
            )}

          {(job.stage === "ready" || job.stage === "done") && (
            <AiLaunchButtons
              compact
              variant="secondary"
              label="نسخ برومبت SEO"
              onNotify={onNotify}
              getPrompt={async () => {
                const { prompt } = await api.buildSeoPrompt(
                  job.title,
                  `(فترة الكليب: ${fmtTime(job.startSec)} إلى ${fmtTime(job.endSec)})`,
                );
                return prompt;
              }}
            />
          )}

          {job.stage === "ready" && (
            <Button
              type="button"
              variant="primary"
              size="small"
              leadingIcon={RiUploadCloud2Line}
              onClick={() => onPublish(job)}
            >
              انشر على يوتيوب
            </Button>
          )}

          {job.youtubeUrl && (
            <>
              <a
                href={job.youtubeUrl}
                target="_blank"
                rel="noreferrer"
                className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-border-button-default bg-background-primary-default px-3 text-body-2-medium text-status-rose-text transition-colors hover:bg-background-primary-hover"
              >
                <RiExternalLinkLine className="size-4" aria-hidden />
                افتح على يوتيوب
              </a>
              <Button
                type="button"
                variant="secondary"
                size="small"
                leadingIcon={RiFileTextLine}
                disabled={transcriptLoadingId === job.id}
                onClick={() => handleGetPublishedTranscript(job)}
              >
                {transcriptLoadingId === job.id ? "جاري الجلب…" : "الترانسكريبت"}
              </Button>
            </>
          )}
        </div>
      )}
    </article>
  );
}

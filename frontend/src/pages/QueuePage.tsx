import React, { useEffect, useRef, useState } from "react";
import {
  RiCalendarScheduleLine,
  RiCheckLine,
  RiCheckboxCircleLine,
  RiCloseCircleLine,
  RiDeleteBinLine,
  RiDownloadLine,
  RiExternalLinkLine,
  RiFileCopyLine,
  RiFileTextLine,
  RiFilmLine,
  RiFlashlightLine,
  RiFolderOpenLine,
  RiImageAddLine,
  RiPlayCircleLine,
  RiRestartLine,
  RiScissorsLine,
  RiSparklingLine,
  RiStackLine,
  RiUploadCloud2Line,
  RiYoutubeLine,
} from "@remixicon/react";
import { api } from "@/api";
import { AiLaunchButtons } from "@/components/AiLaunchButtons";
import { CookiesRecoveryCard } from "@/components/CookiesRecoveryCard";
import { FormSelect } from "@/components/FormSelect";
import { VideoPreviewPlayer } from "@/components/VideoPreviewPlayer";
import { StatCards } from "@/components/application/dashboard/stat-cards";
import { Chip, type ChipColor } from "@/components/base/badges/chip";
import { Counter } from "@/components/base/badges/counter";
import { StatusDot } from "@/components/base/badges/status-dot";
import { Button } from "@/components/base/buttons/button";
import { ButtonGroup, ButtonGroupItem } from "@/components/base/buttons/button-group";
import { Input } from "@/components/base/input/input";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/components/base/modal/modal";
import { Notification } from "@/components/base/notification/notification";
import { ProgressTrack } from "@/components/base/progress/progress";
import { Spinner } from "@/components/base/spinner/spinner";
import { Switch } from "@/components/base/switch/switch";
import { Textarea } from "@/components/base/textarea/textarea";
import { parsePublishTags, validateScheduleInput } from "@/pages/discoverModel";
import { fmtTime, type BulkJob, type JobStage, type PublicYoutubeAccount } from "@/types";
import { cx } from "@/utils/cx";
import { localizeError } from "@/utils/errorLocalization";
import { formatQueueProgress, isActiveJobStage } from "@/utils/jobProgress";
import { singleFlight } from "@/utils/singleFlight";

interface Props {
  jobs: BulkJob[];
  accounts: PublicYoutubeAccount[];
  onNotify: (msg: string) => void;
  onConnectYoutube: () => void;
  onRefresh: () => void;
  onGoToStudio?: () => void;
  loadState: "loading" | "ready" | "error";
}

const STAGE_META: Record<JobStage, { text: string; color: ChipColor }> = {
  queued: { text: "في الطابور", color: "neutral" },
  downloading: { text: "جاري التحميل", color: "cyan" },
  analyzingSilence: { text: "قص السكتات", color: "yellow" },
  rendering: { text: "تجهيز ورندر GPU", color: "purple" },
  ready: { text: "جاهز للنشر", color: "lime" },
  uploading: { text: "جاري الرفع ليوتيوب", color: "blue" },
  uploadUncertain: { text: "نتيجة الرفع غير مؤكدة", color: "yellow" },
  done: { text: "تم النشر", color: "lime" },
  failed: { text: "تعذرت المعالجة", color: "rose" },
  cancelled: { text: "ملغي", color: "neutral" },
};

const PIPELINE_STEPS: { key: JobStage; label: string; Icon: typeof RiDownloadLine }[] = [
  { key: "downloading", label: "التحميل", Icon: RiDownloadLine },
  { key: "analyzingSilence", label: "قص السكتات", Icon: RiScissorsLine },
  { key: "rendering", label: "القالب والرندر", Icon: RiFilmLine },
  { key: "ready", label: "جاهز للنشر", Icon: RiCheckboxCircleLine },
];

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
  const publishOnceRef = useRef(singleFlight());
  const [page, setPage] = useState(0);
  const [publishTarget, setPublishTarget] = useState<BulkJob | null>(null);
  const [previewJob, setPreviewJob] = useState<BulkJob | null>(null);
  const [accountId, setAccountId] = useState(accounts[0]?.id ?? "");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [tagsRaw, setTagsRaw] = useState("");
  const [privacyStatus, setPrivacyStatus] = useState<"unlisted" | "private" | "public">("unlisted");
  const [scheduleEnabled, setScheduleEnabled] = useState(false);
  const [scheduleLocal, setScheduleLocal] = useState("");
  const [dailyHour, setDailyHour] = useState("20:00");
  const [thumbFile, setThumbFile] = useState<File | null>(null);
  const [thumbPreview, setThumbPreview] = useState<string | null>(null);
  const [deleteLocal, setDeleteLocal] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [publishError, setPublishError] = useState<string | null>(null);
  const [busyJobId, setBusyJobId] = useState<string | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [filter, setFilter] = useState<"all" | "active" | "ready" | "done" | "failed" | "uploadUncertain">("all");
  const [clearingFinished, setClearingFinished] = useState(false);
  const [transcriptModal, setTranscriptModal] = useState<{ title: string; text: string } | null>(null);
  const [transcriptLoadingId, setTranscriptLoadingId] = useState<string | null>(null);

  const hasActive = jobs.some((j) => isActiveJobStage(j.stage));

  useEffect(() => {
    return () => {
      if (thumbPreview) URL.revokeObjectURL(thumbPreview);
    };
  }, [thumbPreview]);

  function computeNextSmartSlot(hhmm: string): string {
    const [h, m] = hhmm.split(":").map((x) => Number(x) || 0);
    const lastMs = Number(localStorage.getItem("clipflow_last_scheduled_ms") || "0");
    const base = new Date(Math.max(Date.now(), lastMs));
    const slot = new Date(base);
    slot.setHours(h, m, 0, 0);
    if (slot.getTime() <= Math.max(Date.now() + 5 * 60_000, lastMs)) {
      slot.setDate(slot.getDate() + 1);
    }
    const pad = (n: number) => String(n).padStart(2, "0");
    return `${slot.getFullYear()}-${pad(slot.getMonth() + 1)}-${pad(slot.getDate())}T${pad(slot.getHours())}:${pad(slot.getMinutes())}`;
  }

  function openPublish(job: BulkJob) {
    setPublishTarget(job);
    const preferred =
      job.targetAccountId && accounts.some((a) => a.id === job.targetAccountId)
        ? job.targetAccountId
        : accounts[0]?.id ?? "";
    setAccountId(preferred);
    setTitle(job.title);
    setDescription("");
    setTagsRaw("");
    setPrivacyStatus("unlisted");
    setScheduleEnabled(false);
    setScheduleLocal(computeNextSmartSlot(dailyHour));
    setThumbFile(null);
    if (thumbPreview) URL.revokeObjectURL(thumbPreview);
    setThumbPreview(null);
    setDeleteLocal(false);
    setPublishError(null);
    setError(null);
  }

  async function handleRetryJob(jobId: string) {
    if (busyJobId === jobId) return;
    setBusyJobId(jobId);
    setError(null);
    try {
      await api.retryJob(jobId);
      onNotify("جاري إعادة المحاولة…");
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "تعذرت إعادة المحاولة").friendly);
    } finally {
      setBusyJobId(null);
    }
  }

  async function handleCancelJob(jobId: string) {
    if (busyJobId === jobId) return;
    setBusyJobId(jobId);
    try {
      await api.cancelJob(jobId);
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "تعذر إلغاء المهمة").friendly);
    } finally {
      setBusyJobId(null);
    }
  }

  async function handleDeleteJob(jobId: string) {
    if (busyJobId === jobId) return;
    if (!window.confirm("حذف المهمة والملفات الناتجة منها؟ الملف الأصلي المحلي لن يُحذف.")) return;
    setBusyJobId(jobId);
    try {
      await api.deleteJob(jobId);
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "تعذر حذف المهمة").friendly);
    } finally {
      setBusyJobId(null);
    }
  }

  async function handleResolveUpload(job: BulkJob, published: boolean) {
    if (busyJobId === job.id) return;
    const videoId = published
      ? window.prompt("بعد مراجعة استوديو يوتيوب، أدخل معرف الفيديو المنشور (11 حرفًا):")?.trim()
      : undefined;
    if (published && !videoId) return;
    if (
      !published &&
      !window.confirm("هل راجعت القناة وتأكدت أن الفيديو لم يُنشر؟ إعادة الرفع قد تنشر نسخة مكررة.")
    ) {
      return;
    }
    setBusyJobId(job.id);
    setError(null);
    try {
      await api.resolveUpload(job.id, videoId ? { videoId } : { confirmedNotUploaded: true });
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "تعذر تأكيد نتيجة الرفع").friendly);
    } finally {
      setBusyJobId(null);
    }
  }

  async function handlePublishSubmit(e: React.FormEvent) {
    e.preventDefault();
    await publishOnceRef.current(async () => {
      if (!publishTarget || publishing) return;
      const targetAccount = accounts.some((a) => a.id === accountId) ? accountId : accounts[0]?.id;
      if (!targetAccount) {
        setPublishError("اربط قناتك على يوتيوب أولاً من الشريط العلوي.");
        return;
      }
      setPublishing(true);
      setPublishError(null);
      try {
        const sched = validateScheduleInput(
          scheduleEnabled ? "schedule" : "now",
          scheduleLocal,
          privacyStatus,
        );
        if (!sched.ok) {
          setPublishError(sched.error);
          setPublishing(false);
          return;
        }
        const publishAt = sched.publishAtIso ?? null;
        const effectivePrivacy = sched.effectivePrivacy;
        const tags = parsePublishTags(tagsRaw);

        let thumbnailAssetId: string | null = null;
        if (thumbFile) {
          const uploadedThumb = await api.uploadAsset("thumbnail", thumbFile);
          thumbnailAssetId = uploadedThumb.id;
        }

        await api.publishJob(publishTarget.id, {
          accountId: targetAccount,
          title: title.trim() || publishTarget.title,
          description,
          tags,
          privacyStatus: effectivePrivacy,
          publishAt,
          deleteLocalAfterUpload: deleteLocal,
          thumbnailAssetId,
        });
        if (publishAt) {
          localStorage.setItem("clipflow_last_scheduled_ms", String(new Date(publishAt).getTime()));
        }
        setPublishTarget(null);
        onNotify("تم نشر الفيديو على يوتيوب.");
        onRefresh();
      } catch (err) {
        setPublishError(
          localizeError(err instanceof Error ? err.message : "تعذر النشر على يوتيوب").friendly,
        );
      } finally {
        setPublishing(false);
      }
    });
  }

  async function handleGetPublishedTranscript(job: BulkJob) {
    const target = job.youtubeUrl || job.url;
    setTranscriptLoadingId(job.id);
    setError(null);
    try {
      const res = await api.fetchTranscript(target);
      setTranscriptModal({
        title: job.title,
        text: res.text || "ما زال الترانسكريبت قيد التجهيز على يوتيوب. حاول مرة أخرى بعد دقائق.",
      });
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "تعذر جلب الترانسكريبت").friendly);
    } finally {
      setTranscriptLoadingId(null);
    }
  }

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

  async function handleClearFinished() {
    setClearingFinished(true);
    try {
      const { removed } = await api.clearFinishedJobs();
      onNotify(removed > 0 ? `تم تنظيف ${removed} مهمة منتهية.` : "لا توجد مهام منتهية للتنظيف.");
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "تعذر تنظيف المهام").friendly);
    } finally {
      setClearingFinished(false);
    }
  }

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
          {filteredJobs.slice(offset, offset + PAGE_SIZE).map((job) => {
            const badge = STAGE_META[job.stage] ?? STAGE_META.queued;
            const prog = formatQueueProgress(job);
            const pct = prog.overallPct;
            const isActive = isActiveJobStage(job.stage);
            const curStep = prog.activeStepIndex;
            const localizedErr =
              job.stage === "failed" ? localizeError(job.error || job.statusMessage) : null;

            return (
              <article
                key={job.id}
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
                            onClick={() => {
                              setPreviewError(null);
                              setPreviewJob(job);
                            }}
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
                        onClick={() => openPublish(job)}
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
          })}
        </div>
      )}

      {/* BoardUI Publish Modal */}
      <Modal
        isOpen={Boolean(publishTarget)}
        onOpenChange={(next) => {
          if (!next && !publishing) setPublishTarget(null);
        }}
        size="md"
        aria-label="النشر على قناتك"
      >
        <ModalHeader
          title="النشر على قناتك"
          description="اختر القناة والخصوصية والوصف قبل رفع الفيديو على يوتيوب."
        />
        <ModalBody className="space-y-4">
          {accounts.length === 0 ? (
            <div className="space-y-3 rounded-2xl border border-separator-border bg-background-secondary-default p-5 text-center">
              <p className="text-body-2-medium text-text-secondary">
                اربط قناتك على يوتيوب أولاً بخطوة واحدة:
              </p>
              <Button
                type="button"
                variant="primary"
                size="medium"
                leadingIcon={RiYoutubeLine}
                onClick={onConnectYoutube}
              >
                تسجيل الدخول بحساب جوجل
              </Button>
            </div>
          ) : (
            <form id="publish-video-form" onSubmit={handlePublishSubmit} className="space-y-3.5">
              {accounts.length > 1 && (
                <FormSelect
                  label="القناة"
                  size="sm"
                  value={accountId || accounts[0].id}
                  onChange={setAccountId}
                  options={accounts.map((a) => ({ value: a.id, label: a.channelTitle }))}
                />
              )}

              <Input
                label="عنوان الفيديو"
                isRequired
                maxLength={100}
                value={title}
                onChange={(val) => setTitle(val)}
                placeholder="عنوان الفيديو (بحد أقصى 100 حرف)"
                hint={`${title.length} / 100`}
              />

              <Textarea
                label="الوصف (اختياري)"
                rows={3}
                resize="none"
                value={description}
                onChange={(val) => setDescription(val)}
                placeholder="أدخل وصف الفيديو هنا"
              />

              <Input
                label="الوسوم (اختياري)"
                value={tagsRaw}
                onChange={(val) => setTagsRaw(val)}
                placeholder="التاجز مفصولة بفواصل (اختياري)"
              />

              <div className="flex items-center gap-3 rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3">
                {thumbPreview ? (
                  <img
                    src={thumbPreview}
                    alt="الصورة المصغرة"
                    className="h-12 w-20 rounded-lg border border-separator-border object-cover"
                  />
                ) : (
                  <div className="flex h-12 w-20 items-center justify-center rounded-lg bg-background-tertiary-default text-text-tertiary">
                    <RiImageAddLine className="size-5" aria-hidden />
                  </div>
                )}
                <div className="min-w-0 flex-1">
                  <p className="text-body-2-medium text-text-primary">الصورة المصغرة (اختياري)</p>
                  <p className="text-caption-1-regular text-text-tertiary">
                    تُرفع تلقائياً مع الفيديو على يوتيوب
                  </p>
                </div>
                <label className="inline-flex h-8 cursor-pointer items-center rounded-lg border border-border-button-default bg-background-primary-default px-3 text-caption-1-semibold text-text-primary hover:bg-background-primary-hover">
                  اختيار صورة
                  <input
                    type="file"
                    accept="image/png,image/jpeg,image/webp"
                    className="hidden"
                    onChange={(e) => {
                      const f = e.target.files?.[0] ?? null;
                      setThumbFile(f);
                      if (thumbPreview) URL.revokeObjectURL(thumbPreview);
                      setThumbPreview(f ? URL.createObjectURL(f) : null);
                    }}
                  />
                </label>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <FormSelect
                  label="الخصوصية"
                  size="sm"
                  value={privacyStatus}
                  disabled={scheduleEnabled}
                  onChange={(val) => setPrivacyStatus(val as "unlisted" | "private" | "public")}
                  options={[
                    { value: "unlisted", label: "غير مدرج (Unlisted)" },
                    { value: "private", label: "خاص (Private)" },
                    { value: "public", label: "علني (Public)" },
                  ]}
                />

                <div className="flex items-end">
                  <div className="flex h-9 w-full items-center rounded-lg border border-border-button-default bg-background-secondary-default px-3">
                    <Switch
                      size="sm"
                      isSelected={scheduleEnabled}
                      onChange={(checked) => {
                        setScheduleEnabled(checked);
                        if (checked && !scheduleLocal) {
                          setScheduleLocal(computeNextSmartSlot(dailyHour));
                        }
                      }}
                    >
                      <span className="text-caption-1-semibold text-text-primary">
                        جدولة ذكية يومياً
                      </span>
                    </Switch>
                  </div>
                </div>
              </div>

              {scheduleEnabled && (
                <div className="space-y-2.5 rounded-xl border border-border-button-default bg-background-secondary-default p-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="inline-flex items-center gap-1.5 text-caption-1-semibold text-text-primary">
                      <RiCalendarScheduleLine className="size-4 text-accent-600" aria-hidden />
                      ساعة النشر اليومية
                    </span>
                    <div className="flex items-center gap-1.5">
                      <input
                        type="time"
                        dir="ltr"
                        value={dailyHour}
                        onChange={(e) => {
                          setDailyHour(e.target.value);
                          setScheduleLocal(computeNextSmartSlot(e.target.value));
                        }}
                        className="h-8 rounded-lg border border-border-button-default bg-background-primary-default px-2 font-mono text-caption-1-semibold text-text-primary tabular-nums"
                      />
                      <Button
                        type="button"
                        variant="secondary"
                        size="xs"
                        onClick={() => setScheduleLocal(computeNextSmartSlot(dailyHour))}
                      >
                        أقرب يوم متاح
                      </Button>
                    </div>
                  </div>
                  <Input
                    aria-label="موعد النشر المجدول"
                    type="datetime-local"
                    dir="ltr"
                    size="small"
                    isRequired
                    value={scheduleLocal}
                    onChange={setScheduleLocal}
                    inputClassName="font-mono tabular-nums"
                  />
                </div>
              )}

              <Switch size="sm" isSelected={deleteLocal} onChange={setDeleteLocal}>
                <span className="text-caption-1-medium text-text-secondary">
                  حذف الفيديو من الجهاز تلقائياً بعد اكتمال الرفع
                </span>
              </Switch>

              {publishError && <Notification status="error" title={publishError} dismissible={false} />}
            </form>
          )}
        </ModalBody>
        {accounts.length > 0 && (
          <ModalFooter>
            <Button
              type="button"
              variant="secondary"
              disabled={publishing}
              onClick={() => setPublishTarget(null)}
            >
              إلغاء
            </Button>
            <Button
              type="submit"
              form="publish-video-form"
              variant="primary"
              leadingIcon={RiUploadCloud2Line}
              disabled={publishing}
            >
              {publishing ? "جاري الرفع…" : "رفع الآن"}
            </Button>
          </ModalFooter>
        )}
      </Modal>

      {/* BoardUI Video Preview Modal */}
      <Modal
        isOpen={Boolean(previewJob)}
        onOpenChange={(next) => {
          if (!next) {
            setPreviewJob(null);
            setPreviewError(null);
          }
        }}
        size="xl"
        aria-label={previewJob ? `معاينة: ${previewJob.title}` : "معاينة الفيديو"}
      >
        <ModalHeader title={previewJob ? `معاينة: ${previewJob.title}` : "معاينة الفيديو"} />
        <ModalBody>
          {previewError ? (
            <Notification status="error" title={previewError} dismissible={false} />
          ) : (
            previewJob && (
              <VideoPreviewPlayer
                src={api.jobVideoUrl(previewJob.id)}
                title={previewJob.title}
                onError={() =>
                  setPreviewError("تعذر تشغيل ملف الفيديو. تأكد من عدم حذفه من الجهاز.")
                }
              />
            )
          )}
        </ModalBody>
      </Modal>

      {/* BoardUI Transcript Modal */}
      <Modal
        isOpen={Boolean(transcriptModal)}
        onOpenChange={(next) => {
          if (!next) setTranscriptModal(null);
        }}
        size="lg"
        aria-label="نص الفيديو"
      >
        <ModalHeader title={transcriptModal?.title ?? "نص الفيديو"} />
        <ModalBody>
          <Textarea
            aria-label="نص الترانسكريبت"
            isReadOnly
            resize="none"
            rows={12}
            value={transcriptModal?.text ?? ""}
          />
        </ModalBody>
        <ModalFooter className="border-t border-separator-border pt-3">
          <Button type="button" variant="secondary" onClick={() => setTranscriptModal(null)}>
            إغلاق
          </Button>
          <Button
            type="button"
            variant="primary"
            leadingIcon={RiFileCopyLine}
            onClick={async () => {
              if (!transcriptModal) return;
              try {
                await navigator.clipboard.writeText(transcriptModal.text);
                onNotify("تم نسخ النص إلى الحافظة.");
              } catch {
                onNotify("تعذر النسخ التلقائي. حدد النص واضغط Ctrl+C.");
              }
            }}
          >
            نسخ النص
          </Button>
        </ModalFooter>
      </Modal>
    </div>
  );
};

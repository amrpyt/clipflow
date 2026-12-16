import React, { useEffect, useRef, useState } from "react";
import {
  CalendarClock,
  Check,
  CheckCircle2,
  ChevronDown,
  Copy,
  Download,
  ExternalLink,
  FileText,
  Film,
  FolderOpen,
  ImagePlus,
  Layers,
  Loader2,
  PlayCircle,
  RotateCcw,
  Scissors,
  Trash2,
  UploadCloud,
  X,
  XCircle,
  Youtube,
  Zap,
} from "lucide-react";
import { api } from "../api";
import { AiLaunchButtons } from "../components/AiLaunchButtons";
import { BoardButtonGroup, BoardEmptyState, BoardStatCard } from "../components/boardui/BoardPrimitives";
import { CookiesRecoveryCard } from "../components/CookiesRecoveryCard";
import { VideoPreviewPlayer } from "../components/VideoPreviewPlayer";
import { fmtTime, type BulkJob, type JobStage, type PublicYoutubeAccount } from "../types";
import { localizeError } from "../utils/errorLocalization";
import { formatQueueProgress } from "../utils/jobProgress";
import { parsePublishTags } from "./discoverModel";
import { singleFlight } from "../utils/singleFlight";

interface Props {
  jobs: BulkJob[];
  accounts: PublicYoutubeAccount[];
  onNotify: (msg: string) => void;
  onConnectYoutube: () => void;
  onRefresh: () => void;
  loadState: "loading" | "ready" | "error";
}

const STAGE_LABEL: Record<JobStage, { text: string; cls: string }> = {
  queued: { text: "في الطابور", cls: "bg-slate-100 text-slate-700" },
  downloading: { text: "جاري التحميل", cls: "bg-sky-100 text-sky-800" },
  analyzingSilence: { text: "قص السكتات", cls: "bg-amber-100 text-amber-800" },
  rendering: { text: "تجهيز ورندر GPU", cls: "bg-violet-100 text-violet-800" },
  ready: { text: "جاهز للنشر!", cls: "bg-emerald-100 text-emerald-800" },
  uploading: { text: "جاري الرفع ليوتيوب", cls: "bg-indigo-100 text-indigo-800" },
  uploadUncertain: { text: "نتيجة الرفع غير مؤكدة", cls: "bg-amber-100 text-amber-800" },
  done: { text: "تم النشر ✓", cls: "bg-emerald-600 text-white" },
  failed: { text: "حصلت مشكلة", cls: "bg-rose-100 text-rose-800" },
  cancelled: { text: "ملغي", cls: "bg-slate-100 text-slate-500" },
};

const PIPELINE_STEPS: { key: JobStage; label: string; icon: React.ReactNode }[] = [
  { key: "downloading", label: "التحميل", icon: <Download className="h-3.5 w-3.5" /> },
  { key: "analyzingSilence", label: "قص السكتات", icon: <Scissors className="h-3.5 w-3.5" /> },
  { key: "rendering", label: "التمبلت والرندر", icon: <Film className="h-3.5 w-3.5" /> },
  { key: "ready", label: "جاهز للنشر", icon: <CheckCircle2 className="h-3.5 w-3.5" /> },
];

function Elapsed({ createdAt }: { createdAt: string }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  const elapsed = Math.max(0, Math.floor((now - Date.parse(createdAt)) / 1000));
  return Number.isFinite(elapsed) ? <span dir="ltr" className="font-mono text-xs text-slate-500">⏱ {fmtTime(elapsed)}</span> : null;
}

const PAGE_SIZE = 25;

export const QueuePage: React.FC<Props> = ({ jobs, loadState, accounts, onNotify, onConnectYoutube, onRefresh }) => {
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
  const [deleteLocal, setDeleteLocal] = useState(true);
  const [publishing, setPublishing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [publishError, setPublishError] = useState<string | null>(null);
  const [busyJobId, setBusyJobId] = useState<string | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [filter, setFilter] = useState<"all" | "active" | "ready" | "done" | "failed" | "uploadUncertain">("all");
  const [clearingFinished, setClearingFinished] = useState(false);
  const [transcriptModal, setTranscriptModal] = useState<{ title: string; text: string } | null>(null);
  const [transcriptLoadingId, setTranscriptLoadingId] = useState<string | null>(null);

  const hasActive = jobs.some((j) =>
    ["queued", "downloading", "analyzingSilence", "rendering", "uploading"].includes(j.stage),
  );

  // Revoke thumbnail preview blob on unmount
  useEffect(() => {
    return () => {
      if (thumbPreview) URL.revokeObjectURL(thumbPreview);
    };
  }, [thumbPreview]);

  // Close open modals on Escape
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key !== "Escape") return;
      if (previewJob) setPreviewJob(null);
      else if (transcriptModal) setTranscriptModal(null);
      else if (publishTarget && !publishing) setPublishTarget(null);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [previewJob, transcriptModal, publishTarget, publishing]);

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
    setDeleteLocal(true);
    setPublishError(null);
    setError(null);
  }

  async function handleRetryJob(jobId: string) {
    if (busyJobId === jobId) return;
    setBusyJobId(jobId);
    setError(null);
    try {
      await api.retryJob(jobId);
      onNotify("جاري إعادة المحاولة...");
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "فشل إعادة المحاولة").friendly);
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
    const videoId = published ? window.prompt("بعد مراجعة استوديو يوتيوب، أدخل معرف الفيديو المنشور (11 حرفًا):")?.trim() : undefined;
    if (published && !videoId) return;
    if (!published && !window.confirm("هل راجعت القناة وتأكدت أن الفيديو لم يُنشر؟ إعادة الرفع قد تنشر نسخة مكررة إذا لم تتأكد.")) return;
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
      setPublishError("اربط قناتك على يوتيوب الأول من الزرار فوق.");
      return;
    }
    setPublishing(true);
    setPublishError(null);
    try {
      let publishAt: string | null = null;
      let effectivePrivacy = privacyStatus;
      if (scheduleEnabled) {
        const dt = scheduleLocal ? new Date(scheduleLocal) : null;
        if (!dt || Number.isNaN(dt.getTime())) {
          setPublishError("اختر تاريخ ووقت جدولة صحيح.");
          setPublishing(false);
          return;
        }
        if (dt.getTime() <= Date.now() + 60_000) {
          setPublishError("وقت الجدولة لازم يكون في المستقبل (على الأقل بعد دقيقة من الآن).");
          setPublishing(false);
          return;
        }
        publishAt = dt.toISOString();
        effectivePrivacy = "private";
      }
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
      onNotify("تم رفع الفيديو على يوتيوب بنجاح!");
      onRefresh();
    } catch (err) {
      setPublishError(localizeError(err instanceof Error ? err.message : "فشل الرفع لليوتيوب").friendly);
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
        text: res.text || "الترانسكريبت لسه بيتجهز على يوتيوب — جرب بعد دقايق.",
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "تعذر جلب الترانسكريبت");
    } finally {
      setTranscriptLoadingId(null);
    }
  }

  const activeCount = jobs.filter((j) =>
    ["queued", "downloading", "analyzingSilence", "rendering", "uploading"].includes(j.stage),
  ).length;
  const readyCount = jobs.filter((j) => j.stage === "ready").length;
  const doneCount = jobs.filter((j) => j.stage === "done").length;
  const uncertain = jobs.filter(j => j.stage === "uploadUncertain").length;
  const failedCount = jobs.filter((j) => j.stage === "failed" || j.stage === "cancelled").length;
  const filteredJobs = jobs.filter((j) => {
    if (filter === "active") return ["queued", "downloading", "analyzingSilence", "rendering", "uploading"].includes(j.stage);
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

  return (
    <div className="mx-auto max-w-4xl space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-xl font-extrabold text-text-primary">المهام والنشر ({jobs.length})</h2>
          <p className="text-xs text-text-tertiary">
            تابع التحميل وقص السكتات وانترو الهوك والرندر لحظة بلحظة.
          </p>
        </div>
        <div className="flex items-center gap-2">
          {hasActive && (
            <span className="inline-flex items-center gap-2 rounded-full border border-accent-200 bg-accent-50 px-3.5 py-1.5 text-xs font-bold text-accent-700">
              <span className="relative flex h-2.5 w-2.5">
                <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-accent-500 opacity-75" />
                <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-accent-600" />
              </span>
              شغّال الآن لايف
            </span>
          )}
          {(doneCount > 0 || failedCount > 0) && (
            <button
              type="button"
              disabled={clearingFinished}
              onClick={handleClearFinished}
              className="inline-flex items-center gap-1.5 rounded-xl border border-border-button-default bg-background-primary-default px-3 py-1.5 text-xs font-semibold text-text-secondary hover:bg-background-secondary-default hover:text-text-primary disabled:opacity-50"
            >
              <Trash2 className="h-3.5 w-3.5" />
              تنظيف المنتهي
            </button>
          )}
        </div>
      </div>

      {/* BoardUI KPI Stat Cards */}
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <BoardStatCard label="إجمالي المقاطع" value={jobs.length} icon={<Layers className="h-5 w-5" />} tone="neutral" />
        <BoardStatCard label="شغّال الآن" value={activeCount} icon={<Zap className="h-5 w-5" />} tone="accent" />
        <BoardStatCard label="جاهز للنشر" value={readyCount} icon={<CheckCircle2 className="h-5 w-5" />} tone="success" />
        <BoardStatCard label="تم النشر" value={doneCount} icon={<Youtube className="h-5 w-5" />} tone="danger" />
      </div>

      {/* BoardUI Filter ButtonGroup */}
      {jobs.length > 0 && (
        <BoardButtonGroup
          value={filter}
          onChange={value => { setPage(0); setFilter(value); }}
          options={[
            { id: "all", label: "الكل", count: jobs.length },
            { id: "active", label: "شغّال", count: activeCount },
            { id: "ready", label: "جاهز للنشر", count: readyCount },
            { id: "done", label: "منشور", count: doneCount },
            ...(uncertain || filter === "uploadUncertain" ? [{ id: "uploadUncertain" as const, label: "راجع الرفع", count: uncertain }] : []),
            { id: "failed", label: "فشل / ملغي", count: failedCount },
          ]}
        />
      )}

      {error && (
        <div className="rounded-2xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs text-rose-700">
          {error}
        </div>
      )}

      {loadState === "error" && (
        <div role="alert" className="flex items-center justify-between rounded-xl bg-amber-50 p-4 text-sm text-amber-950">
          {jobs.length ? "تعذر التحديث. بنعرض آخر بيانات متاحة." : "تعذر تحميل المهام"}
          <button type="button" className="rounded-lg border border-amber-300 bg-white px-3 py-2 font-bold" onClick={onRefresh}>إعادة تحميل المهام</button>
        </div>
      )}
      {last > 0 && <nav aria-label="صفحات المهام" className="flex items-center justify-center gap-4 text-sm">
        <button disabled={!current} onClick={() => setPage(current - 1)} className="rounded-lg border bg-white px-3 py-2 disabled:opacity-40">السابق</button>
        <span>{offset + 1} – {Math.min(offset + PAGE_SIZE, filteredJobs.length)} من {filteredJobs.length}</span>
        <button disabled={current === last} onClick={() => setPage(current + 1)} className="rounded-lg border bg-white px-3 py-2 disabled:opacity-40">التالي</button>
      </nav>}
      {loadState === "loading" && !jobs.length ? <p role="status">جاري تحميل المهام…</p> :
      loadState === "error" && !jobs.length ? null : filteredJobs.length === 0 ? (
        <BoardEmptyState
          icon={<Layers className="h-6 w-6" />}
          title={jobs.length === 0 ? "مفيش فيديوهات قيد التجهيز دلوقتي" : "مفيش مهام في هذا الفلتر"}
          description="أضف رابط فيديو أو ملف من شاشة «الكليبس» وهتتابع التجهيز والنشر هنا لحظة بلحظة."
        />
      ) : (
        <div className="space-y-4">
          {filteredJobs.slice(offset, offset + PAGE_SIZE).map((job) => {
            const badge = STAGE_LABEL[job.stage] ?? STAGE_LABEL.queued;
            const prog = formatQueueProgress(job);
            const pct = prog.overallPct;
            const isActive = ["queued", "downloading", "analyzingSilence", "rendering", "uploading"].includes(
              job.stage,
            );
            const curStep = prog.activeStepIndex;
            const localizedErr =
              job.stage === "failed" ? localizeError(job.error || job.statusMessage) : null;

            return (
              <div
                key={job.id}
                className={`space-y-2 rounded-2xl border p-4 shadow-sm transition ${
                  isActive
                    ? "border-violet-200 bg-white ring-2 ring-violet-500/10"
                    : job.stage === "ready" || job.stage === "done"
                      ? "border-emerald-200 bg-white"
                      : "border-slate-200 bg-white"
                }`}
              >
                {/* Header row: Title + Big % + Action buttons */}
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-2">
                      <span
                        className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-bold ${badge.cls}`}
                      >
                        {isActive && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                        {badge.text}
                      </span>
                      <span dir="ltr" className="rounded-full bg-slate-100 px-2.5 py-0.5 font-mono text-xs text-slate-600">
                        {job.startSec === 0 && job.endSec === 0
                          ? "فيديو كامل"
                          : `${fmtTime(job.startSec)} → ${fmtTime(job.endSec)}`}
                      </span>
                      {job.autoPublish && (
                        <span className="inline-flex items-center gap-1 rounded-full bg-emerald-100 px-2.5 py-0.5 text-[11px] font-bold text-emerald-800">
                          🚀 نشر تلقائي
                        </span>
                      )}
                      {isActive && <Elapsed createdAt={job.createdAt} />}
                    </div>
                    <h3 className="text-base font-bold text-slate-900">{job.title}</h3>
                    {(job.compositionSnapshot || job.targetAccountId) && (
                      <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
                        {job.targetAccountId && (() => {
                          const acc = accounts.find((a) => a.id === job.targetAccountId);
                          return acc ? (
                            <span className="inline-flex items-center gap-1 rounded-md bg-red-50 px-2 py-0.5 font-semibold text-red-700">
                              <Youtube className="h-3 w-3" />
                              {acc.channelTitle}
                            </span>
                          ) : null;
                        })()}
                        {job.compositionSnapshot && (
                          <>
                            <span className="rounded-md bg-indigo-50 px-2 py-0.5 font-semibold text-indigo-700">
                              قالب: {job.compositionSnapshot.name}
                            </span>
                            <span dir="ltr" className="font-mono text-[10px] text-slate-400">
                              rev {job.compositionSnapshot.revisionId.slice(0, 8)}
                            </span>
                          </>
                        )}
                      </div>
                    )}
                  </div>

                  {/* Big Live Percentage Pill */}
                  <div className="flex items-center gap-2">
                    <div
                      className={`rounded-2xl px-3.5 py-1.5 text-center font-mono text-lg font-extrabold ${
                        job.stage === "failed"
                          ? "bg-rose-50 text-rose-600"
                          : job.stage === "ready" || job.stage === "done"
                            ? "bg-emerald-50 text-emerald-700"
                            : "bg-violet-50 text-violet-700"
                      }`}
                    >
                      {pct}%
                    </div>

                    {(job.stage === "failed" || job.stage === "cancelled") && (
                      <button
                        type="button"
                        disabled={busyJobId === job.id}
                        onClick={() => handleRetryJob(job.id)}
                        className="inline-flex items-center gap-1 rounded-xl bg-violet-600 px-3 py-1.5 text-xs font-bold text-white hover:bg-violet-700 disabled:opacity-50"
                      >
                        {busyJobId === job.id ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <RotateCcw className="h-3.5 w-3.5" />
                        )}
                        إعادة المحاولة
                      </button>
                    )}

                    {isActive && (
                      <button
                        type="button"
                        disabled={busyJobId === job.id}
                        onClick={() => handleCancelJob(job.id)}
                        aria-label="إلغاء"
                        title="إلغاء المهمة"
                        className="rounded-xl border border-slate-200 p-2 text-slate-400 hover:bg-amber-50 hover:text-amber-600 disabled:opacity-50"
                      >
                        <XCircle className="h-4 w-4" />
                      </button>
                    )}

                    <button
                      type="button"
                      disabled={busyJobId === job.id || job.stage === "uploading" || job.stage === "uploadUncertain"}
                      onClick={() => handleDeleteJob(job.id)}
                      aria-label="حذف"
                      title="حذف المهمة"
                      className="rounded-xl border border-slate-200 p-2 text-slate-400 hover:bg-rose-50 hover:text-rose-600 disabled:opacity-50"
                    >
                      <Trash2 className="h-4 w-4" />
                    </button>
                  </div>
                </div>

                {/* Animated Shimmer Progress Bar + Live Telemetry */}
                <div className="space-y-2.5">
                  <div className="relative h-2.5 w-full overflow-hidden rounded-full bg-slate-100">
                    {isActive && pct === 0 ? (
                      <div className="animate-shimmer h-full w-1/3 rounded-full bg-gradient-to-l from-violet-500/70 via-indigo-400 to-sky-400/70" />
                    ) : (
                      <div
                        className={`relative h-full rounded-full transition-all duration-500 ${
                          job.stage === "failed"
                            ? "bg-rose-500"
                            : job.stage === "done" || job.stage === "ready"
                              ? "bg-gradient-to-l from-emerald-500 to-teal-500"
                              : "bg-gradient-to-l from-violet-600 via-indigo-500 to-sky-500"
                        }`}
                        style={{ width: `${pct}%` }}
                      >
                        {isActive && (
                          <div className="animate-shimmer absolute inset-0 w-1/2 bg-gradient-to-r from-transparent via-white/40 to-transparent" />
                        )}
                      </div>
                    )}
                  </div>

                  {/* Clean Single Status / Error Message (never duplicated!) */}
                  {localizedErr ? (
                    <div className="space-y-2.5">
                      <div className="rounded-2xl border border-rose-200 bg-rose-50/80 px-3.5 py-2.5 text-xs text-rose-800">
                        <p className="font-semibold leading-relaxed">{localizedErr.friendly}</p>
                        {localizedErr.technical && (
                          <details className="mt-2">
                            <summary className="inline-flex cursor-pointer items-center gap-1 text-[11px] font-medium text-rose-600 hover:text-rose-800">
                              <ChevronDown className="h-3 w-3" />
                              التفاصيل التقنية
                            </summary>
                            <pre
                              dir="ltr"
                              className="mt-1.5 max-h-28 overflow-auto rounded-lg bg-white/80 p-2 font-mono text-[10px] whitespace-pre-wrap text-slate-600"
                            >
                              {localizedErr.technical}
                            </pre>
                          </details>
                        )}
                      </div>
                      {localizedErr.isBotCheck && (
                        <CookiesRecoveryCard
                          onNotify={onNotify}
                          actionLabel="إعادة تحميل الفيديو"
                          onResolved={() => handleRetryJob(job.id)}
                        />
                      )}
                    </div>
                  ) : (
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                      <span className="inline-flex items-center gap-1.5 font-medium text-slate-600">
                        {isActive && <Zap className="h-3.5 w-3.5 text-amber-500" />}
                        {prog.cleanStatus || badge.text}
                      </span>
                      {isActive && prog.stagePct !== null && (
                        <span dir="ltr" className="rounded-md bg-slate-100 px-2 py-0.5 font-mono text-[11px] font-bold text-slate-600">
                          {badge.text} {prog.stagePct}%
                        </span>
                      )}
                    </div>
                  )}
                </div>

                {/* Always-Visible 4-Stage Visual Pipeline Stepper */}
                {job.stage !== "cancelled" && job.stage !== "failed" && (
                  <div className="grid grid-cols-4 gap-1.5 rounded-2xl border border-slate-100 bg-slate-50/80 p-2">
                    {PIPELINE_STEPS.map((st, idx) => {
                      const done = curStep > idx || job.stage === "ready" || job.stage === "done";
                      const active = curStep === idx && isActive;
                      return (
                        <div
                          key={st.key}
                          className={`flex items-center justify-center gap-1.5 rounded-xl px-2 py-1.5 text-[11px] font-bold transition ${
                            done
                              ? "bg-emerald-50 text-emerald-700"
                              : active
                                ? "bg-violet-600 text-white shadow-sm"
                                : "text-slate-400"
                          }`}
                        >
                          {done ? <Check className="h-3.5 w-3.5" /> : active ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : st.icon}
                          <span className="truncate">{st.label}</span>
                        </div>
                      );
                    })}
                  </div>
                )}

                {/* Action Buttons when Ready / Published */}
                {job.stage === "uploadUncertain" && (
                  <div className="space-y-2 rounded-xl border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
                    <p>راجع الفيديوهات في استوديو يوتيوب بالحساب المقصود أولاً. لن يتم تكرار الرفع أو حذف الملف تلقائياً.</p>
                    <div className="flex flex-wrap gap-2">
                      <button type="button" disabled={busyJobId === job.id} onClick={() => handleResolveUpload(job, true)} className="rounded-lg border border-amber-300 bg-white px-3 py-2 font-semibold">تم النشر — إدخال معرف الفيديو</button>
                      <button type="button" disabled={busyJobId === job.id} onClick={() => handleResolveUpload(job, false)} className="rounded-lg border border-amber-300 bg-white px-3 py-2 font-semibold">تأكدت أنه لم يُنشر</button>
                    </div>
                  </div>
                )}
                {(job.stage === "ready" || job.stage === "done" || job.stage === "uploadUncertain" || job.youtubeUrl) && (
                  <div className="flex flex-wrap items-center gap-2 border-t border-slate-100 pt-3">
                    {(job.stage === "ready" || job.stage === "uploadUncertain" || job.stage === "done") && job.outputFilePath && (
                      <>
                        <button
                          type="button"
                          onClick={() => setPreviewJob(job)}
                          className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2 text-xs font-bold text-slate-800 hover:bg-slate-100"
                        >
                          <PlayCircle className="h-4 w-4 text-violet-600" />
                          معاينة الفيديو
                        </button>
                        <button
                          type="button"
                          onClick={() =>
                            api.revealJobFile(job.id).catch(() => onNotify("تعذر فتح المجلد"))
                          }
                          className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs font-semibold text-slate-700 hover:bg-slate-100"
                        >
                          <FolderOpen className="h-4 w-4 text-amber-600" />
                          فتح المجلد
                        </button>
                      </>
                    )}

                    {(job.stage === "ready" || job.stage === "done") && (
                      <AiLaunchButtons
                        compact
                        labelPrefix="SEO"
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
                      <button
                        type="button"
                        onClick={() => openPublish(job)}
                        className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-4 py-2 text-xs font-bold text-white shadow-sm hover:bg-emerald-700"
                      >
                        <UploadCloud className="h-4 w-4" />
                        انشر على يوتيوب
                      </button>
                    )}

                    {job.youtubeUrl && (
                      <>
                        <a
                          href={job.youtubeUrl}
                          target="_blank"
                          rel="noreferrer"
                          className="inline-flex items-center gap-1.5 rounded-xl border border-red-200 bg-red-50 px-3.5 py-2 text-xs font-bold text-red-700 hover:bg-red-100"
                        >
                          <ExternalLink className="h-4 w-4" />
                          افتح على يوتيوب
                        </a>
                        <button
                          type="button"
                          onClick={() => handleGetPublishedTranscript(job)}
                          disabled={transcriptLoadingId === job.id}
                          className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2 text-xs font-semibold text-slate-700 hover:bg-slate-100"
                        >
                          {transcriptLoadingId === job.id ? (
                            <Loader2 className="h-4 w-4 animate-spin" />
                          ) : (
                            <FileText className="h-4 w-4" />
                          )}
                          الترانسكريبت
                        </button>
                      </>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Clean Publish Modal */}
      {publishTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-xs">
          <div role="dialog" aria-modal="true" aria-label="النشر على قناتك" className="w-full max-w-lg space-y-4 rounded-3xl border border-slate-200 bg-white p-6 shadow-2xl">
            <div className="flex items-center justify-between">
              <h3 className="text-base font-bold text-slate-900">النشر على قناتك</h3>
              <button
                type="button"
                onClick={() => setPublishTarget(null)}
                className="rounded-full p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700"
              >
                <X className="h-5 w-5" />
              </button>
            </div>

            {accounts.length === 0 ? (
              <div className="space-y-3 rounded-2xl border border-slate-200 bg-slate-50 p-5 text-center">
                <p className="text-sm font-medium text-slate-700">اربط قناتك على يوتيوب الأول بضغطة واحدة:</p>
                <button
                  type="button"
                  onClick={onConnectYoutube}
                  className="inline-flex items-center gap-2 rounded-full bg-red-600 px-5 py-2.5 text-xs font-semibold text-white hover:bg-red-700"
                >
                  <Youtube className="h-4 w-4" />
                  تسجيل الدخول بحساب جوجل
                </button>
              </div>
            ) : (
              <form onSubmit={handlePublishSubmit} className="space-y-3 text-xs">
                {accounts.length > 1 && (
                  <select
                    value={accountId || accounts[0].id}
                    onChange={(e) => setAccountId(e.target.value)}
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-slate-900"
                  >
                    {accounts.map((a) => (
                      <option key={a.id} value={a.id}>
                        {a.channelTitle}
                      </option>
                    ))}
                  </select>
                )}

                <div className="space-y-1">
                  <input
                    type="text"
                    required
                    maxLength={100}
                    value={title}
                    onChange={(e) => setTitle(e.target.value)}
                    placeholder="عنوان الفيديو (بحد أقصى 100 حرف)"
                    className="w-full rounded-xl border border-slate-300 px-3.5 py-2.5 text-slate-900"
                  />
                  <div className="flex justify-end text-[10px] text-slate-400" dir="ltr">
                    {title.length} / 100
                  </div>
                </div>

                <textarea
                  rows={3}
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                  placeholder="الوصف (اختياري — الصق وصف ChatGPT / Gemini هنا)"
                  className="w-full rounded-xl border border-slate-300 px-3.5 py-2 text-slate-900"
                />

                <input
                  type="text"
                  value={tagsRaw}
                  onChange={(e) => setTagsRaw(e.target.value)}
                  placeholder="التاجز مفصولة بفواصل (اختياري)"
                  className="w-full rounded-xl border border-slate-300 px-3.5 py-2 text-slate-900"
                />

                <div className="flex items-center gap-3 rounded-xl border border-dashed border-slate-300 bg-slate-50 p-2.5">
                  {thumbPreview ? (
                    <img src={thumbPreview} alt="Thumbnail" className="h-12 w-20 rounded-lg border border-slate-200 object-cover" />
                  ) : (
                    <div className="flex h-12 w-20 items-center justify-center rounded-lg bg-slate-200/70 text-slate-400">
                      <ImagePlus className="h-5 w-5" />
                    </div>
                  )}
                  <div className="flex-1">
                    <p className="font-semibold text-slate-700">الصورة المصغرة (اختياري)</p>
                    <p className="text-[11px] text-slate-500">تترفع تلقائياً مع الفيديو على يوتيوب</p>
                  </div>
                  <label className="cursor-pointer rounded-lg border border-slate-300 bg-white px-3 py-1.5 font-medium text-slate-700 hover:bg-slate-100">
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

                <div className="grid grid-cols-2 gap-3">
                  <select
                    value={privacyStatus}
                    disabled={scheduleEnabled}
                    onChange={(e) => setPrivacyStatus(e.target.value as "unlisted" | "private" | "public")}
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-slate-900 disabled:opacity-50"
                  >
                    <option value="unlisted">غير مدرج (Unlisted)</option>
                    <option value="private">خاص (Private)</option>
                    <option value="public">عام (Public)</option>
                  </select>

                  <label className="flex cursor-pointer items-center gap-2 rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-slate-700">
                    <input
                      type="checkbox"
                      checked={scheduleEnabled}
                      onChange={(e) => {
                        const checked = e.target.checked;
                        setScheduleEnabled(checked);
                        if (checked && !scheduleLocal) setScheduleLocal(computeNextSmartSlot(dailyHour));
                      }}
                      className="h-4 w-4 accent-violet-600"
                    />
                    جدولة ذكية يومياً
                  </label>
                </div>

                {scheduleEnabled && (
                  <div className="space-y-2 rounded-xl border border-violet-200 bg-violet-50/60 p-3">
                    <div className="flex items-center justify-between gap-2">
                      <span className="inline-flex items-center gap-1 font-semibold text-violet-800">
                        <CalendarClock className="h-3.5 w-3.5" />
                        ساعة النشر اليومية
                      </span>
                      <div className="flex items-center gap-1.5">
                        <input
                          type="time"
                          value={dailyHour}
                          onChange={(e) => {
                            setDailyHour(e.target.value);
                            setScheduleLocal(computeNextSmartSlot(e.target.value));
                          }}
                          className="rounded-lg border border-violet-300 bg-white px-2 py-1 font-mono text-slate-900"
                        />
                        <button
                          type="button"
                          onClick={() => setScheduleLocal(computeNextSmartSlot(dailyHour))}
                          className="rounded-lg bg-violet-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-violet-700"
                        >
                          أقرب يوم فاضي
                        </button>
                      </div>
                    </div>
                    <input
                      type="datetime-local"
                      required
                      value={scheduleLocal}
                      onChange={(e) => setScheduleLocal(e.target.value)}
                      className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-slate-900"
                    />
                  </div>
                )}

                <label className="flex cursor-pointer items-center gap-2 text-slate-600">
                  <input
                    type="checkbox"
                    checked={deleteLocal}
                    onChange={(e) => setDeleteLocal(e.target.checked)}
                    className="h-4 w-4 accent-emerald-600"
                  />
                  امسح الفيديو من اللابتوب تلقائياً بعد اكتمال الرفع لتوفير المساحة
                </label>

                {publishError && (
                  <div className="rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs font-semibold text-rose-700">
                    {publishError}
                  </div>
                )}

                <div className="flex justify-end gap-2 pt-2">
                  <button
                    type="button"
                    onClick={() => setPublishTarget(null)}
                    className="rounded-xl border border-slate-300 px-4 py-2 text-slate-700 hover:bg-slate-100"
                  >
                    إلغاء
                  </button>
                  <button
                    type="submit"
                    disabled={publishing}
                    className="inline-flex items-center gap-2 rounded-xl bg-emerald-600 px-5 py-2 font-semibold text-white hover:bg-emerald-700 disabled:opacity-50"
                  >
                    {publishing ? <Loader2 className="h-4 w-4 animate-spin" /> : <UploadCloud className="h-4 w-4" />}
                    رفع الآن
                  </button>
                </div>
              </form>
            )}
          </div>
        </div>
      )}

      {/* In-App Video Player Preview Modal (supports both 16:9 and 9:16 Shorts!) */}
      {previewJob && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/60 p-4 backdrop-blur-xs"
          onClick={() => {
            setPreviewJob(null);
            setPreviewError(null);
          }}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-label={`معاينة: ${previewJob.title}`}
            className="w-full max-w-3xl space-y-3 rounded-3xl border border-slate-200 bg-white p-5 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between">
              <h3 className="truncate text-sm font-bold text-slate-900">معاينة: {previewJob.title}</h3>
              <button
                type="button"
                onClick={() => {
                  setPreviewJob(null);
                  setPreviewError(null);
                }}
                className="rounded-full p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700"
              >
                <X className="h-5 w-5" />
              </button>
            </div>
            {previewError ? (
              <div className="rounded-2xl border border-rose-200 bg-rose-50 p-6 text-center text-xs font-semibold text-rose-700">
                {previewError}
              </div>
            ) : (
              <VideoPreviewPlayer
                src={api.jobVideoUrl(previewJob.id)}
                title={previewJob.title}
                onError={() => setPreviewError("تعذر تشغيل ملف الفيديو — تأكد إنه لم يُحذف من الجهاز.")}
              />
            )}
          </div>
        </div>
      )}

      {/* Transcript Viewer Modal */}
      {transcriptModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-xs">
          <div role="dialog" aria-modal="true" aria-label="نص الفيديو" className="w-full max-w-2xl space-y-3 rounded-3xl border border-slate-200 bg-white p-6 shadow-2xl">
            <div className="flex items-center justify-between">
              <h3 className="truncate text-sm font-bold text-slate-900">{transcriptModal.title}</h3>
              <button
                type="button"
                onClick={() => setTranscriptModal(null)}
                className="rounded-full p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700"
              >
                <X className="h-5 w-5" />
              </button>
            </div>
            <textarea
              readOnly
              rows={12}
              value={transcriptModal.text}
              className="w-full rounded-2xl border border-slate-200 bg-slate-50 p-3 text-xs text-slate-800"
            />
            <div className="flex justify-end">
              <button
                type="button"
                onClick={() => navigator.clipboard.writeText(transcriptModal.text)}
                className="inline-flex items-center gap-1.5 rounded-xl bg-violet-600 px-4 py-2 text-xs font-semibold text-white hover:bg-violet-700"
              >
                <Copy className="h-3.5 w-3.5" /> نسخ النص
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

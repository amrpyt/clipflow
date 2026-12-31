import { useState } from "react";
import { api } from "@/shared/api";
import type { BulkJob } from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";
import type { Transcript } from "./TranscriptDialog";

/** Retry, cancel, delete, resolve, clear and transcript for jobs in the queue. */
export function useJobActions(onNotify: (msg: string) => void, onRefresh: () => void) {
  const [error, setError] = useState<string | null>(null);
  const [busyJobId, setBusyJobId] = useState<string | null>(null);
  const [clearingFinished, setClearingFinished] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);
  const [transcriptModal, setTranscriptModal] = useState<Transcript | null>(null);
  const [transcriptLoadingId, setTranscriptLoadingId] = useState<string | null>(null);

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

  /** Asks first: the page shows a dialog while `deleteTarget` is set. */
  function handleDeleteJob(jobId: string) {
    if (busyJobId !== jobId) setDeleteTarget(jobId);
  }

  async function confirmDeleteJob() {
    const jobId = deleteTarget;
    if (!jobId) return;
    setDeleteTarget(null);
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

  return {
    error,
    setError,
    busyJobId,
    clearingFinished,
    deleteTarget,
    cancelDeleteJob: () => setDeleteTarget(null),
    confirmDeleteJob,
    transcriptModal,
    setTranscriptModal,
    transcriptLoadingId,
    handleRetryJob,
    handleCancelJob,
    handleDeleteJob,
    handleResolveUpload,
    handleGetPublishedTranscript,
    handleClearFinished,
  };
}

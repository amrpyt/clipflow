import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@/shared/api";
import type { BulkJob, JobProgressEvent } from "@/shared/types";
import { useUnmountedRef } from "@/shared/lib/useUnmountedRef";

function applyProgress(job: BulkJob, ev: JobProgressEvent): BulkJob {
  return {
    ...job,
    stage: ev.stage,
    progress: ev.progress,
    statusMessage: ev.statusMessage,
    outputFilePath: ev.outputFilePath ?? job.outputFilePath,
    youtubeVideoId: ev.youtubeVideoId ?? job.youtubeVideoId,
    youtubeUrl: ev.youtubeUrl ?? job.youtubeUrl,
    error: ev.error,
    warnings: ev.warnings ?? job.warnings,
  };
}

/** The job list: first snapshot from the server, then live progress events on top of it. */
export function useJobs(notify: (msg: string, tone?: "success" | "error") => void) {
  const [jobs, setJobs] = useState<BulkJob[]>([]);
  const jobsRef = useRef<BulkJob[]>([]);
  const unmountedRef = useUnmountedRef();
  const [jobLoad, setJobLoad] = useState<"loading" | "ready" | "error">("loading");
  const pendingEvents = useRef<Map<string, JobProgressEvent> | null>(null);
  const refreshAgain = useRef(false);

  const refreshJobs = useCallback(async () => {
    if (pendingEvents.current) {
      refreshAgain.current = true;
      return;
    }
    do {
      refreshAgain.current = false;
      const events = new Map<string, JobProgressEvent>();
      pendingEvents.current = events;
      try {
        const snapshot = await api.listJobs();
        const latest = snapshot.map((job) => {
          const event = events.get(job.id);
          return event ? applyProgress(job, event) : job;
        });
        jobsRef.current = latest;
        setJobs(latest);
        setJobLoad("ready");
      } catch {
        setJobLoad("error");
      } finally {
        pendingEvents.current = null;
      }
    } while (refreshAgain.current && !unmountedRef.current);
  }, []);

  /** Refresh unless a snapshot is already on its way. */
  const refreshIfIdle = useCallback(() => {
    if (!pendingEvents.current) void refreshJobs();
  }, [refreshJobs]);

  useEffect(() => {
    const unsub = api.subscribeJobEvents(
      (ev) => {
        pendingEvents.current?.set(ev.jobId, ev);
        const current = jobsRef.current;
        const existingIdx = current.findIndex((j) => j.id === ev.jobId);
        if (existingIdx === -1) {
          refreshJobs();
          return;
        }
        const prevJob = current[existingIdx];
        if (ev.stage === "ready" && prevJob.stage !== "ready") {
          if (ev.warnings?.length) notify(`راجع قبل النشر: ${prevJob.title}`, "error");
          else notify(`جاهز للنشر: ${prevJob.title}`);
        }
        const next = [...current];
        next[existingIdx] = applyProgress(prevJob, ev);
        jobsRef.current = next;
        setJobs(next);
      },
      () => {
        refreshJobs();
      },
    );
    return unsub;
  }, [notify, refreshJobs]);

  return { jobs, jobLoad, refreshJobs, refreshIfIdle };
}

import type { BulkJob, JobStage } from "@/shared/types";

export const ACTIVE_JOB_STAGES: readonly JobStage[] = [
  "queued",
  "downloading",
  "analyzingSilence",
  "rendering",
  "uploading",
];

export function isActiveJobStage(stage: JobStage): boolean {
  return ACTIVE_JOB_STAGES.includes(stage);
}

export interface QueueProgressView {
  overallPct: number;
  stagePct: number | null;
  activeStepIndex: number;
  cleanStatus: string;
}

export function stageStepIndex(stage: JobStage): number {
  switch (stage) {
    case "queued":
      return -1;
    case "downloading":
      return 0;
    case "analyzingSilence":
      return 1;
    case "rendering":
      return 2;
    case "ready":
    case "uploading":
    case "uploadUncertain":
    case "done":
      return 3;
    default:
      return -1;
  }
}

function stripRedundantPercent(message: string): string {
  return message
    .replace(/\.\.\.\s*\d+(?:\.\d+)?%/g, "...")
    .replace(/\s*\(\s*\d+(?:\.\d+)?%\s*\)/g, "")
    .replace(/\s+\d+(?:\.\d+)?%/g, "")
    .replace(/\s{2,}/g, " ")
    .trim();
}

/**
 * Compute consistent overall percentage, per-stage percentage, and cleaned status copy
 * so the Queue progress bar and status text never contradict each other.
 */
export function formatQueueProgress(
  job: Pick<BulkJob, "stage" | "progress" | "statusMessage">,
): QueueProgressView {
  const clamped = Number.isFinite(job.progress) ? Math.min(1, Math.max(0, job.progress)) : 0;
  const overallPct =
    job.stage === "ready" || job.stage === "done"
      ? 100
      : job.stage === "queued"
        ? 0
        : Math.round(clamped * 100);

  let stagePct: number | null = null;
  if (job.stage === "downloading") {
    stagePct = Math.round(Math.min(1, Math.max(0, clamped / 0.4)) * 100);
  } else if (job.stage === "rendering") {
    stagePct = Math.round(Math.min(1, Math.max(0, (clamped - 0.5) / 0.49)) * 100);
  } else if (job.stage === "uploading") {
    stagePct = Math.round(clamped * 100);
  }

  const rawMsg = (job.statusMessage || "").trim();
  const cleanStatus = stagePct !== null ? stripRedundantPercent(rawMsg) : rawMsg;

  return {
    overallPct,
    stagePct,
    activeStepIndex: stageStepIndex(job.stage),
    cleanStatus,
  };
}

import type { BulkJob } from "@/shared/types";

const YOUTUBE_ID = /(?:youtu\.be\/|[?&]v=|\/live\/|\/shorts\/|\/embed\/)([\w-]{11})/;

export function jobThumbUrl(job: Pick<BulkJob, "id" | "url" | "outputFilePath">): string | null {
  if (job.outputFilePath) return `/api/jobs/${encodeURIComponent(job.id)}/thumb`;
  const id = YOUTUBE_ID.exec(job.url)?.[1];
  return id ? `https://i.ytimg.com/vi/${id}/mqdefault.jpg` : null;
}

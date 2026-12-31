import { useState } from "react";
import { RiFilmLine } from "@remixicon/react";
import { cx } from "@/shared/lib/cx";
import { jobThumbUrl } from "@/shared/lib/jobThumb";
import type { BulkJob } from "@/shared/types";

/** A frame of the finished file, or YouTube's own picture while the job runs. */
export function JobThumb({ job, className }: { job: BulkJob; className?: string }) {
  const src = jobThumbUrl(job);
  const [failed, setFailed] = useState<string | null>(null);
  const box = cx("aspect-video shrink-0 overflow-hidden rounded-lg bg-background-secondary-default", className);
  if (!src || failed === src) {
    return (
      <div className={cx(box, "flex items-center justify-center")}>
        <RiFilmLine className="size-6 text-text-tertiary" aria-hidden />
      </div>
    );
  }
  return <img src={src} alt="" loading="lazy" className={cx(box, "object-contain")} onError={() => setFailed(src)} />;
}

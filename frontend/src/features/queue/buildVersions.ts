import type { BulkJob, CompositionDocument } from "@/shared/types";

/** One request per template, all reading the finished file of `job`. */
export function buildVersions(job: BulkJob, templates: CompositionDocument[]) {
  return templates.map((t) => ({
    url: "",
    localSourcePath: job.outputFilePath,
    templateId: t.templateId,
    title: `${job.title.slice(0, 400)} · ${t.name.slice(0, 90)}`,
    startSec: 0,
    endSec: 0,
  }));
}

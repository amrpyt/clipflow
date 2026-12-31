import { useState } from "react";
import { RiFolderOpenLine, RiStackLine, RiUploadCloud2Line } from "@remixicon/react";
import { api } from "@/shared/api";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { JobThumb } from "@/shared/ui/JobThumb";
import type { BulkJob, PublicYoutubeAccount } from "@/shared/types";
import { FactoryDialog } from "./FactoryDialog";
import { PreviewDialog } from "./PreviewDialog";
import { PublishDialog } from "./PublishDialog";
import { usePublishForm } from "./usePublishForm";

interface Props {
  jobs: BulkJob[];
  accounts: PublicYoutubeAccount[];
  onNotify: (msg: string) => void;
  onConnectYoutube: () => void;
  onRefresh: () => void;
  onGoToStudio: () => void;
}

/** Every finished video, as pictures. */
export function LibraryPage({ jobs, accounts, onNotify, onConnectYoutube, onRefresh, onGoToStudio }: Props) {
  const [search, setSearch] = useState("");
  const [previewJob, setPreviewJob] = useState<BulkJob | null>(null);
  const [factoryJob, setFactoryJob] = useState<BulkJob | null>(null);
  const publishForm = usePublishForm({ accounts, onNotify, onRefresh, onOpen: () => {} });

  const finished = jobs.filter((j) => j.outputFilePath);
  const shown = finished.filter((j) => j.title.toLowerCase().includes(search.trim().toLowerCase()));

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-title-1-semibold text-text-primary">مكتبتي ({finished.length})</h2>
        {finished.length > 0 && (
          <Input aria-label="بحث بالعنوان" placeholder="ابحث بالعنوان" value={search} onChange={setSearch} />
        )}
      </div>

      {finished.length === 0 && (
        <div className="space-y-3 rounded-2xl border border-separator-border p-10 text-center">
          <p className="text-body-medium text-text-secondary">مفيش فيديوهات جاهزة لسه.</p>
          <Button type="button" variant="primary" onClick={onGoToStudio}>
            اعمل أول فيديو
          </Button>
        </div>
      )}

      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {shown.map((job) => (
          <article
            key={job.id}
            className="space-y-2 rounded-2xl border border-border-button-default bg-background-primary-default p-3"
          >
            <button
              type="button"
              aria-label={`معاينة ${job.title}`}
              onClick={() => setPreviewJob(job)}
              className="block w-full cursor-pointer rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
            >
              <JobThumb job={job} className="w-full" />
            </button>
            <h3 className="line-clamp-2 text-body-medium text-text-primary">{job.title}</h3>
            {job.youtubeUrl && (
              <a href={job.youtubeUrl} target="_blank" rel="noreferrer">
                <Chip variant="caption" color="lime">
                  منشور على يوتيوب
                </Chip>
              </a>
            )}
            <div className="flex flex-wrap items-center gap-2">
              {job.stage === "ready" && (
                <Button
                  type="button"
                  variant="primary"
                  size="small"
                  leadingIcon={RiUploadCloud2Line}
                  onClick={() => publishForm.openPublish(job)}
                >
                  انشر
                </Button>
              )}
              <Button
                type="button"
                variant="secondary"
                size="small"
                leadingIcon={RiStackLine}
                onClick={() => setFactoryJob(job)}
              >
                نسخ بقوالب
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="small"
                iconOnly
                leadingIcon={RiFolderOpenLine}
                aria-label="فتح المجلد"
                title="فتح المجلد"
                onClick={() => api.revealJobFile(job.id).catch(() => onNotify("تعذر فتح المجلد"))}
              />
            </div>
          </article>
        ))}
      </div>

      <PublishDialog form={publishForm} accounts={accounts} onConnectYoutube={onConnectYoutube} />
      <PreviewDialog job={previewJob} onClose={() => setPreviewJob(null)} />
      <FactoryDialog job={factoryJob} onClose={() => setFactoryJob(null)} onNotify={onNotify} onQueued={onRefresh} />
    </div>
  );
}

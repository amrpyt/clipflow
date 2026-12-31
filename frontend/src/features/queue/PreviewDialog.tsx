import { useState } from "react";
import { api } from "@/shared/api";
import { VideoPreviewPlayer } from "./VideoPreviewPlayer";
import { Modal, ModalBody, ModalHeader } from "@/shared/ui/base/modal/modal";
import { Notification } from "@/shared/ui/base/notification/notification";
import type { BulkJob } from "@/shared/types";

export function PreviewDialog({ job, onClose }: { job: BulkJob | null; onClose: () => void }) {
  const [previewError, setPreviewError] = useState<string | null>(null);

  return (
    <Modal
      isOpen={Boolean(job)}
      onOpenChange={(next) => {
        if (!next) {
          onClose();
          setPreviewError(null);
        }
      }}
      size="xl"
      aria-label={job ? `معاينة: ${job.title}` : "معاينة الفيديو"}
    >
      <ModalHeader title={job ? `معاينة: ${job.title}` : "معاينة الفيديو"} />
      <ModalBody>
        {previewError ? (
          <Notification status="error" title={previewError} dismissible={false} />
        ) : (
          job && (
            <VideoPreviewPlayer
              src={api.jobVideoUrl(job.id)}
              title={job.title}
              onError={() =>
                setPreviewError("تعذر تشغيل ملف الفيديو. تأكد من عدم حذفه من الجهاز.")
              }
            />
          )
        )}
      </ModalBody>
    </Modal>

  );
}

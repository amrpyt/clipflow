import { RiFileCopyLine } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/shared/ui/base/modal/modal";
import { Textarea } from "@/shared/ui/base/textarea/textarea";

export interface Transcript {
  title: string;
  text: string;
}

interface Props {
  transcript: Transcript | null;
  onClose: () => void;
  onNotify: (msg: string) => void;
}

export function TranscriptDialog({ transcript, onClose, onNotify }: Props) {
  return (
    <Modal
      isOpen={Boolean(transcript)}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
      size="lg"
      aria-label="نص الفيديو"
    >
      <ModalHeader title={transcript?.title ?? "نص الفيديو"} />
      <ModalBody>
        <Textarea
          aria-label="نص الترانسكريبت"
          isReadOnly
          resize="none"
          rows={12}
          value={transcript?.text ?? ""}
        />
      </ModalBody>
      <ModalFooter className="border-t border-separator-border pt-3">
        <Button type="button" variant="secondary" onClick={() => onClose()}>
          إغلاق
        </Button>
        <Button
          type="button"
          variant="primary"
          leadingIcon={RiFileCopyLine}
          onClick={async () => {
            if (!transcript) return;
            try {
              await navigator.clipboard.writeText(transcript.text);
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
  );
}

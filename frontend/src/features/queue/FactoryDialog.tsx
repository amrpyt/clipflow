import { useEffect, useState } from "react";
import { api } from "@/shared/api";
import { SILENCE_PRESET_CONFIGS } from "@/shared/lib/silencePresets";
import { Button } from "@/shared/ui/base/buttons/button";
import { Checkbox } from "@/shared/ui/base/checkbox/checkbox";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/shared/ui/base/modal/modal";
import type { BulkJob, CompositionDocument } from "@/shared/types";
import { buildVersions } from "./buildVersions";

interface Props {
  job: BulkJob | null;
  onClose: () => void;
  onNotify: (msg: string) => void;
  onQueued: () => void;
}

/** One finished video, one new job per chosen template. Nothing is downloaded again. */
export function FactoryDialog({ job, onClose, onNotify, onQueued }: Props) {
  const [templates, setTemplates] = useState<CompositionDocument[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!job) return;
    setPicked(new Set());
    setTemplates(null);
    api
      .listCompositions()
      .then(setTemplates)
      .catch(() => {
        setTemplates([]);
        onNotify("تعذر تحميل القوالب");
      });
  }, [job?.id]);

  async function start() {
    if (!job) return;
    setBusy(true);
    try {
      const clips = buildVersions(job, templates?.filter((t) => picked.has(t.templateId)) ?? []);
      // The source was already cut, so silence removal stays off.
      await api.enqueueBulk(clips, job.quality, null, SILENCE_PRESET_CONFIGS.off, crypto.randomUUID());
      onNotify(`دخل الطابور: ${clips.length} من النسخ`);
      onQueued();
      onClose();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر بدء النسخ");
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal
      isOpen={Boolean(job)}
      onOpenChange={(next) => {
        if (!next && !busy) onClose();
      }}
      size="md"
      aria-label="نسخ بقوالب"
    >
      <ModalHeader title="نسخ بقوالب" />
      <ModalBody>
        <p className="mb-3 text-body-2-medium text-text-secondary">
          كل قالب تختاره يطلّع نسخة من الفيديو ده. متمسحش الأصل قبل ما النسخ تخلص.
        </p>
        {templates === null && <p className="text-body-2-medium">جاري تحميل القوالب…</p>}
        {templates?.length === 0 && (
          <p className="text-body-2-medium">مفيش قوالب لسه. اعمل قالب من استوديو القوالب الأول.</p>
        )}
        <div className="flex max-h-72 flex-col gap-2 overflow-y-auto">
          {templates?.map((t) => (
            <Checkbox
              key={t.templateId}
              isSelected={picked.has(t.templateId)}
              onChange={(on) =>
                setPicked((prev) => {
                  const next = new Set(prev);
                  if (on) next.add(t.templateId);
                  else next.delete(t.templateId);
                  return next;
                })
              }
            >
              {t.name}
            </Checkbox>
          ))}
        </div>
      </ModalBody>
      <ModalFooter className="border-t border-separator-border pt-3">
        <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
          إلغاء
        </Button>
        <Button type="button" variant="primary" disabled={busy || picked.size === 0} onClick={start}>
          {busy ? "جاري الإضافة…" : `اعمل النسخ (${picked.size})`}
        </Button>
      </ModalFooter>
    </Modal>
  );
}

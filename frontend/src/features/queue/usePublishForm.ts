import { useEffect, useRef, useState, type FormEvent } from "react";
import { api } from "@/shared/api";
import { parsePublishTags, validateScheduleInput } from "@/shared/lib/publishInput";
import type { BulkJob, PublicYoutubeAccount } from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";
import { singleFlight } from "@/shared/lib/singleFlight";
import { computeNextSmartSlot } from "./scheduleSlot";

interface Options {
  accounts: PublicYoutubeAccount[];
  onNotify: (msg: string) => void;
  onRefresh: () => void;
  /** Called whenever the dialog opens, so the page can clear its own error. */
  onOpen: () => void;
}

/** Form state and submit logic behind the publish dialog. */
export function usePublishForm({ accounts, onNotify, onRefresh, onOpen }: Options) {
  const publishOnceRef = useRef(singleFlight());
  const [publishTarget, setPublishTarget] = useState<BulkJob | null>(null);
  const [accountId, setAccountId] = useState(accounts[0]?.id ?? "");
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [tagsRaw, setTagsRaw] = useState("");
  const [privacyStatus, setPrivacyStatus] = useState<"unlisted" | "private" | "public">("unlisted");
  const [scheduleEnabled, setScheduleEnabled] = useState(false);
  const [scheduleLocal, setScheduleLocal] = useState("");
  const [dailyHour, setDailyHour] = useState("20:00");
  const [thumbFile, setThumbFile] = useState<File | null>(null);
  const [thumbPreview, setThumbPreview] = useState<string | null>(null);
  const [deleteLocal, setDeleteLocal] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [publishError, setPublishError] = useState<string | null>(null);

  useEffect(() => {
    return () => {
      if (thumbPreview) URL.revokeObjectURL(thumbPreview);
    };
  }, [thumbPreview]);

  function openPublish(job: BulkJob) {
    setPublishTarget(job);
    const preferred =
      job.targetAccountId && accounts.some((a) => a.id === job.targetAccountId)
        ? job.targetAccountId
        : accounts[0]?.id ?? "";
    setAccountId(preferred);
    setTitle(job.title);
    setDescription("");
    setTagsRaw("");
    setPrivacyStatus("unlisted");
    setScheduleEnabled(false);
    setScheduleLocal(computeNextSmartSlot(dailyHour));
    setThumbFile(null);
    if (thumbPreview) URL.revokeObjectURL(thumbPreview);
    setThumbPreview(null);
    setDeleteLocal(false);
    setPublishError(null);
    onOpen();
  }

  async function handlePublishSubmit(e: FormEvent) {
    e.preventDefault();
    await publishOnceRef.current(async () => {
      if (!publishTarget || publishing) return;
      const targetAccount = accounts.some((a) => a.id === accountId) ? accountId : accounts[0]?.id;
      if (!targetAccount) {
        setPublishError("اربط قناتك على يوتيوب أولاً من الشريط العلوي.");
        return;
      }
      setPublishing(true);
      setPublishError(null);
      try {
        const sched = validateScheduleInput(
          scheduleEnabled ? "schedule" : "now",
          scheduleLocal,
          privacyStatus,
        );
        if (!sched.ok) {
          setPublishError(sched.error);
          setPublishing(false);
          return;
        }
        const publishAt = sched.publishAtIso ?? null;
        const effectivePrivacy = sched.effectivePrivacy;
        const tags = parsePublishTags(tagsRaw);

        let thumbnailAssetId: string | null = null;
        if (thumbFile) {
          const uploadedThumb = await api.uploadAsset("thumbnail", thumbFile);
          thumbnailAssetId = uploadedThumb.id;
        }

        await api.publishJob(publishTarget.id, {
          accountId: targetAccount,
          title: title.trim() || publishTarget.title,
          description,
          tags,
          privacyStatus: effectivePrivacy,
          publishAt,
          deleteLocalAfterUpload: deleteLocal,
          thumbnailAssetId,
        });
        if (publishAt) {
          localStorage.setItem("clipflow_last_scheduled_ms", String(new Date(publishAt).getTime()));
        }
        setPublishTarget(null);
        onNotify("تم نشر الفيديو على يوتيوب.");
        onRefresh();
      } catch (err) {
        setPublishError(
          localizeError(err instanceof Error ? err.message : "تعذر النشر على يوتيوب").friendly,
        );
      } finally {
        setPublishing(false);
      }
    });
  }

  return {
    publishTarget,
    setPublishTarget,
    accountId,
    setAccountId,
    title,
    setTitle,
    description,
    setDescription,
    tagsRaw,
    setTagsRaw,
    privacyStatus,
    setPrivacyStatus,
    scheduleEnabled,
    setScheduleEnabled,
    scheduleLocal,
    setScheduleLocal,
    dailyHour,
    setDailyHour,
    thumbPreview,
    setThumbFile,
    setThumbPreview,
    deleteLocal,
    setDeleteLocal,
    publishing,
    publishError,
    openPublish,
    handlePublishSubmit,
  };
}

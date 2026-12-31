import { RiCheckboxCircleLine, RiDownloadLine, RiFilmLine, RiScissorsLine } from "@remixicon/react";
import type { ChipColor } from "@/shared/ui/base/badges/chip";
import type { JobStage } from "@/shared/types";

export const STAGE_META: Record<JobStage, { text: string; color: ChipColor }> = {
  queued: { text: "في الطابور", color: "neutral" },
  downloading: { text: "جاري التحميل", color: "cyan" },
  analyzingSilence: { text: "قص السكتات", color: "yellow" },
  rendering: { text: "تجهيز ورندر GPU", color: "purple" },
  ready: { text: "جاهز للنشر", color: "lime" },
  uploading: { text: "جاري الرفع ليوتيوب", color: "blue" },
  uploadUncertain: { text: "نتيجة الرفع غير مؤكدة", color: "yellow" },
  done: { text: "تم النشر", color: "lime" },
  failed: { text: "تعذرت المعالجة", color: "rose" },
  cancelled: { text: "ملغي", color: "neutral" },
};

export const PIPELINE_STEPS: { key: JobStage; label: string; Icon: typeof RiDownloadLine }[] = [
  { key: "downloading", label: "التحميل", Icon: RiDownloadLine },
  { key: "analyzingSilence", label: "قص السكتات", Icon: RiScissorsLine },
  { key: "rendering", label: "القالب والرندر", Icon: RiFilmLine },
  { key: "ready", label: "جاهز للنشر", Icon: RiCheckboxCircleLine },
];

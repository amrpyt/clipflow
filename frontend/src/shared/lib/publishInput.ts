export function parsePublishTags(text: string): string[] {
  return text.split(/[,،\n]/).map((tag) => tag.trim()).filter(Boolean);
}

export function validateScheduleInput(
  scheduleMode: "now" | "schedule",
  scheduledAt: string,
  privacy: "private" | "unlisted" | "public",
  nowMs = Date.now(),
): { ok: true; publishAtIso?: string; effectivePrivacy: "private" | "unlisted" | "public" } | { ok: false; error: string } {
  if (scheduleMode !== "schedule") {
    return { ok: true, publishAtIso: undefined, effectivePrivacy: privacy };
  }
  if (!scheduledAt.trim()) {
    return { ok: false, error: "اختر تاريخ ووقت الجدولة أولاً." };
  }
  const dt = new Date(scheduledAt);
  if (Number.isNaN(dt.getTime()) || dt.getTime() <= nowMs + 60_000) {
    return { ok: false, error: "وقت الجدولة يجب أن يكون في المستقبل (بعد دقيقة على الأقل)." };
  }
  return { ok: true, publishAtIso: dt.toISOString(), effectivePrivacy: "private" };
}

import type { AutoPublishDraft } from "./AutoPublishPanel";
import type { AutomationProfile, HookIntroConfig } from "@/shared/types";

const STORAGE_PREFIX = "clipflow_last_scheduled_ms_";

function storageKeyForChannel(accountId: string): string {
  return `${STORAGE_PREFIX}${accountId.trim() || "default"}`;
}

function readChannelLastScheduledMs(accountId: string): number {
  try {
    const raw = globalThis.localStorage?.getItem(storageKeyForChannel(accountId));
    const parsed = raw ? Number(raw) : 0;
    return Number.isFinite(parsed) && parsed > 0 ? parsed : 0;
  } catch {
    return 0;
  }
}

export function advanceChannelScheduledMs(accountId: string, scheduledMs: number): void {
  if (!Number.isFinite(scheduledMs) || scheduledMs <= 0) return;
  try {
    const prev = readChannelLastScheduledMs(accountId);
    if (scheduledMs > prev) {
      globalThis.localStorage?.setItem(storageKeyForChannel(accountId), String(scheduledMs));
    }
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

export function formatLocalDateTimeInput(dt: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}T${pad(dt.getHours())}:${pad(dt.getMinutes())}`;
}

function parseDailyHour(raw: string): { hour: number; minute: number } {
  const match = raw.trim().match(/^(\d{1,2}):(\d{2})$/);
  if (!match) return { hour: 20, minute: 0 };
  const hour = Math.min(23, Math.max(0, Number(match[1])));
  const minute = Math.min(59, Math.max(0, Number(match[2])));
  return { hour, minute };
}

/**
 * Compute the next editable local datetime string (`YYYY-MM-DDTHH:MM`) for a channel's
 * daily slot schedule, staggered by `indexOffset` days from the latest scheduled clip
 * on THIS channel alone.
 */
export function computeDailySlotForChannel(
  accountId: string,
  dailyHour: string,
  indexOffset: number,
  nowMs = Date.now(),
): string {
  const { hour, minute } = parseDailyHour(dailyHour);
  const lastMs = readChannelLastScheduledMs(accountId);
  const floorMs = Math.max(nowMs + 60_000, lastMs);
  const base = new Date(Math.max(nowMs, lastMs));
  base.setHours(hour, minute, 0, 0);
  while (base.getTime() <= floorMs) {
    base.setDate(base.getDate() + 1);
  }
  const offset = Math.max(0, Math.floor(indexOffset));
  if (offset > 0) {
    base.setDate(base.getDate() + offset);
  }
  return formatLocalDateTimeInput(base);
}

export interface AppliedProfileDraft {
  targetAccountId: string;
  templateId: string;
  templateSource: "manual";
  downloadOnly: false;
  hookIntro: HookIntroConfig;
  autoPublish: AutoPublishDraft;
}

/**
 * Translate a saved `AutomationProfile` into concrete per-clip row defaults.
 * Always sets `templateSource = "manual"` so a neutral profile (`templateId: null`)
 * overrides any legacy `ChannelBinding` instead of silently falling back to it.
 */
export function applyProfileToDraft(
  profile: AutomationProfile,
  indexOffset: number,
  nowMs = Date.now(),
  fallbackAccountId = "",
): AppliedProfileDraft {
  const targetAccountId = profile.accountId ?? "";
  const scheduleChannelKey = targetAccountId || fallbackAccountId;
  const isDailySlot = profile.autoPublish.scheduleMode === "dailySlot";
  return {
    targetAccountId,
    templateId: profile.templateId ?? "",
    templateSource: "manual",
    downloadOnly: false,
    hookIntro: {
      ...profile.hookIntro,
      moments: [],
    },
    autoPublish: {
      enabled: profile.autoPublish.enabled,
      privacyStatus: profile.autoPublish.privacyStatus,
      scheduleEnabled: isDailySlot,
      scheduleLocal: isDailySlot
        ? computeDailySlotForChannel(scheduleChannelKey, profile.autoPublish.dailyHour, indexOffset, nowMs)
        : "",
      description: profile.autoPublish.defaultDescription,
      tagsRaw: profile.autoPublish.defaultTags.join(", "),
      deleteLocalAfterUpload: profile.autoPublish.deleteLocalAfterUpload,
      thumbFile: null,
    },
  };
}

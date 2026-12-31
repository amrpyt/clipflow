import { parseTimeInput, validateClipRange } from "./discoverModel";
import { parsePublishTags, validateScheduleInput } from "@/shared/lib/publishInput";
import {
  fmtClipTime,
  type HookIntroConfig,
  type PublicYoutubeAccount,
  type PublishRequest,
} from "@/shared/types";
import type { ClipRow } from "./clipRow";

export interface ClipDraft {
  url: string;
  localSourcePath?: string | null;
  templateId?: string | null;
  forceNeutral?: boolean;
  downloadOnly?: boolean;
  targetAccountId?: string | null;
  hookIntro?: HookIntroConfig | null;
  autoPublish?: PublishRequest | null;
  title: string;
  startSec: number;
  endSec: number;
  thumbFile?: File | null;
}

/** Check every card and turn it into a clip request, or explain what is wrong. No side effects. */
export function buildClipRequests(
  rows: ClipRow[],
  accounts: PublicYoutubeAccount[],
): { clips: ClipDraft[] } | { error: string } {
  const validClips: ClipDraft[] = [];

  for (let i = 0; i < rows.length; i++) {
    const r = rows[i];
    const isLocal = r.sourceKind === "local";
    const url = isLocal ? "" : r.url.trim();
    const localPath = isLocal ? r.localFilePath.trim() : "";
    if (!url && !localPath) continue;

    const baseTitle =
      r.title.trim() ||
      (isLocal ? r.localFileName.replace(/\.[^.]+$/, "") : r.meta?.title) ||
      `مقطع #${i + 1}`;
    const downloadOnly = !!r.downloadOnly;
    const rowTpl = downloadOnly ? null : r.templateId || null;
    const forceNeutral = downloadOnly || (r.templateSource === "manual" && !r.templateId);
    const rowAcc = r.targetAccountId || null;
    const rowHook = !downloadOnly && r.hookIntro.enabled && r.hookIntro.moments.length > 0 ? r.hookIntro : null;

    let rowAutoPublish: PublishRequest | null = null;
    if (!downloadOnly && r.autoPublish.enabled) {
      const effectiveAcc = r.targetAccountId || accounts[0]?.id || "";
      if (!effectiveAcc) {
        return { error: `في «مقطع #${i + 1}» فعّلت النشر التلقائي بدون ربط قناة يوتيوب. اربط قناتك أولاً.` };
      }
      const sched = validateScheduleInput(
        r.autoPublish.scheduleEnabled ? "schedule" : "now",
        r.autoPublish.scheduleLocal,
        r.autoPublish.privacyStatus,
      );
      if (!sched.ok) {
        return { error: `في «مقطع #${i + 1}» ${sched.error}` };
      }
      rowAutoPublish = {
        accountId: effectiveAcc,
        title: baseTitle,
        description: r.autoPublish.description,
        tags: parsePublishTags(r.autoPublish.tagsRaw),
        privacyStatus: sched.effectivePrivacy,
        publishAt: sched.publishAtIso ?? null,
        deleteLocalAfterUpload: r.autoPublish.deleteLocalAfterUpload,
        thumbnailAssetId: null,
      };
    }

    if (r.mode === "full") {
      validClips.push({
        url,
        localSourcePath: localPath || null,
        templateId: rowTpl,
        forceNeutral,
        downloadOnly,
        targetAccountId: rowAcc,
        hookIntro: rowHook,
        autoPublish: rowAutoPublish,
        title: baseTitle,
        startSec: 0,
        endSec: 0,
        thumbFile: rowAutoPublish ? r.autoPublish.thumbFile : null,
      });
    } else {
      const s = parseTimeInput(r.fromText);
      const e = parseTimeInput(r.toText);
      if (s === null && e === null) {
        return { error: 
          `في «مقطع #${i + 1}» اخترت «جزء محدد» بدون كتابة التوقيت. أدخل البداية والنهاية أو اختر «الفيديو كامل».`,
         };
      } else if (
        s === null ||
        e === null ||
        !validateClipRange(s, e, isLocal ? r.localDurationSec : r.meta?.durationSec || null)
      ) {
        return { error: 
          `راجع التوقيت في «مقطع #${i + 1}» — اكتب البداية والنهاية بشكل صحيح (مثال: 01:00 إلى 05:30).`,
         };
      } else {
        const clipTitle =
          r.title.trim() || `${baseTitle.slice(0, 45)} (${fmtClipTime(s)} - ${fmtClipTime(e)})`;
        if (rowAutoPublish) rowAutoPublish.title = clipTitle;
        validClips.push({
          url,
          localSourcePath: localPath || null,
          templateId: rowTpl,
          forceNeutral,
          downloadOnly,
          targetAccountId: rowAcc,
          hookIntro: rowHook,
          autoPublish: rowAutoPublish,
          title: clipTitle,
          startSec: s,
          endSec: e,
          thumbFile: rowAutoPublish ? r.autoPublish.thumbFile : null,
        });
      }
    }
  }

  if (validClips.length === 0) {
    return { error: "أضف رابط فيديو أو اختر ملفاً من جهازك للبدء." };
  }

  return { clips: validClips };
}

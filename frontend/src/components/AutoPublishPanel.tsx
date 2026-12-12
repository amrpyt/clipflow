import React from "react";
import { CalendarClock, ImagePlus, Rocket, Youtube } from "lucide-react";
import type { PublicYoutubeAccount } from "@/types";

export interface AutoPublishDraft {
  enabled: boolean;
  privacyStatus: "unlisted" | "private" | "public";
  scheduleEnabled: boolean;
  scheduleLocal: string;
  description: string;
  tagsRaw: string;
  deleteLocalAfterUpload: boolean;
  thumbFile: File | null;
}

export function createDefaultAutoPublish(): AutoPublishDraft {
  return {
    enabled: false,
    privacyStatus: "unlisted",
    scheduleEnabled: false,
    scheduleLocal: "",
    description: "",
    tagsRaw: "",
    deleteLocalAfterUpload: true,
    thumbFile: null,
  };
}

interface Props {
  draft: AutoPublishDraft;
  accounts: PublicYoutubeAccount[];
  selectedAccountId: string;
  onSelectAccount: (accountId: string) => void;
  onConnectYoutube: () => void;
  onChange: (next: AutoPublishDraft) => void;
}

/**
 * Progressive-disclosure per-video Auto-Publish toggle & settings panel.
 */
export const AutoPublishPanel: React.FC<Props> = ({
  draft,
  accounts,
  selectedAccountId,
  onSelectAccount,
  onConnectYoutube,
  onChange,
}) => {
  const effectiveAccId = selectedAccountId || accounts[0]?.id || "";
  const activeChannelName = accounts.find((a) => a.id === effectiveAccId)?.channelTitle;

  return (
    <div className="rounded-2xl border border-border-button-default bg-emerald-50/40 p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label className="inline-flex cursor-pointer items-center gap-2 text-xs font-bold text-text-primary">
          <input
            type="checkbox"
            data-testid="auto-publish-toggle"
            checked={draft.enabled}
            onChange={(e) => onChange({ ...draft, enabled: e.target.checked })}
            className="h-4 w-4 accent-emerald-600"
          />
          <Rocket className="h-3.5 w-3.5 text-emerald-600" />
          <span>النشر التلقائي على يوتيوب فور الانتهاء</span>
          {draft.enabled && activeChannelName && (
            <span className="rounded-full bg-emerald-100 px-2 py-0.5 text-[10px] font-bold text-emerald-800">
              {activeChannelName}
            </span>
          )}
        </label>
        <span className="text-[11px] text-text-tertiary">
          يرفع تلقائياً بمجرد انتهاء الرندر (والملف محفوظ لو فشل الرفع)
        </span>
      </div>

      {draft.enabled && (
        <div className="mt-3 space-y-2.5 border-t border-emerald-200/70 pt-3 text-xs">
          {accounts.length === 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-200 bg-amber-50 p-3">
              <span className="font-semibold text-amber-900">
                اربط قناتك على يوتيوب أولاً لتفعيل النشر التلقائي:
              </span>
              <button
                type="button"
                onClick={onConnectYoutube}
                className="inline-flex items-center gap-1.5 rounded-xl bg-red-600 px-3 py-1.5 text-xs font-bold text-white hover:bg-red-700"
              >
                <Youtube className="h-3.5 w-3.5" />
                ربط قناة يوتيوب
              </button>
            </div>
          ) : (
            <>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
                  القناة
                  <select
                    data-testid="auto-publish-channel"
                    value={effectiveAccId}
                    onChange={(e) => onSelectAccount(e.target.value)}
                    className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
                  >
                    {accounts.map((a) => (
                      <option key={a.id} value={a.id}>
                        {a.channelTitle}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
                  الخصوصية
                  <select
                    data-testid="auto-publish-privacy"
                    disabled={draft.scheduleEnabled}
                    value={draft.privacyStatus}
                    onChange={(e) =>
                      onChange({
                        ...draft,
                        privacyStatus: e.target.value as "unlisted" | "private" | "public",
                      })
                    }
                    className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary disabled:opacity-50"
                  >
                    <option value="unlisted">غير مدرج (Unlisted)</option>
                    <option value="private">خاص (Private)</option>
                    <option value="public">عام (Public)</option>
                  </select>
                </label>

                <label className="flex cursor-pointer items-center gap-2 self-end rounded-xl border border-border-button-default bg-background-primary-default px-3 py-1.5 text-xs font-semibold text-text-primary">
                  <input
                    type="checkbox"
                    checked={draft.scheduleEnabled}
                    onChange={(e) => onChange({ ...draft, scheduleEnabled: e.target.checked })}
                    className="h-3.5 w-3.5 accent-accent-600"
                  />
                  <CalendarClock className="h-3.5 w-3.5 text-accent-600" />
                  جدولة وقت النشر
                </label>
              </div>

              {draft.scheduleEnabled && (
                <input
                  type="datetime-local"
                  value={draft.scheduleLocal}
                  onChange={(e) => onChange({ ...draft, scheduleLocal: e.target.value })}
                  className="w-full rounded-xl border border-accent-200 bg-background-primary-default px-3 py-1.5 text-xs text-text-primary"
                />
              )}

              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <input
                  type="text"
                  value={draft.description}
                  onChange={(e) => onChange({ ...draft, description: e.target.value })}
                  placeholder="الوصف (اختياري)"
                  className="rounded-xl border border-border-button-default bg-background-primary-default px-3 py-1.5 text-xs text-text-primary"
                />
                <input
                  type="text"
                  value={draft.tagsRaw}
                  onChange={(e) => onChange({ ...draft, tagsRaw: e.target.value })}
                  placeholder="التاجز مفصولة بفواصل (اختياري)"
                  className="rounded-xl border border-border-button-default bg-background-primary-default px-3 py-1.5 text-xs text-text-primary"
                />
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2">
                <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border-button-default bg-background-primary-default px-3 py-1.5 text-[11px] font-semibold text-text-secondary hover:bg-background-secondary-default">
                  <ImagePlus className="h-3.5 w-3.5 text-accent-600" />
                  <span>{draft.thumbFile ? `صورة: ${draft.thumbFile.name}` : "صورة مصغرة (اختياري)"}</span>
                  <input
                    type="file"
                    accept="image/png,image/jpeg,image/webp"
                    className="hidden"
                    onChange={(e) => {
                      const f = e.target.files?.[0] ?? null;
                      e.target.value = "";
                      onChange({ ...draft, thumbFile: f });
                    }}
                  />
                </label>

                <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11px] text-text-secondary">
                  <input
                    type="checkbox"
                    checked={draft.deleteLocalAfterUpload}
                    onChange={(e) => onChange({ ...draft, deleteLocalAfterUpload: e.target.checked })}
                    className="h-3.5 w-3.5 accent-emerald-600"
                  />
                  مسح الفيديو من الجهاز تلقائياً بعد اكتمال الرفع
                </label>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
};

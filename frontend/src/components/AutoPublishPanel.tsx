import React from "react";
import {
  RiCalendarScheduleLine,
  RiImageAddLine,
  RiRocketLine,
  RiYoutubeLine,
} from "@remixicon/react";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import { Input } from "@/components/base/input/input";
import { Switch } from "@/components/base/switch/switch";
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

const SELECT_CLS =
  "h-9 w-full rounded-lg border border-border-button-default bg-background-primary-default px-2.5 text-body-2-medium text-text-primary outline-none transition-colors focus:border-accent-500 focus:ring-2 focus:ring-border-focus-ring disabled:opacity-50";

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
    <div className="rounded-2xl border border-border-button-default bg-background-secondary-default p-3.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label className="inline-flex cursor-pointer items-center gap-2 text-body-2-semibold text-text-primary">
          <input
            type="checkbox"
            data-testid="auto-publish-toggle"
            checked={draft.enabled}
            onChange={(e) => onChange({ ...draft, enabled: e.target.checked })}
            className="size-4 accent-accent-600"
          />
          <RiRocketLine className="size-4 text-status-lime-text" aria-hidden />
          <span>النشر التلقائي على يوتيوب فور الانتهاء</span>
          {draft.enabled && activeChannelName && (
            <Chip variant="caption" color="lime">
              {activeChannelName}
            </Chip>
          )}
        </label>
        <span className="text-caption-1-regular text-text-tertiary">
          يرفع تلقائياً بعد الرندر مع حفظ النسخة محلياً عند تعذر الرفع
        </span>
      </div>

      {draft.enabled && (
        <div className="mt-3 space-y-3 border-t border-separator-border pt-3">
          {accounts.length === 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border-button-default bg-status-yellow-background p-3">
              <span className="text-body-2-medium text-status-yellow-text">
                اربط قناتك على يوتيوب أولاً لتفعيل النشر التلقائي.
              </span>
              <Button
                type="button"
                variant="primary"
                size="small"
                leadingIcon={RiYoutubeLine}
                onClick={onConnectYoutube}
              >
                ربط قناة يوتيوب
              </Button>
            </div>
          ) : (
            <>
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                <label className="space-y-1 text-caption-1-semibold text-text-secondary">
                  <span>القناة</span>
                  <select
                    data-testid="auto-publish-channel"
                    value={effectiveAccId}
                    onChange={(e) => onSelectAccount(e.target.value)}
                    className={SELECT_CLS}
                  >
                    {accounts.map((a) => (
                      <option key={a.id} value={a.id}>
                        {a.channelTitle}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="space-y-1 text-caption-1-semibold text-text-secondary">
                  <span>الخصوصية</span>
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
                    className={SELECT_CLS}
                  >
                    <option value="unlisted">غير مدرج (Unlisted)</option>
                    <option value="private">خاص (Private)</option>
                    <option value="public">علني (Public)</option>
                  </select>
                </label>

                <div className="flex items-end">
                  <div className="flex h-9 w-full items-center justify-between rounded-lg border border-border-button-default bg-background-primary-default px-3">
                    <Switch
                      size="sm"
                      isSelected={draft.scheduleEnabled}
                      onChange={(scheduleEnabled) => onChange({ ...draft, scheduleEnabled })}
                    >
                      <span className="inline-flex items-center gap-1 text-caption-1-semibold text-text-primary">
                        <RiCalendarScheduleLine className="size-3.5 text-accent-600" aria-hidden />
                        جدولة وقت النشر
                      </span>
                    </Switch>
                  </div>
                </div>
              </div>

              {draft.scheduleEnabled && (
                <input
                  type="datetime-local"
                  dir="ltr"
                  aria-label="تاريخ ووقت النشر المجدول"
                  value={draft.scheduleLocal}
                  onChange={(e) => onChange({ ...draft, scheduleLocal: e.target.value })}
                  className={`${SELECT_CLS} font-mono tabular-nums`}
                />
              )}

              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                <Input
                  size="small"
                  value={draft.description}
                  onChange={(val) => onChange({ ...draft, description: val })}
                  placeholder="الوصف (اختياري)"
                />
                <Input
                  size="small"
                  value={draft.tagsRaw}
                  onChange={(val) => onChange({ ...draft, tagsRaw: val })}
                  placeholder="التاجز مفصولة بفواصل (اختياري)"
                />
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2.5">
                <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-button-default bg-background-primary-default px-3 text-caption-1-semibold text-text-secondary transition-colors hover:bg-background-primary-hover hover:text-text-primary">
                  <RiImageAddLine className="size-4 text-accent-600" aria-hidden />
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

                <Switch
                  size="sm"
                  isSelected={draft.deleteLocalAfterUpload}
                  onChange={(deleteLocalAfterUpload) =>
                    onChange({ ...draft, deleteLocalAfterUpload })
                  }
                >
                  <span className="text-caption-1-medium text-text-secondary">
                    حذف الملف المحلي بعد نجاح النشر
                  </span>
                </Switch>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
};

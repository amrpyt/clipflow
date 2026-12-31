import React from "react";
import {
  RiCalendarScheduleLine,
  RiImageAddLine,
  RiRocketLine,
  RiYoutubeLine,
} from "@remixicon/react";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { Switch } from "@/shared/ui/base/switch/switch";
import { SwitchCard } from "@/shared/ui/base/switch/switch-card";
import type { PublicYoutubeAccount } from "@/shared/types";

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
    deleteLocalAfterUpload: false,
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
 * Progressive-disclosure per-video Auto-Publish panel using BoardUI SwitchCard & FormSelect.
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
    <div className="space-y-3">
      <SwitchCard
        icon={RiRocketLine}
        size="sm"
        data-testid="auto-publish-toggle"
        isSelected={draft.enabled}
        onChange={(enabled) => onChange({ ...draft, enabled })}
        title={
          <span className="inline-flex flex-wrap items-center gap-2">
            <span>النشر التلقائي على يوتيوب فور الانتهاء</span>
            {draft.enabled && activeChannelName && (
              <Chip variant="caption" color="lime">
                {activeChannelName}
              </Chip>
            )}
          </span>
        }
        description="يرفع تلقائياً بعد الرندر مع حفظ النسخة محلياً عند تعذر الرفع."
      />

      {draft.enabled && (
        <div className="space-y-3.5 rounded-2xl border border-border-button-default bg-background-secondary-default p-4">
          {accounts.length === 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-separator-border bg-status-yellow-background p-3.5">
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
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <FormSelect
                  label="القناة"
                  data-testid="auto-publish-channel"
                  value={effectiveAccId}
                  onChange={onSelectAccount}
                  options={accounts.map((a) => ({ value: a.id, label: a.channelTitle }))}
                />

                <FormSelect
                  label="الخصوصية"
                  data-testid="auto-publish-privacy"
                  disabled={draft.scheduleEnabled}
                  value={draft.privacyStatus}
                  onChange={(val) =>
                    onChange({
                      ...draft,
                      privacyStatus: val as "unlisted" | "private" | "public",
                    })
                  }
                  options={[
                    { value: "unlisted", label: "غير مدرج (بالرابط بس)" },
                    { value: "private", label: "خاص (Private)" },
                    { value: "public", label: "علني (Public)" },
                  ]}
                />

                <div className="flex items-end">
                  <div className="flex h-9 w-full items-center justify-between rounded-2lg border border-border-button-default bg-background-primary-default px-3">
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
                <Input
                  label="موعد النشر المجدول"
                  type="datetime-local"
                  inputDir="ltr"
                  value={draft.scheduleLocal}
                  onChange={(scheduleLocal) => onChange({ ...draft, scheduleLocal })}
                  inputClassName="font-mono tabular-nums"
                />
              )}

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Input
                  size="small"
                  value={draft.description}
                  onChange={(description) => onChange({ ...draft, description })}
                  placeholder="الوصف (اختياري)"
                />
                <Input
                  size="small"
                  value={draft.tagsRaw}
                  onChange={(tagsRaw) => onChange({ ...draft, tagsRaw })}
                  placeholder="التاجز مفصولة بفواصل (اختياري)"
                />
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2.5">
                <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-button-default bg-background-primary-default px-3 text-caption-1-semibold text-text-primary transition-colors hover:bg-background-primary-hover">
                  <RiImageAddLine className="size-4 text-accent-600" aria-hidden />
                  <span>
                    {draft.thumbFile ? `صورة: ${draft.thumbFile.name}` : "صورة مصغرة (اختياري)"}
                  </span>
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

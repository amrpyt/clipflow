import {
  RiCalendarScheduleLine,
  RiImageAddLine,
  RiUploadCloud2Line,
  RiYoutubeLine,
} from "@remixicon/react";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/shared/ui/base/modal/modal";
import { Notification } from "@/shared/ui/base/notification/notification";
import { Switch } from "@/shared/ui/base/switch/switch";
import { Textarea } from "@/shared/ui/base/textarea/textarea";
import type { PublicYoutubeAccount } from "@/shared/types";
import { computeNextSmartSlot } from "./scheduleSlot";
import type { usePublishForm } from "./usePublishForm";

interface Props {
  form: ReturnType<typeof usePublishForm>;
  accounts: PublicYoutubeAccount[];
  onConnectYoutube: () => void;
}

export function PublishDialog({ form, accounts, onConnectYoutube }: Props) {
  const {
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
    handlePublishSubmit,
  } = form;

  return (
    <Modal
      isOpen={Boolean(publishTarget)}
      onOpenChange={(next) => {
        if (!next && !publishing) setPublishTarget(null);
      }}
      size="md"
      aria-label="النشر على قناتك"
    >
      <ModalHeader
        title="النشر على قناتك"
        description="اختر القناة والخصوصية والوصف قبل رفع الفيديو على يوتيوب."
      />
      <ModalBody className="space-y-4">
        {accounts.length === 0 ? (
          <div className="space-y-3 rounded-2xl border border-separator-border bg-background-secondary-default p-5 text-center">
            <p className="text-body-2-medium text-text-secondary">
              اربط قناتك على يوتيوب أولاً بخطوة واحدة:
            </p>
            <Button
              type="button"
              variant="primary"
              size="medium"
              leadingIcon={RiYoutubeLine}
              onClick={onConnectYoutube}
            >
              تسجيل الدخول بحساب جوجل
            </Button>
          </div>
        ) : (
          <form id="publish-video-form" onSubmit={handlePublishSubmit} className="space-y-3.5">
            {accounts.length > 1 && (
              <FormSelect
                label="القناة"
                size="sm"
                value={accountId || accounts[0].id}
                onChange={setAccountId}
                options={accounts.map((a) => ({ value: a.id, label: a.channelTitle }))}
              />
            )}

            <Input
              label="عنوان الفيديو"
              isRequired
              maxLength={100}
              value={title}
              onChange={(val) => setTitle(val)}
              placeholder="عنوان الفيديو (بحد أقصى 100 حرف)"
              hint={`${title.length} / 100`}
            />

            <Textarea
              label="الوصف (اختياري)"
              rows={3}
              resize="none"
              value={description}
              onChange={(val) => setDescription(val)}
              placeholder="أدخل وصف الفيديو هنا"
            />

            <Input
              label="الوسوم (اختياري)"
              value={tagsRaw}
              onChange={(val) => setTagsRaw(val)}
              placeholder="التاجز مفصولة بفواصل (اختياري)"
            />

            <div className="flex items-center gap-3 rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-3">
              {thumbPreview ? (
                <img
                  src={thumbPreview}
                  alt="الصورة المصغرة"
                  className="h-12 w-20 rounded-lg border border-separator-border object-cover"
                />
              ) : (
                <div className="flex h-12 w-20 items-center justify-center rounded-lg bg-background-tertiary-default text-text-tertiary">
                  <RiImageAddLine className="size-5" aria-hidden />
                </div>
              )}
              <div className="min-w-0 flex-1">
                <p className="text-body-2-medium text-text-primary">الصورة المصغرة (اختياري)</p>
                <p className="text-caption-1-regular text-text-tertiary">
                  تُرفع تلقائياً مع الفيديو على يوتيوب
                </p>
              </div>
              <label className="inline-flex h-8 cursor-pointer items-center rounded-lg border border-border-button-default bg-background-primary-default px-3 text-caption-1-semibold text-text-primary hover:bg-background-primary-hover">
                اختيار صورة
                <input
                  type="file"
                  accept="image/png,image/jpeg,image/webp"
                  className="hidden"
                  onChange={(e) => {
                    const f = e.target.files?.[0] ?? null;
                    setThumbFile(f);
                    if (thumbPreview) URL.revokeObjectURL(thumbPreview);
                    setThumbPreview(f ? URL.createObjectURL(f) : null);
                  }}
                />
              </label>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <FormSelect
                label="الخصوصية"
                size="sm"
                value={privacyStatus}
                disabled={scheduleEnabled}
                onChange={(val) => setPrivacyStatus(val as "unlisted" | "private" | "public")}
                options={[
                  { value: "unlisted", label: "غير مدرج (بالرابط بس)" },
                  { value: "private", label: "خاص (Private)" },
                  { value: "public", label: "علني (Public)" },
                ]}
              />

              <div className="flex items-end">
                <div className="flex h-9 w-full items-center rounded-lg border border-border-button-default bg-background-secondary-default px-3">
                  <Switch
                    size="sm"
                    isSelected={scheduleEnabled}
                    onChange={(checked) => {
                      setScheduleEnabled(checked);
                      if (checked && !scheduleLocal) {
                        setScheduleLocal(computeNextSmartSlot(dailyHour));
                      }
                    }}
                  >
                    <span className="text-caption-1-semibold text-text-primary">
                      جدولة ذكية يومياً
                    </span>
                  </Switch>
                </div>
              </div>
            </div>

            {scheduleEnabled && (
              <div className="space-y-2.5 rounded-xl border border-border-button-default bg-background-secondary-default p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 text-caption-1-semibold text-text-primary">
                    <RiCalendarScheduleLine className="size-4 text-accent-600" aria-hidden />
                    ساعة النشر اليومية
                  </span>
                  <div className="flex items-center gap-1.5">
                    <input
                      type="time"
                      dir="ltr"
                      value={dailyHour}
                      onChange={(e) => {
                        setDailyHour(e.target.value);
                        setScheduleLocal(computeNextSmartSlot(e.target.value));
                      }}
                      className="h-8 rounded-lg border border-border-button-default bg-background-primary-default px-2 font-mono text-caption-1-semibold text-text-primary tabular-nums"
                    />
                    <Button
                      type="button"
                      variant="secondary"
                      size="xs"
                      onClick={() => setScheduleLocal(computeNextSmartSlot(dailyHour))}
                    >
                      أقرب يوم متاح
                    </Button>
                  </div>
                </div>
                <Input
                  aria-label="موعد النشر المجدول"
                  type="datetime-local"
                  dir="ltr"
                  size="small"
                  isRequired
                  value={scheduleLocal}
                  onChange={setScheduleLocal}
                  inputClassName="font-mono tabular-nums"
                />
              </div>
            )}

            <Switch size="sm" isSelected={deleteLocal} onChange={setDeleteLocal}>
              <span className="text-caption-1-medium text-text-secondary">
                حذف الفيديو من الجهاز تلقائياً بعد اكتمال الرفع
              </span>
            </Switch>

            {publishError && <Notification status="error" title={publishError} dismissible={false} />}
          </form>
        )}
      </ModalBody>
      {accounts.length > 0 && (
        <ModalFooter>
          <Button
            type="button"
            variant="secondary"
            disabled={publishing}
            onClick={() => setPublishTarget(null)}
          >
            إلغاء
          </Button>
          <Button
            type="submit"
            form="publish-video-form"
            variant="primary"
            leadingIcon={RiUploadCloud2Line}
            disabled={publishing}
          >
            {publishing ? "جاري الرفع…" : "رفع الآن"}
          </Button>
        </ModalFooter>
      )}
    </Modal>

  );
}

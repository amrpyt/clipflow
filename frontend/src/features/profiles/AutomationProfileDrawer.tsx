import React, { useEffect, useRef, useState } from "react";
import {
  RiAddLine,
  RiCheckLine,
  RiDeleteBinLine,
  RiRocketLine,
  RiSparkling2Line,
  RiStarFill,
} from "@remixicon/react";
import { SILENCE_PRESET_CONFIGS } from "@/shared/lib/silencePresets";
import { api } from "@/shared/api";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Checkbox } from "@/shared/ui/base/checkbox/checkbox";
import { Divider } from "@/shared/ui/base/divider/divider";
import {
  Drawer,
  DrawerBody,
  DrawerFooter,
  DrawerHeader,
} from "@/shared/ui/base/drawer/drawer";
import { Input } from "@/shared/ui/base/input/input";
import { Notification } from "@/shared/ui/base/notification/notification";
import { Switch } from "@/shared/ui/base/switch/switch";
import { SwitchCard } from "@/shared/ui/base/switch/switch-card";
import { Textarea } from "@/shared/ui/base/textarea/textarea";
import { SILENCE_PRESET_OPTIONS } from "@/shared/lib/silencePresets";
import { parsePublishTags } from "@/shared/lib/publishInput";
import type {
  AutomationProfile,
  CompositionDocument,
  HookTransition,
  PublicYoutubeAccount,
  QualityPreset,
  ScheduleMode,
  SilencePresetKind,
} from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import { localizeError } from "@/shared/lib/errorLocalization";

interface Props {
  open: boolean;
  profiles: AutomationProfile[];
  compositions: CompositionDocument[];
  accounts: PublicYoutubeAccount[];
  initialEditId?: string | null;
  onClose: () => void;
  onProfilesChanged: (next: AutomationProfile[]) => void;
  onApplyProfile: (profile: AutomationProfile) => void;
  onNotify: (msg: string, tone?: "success" | "error") => void;
}

function makeBlankProfile(
  accounts: PublicYoutubeAccount[],
  compositions: CompositionDocument[],
  makeDefault: boolean,
): AutomationProfile {
  return {
    id: "",
    name: "",
    isDefault: makeDefault,
    accountId: accounts[0]?.id ?? null,
    templateId: compositions[0]?.templateId ?? null,
    quality: "mp41080",
    silencePreset: "auto",
    hookIntro: {
      enabled: false,
      badgeText: "تشاهدون في هذه الحلقة",
      badgePosition: "topRight",
      visualFilter: "cinematicContrast",
      transition: "whiteFlash",
      moments: [],
      silence: { ...SILENCE_PRESET_CONFIGS.off },
    },
    autoPublish: {
      enabled: false,
      privacyStatus: "unlisted",
      scheduleMode: "now",
      dailyHour: "20:00",
      defaultDescription: "",
      defaultTags: [],
      deleteLocalAfterUpload: false,
    },
    updatedAt: "",
  };
}

export const AutomationProfileDrawer: React.FC<Props> = ({
  open,
  profiles,
  compositions,
  accounts,
  initialEditId = null,
  onClose,
  onProfilesChanged,
  onApplyProfile,
  onNotify,
}) => {
  const [draft, setDraft] = useState<AutomationProfile>(() =>
    makeBlankProfile(accounts, compositions, profiles.length === 0),
  );
  const [tagsText, setTagsText] = useState("");
  const [saving, setSaving] = useState(false);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);

  const wasOpenRef = useRef(false);
  const lastEditIdRef = useRef<string | null>(null);

  useEffect(() => {
    if (!open) {
      wasOpenRef.current = false;
      return;
    }
    const justOpened = !wasOpenRef.current;
    const editTargetChanged = lastEditIdRef.current !== initialEditId;
    wasOpenRef.current = open;
    lastEditIdRef.current = initialEditId;
    if (!justOpened && !editTargetChanged) return;
    setFormError(null);
    if (initialEditId) {
      const found = profiles.find((p) => p.id === initialEditId);
      if (found) {
        setDraft(found);
        setTagsText(found.autoPublish.defaultTags.join(", "));
        return;
      }
    }
    const blank = makeBlankProfile(accounts, compositions, profiles.length === 0);
    setDraft(blank);
    setTagsText("");
  }, [open, initialEditId, profiles, accounts, compositions]);

  useEffect(() => {
    if (!open) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  function startEdit(p: AutomationProfile) {
    setFormError(null);
    setDraft(p);
    setTagsText(p.autoPublish.defaultTags.join(", "));
  }

  function startNew() {
    setFormError(null);
    setDraft(makeBlankProfile(accounts, compositions, profiles.length === 0));
    setTagsText("");
  }

  async function handleSave(e: React.FormEvent) {
    e.preventDefault();
    const trimmedName = draft.name.trim();
    if (!trimmedName) {
      setFormError("أدخل اسماً للبروفايل مثل «مناظرات 16:9» أو «شورتس يومي».");
      return;
    }
    setSaving(true);
    setFormError(null);
    try {
      const payload: AutomationProfile = {
        ...draft,
        name: trimmedName,
        autoPublish: {
          ...draft.autoPublish,
          defaultTags: parsePublishTags(tagsText),
        },
      };
      const saved = await api.saveProfile(payload);
      const fresh = await api.listProfiles();
      onProfilesChanged(fresh);
      setDraft(saved);
      setTagsText(saved.autoPublish.defaultTags.join(", "));
      onNotify(`تم حفظ بروفايل «${saved.name}».`);
    } catch (err) {
      setFormError(localizeError(err instanceof Error ? err.message : "تعذر حفظ البروفايل.").friendly);
    } finally {
      setSaving(false);
    }
  }

  async function handleDelete(p: AutomationProfile) {
    setDeletingId(p.id);
    try {
      await api.deleteProfile(p.id);
      const fresh = await api.listProfiles();
      onProfilesChanged(fresh);
      if (draft.id === p.id) startNew();
      onNotify(`تم حذف بروفايل «${p.name}».`);
    } catch (err) {
      onNotify(localizeError(err instanceof Error ? err.message : "تعذر حذف البروفايل.").friendly, "error");
    } finally {
      setDeletingId(null);
    }
  }

  return (
    <Drawer
      isOpen={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
      placement="end"
      size="lg"
      aria-label="بروفايلات الأوتوميشن"
      className="overscroll-contain"
    >
      <DrawerHeader
        title="بروفايلات الأوتوميشن"
        description="احفظ القناة والقالب وقص السكتات والهوك والنشر التلقائي في بروفايل واحد وطبّقه بضغطة."
      />
      <DrawerBody className="space-y-5 overscroll-contain">
        <div data-testid="automation-profile-drawer" className="space-y-5">
          {/* Saved Profiles List */}
          <section className="space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <h3 className="text-body-2-semibold text-text-primary">البروفايلات المحفوظة</h3>
                <Chip variant="caption" color="neutral" className="tabular-nums">
                  {profiles.length}
                </Chip>
              </div>
              <Button
                type="button"
                variant="secondary"
                size="xs"
                leadingIcon={RiAddLine}
                data-testid="profile-drawer-new-btn"
                onClick={startNew}
              >
                بروفايل جديد
              </Button>
            </div>

            {profiles.length === 0 ? (
              <div className="rounded-2xl border border-dashed border-border-button-default bg-background-secondary-default p-4 text-center text-body-2-regular text-text-tertiary">
                لا توجد بروفايلات محفوظة بعد. أنشئ أول بروفايل في النموذج أدناه لتطبيقه على دفعاتك القادمة.
              </div>
            ) : (
              <div className="space-y-2">
                {profiles.map((p) => {
                  const selected = draft.id === p.id;
                  const channelTitle = accounts.find((a) => a.id === p.accountId)?.channelTitle;
                  const tplName = compositions.find((c) => c.templateId === p.templateId)?.name;
                  return (
                    <div
                      key={p.id}
                      data-testid={`saved-profile-item-${p.id}`}
                      className={cx(
                        "flex flex-wrap items-center justify-between gap-2 rounded-2xl border px-3.5 py-2.5 transition-colors",
                        selected
                          ? "border-accent-500 bg-background-secondary-default"
                          : "border-border-button-default bg-background-primary-default hover:bg-background-secondary-default",
                      )}
                    >
                      <button
                        type="button"
                        onClick={() => startEdit(p)}
                        className="min-w-0 flex-1 cursor-pointer text-start outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
                      >
                        <div className="flex items-center gap-1.5">
                          {p.isDefault && (
                            <RiStarFill className="size-3.5 shrink-0 text-status-yellow-text" aria-hidden />
                          )}
                          <span className="truncate text-body-2-semibold text-text-primary">{p.name}</span>
                        </div>
                        <p className="mt-0.5 truncate text-caption-1-regular text-text-tertiary">
                          {channelTitle || "بدون قناة"} · {tplName || "قص فقط"} ·{" "}
                          {p.autoPublish.enabled
                            ? p.autoPublish.scheduleMode === "dailySlot"
                              ? `نشر يومي ${p.autoPublish.dailyHour}`
                              : "نشر فوري"
                            : "نشر يدوي"}
                        </p>
                      </button>
                      <div className="flex shrink-0 items-center gap-1.5">
                        <Button
                          type="button"
                          variant="secondary"
                          size="xs"
                          onClick={() => {
                            onApplyProfile(p);
                            onClose();
                          }}
                        >
                          تطبيق
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="xs"
                          iconOnly
                          leadingIcon={RiDeleteBinLine}
                          aria-label={`حذف بروفايل ${p.name}`}
                          disabled={deletingId === p.id}
                          onClick={() => handleDelete(p)}
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>

          <Divider />

          {/* Editor Form — 100% BoardUI primitives */}
          <form id="automation-profile-form" onSubmit={handleSave} className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="text-body-medium text-text-primary">
                {draft.id ? `تعديل «${draft.name || "البروفايل"}»` : "إنشاء بروفايل جديد"}
              </h3>
              <Checkbox
                size="sm"
                data-testid="profile-default-checkbox"
                isSelected={draft.isDefault}
                onChange={(isDefault) => setDraft((d) => ({ ...d, isDefault }))}
              >
                تعيين كبروفايل افتراضي
              </Checkbox>
            </div>

            {formError && <Notification status="error" title={formError} dismissible={false} />}

            <Input
              label="اسم البروفايل"
              placeholder="مثال: مناظرات 16:9 — نشر يومي 20:00"
              value={draft.name}
              onChange={(val) => setDraft((d) => ({ ...d, name: val }))}
              data-testid="profile-name-input"
            />

            <div className="grid gap-3 sm:grid-cols-2">
              <FormSelect
                label="قناة النشر"
                data-testid="profile-channel-select"
                value={draft.accountId ?? ""}
                onChange={(val) => setDraft((d) => ({ ...d, accountId: val || null }))}
                options={[
                  { value: "", label: "بدون تحديد مسبق" },
                  ...accounts.map((acc) => ({ value: acc.id, label: acc.channelTitle })),
                ]}
              />

              <FormSelect
                label="قالب الفيديو"
                data-testid="profile-template-select"
                value={draft.templateId ?? ""}
                onChange={(val) => setDraft((d) => ({ ...d, templateId: val || null }))}
                options={[
                  { value: "", label: "بدون قالب (قص نظيف فقط)" },
                  ...compositions.map((c) => ({ value: c.templateId, label: c.name })),
                ]}
              />
            </div>

            <div className="grid gap-3 sm:grid-cols-2">
              <FormSelect
                label="الجودة"
                data-testid="profile-quality-select"
                value={draft.quality}
                onChange={(val) => setDraft((d) => ({ ...d, quality: val as QualityPreset }))}
                options={[
                  { value: "mp41080", label: "عالية 1080p" },
                  { value: "mp4720", label: "متوسطة 720p" },
                  { value: "mp4480", label: "خفيفة 480p" },
                ]}
              />

              <FormSelect
                label="قص السكتات"
                data-testid="profile-silence-select"
                value={draft.silencePreset}
                onChange={(val) =>
                  setDraft((d) => ({ ...d, silencePreset: val as SilencePresetKind }))
                }
                options={SILENCE_PRESET_OPTIONS.map((opt) => ({
                  value: opt.id,
                  label: opt.label,
                }))}
              />
            </div>

            {/* Hook Intro defaults — BoardUI SwitchCard */}
            <div className="space-y-3">
              <SwitchCard
                icon={RiSparkling2Line}
                size="sm"
                title="تفعيل انترو الهوك افتراضياً"
                description="يضيف شارة وحركة انتقال لأقوى لقطات المقطع."
                isSelected={draft.hookIntro.enabled}
                onChange={(enabled) =>
                  setDraft((d) => ({ ...d, hookIntro: { ...d.hookIntro, enabled } }))
                }
              />

              {draft.hookIntro.enabled && (
                <div className="grid gap-3 rounded-xl border border-separator-border bg-background-secondary-default p-3.5 sm:grid-cols-2">
                  <Input
                    label="نص شارة الهوك"
                    placeholder="تشاهدون في هذه الحلقة"
                    value={draft.hookIntro.badgeText}
                    onChange={(val) =>
                      setDraft((d) => ({
                        ...d,
                        hookIntro: { ...d.hookIntro, badgeText: val },
                      }))
                    }
                  />
                  <FormSelect
                    label="حركة الانتقال"
                    value={draft.hookIntro.transition}
                    onChange={(val) =>
                      setDraft((d) => ({
                        ...d,
                        hookIntro: { ...d.hookIntro, transition: val as HookTransition },
                      }))
                    }
                    options={[
                      { value: "whiteFlash", label: "فلاش أبيض" },
                      { value: "fastDipToBlack", label: "تعتيم سريع" },
                      { value: "crossfade", label: "تداخل ناعم" },
                      { value: "glitch", label: "جليتش سريع" },
                    ]}
                  />
                </div>
              )}
            </div>

            {/* Auto-Publish defaults — BoardUI SwitchCard */}
            <div className="space-y-3">
              <SwitchCard
                icon={RiRocketLine}
                size="sm"
                data-testid="profile-autopublish-checkbox"
                title="تفعيل النشر التلقائي على يوتيوب"
                description="يرفع المقاطع تلقائياً بعد الرندر وفق جدول القناة."
                isSelected={draft.autoPublish.enabled}
                onChange={(enabled) =>
                  setDraft((d) => ({
                    ...d,
                    autoPublish: { ...d.autoPublish, enabled },
                  }))
                }
              />

              {draft.autoPublish.enabled && (
                <div className="space-y-3 rounded-xl border border-separator-border bg-background-secondary-default p-3.5">
                  <div className="grid gap-3 sm:grid-cols-3">
                    <FormSelect
                      label="الخصوصية"
                      value={draft.autoPublish.privacyStatus}
                      onChange={(val) =>
                        setDraft((d) => ({
                          ...d,
                          autoPublish: {
                            ...d.autoPublish,
                            privacyStatus: val as "unlisted" | "private" | "public",
                          },
                        }))
                      }
                      options={[
                        { value: "unlisted", label: "غير مدرج" },
                        { value: "public", label: "علني" },
                        { value: "private", label: "خاص" },
                      ]}
                    />

                    <FormSelect
                      label="توقيت النشر"
                      data-testid="profile-schedule-mode-select"
                      value={draft.autoPublish.scheduleMode}
                      onChange={(val) =>
                        setDraft((d) => ({
                          ...d,
                          autoPublish: { ...d.autoPublish, scheduleMode: val as ScheduleMode },
                        }))
                      }
                      options={[
                        { value: "now", label: "فوري بعد التجهيز" },
                        { value: "dailySlot", label: "مجدول يومياً" },
                      ]}
                    />

                    {draft.autoPublish.scheduleMode === "dailySlot" && (
                      <Input
                        label="الساعة اليومية"
                        type="time"
                        inputDir="ltr"
                        data-testid="profile-daily-hour-input"
                        value={draft.autoPublish.dailyHour}
                        onChange={(val) =>
                          setDraft((d) => ({
                            ...d,
                            autoPublish: { ...d.autoPublish, dailyHour: val },
                          }))
                        }
                        inputClassName="font-mono tabular-nums"
                      />
                    )}
                  </div>

                  <Textarea
                    label="الوصف الافتراضي"
                    rows={2}
                    placeholder="وصف مختصر يظهر مع الفيديوهات المنشورة على هذه القناة"
                    value={draft.autoPublish.defaultDescription}
                    onChange={(val) =>
                      setDraft((d) => ({
                        ...d,
                        autoPublish: { ...d.autoPublish, defaultDescription: val },
                      }))
                    }
                  />

                  <Input
                    label="الوسوم الافتراضية"
                    placeholder="مناظرة، حوار، شورتس"
                    value={tagsText}
                    onChange={(val) => setTagsText(val)}
                  />

                  <Switch
                    size="sm"
                    isSelected={draft.autoPublish.deleteLocalAfterUpload}
                    onChange={(val) =>
                      setDraft((d) => ({
                        ...d,
                        autoPublish: { ...d.autoPublish, deleteLocalAfterUpload: val },
                      }))
                    }
                  >
                    <span className="text-caption-1-medium text-text-secondary">
                      حذف الملف المحلي بعد نجاح النشر على يوتيوب
                    </span>
                  </Switch>
                </div>
              )}
            </div>
          </form>
        </div>
      </DrawerBody>
      <DrawerFooter className="border-t border-separator-border pt-3">
        <Button type="button" variant="secondary" disabled={saving} onClick={onClose}>
          إغلاق
        </Button>
        <Button
          type="submit"
          form="automation-profile-form"
          variant="primary"
          leadingIcon={RiCheckLine}
          data-testid="profile-save-btn"
          disabled={saving}
        >
          {draft.id ? "حفظ التعديلات" : "حفظ البروفايل"}
        </Button>
      </DrawerFooter>
    </Drawer>
  );
};

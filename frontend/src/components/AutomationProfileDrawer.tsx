import React, { useEffect, useRef, useState } from "react";
import {
  RiAddLine,
  RiCheckLine,
  RiDeleteBinLine,
  RiRocketLine,
  RiSparkling2Line,
  RiStarFill,
} from "@remixicon/react";
import { api } from "@/api";
import { createDefaultHookIntro } from "@/components/HookIntroPanel";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import { Divider } from "@/components/base/divider/divider";
import {
  Drawer,
  DrawerBody,
  DrawerFooter,
  DrawerHeader,
} from "@/components/base/drawer/drawer";
import { Input } from "@/components/base/input/input";
import { Notification } from "@/components/base/notification/notification";
import { Switch } from "@/components/base/switch/switch";
import { Textarea } from "@/components/base/textarea/textarea";
import { SILENCE_PRESET_OPTIONS } from "@/editor/silencePresets";
import { parsePublishTags } from "@/pages/discoverModel";
import type {
  AutomationProfile,
  CompositionDocument,
  HookTransition,
  PublicYoutubeAccount,
  QualityPreset,
  ScheduleMode,
  SilencePresetKind,
} from "@/types";
import { cx } from "@/utils/cx";
import { localizeError } from "@/utils/errorLocalization";

interface Props {
  open: boolean;
  profiles: AutomationProfile[];
  compositions: CompositionDocument[];
  accounts: PublicYoutubeAccount[];
  initialEditId?: string | null;
  onClose: () => void;
  onProfilesChanged: (profiles: AutomationProfile[]) => void;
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
    hookIntro: createDefaultHookIntro(),
    autoPublish: {
      enabled: false,
      privacyStatus: "unlisted",
      scheduleMode: "now",
      dailyHour: "20:00",
      defaultDescription: "",
      defaultTags: [],
      deleteLocalAfterUpload: true,
    },
    updatedAt: "",
  };
}

const SELECT_CLS =
  "h-9 w-full rounded-lg border border-border-button-default bg-background-primary-default px-3 text-body-2-medium text-text-primary outline-none transition-colors hover:border-border-button-hover focus-visible:ring-2 focus-visible:ring-border-focus-ring";

export const AutomationProfileDrawer: React.FC<Props> = ({
  open,
  profiles,
  compositions,
  accounts,
  initialEditId,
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
  const lastEditIdRef = useRef<string | null | undefined>(undefined);

  useEffect(() => {
    const justOpened = open && !wasOpenRef.current;
    const editTargetChanged = open && initialEditId !== lastEditIdRef.current;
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
                          ? "border-accent-500 bg-accent-50"
                          : "border-border-button-default bg-background-primary-default hover:bg-background-secondary-default",
                      )}
                    >
                      <button
                        type="button"
                        onClick={() => startEdit(p)}
                        className="min-w-0 flex-1 text-start outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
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

          {/* Editor Form */}
          <form id="automation-profile-form" onSubmit={handleSave} className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="text-body-medium text-text-primary">
                {draft.id ? `تعديل «${draft.name || "البروفايل"}»` : "إنشاء بروفايل جديد"}
              </h3>
              <label className="inline-flex cursor-pointer items-center gap-2 text-caption-1-semibold text-text-secondary">
                <input
                  type="checkbox"
                  data-testid="profile-default-checkbox"
                  checked={draft.isDefault}
                  onChange={(e) => setDraft((d) => ({ ...d, isDefault: e.target.checked }))}
                  className="size-4 accent-accent-600"
                />
                تعيين كبروفايل افتراضي
              </label>
            </div>

            {formError && <Notification status="error" title={formError} />}

            <Input
              label="اسم البروفايل"
              placeholder="مثال: مناظرات 16:9 — نشر يومي 20:00"
              value={draft.name}
              onChange={(val) => setDraft((d) => ({ ...d, name: val }))}
              data-testid="profile-name-input"
            />

            <div className="grid gap-3 sm:grid-cols-2">
              <div className="space-y-1.5">
                <label className="block text-caption-1-semibold text-text-secondary">قناة النشر</label>
                <select
                  data-testid="profile-channel-select"
                  value={draft.accountId ?? ""}
                  onChange={(e) => setDraft((d) => ({ ...d, accountId: e.target.value || null }))}
                  className={SELECT_CLS}
                >
                  <option value="">بدون تحديد مسبق</option>
                  {accounts.map((acc) => (
                    <option key={acc.id} value={acc.id}>
                      {acc.channelTitle}
                    </option>
                  ))}
                </select>
              </div>

              <div className="space-y-1.5">
                <label className="block text-caption-1-semibold text-text-secondary">قالب الفيديو</label>
                <select
                  data-testid="profile-template-select"
                  value={draft.templateId ?? ""}
                  onChange={(e) => setDraft((d) => ({ ...d, templateId: e.target.value || null }))}
                  className={SELECT_CLS}
                >
                  <option value="">بدون قالب (قص نظيف فقط)</option>
                  {compositions.map((c) => (
                    <option key={c.templateId} value={c.templateId}>
                      {c.name}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            <div className="grid gap-3 sm:grid-cols-2">
              <div className="space-y-1.5">
                <label className="block text-caption-1-semibold text-text-secondary">الجودة</label>
                <select
                  data-testid="profile-quality-select"
                  value={draft.quality}
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, quality: e.target.value as QualityPreset }))
                  }
                  className={SELECT_CLS}
                >
                  <option value="mp41080">عالية 1080p</option>
                  <option value="mp4720">متوسطة 720p</option>
                  <option value="mp4480">خفيفة 480p</option>
                </select>
              </div>

              <div className="space-y-1.5">
                <label className="block text-caption-1-semibold text-text-secondary">قص السكتات</label>
                <select
                  data-testid="profile-silence-select"
                  value={draft.silencePreset}
                  onChange={(e) =>
                    setDraft((d) => ({
                      ...d,
                      silencePreset: e.target.value as SilencePresetKind,
                    }))
                  }
                  className={SELECT_CLS}
                >
                  {SILENCE_PRESET_OPTIONS.map((opt) => (
                    <option key={opt.id} value={opt.id}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {/* Hook Intro defaults */}
            <div className="space-y-3 rounded-2xl border border-border-button-default bg-background-secondary-default p-3.5">
              <Switch
                size="sm"
                isSelected={draft.hookIntro.enabled}
                onChange={(enabled) =>
                  setDraft((d) => ({ ...d, hookIntro: { ...d.hookIntro, enabled } }))
                }
              >
                <span className="inline-flex items-center gap-1.5 text-body-2-semibold text-text-primary">
                  <RiSparkling2Line className="size-4 text-accent-600" aria-hidden />
                  تفعيل انترو الهوك افتراضياً
                </span>
              </Switch>

              {draft.hookIntro.enabled && (
                <div className="grid gap-2.5 sm:grid-cols-2">
                  <Input
                    aria-label="نص شارة الهوك"
                    placeholder="تشاهدون في هذه الحلقة"
                    value={draft.hookIntro.badgeText}
                    onChange={(val) =>
                      setDraft((d) => ({
                        ...d,
                        hookIntro: { ...d.hookIntro, badgeText: val },
                      }))
                    }
                  />
                  <select
                    aria-label="حركة الانتقال"
                    value={draft.hookIntro.transition}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        hookIntro: {
                          ...d.hookIntro,
                          transition: e.target.value as HookTransition,
                        },
                      }))
                    }
                    className={SELECT_CLS}
                  >
                    <option value="whiteFlash">فلاش أبيض</option>
                    <option value="fastDipToBlack">تعتيم سريع</option>
                    <option value="crossfade">تداخل ناعم</option>
                    <option value="glitch">جليتش</option>
                  </select>
                </div>
              )}
            </div>

            {/* Auto-Publish & Daily Slot defaults */}
            <div className="space-y-3 rounded-2xl border border-border-button-default bg-background-secondary-default p-3.5">
              <label className="inline-flex cursor-pointer items-center gap-2 text-body-2-semibold text-text-primary">
                <input
                  type="checkbox"
                  data-testid="profile-autopublish-checkbox"
                  checked={draft.autoPublish.enabled}
                  onChange={(e) =>
                    setDraft((d) => ({
                      ...d,
                      autoPublish: { ...d.autoPublish, enabled: e.target.checked },
                    }))
                  }
                  className="size-4 accent-accent-600"
                />
                <RiRocketLine className="size-4 text-accent-600" aria-hidden />
                تفعيل النشر التلقائي على يوتيوب
              </label>

              {draft.autoPublish.enabled && (
                <div className="space-y-3 border-t border-separator-border pt-3">
                  <div className="grid gap-2.5 sm:grid-cols-3">
                    <div className="space-y-1">
                      <label className="block text-caption-1-semibold text-text-secondary">
                        الخصوصية
                      </label>
                      <select
                        value={draft.autoPublish.privacyStatus}
                        onChange={(e) =>
                          setDraft((d) => ({
                            ...d,
                            autoPublish: {
                              ...d.autoPublish,
                              privacyStatus: e.target.value as "unlisted" | "private" | "public",
                            },
                          }))
                        }
                        className={SELECT_CLS}
                      >
                        <option value="unlisted">غير مدرج</option>
                        <option value="public">علني</option>
                        <option value="private">خاص</option>
                      </select>
                    </div>
                    <div className="space-y-1">
                      <label className="block text-caption-1-semibold text-text-secondary">
                        توقيت النشر
                      </label>
                      <select
                        data-testid="profile-schedule-mode-select"
                        value={draft.autoPublish.scheduleMode}
                        onChange={(e) =>
                          setDraft((d) => ({
                            ...d,
                            autoPublish: {
                              ...d.autoPublish,
                              scheduleMode: e.target.value as ScheduleMode,
                            },
                          }))
                        }
                        className={SELECT_CLS}
                      >
                        <option value="now">فوري بعد التجهيز</option>
                        <option value="dailySlot">مجدول يومياً</option>
                      </select>
                    </div>
                    {draft.autoPublish.scheduleMode === "dailySlot" && (
                      <div className="space-y-1">
                        <label className="block text-caption-1-semibold text-text-secondary">
                          الساعة اليومية
                        </label>
                        <input
                          type="time"
                          dir="ltr"
                          data-testid="profile-daily-hour-input"
                          value={draft.autoPublish.dailyHour}
                          onChange={(e) =>
                            setDraft((d) => ({
                              ...d,
                              autoPublish: { ...d.autoPublish, dailyHour: e.target.value },
                            }))
                          }
                          className={cx(SELECT_CLS, "font-mono tabular-nums")}
                        />
                      </div>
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
      <DrawerFooter>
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

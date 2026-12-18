import React, { useEffect, useRef, useState } from "react";
import {
  Check,
  Loader2,
  Plus,
  Rocket,
  Sliders,
  Sparkles,
  Star,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../api";
import { createDefaultHookIntro } from "./HookIntroPanel";
import { SILENCE_PRESET_OPTIONS } from "../editor/silencePresets";
import { parsePublishTags } from "../pages/discoverModel";
import type {
  AutomationProfile,
  CompositionDocument,
  HookTransition,
  PublicYoutubeAccount,
  QualityPreset,
  ScheduleMode,
  SilencePresetKind,
} from "../types";
import { localizeError } from "../utils/errorLocalization";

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
      if (e.key === "Escape" && !saving) onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, saving, onClose]);

  if (!open) return null;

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
      setFormError("اكتب اسم البروفايل الأول (مثال: مناظرات 16:9 أو شورتس).");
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
      onNotify(`تم حفظ بروفايل «${saved.name}» بنجاح ✓`);
    } catch (err) {
      const msg = localizeError(err instanceof Error ? err.message : "تعذر حفظ البروفايل").friendly;
      setFormError(msg);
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
      if (draft.id === p.id) {
        startNew();
      }
      onNotify(`تم حذف بروفايل «${p.name}»`);
    } catch (err) {
      onNotify(localizeError(err instanceof Error ? err.message : "تعذر حذف البروفايل").friendly, "error");
    } finally {
      setDeletingId(null);
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex justify-end bg-slate-900/45 backdrop-blur-xs"
      onClick={() => {
        if (!saving) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="بروفايلات الأوتوميشن"
        data-testid="automation-profile-drawer"
        onClick={(e) => e.stopPropagation()}
        className="flex h-full w-full max-w-xl flex-col bg-white shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-slate-200 px-5 py-4">
          <div className="flex items-center gap-2.5">
            <span className="inline-flex h-9 w-9 items-center justify-center rounded-2xl bg-violet-100 text-violet-700">
              <Sliders className="h-4.5 w-4.5" />
            </span>
            <div>
              <h2 className="text-sm font-extrabold text-slate-900">بروفايلات الأوتوميشن</h2>
              <p className="text-[11px] text-slate-500">
                اضبط القناة + القالب + السكتات + الهوك + النشر التلقائي مرة واحدة وطبّقها بضغطة.
              </p>
            </div>
          </div>
          <button
            type="button"
            disabled={saving}
            onClick={onClose}
            aria-label="إغلاق"
            className="rounded-full p-1.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="flex-1 space-y-5 overflow-y-auto p-5">
          {/* Saved Profiles List */}
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold text-slate-700">
                البروفايلات المحفوظة ({profiles.length})
              </span>
              <button
                type="button"
                data-testid="profile-drawer-new-btn"
                onClick={startNew}
                className="inline-flex items-center gap-1 rounded-xl border border-violet-200 bg-violet-50 px-2.5 py-1 text-[11px] font-bold text-violet-700 hover:bg-violet-100"
              >
                <Plus className="h-3.5 w-3.5" />
                بروفايل جديد
              </button>
            </div>

            {profiles.length === 0 ? (
              <div className="rounded-2xl border border-dashed border-slate-200 bg-slate-50/70 p-4 text-center text-xs text-slate-500">
                لا توجد بروفايلات بعد — أنشئ أول بروفايل أوتوميشن تحت وطبّقه على أي دفعة مقاطع بضغطة واحدة.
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
                      className={`flex flex-wrap items-center justify-between gap-2 rounded-2xl border px-3.5 py-2.5 transition ${
                        selected
                          ? "border-violet-400 bg-violet-50/70"
                          : "border-slate-200 bg-white hover:border-slate-300"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => startEdit(p)}
                        className="min-w-0 flex-1 text-right"
                      >
                        <div className="flex items-center gap-1.5">
                          {p.isDefault && (
                            <Star className="h-3.5 w-3.5 shrink-0 fill-amber-400 text-amber-500" />
                          )}
                          <span className="truncate text-xs font-bold text-slate-900">{p.name}</span>
                        </div>
                        <p className="mt-0.5 truncate text-[11px] text-slate-500">
                          {channelTitle || "بدون قناة"} · {tplName || "قص فقط"} ·{" "}
                          {p.autoPublish.enabled
                            ? p.autoPublish.scheduleMode === "dailySlot"
                              ? `نشر يومي ${p.autoPublish.dailyHour}`
                              : "نشر فوري"
                            : "نشر يدوي"}
                        </p>
                      </button>
                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            onApplyProfile(p);
                            onClose();
                          }}
                          className="rounded-xl bg-slate-900 px-2.5 py-1 text-[11px] font-bold text-white hover:bg-slate-800"
                        >
                          تطبيق
                        </button>
                        <button
                          type="button"
                          disabled={deletingId === p.id}
                          onClick={() => handleDelete(p)}
                          aria-label={`حذف ${p.name}`}
                          className="rounded-xl p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600 disabled:opacity-40"
                        >
                          {deletingId === p.id ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Trash2 className="h-3.5 w-3.5" />
                          )}
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* Editor Form */}
          <form onSubmit={handleSave} className="space-y-4 rounded-3xl border border-slate-200 bg-slate-50/50 p-4">
            <div className="flex items-center justify-between">
              <h3 className="text-xs font-extrabold text-slate-900">
                {draft.id ? `تعديل «${draft.name || "البروفايل"}»` : "إنشاء بروفايل جديد"}
              </h3>
              <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11px] font-semibold text-slate-700">
                <input
                  type="checkbox"
                  data-testid="profile-default-checkbox"
                  checked={draft.isDefault}
                  onChange={(e) => setDraft((d) => ({ ...d, isDefault: e.target.checked }))}
                  className="h-3.5 w-3.5 accent-violet-600"
                />
                تعيين كافتراضي
              </label>
            </div>

            {formError && (
              <div className="rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs font-semibold text-rose-700">
                {formError}
              </div>
            )}

            <div>
              <label className="mb-1 block text-[11px] font-semibold text-slate-600">
                اسم البروفايل
              </label>
              <input
                type="text"
                data-testid="profile-name-input"
                value={draft.name}
                onChange={(e) => setDraft((d) => ({ ...d, name: e.target.value }))}
                placeholder="مثال: قناة المناظرات 16:9 — نشر يومي 8م"
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-semibold text-slate-900 focus:border-violet-500 focus:outline-none"
              />
            </div>

            <div className="grid gap-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11px] font-semibold text-slate-600">
                  قناة النشر
                </label>
                <select
                  data-testid="profile-channel-select"
                  value={draft.accountId ?? ""}
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, accountId: e.target.value || null }))
                  }
                  className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-semibold text-slate-800"
                >
                  <option value="">بدون تحديد مسبق</option>
                  {accounts.map((acc) => (
                    <option key={acc.id} value={acc.id}>
                      {acc.channelTitle}
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-semibold text-slate-600">
                  قالب الفيديو
                </label>
                <select
                  data-testid="profile-template-select"
                  value={draft.templateId ?? ""}
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, templateId: e.target.value || null }))
                  }
                  className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-semibold text-slate-800"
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
              <div>
                <label className="mb-1 block text-[11px] font-semibold text-slate-600">
                  الجودة الافتراضية
                </label>
                <select
                  data-testid="profile-quality-select"
                  value={draft.quality}
                  onChange={(e) =>
                    setDraft((d) => ({ ...d, quality: e.target.value as QualityPreset }))
                  }
                  className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-semibold text-slate-800"
                >
                  <option value="mp41080">عالية 1080p</option>
                  <option value="mp4720">متوسطة 720p</option>
                  <option value="mp4480">خفيفة 480p</option>
                </select>
              </div>

              <div>
                <label className="mb-1 block text-[11px] font-semibold text-slate-600">
                  قص السكتات
                </label>
                <select
                  data-testid="profile-silence-select"
                  value={draft.silencePreset}
                  onChange={(e) =>
                    setDraft((d) => ({
                      ...d,
                      silencePreset: e.target.value as SilencePresetKind,
                    }))
                  }
                  className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-semibold text-slate-800"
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
            <div className="space-y-2.5 rounded-2xl border border-violet-200/80 bg-white p-3">
              <label className="inline-flex cursor-pointer items-center gap-2 text-xs font-bold text-slate-800">
                <input
                  type="checkbox"
                  checked={draft.hookIntro.enabled}
                  onChange={(e) =>
                    setDraft((d) => ({
                      ...d,
                      hookIntro: { ...d.hookIntro, enabled: e.target.checked },
                    }))
                  }
                  className="h-4 w-4 accent-violet-600"
                />
                <Sparkles className="h-3.5 w-3.5 text-violet-600" />
                تفعيل انترو الهوك افتراضياً
              </label>
              {draft.hookIntro.enabled && (
                <div className="grid gap-2 sm:grid-cols-2">
                  <input
                    type="text"
                    value={draft.hookIntro.badgeText}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        hookIntro: { ...d.hookIntro, badgeText: e.target.value },
                      }))
                    }
                    placeholder="نص شارة الهوك"
                    className="rounded-xl border border-slate-300 px-2.5 py-1.5 text-xs text-slate-800"
                  />
                  <select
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
                    className="rounded-xl border border-slate-300 px-2.5 py-1.5 text-xs text-slate-800"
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
            <div className="space-y-2.5 rounded-2xl border border-emerald-200/80 bg-white p-3">
              <label className="inline-flex cursor-pointer items-center gap-2 text-xs font-bold text-slate-800">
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
                  className="h-4 w-4 accent-emerald-600"
                />
                <Rocket className="h-3.5 w-3.5 text-emerald-600" />
                تفعيل النشر التلقائي على يوتيوب
              </label>

              {draft.autoPublish.enabled && (
                <div className="space-y-2.5 border-t border-emerald-100 pt-2.5 text-xs">
                  <div className="grid gap-2 sm:grid-cols-3">
                    <div>
                      <label className="mb-1 block text-[11px] font-semibold text-slate-600">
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
                        className="w-full rounded-xl border border-slate-300 px-2.5 py-1.5 text-xs"
                      >
                        <option value="unlisted">غير مدرج</option>
                        <option value="public">علني</option>
                        <option value="private">خاص</option>
                      </select>
                    </div>
                    <div>
                      <label className="mb-1 block text-[11px] font-semibold text-slate-600">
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
                        className="w-full rounded-xl border border-slate-300 px-2.5 py-1.5 text-xs"
                      >
                        <option value="now">فوري بعد الرندر</option>
                        <option value="dailySlot">مجدول يومياً (توزيع تلقائي)</option>
                      </select>
                    </div>
                    {draft.autoPublish.scheduleMode === "dailySlot" && (
                      <div>
                        <label className="mb-1 block text-[11px] font-semibold text-slate-600">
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
                          className="w-full rounded-xl border border-slate-300 px-2.5 py-1.5 font-mono text-xs"
                        />
                      </div>
                    )}
                  </div>

                  <textarea
                    rows={2}
                    value={draft.autoPublish.defaultDescription}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        autoPublish: { ...d.autoPublish, defaultDescription: e.target.value },
                      }))
                    }
                    placeholder="وصف افتراضي للفيديوهات المنشورة بهذه القناة..."
                    className="w-full rounded-xl border border-slate-300 px-2.5 py-1.5 text-xs"
                  />

                  <input
                    type="text"
                    value={tagsText}
                    onChange={(e) => setTagsText(e.target.value)}
                    placeholder="كلمات مفتاحية افتراضية مفصولة بفاصلة (مثال: مناظرة، حوار، شورتس)"
                    className="w-full rounded-xl border border-slate-300 px-2.5 py-1.5 text-xs"
                  />

                  <label className="inline-flex cursor-pointer items-center gap-2 text-[11px] text-slate-600">
                    <input
                      type="checkbox"
                      checked={draft.autoPublish.deleteLocalAfterUpload}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          autoPublish: {
                            ...d.autoPublish,
                            deleteLocalAfterUpload: e.target.checked,
                          },
                        }))
                      }
                      className="h-3.5 w-3.5 accent-emerald-600"
                    />
                    حذف الملف المحلي تلقائياً بعد نجاح النشر على يوتيوب
                  </label>
                </div>
              )}
            </div>

            <button
              type="submit"
              data-testid="profile-save-btn"
              disabled={saving}
              className="inline-flex w-full items-center justify-center gap-2 rounded-2xl bg-violet-600 px-4 py-2.5 text-xs font-extrabold text-white shadow-sm transition hover:bg-violet-700 disabled:opacity-50"
            >
              {saving ? <Loader2 className="h-4 w-4 animate-spin" /> : <Check className="h-4 w-4" />}
              {draft.id ? "حفظ تعديلات البروفايل" : "حفظ البروفايل الجديد"}
            </button>
          </form>
        </div>
      </div>
    </div>
  );
};

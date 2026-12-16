import React from "react";
import { FolderOpen, Loader2, Trash2, Upload, X, Youtube } from "lucide-react";
import { api } from "../api";
import type { AppSettings, PublicYoutubeAccount } from "../types";

interface Props {
  open: boolean;
  settings: AppSettings | null;
  settingsMsg: string | null;
  accounts: PublicYoutubeAccount[];
  connecting: boolean;
  onClose: () => void;
  onSettingsChange: (next: AppSettings) => void;
  onSettingsMsg: (msg: string | null) => void;
  onAccountRemoved: (id: string) => void;
  onConnectYoutube: () => void;
}

export const SettingsModal: React.FC<Props> = ({
  open,
  settings,
  settingsMsg,
  accounts,
  connecting,
  onClose,
  onSettingsChange,
  onSettingsMsg,
  onAccountRemoved,
  onConnectYoutube,
}) => {
  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-xs"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="الحساب والإعدادات السريعة"
        className="w-full max-w-md space-y-5 rounded-3xl border border-slate-200 bg-white p-6 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between">
          <h2 className="text-base font-bold text-slate-900">الحساب والإعدادات السريعة</h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="إغلاق"
            className="rounded-full p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        {!settings ? (
          <div className="flex items-center justify-center gap-2 py-10 text-xs text-slate-500">
            <Loader2 className="h-4 w-4 animate-spin text-violet-600" />
            جاري تحميل الإعدادات...
          </div>
        ) : (
          <>
            {settingsMsg && (
              <div className="rounded-xl border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-700">
                {settingsMsg}
              </div>
            )}

            <div className="space-y-2">
              <p className="text-xs font-semibold text-slate-700">قنوات اليوتيوب المربوطة</p>
              {accounts.length === 0 ? (
                <p className="text-xs text-slate-500">مفيش قناة مربوطة لسه.</p>
              ) : (
                <div className="space-y-1.5">
                  {accounts.map((acc) => (
                    <div
                      key={acc.id}
                      className="flex items-center justify-between rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs"
                    >
                      <span className="font-semibold text-slate-800">{acc.channelTitle}</span>
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            await api.deleteAccount(acc.id);
                            onAccountRemoved(acc.id);
                          } catch (err) {
                            onSettingsMsg(err instanceof Error ? err.message : "تعذر حذف القناة");
                          }
                        }}
                        className="text-slate-400 hover:text-rose-600"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
              <button
                type="button"
                onClick={onConnectYoutube}
                disabled={connecting}
                className="inline-flex w-full items-center justify-center gap-2 rounded-xl bg-red-600 px-4 py-2.5 text-xs font-semibold text-white hover:bg-red-700 disabled:opacity-60"
              >
                {connecting ? <Loader2 className="h-4 w-4 animate-spin" /> : <Youtube className="h-4 w-4" />}
                ربط قناة يوتيوب بحساب جوجل
              </button>
            </div>

            <div className="space-y-2 border-t border-slate-100 pt-4">
              <div className="flex items-center justify-between gap-2">
                <label className="flex items-center gap-1.5 text-xs font-semibold text-slate-700">
                  <FolderOpen className="h-3.5 w-3.5 text-slate-500" />
                  مكان حفظ الفيديوهات على الجهاز
                </label>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        const res = await api.pickLocalFolder();
                        if (!res.cancelled && res.path) {
                          const saved = await api.saveSettings({ ...settings, outputDir: res.path });
                          onSettingsChange(saved);
                          onSettingsMsg("تم تغيير مجلد حفظ الفيديوهات بنجاح ✓");
                        }
                      } catch (err) {
                        onSettingsMsg(err instanceof Error ? err.message : "تعذر اختيار المجلد");
                      }
                    }}
                    className="rounded-lg border border-violet-200 bg-violet-50 px-2.5 py-1 text-[11px] font-bold text-violet-700 hover:bg-violet-100"
                  >
                    اختر مجلد...
                  </button>
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        await api.openLocalFolder(settings.outputDir);
                      } catch (err) {
                        onSettingsMsg(err instanceof Error ? err.message : "تعذر فتح المجلد");
                      }
                    }}
                    className="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-600 hover:bg-slate-50"
                  >
                    فتح
                  </button>
                </div>
              </div>
              <div className="flex gap-2">
                <input
                  type="text"
                  dir="ltr"
                  value={settings.outputDir}
                  onChange={(e) => onSettingsChange({ ...settings, outputDir: e.target.value })}
                  className="flex-1 rounded-xl border border-slate-300 px-3 py-2 font-mono text-xs text-slate-800"
                />
                <button
                  type="button"
                  onClick={async () => {
                    try {
                      const saved = await api.saveSettings(settings);
                      onSettingsChange(saved);
                      onSettingsMsg("تم حفظ مجلد الفيديوهات.");
                    } catch (err) {
                      onSettingsMsg(err instanceof Error ? err.message : "فشل حفظ الإعدادات");
                    }
                  }}
                  className="rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-medium text-white hover:bg-slate-800"
                >
                  حفظ
                </button>
              </div>
            </div>

            <div className="space-y-2 border-t border-slate-100 pt-4">
              <p className="text-xs font-semibold text-slate-700">سرعة التحميل المتوازي (عدد الفيديوهات سوا)</p>
              <div className="grid grid-cols-3 gap-1.5">
                {(
                  [
                    [2, "2 (هادي)"],
                    [3, "3 (موصى به)"],
                    [5, "5 (سريع)"],
                  ] as const
                ).map(([n, label]) => (
                  <button
                    key={n}
                    type="button"
                    onClick={async () => {
                      try {
                        const saved = await api.saveSettings({ ...settings, maxConcurrentDownloads: n });
                        onSettingsChange(saved);
                        onSettingsMsg(`تم ضبط التحميل المتوازي على ${n} فيديوهات في نفس الوقت.`);
                      } catch (err) {
                        onSettingsMsg(err instanceof Error ? err.message : "فشل حفظ الإعداد");
                      }
                    }}
                    className={`rounded-xl border py-2 text-xs font-semibold transition ${
                      settings.maxConcurrentDownloads === n
                        ? "border-violet-400 bg-violet-50 text-violet-700"
                        : "border-slate-200 bg-slate-50 text-slate-600 hover:bg-slate-100"
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>

            <div className="space-y-2 border-t border-slate-100 pt-4">
              <p className="text-xs font-semibold text-slate-700">
                كوكيز يوتيوب {settings.cookiesFile ? "(مفعّل ✓)" : "(مطلوب لو يوتيوب طلب تأكيد)"}
              </p>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={async () => {
                    try {
                      const res = await api.autoImportCookies();
                      if (res.found && res.settings) {
                        onSettingsChange(res.settings);
                        onSettingsMsg("تم سحب كوكيز يوتيوب تلقائياً من Downloads!");
                      } else {
                        onSettingsMsg("افتح يوتيوب في Chrome واضغط Export من إضافة Get cookies.txt LOCALLY أولاً.");
                      }
                    } catch (err) {
                      onSettingsMsg(err instanceof Error ? err.message : "تعذر سحب الكوكيز");
                    }
                  }}
                  className="flex-1 rounded-xl bg-amber-500 px-3 py-2 text-xs font-semibold text-white hover:bg-amber-600"
                >
                  سحب تلقائي من Downloads
                </button>
                <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50">
                  <Upload className="h-3.5 w-3.5" />
                  اختيار ملف
                  <input
                    type="file"
                    accept=".txt"
                    className="hidden"
                    onChange={async (e) => {
                      const f = e.target.files?.[0];
                      e.target.value = "";
                      if (!f) return;
                      try {
                        const updated = await api.uploadCookies(f);
                        onSettingsChange(updated);
                        onSettingsMsg("تم حفظ ملف الكوكيز بنجاح!");
                      } catch (err) {
                        onSettingsMsg(err instanceof Error ? err.message : "فشل رفع ملف الكوكيز");
                      }
                    }}
                  />
                </label>
              </div>
            </div>
          </>
        )}
      </div>
    </div>
  );
};

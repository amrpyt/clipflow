import React, { useEffect, useState } from "react";
import { AlertCircle, FolderOpen, Loader2, RefreshCw, RotateCcw, Trash2, Upload, X, Youtube } from "lucide-react";
import { api } from "../api";
import type { AppSettings, PublicYoutubeAccount } from "../types";
import { localizeError } from "../utils/errorLocalization";

export interface SettingsFeedback {
  text: string;
  tone: "success" | "error";
}

interface Props {
  open: boolean;
  settings: AppSettings | null;
  loadError: string | null;
  settingsMsg: SettingsFeedback | null;
  accounts: PublicYoutubeAccount[];
  connecting: boolean;
  onClose: () => void;
  onRetryLoad: () => void;
  onSettingsChange: (next: AppSettings) => void;
  onSettingsMsg: (msg: SettingsFeedback | null) => void;
  onAccountRemoved: (id: string) => void;
  onConnectYoutube: () => void;
}

export const SettingsModal: React.FC<Props> = ({
  open,
  settings,
  loadError,
  settingsMsg,
  accounts,
  connecting,
  onClose,
  onRetryLoad,
  onSettingsChange,
  onSettingsMsg,
  onAccountRemoved,
  onConnectYoutube,
}) => {
  const [busy, setBusy] = useState(false);
  const [outputDirDraft, setOutputDirDraft] = useState(settings?.outputDir ?? "");

  useEffect(() => {
    if (open && settings) {
      setOutputDirDraft(settings.outputDir);
    }
  }, [open, settings?.outputDir]);

  useEffect(() => {
    if (!open) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !busy) onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, busy, onClose]);

  if (!open) return null;

  function reportErr(err: unknown, fallback: string) {
    const raw = err instanceof Error ? err.message : fallback;
    onSettingsMsg({ text: localizeError(raw).friendly, tone: "error" });
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-xs"
      onClick={() => {
        if (!busy) onClose();
      }}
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
            disabled={busy}
            onClick={onClose}
            aria-label="إغلاق"
            className="rounded-full p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 disabled:opacity-40"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        {!settings ? (
          loadError ? (
            <div className="space-y-3 rounded-2xl border border-rose-200 bg-rose-50 p-4 text-center text-xs text-rose-700">
              <div className="flex items-center justify-center gap-1.5 font-semibold">
                <AlertCircle className="h-4 w-4" />
                <span>{loadError}</span>
              </div>
              <button
                type="button"
                onClick={onRetryLoad}
                className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3.5 py-2 font-semibold text-white hover:bg-rose-700"
              >
                <RotateCcw className="h-3.5 w-3.5" />
                إعادة المحاولة
              </button>
            </div>
          ) : (
            <div className="flex items-center justify-center gap-2 py-10 text-xs text-slate-500">
              <Loader2 className="h-4 w-4 animate-spin text-violet-600" />
              جاري تحميل الإعدادات...
            </div>
          )
        ) : (
          <>
            {settingsMsg && (
              <div
                className={`rounded-xl border px-3 py-2 text-xs ${
                  settingsMsg.tone === "error"
                    ? "border-rose-200 bg-rose-50 text-rose-700"
                    : "border-emerald-200 bg-emerald-50 text-emerald-700"
                }`}
              >
                {settingsMsg.text}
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
                        disabled={busy}
                        onClick={async () => {
                          setBusy(true);
                          try {
                            await api.deleteAccount(acc.id);
                            onAccountRemoved(acc.id);
                          } catch (err) {
                            reportErr(err, "تعذر حذف القناة");
                          } finally {
                            setBusy(false);
                          }
                        }}
                        className="text-slate-400 hover:text-rose-600 disabled:opacity-40"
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
                disabled={connecting || busy}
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
                    disabled={busy}
                    onClick={async () => {
                      setBusy(true);
                      try {
                        const res = await api.pickLocalFolder();
                        if (!res.cancelled && res.path) {
                          const saved = await api.saveSettings({ ...settings, outputDir: res.path });
                          onSettingsChange(saved);
                          setOutputDirDraft(saved.outputDir);
                          onSettingsMsg({ text: "تم تغيير مجلد حفظ الفيديوهات بنجاح ✓", tone: "success" });
                        }
                      } catch (err) {
                        reportErr(err, "تعذر اختيار المجلد");
                      } finally {
                        setBusy(false);
                      }
                    }}
                    className="rounded-lg border border-violet-200 bg-violet-50 px-2.5 py-1 text-[11px] font-bold text-violet-700 hover:bg-violet-100 disabled:opacity-50"
                  >
                    اختر مجلد...
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={async () => {
                      setBusy(true);
                      try {
                        await api.openLocalFolder(settings.outputDir);
                      } catch (err) {
                        reportErr(err, "تعذر فتح المجلد");
                      } finally {
                        setBusy(false);
                      }
                    }}
                    className="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-600 hover:bg-slate-50 disabled:opacity-50"
                  >
                    فتح
                  </button>
                </div>
              </div>
              <div className="flex gap-2">
                <input
                  type="text"
                  dir="ltr"
                  value={outputDirDraft}
                  onChange={(e) => setOutputDirDraft(e.target.value)}
                  className="flex-1 rounded-xl border border-slate-300 px-3 py-2 font-mono text-xs text-slate-800"
                />
                <button
                  type="button"
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    try {
                      const saved = await api.saveSettings({ ...settings, outputDir: outputDirDraft });
                      onSettingsChange(saved);
                      setOutputDirDraft(saved.outputDir);
                      onSettingsMsg({ text: "تم حفظ مجلد الفيديوهات ✓", tone: "success" });
                    } catch (err) {
                      reportErr(err, "فشل حفظ الإعدادات");
                    } finally {
                      setBusy(false);
                    }
                  }}
                  className="rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50"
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
                    disabled={busy}
                    onClick={async () => {
                      setBusy(true);
                      try {
                        const saved = await api.saveSettings({ ...settings, maxConcurrentDownloads: n });
                        onSettingsChange(saved);
                        onSettingsMsg({
                          text: `تم ضبط التحميل المتوازي على ${n} فيديوهات في نفس الوقت.`,
                          tone: "success",
                        });
                      } catch (err) {
                        reportErr(err, "فشل حفظ الإعداد");
                      } finally {
                        setBusy(false);
                      }
                    }}
                    className={`rounded-xl border py-2 text-xs font-semibold transition disabled:opacity-50 ${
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
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    try {
                      const res = await api.autoImportCookies();
                      if (res.found && res.settings) {
                        onSettingsChange(res.settings);
                        onSettingsMsg({ text: "تم سحب كوكيز يوتيوب تلقائياً من Downloads ✓", tone: "success" });
                      } else {
                        onSettingsMsg({
                          text: "افتح يوتيوب في Chrome واضغط Export من إضافة Get cookies.txt LOCALLY أولاً.",
                          tone: "error",
                        });
                      }
                    } catch (err) {
                      reportErr(err, "تعذر سحب الكوكيز");
                    } finally {
                      setBusy(false);
                    }
                  }}
                  className="flex-1 rounded-xl bg-amber-500 px-3 py-2 text-xs font-semibold text-white hover:bg-amber-600 disabled:opacity-50"
                >
                  سحب تلقائي من Downloads
                </button>
                <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50">
                  <Upload className="h-3.5 w-3.5" />
                  اختيار ملف
                  <input
                    type="file"
                    accept=".txt"
                    disabled={busy}
                    className="hidden"
                    onChange={async (e) => {
                      const f = e.target.files?.[0];
                      e.target.value = "";
                      if (!f) return;
                      setBusy(true);
                      try {
                        const updated = await api.uploadCookies(f);
                        onSettingsChange(updated);
                        onSettingsMsg({ text: "تم حفظ ملف الكوكيز بنجاح ✓", tone: "success" });
                      } catch (err) {
                        reportErr(err, "فشل رفع ملف الكوكيز");
                      } finally {
                        setBusy(false);
                      }
                    }}
                  />
                </label>
              </div>
            </div>

            <div className="space-y-2 border-t border-slate-100 pt-4">
              <div className="flex items-center justify-between gap-2">
                <div>
                  <p className="text-xs font-semibold text-slate-700">محرك تحميل يوتيوب (yt-dlp)</p>
                  <p className="text-[11px] text-slate-500">
                    كل المحركات مدمجة داخل البرنامج — حدّث yt-dlp فقط لو يوتيوب غيّر حمايته.
                  </p>
                </div>
                <button
                  type="button"
                  data-testid="update-ytdlp-btn"
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    try {
                      await api.updateYtDlp();
                      onSettingsMsg({
                        text: "تم تحديث محرك يوتيوب (yt-dlp) لأحدث إصدار بنجاح ✓",
                        tone: "success",
                      });
                    } catch (err) {
                      reportErr(err, "تعذر تحديث محرك يوتيوب الآن");
                    } finally {
                      setBusy(false);
                    }
                  }}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-violet-200 bg-violet-50 px-3 py-2 text-xs font-bold text-violet-700 hover:bg-violet-100 disabled:opacity-50"
                >
                  {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <RefreshCw className="h-3.5 w-3.5" />}
                  تحديث yt-dlp
                </button>
              </div>
            </div>
          </>
        )}
      </div>
    </div>
  );
};

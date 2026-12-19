import React, { useEffect, useState } from "react";
import {
  RiDeleteBinLine,
  RiFolderOpenLine,
  RiRefreshLine,
  RiRestartLine,
  RiSaveLine,
  RiUpload2Line,
  RiYoutubeLine,
} from "@remixicon/react";
import { api } from "@/api";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import { Divider } from "@/components/base/divider/divider";
import { Input } from "@/components/base/input/input";
import {
  Modal,
  ModalBody,
  ModalFooter,
  ModalHeader,
} from "@/components/base/modal/modal";
import { Notification } from "@/components/base/notification/notification";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@/components/base/segmented-control/segmented-control";
import { Spinner } from "@/components/base/spinner/spinner";
import type { AppSettings, PublicYoutubeAccount } from "@/types";
import { localizeError } from "@/utils/errorLocalization";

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

  function reportErr(err: unknown, fallback: string) {
    const raw = err instanceof Error ? err.message : fallback;
    onSettingsMsg({ text: localizeError(raw).friendly, tone: "error" });
  }

  return (
    <Modal
      isOpen={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !busy) onClose();
      }}
      size="md"
      aria-label="الإعدادات والحسابات"
    >
      <ModalHeader
        title="الإعدادات والحسابات"
        description="إدارة قنوات يوتيوب ومجلد الحفظ وسرعة التحميل ومحرك يوتيوب."
      />
      <ModalBody className="space-y-5 overscroll-contain">
        {!settings ? (
          loadError ? (
            <Notification
              status="error"
              title="تعذر تحميل الإعدادات"
              description={loadError}
              actions={[{ label: "إعادة المحاولة", onClick: onRetryLoad, variant: "primary" }]}
            />
          ) : (
            <div className="flex items-center justify-center gap-2.5 py-10 text-body-2-regular text-text-secondary">
              <Spinner size="sm" />
              <span>جاري تحميل الإعدادات…</span>
            </div>
          )
        ) : (
          <>
            {settingsMsg && (
              <Notification
                status={settingsMsg.tone === "error" ? "error" : "success"}
                title={settingsMsg.text}
                dismissible
                onDismiss={() => onSettingsMsg(null)}
              />
            )}

            {/* Connected YouTube Channels */}
            <section className="space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-body-2-semibold text-text-primary">قنوات يوتيوب المربوطة</h3>
                <Chip variant="caption" color={accounts.length > 0 ? "lime" : "neutral"}>
                  {accounts.length} {accounts.length === 1 ? "قناة" : "قنوات"}
                </Chip>
              </div>
              {accounts.length === 0 ? (
                <p className="text-caption-1-regular text-text-tertiary">
                  لا توجد قنوات مربوطة بعد. اربط قناتك للنشر المباشر أو المجدول.
                </p>
              ) : (
                <div className="space-y-1.5">
                  {accounts.map((acc) => (
                    <div
                      key={acc.id}
                      className="flex items-center justify-between gap-2 rounded-xl border border-border-button-default bg-background-secondary-default px-3 py-2"
                    >
                      <span className="min-w-0 truncate text-body-2-medium text-text-primary">
                        {acc.channelTitle}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="xs"
                        iconOnly
                        leadingIcon={RiDeleteBinLine}
                        aria-label={`فصل قناة ${acc.channelTitle}`}
                        disabled={busy}
                        onClick={async () => {
                          setBusy(true);
                          try {
                            await api.deleteAccount(acc.id);
                            onAccountRemoved(acc.id);
                          } catch (err) {
                            reportErr(err, "تعذر فصل القناة. حاول مرة أخرى.");
                          } finally {
                            setBusy(false);
                          }
                        }}
                      />
                    </div>
                  ))}
                </div>
              )}
              <Button
                type="button"
                variant="primary"
                size="small"
                leadingIcon={RiYoutubeLine}
                disabled={connecting || busy}
                onClick={onConnectYoutube}
                className="w-full"
              >
                {connecting ? "جاري فتح صفحة Google…" : "ربط قناة يوتيوب"}
              </Button>
            </section>

            <Divider />

            {/* Output Directory */}
            <section className="space-y-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="text-body-2-semibold text-text-primary">مجلد حفظ المقاطع</h3>
                <div className="flex items-center gap-1.5">
                  <Button
                    type="button"
                    variant="secondary"
                    size="xs"
                    leadingIcon={RiFolderOpenLine}
                    disabled={busy}
                    onClick={async () => {
                      setBusy(true);
                      try {
                        const res = await api.pickLocalFolder();
                        if (!res.cancelled && res.path) {
                          const saved = await api.saveSettings({ ...settings, outputDir: res.path });
                          onSettingsChange(saved);
                          setOutputDirDraft(saved.outputDir);
                          onSettingsMsg({ text: "تم تحديث مجلد الحفظ.", tone: "success" });
                        }
                      } catch (err) {
                        reportErr(err, "تعذر اختيار المجلد.");
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    اختيار مجلد
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="xs"
                    disabled={busy}
                    onClick={async () => {
                      setBusy(true);
                      try {
                        await api.openLocalFolder(settings.outputDir);
                      } catch (err) {
                        reportErr(err, "تعذر فتح المجلد.");
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    فتح المجلد
                  </Button>
                </div>
              </div>
              <div className="flex items-end gap-2">
                <Input
                  aria-label="مسار مجلد الحفظ"
                  inputDir="ltr"
                  value={outputDirDraft}
                  onChange={(val) => setOutputDirDraft(val)}
                  className="min-w-0 flex-1 font-mono"
                />
                <Button
                  type="button"
                  variant="secondary"
                  size="medium"
                  leadingIcon={RiSaveLine}
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    try {
                      const saved = await api.saveSettings({ ...settings, outputDir: outputDirDraft });
                      onSettingsChange(saved);
                      setOutputDirDraft(saved.outputDir);
                      onSettingsMsg({ text: "تم حفظ مسار المجلد.", tone: "success" });
                    } catch (err) {
                      reportErr(err, "تعذر حفظ المسار.");
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  حفظ
                </Button>
              </div>
            </section>

            <Divider />

            {/* Parallel Downloads */}
            <section className="space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-body-2-semibold text-text-primary">التحميل المتوازي</h3>
                <span className="text-caption-1-regular text-text-tertiary">
                  عدد المقاطع في وقت واحد
                </span>
              </div>
              <SegmentedControl
                aria-label="عدد التحميلات المتوازية"
                selectedKeys={[String(settings.maxConcurrentDownloads)]}
                onSelectionChange={async (keys) => {
                  const next = Number([...(keys as Set<string>)][0]);
                  if (!Number.isFinite(next) || next === settings.maxConcurrentDownloads) return;
                  setBusy(true);
                  try {
                    const saved = await api.saveSettings({ ...settings, maxConcurrentDownloads: next });
                    onSettingsChange(saved);
                    onSettingsMsg({
                      text: `تم ضبط التحميل المتوازي على ${next} مقاطع.`,
                      tone: "success",
                    });
                  } catch (err) {
                    reportErr(err, "تعذر حفظ الإعداد.");
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                <SegmentedControlItem id="2">2 (متوازن)</SegmentedControlItem>
                <SegmentedControlItem id="3">3 (موصى به)</SegmentedControlItem>
                <SegmentedControlItem id="5">5 (سريع)</SegmentedControlItem>
              </SegmentedControl>
            </section>

            <Divider />

            {/* YouTube Cookies */}
            <section className="space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-body-2-semibold text-text-primary">كوكيز يوتيوب</h3>
                <Chip variant="caption" color={settings.cookiesFile ? "lime" : "neutral"}>
                  {settings.cookiesFile ? "مفعّل" : "اختياري"}
                </Chip>
              </div>
              <p className="text-caption-1-regular text-text-tertiary">
                مطلوب فقط إذا طلب يوتيوب تأكيد تسجيل الدخول على شبكتك.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  type="button"
                  variant="secondary"
                  size="small"
                  leadingIcon={RiRestartLine}
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    try {
                      const res = await api.autoImportCookies();
                      if (res.found && res.settings) {
                        onSettingsChange(res.settings);
                        onSettingsMsg({ text: "تم استيراد ملف الكوكيز من Downloads.", tone: "success" });
                      } else {
                        onSettingsMsg({
                          text: "صدّر ملف cookies.txt من إضافة Get cookies.txt LOCALLY أولاً ثم أعد المحاولة.",
                          tone: "error",
                        });
                      }
                    } catch (err) {
                      reportErr(err, "تعذر استيراد ملف الكوكيز.");
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  استيراد من Downloads
                </Button>
                <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-button-default bg-background-primary-default px-3 text-body-2-medium text-text-secondary transition-colors hover:bg-background-secondary-default hover:text-text-primary">
                  <RiUpload2Line className="size-4 shrink-0" aria-hidden />
                  <span>اختيار ملف</span>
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
                        onSettingsMsg({ text: "تم حفظ ملف الكوكيز.", tone: "success" });
                      } catch (err) {
                        reportErr(err, "تعذر رفع ملف الكوكيز.");
                      } finally {
                        setBusy(false);
                      }
                    }}
                  />
                </label>
              </div>
            </section>

            <Divider />

            {/* Embedded yt-dlp engine updater */}
            <section className="flex flex-wrap items-center justify-between gap-3">
              <div className="min-w-0 flex-1 space-y-0.5">
                <h3 className="text-body-2-semibold text-text-primary">محرك يوتيوب (yt-dlp)</h3>
                <p className="text-caption-1-regular text-text-tertiary">
                  جميع المحركات مدمجة مسبقاً. حدّث yt-dlp عند تغيّر قيود يوتيوب ويعمل فوراً بدون إعادة تشغيل.
                </p>
              </div>
              <Button
                type="button"
                variant="secondary"
                size="small"
                leadingIcon={RiRefreshLine}
                data-testid="update-ytdlp-btn"
                disabled={busy}
                onClick={async () => {
                  setBusy(true);
                  try {
                    await api.updateYtDlp();
                    onSettingsMsg({
                      text: "تم تحديث محرك يوتيوب (yt-dlp) ويعمل فوراً.",
                      tone: "success",
                    });
                  } catch (err) {
                    reportErr(err, "تعذر تحديث محرك يوتيوب.");
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                تحديث المحرك
              </Button>
            </section>
          </>
        )}
      </ModalBody>
      <ModalFooter>
        <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
          إغلاق
        </Button>
      </ModalFooter>
    </Modal>
  );
};

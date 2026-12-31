import React, { useEffect, useState } from "react";
import {
  RiCpuLine,
  RiDeleteBinLine,
  RiFolderOpenLine,
  RiHardDrive2Line,
  RiRefreshLine,
  RiRestartLine,
  RiSaveLine,
  RiUpload2Line,
  RiYoutubeLine,
} from "@remixicon/react";
import { api } from "@/shared/api";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Button } from "@/shared/ui/base/buttons/button";
import { Divider } from "@/shared/ui/base/divider/divider";
import { Input } from "@/shared/ui/base/input/input";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/shared/ui/base/modal/modal";
import { Notification } from "@/shared/ui/base/notification/notification";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@/shared/ui/base/segmented-control/segmented-control";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { Tab, TabList, TabPanel, Tabs } from "@/shared/ui/base/tabs/tabs";
import type { AppSettings, PublicYoutubeAccount } from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";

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
      size="lg"
      aria-label="الإعدادات والحسابات"
    >
      <ModalHeader
        title="الإعدادات والحسابات"
        description="إدارة قنوات يوتيوب ومجلد الحفظ وسرعة التحميل ومحرك يوتيوب."
      />
      <ModalBody className="space-y-4 overscroll-contain">
        {!settings ? (
          loadError ? (
            <Notification
              status="error"
              title="تعذر تحميل الإعدادات"
              description={loadError}
              actions={[{ label: "إعادة المحاولة", onClick: onRetryLoad, variant: "primary" }]}
            />
          ) : (
            <div className="flex items-center justify-center gap-2.5 py-12 text-body-2-regular text-text-secondary">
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

            <Tabs defaultSelectedKey="channels">
              <TabList aria-label="أقسام الإعدادات">
                <Tab id="channels" icon={RiYoutubeLine} count={accounts.length}>
                  القنوات
                </Tab>
                <Tab id="storage" icon={RiHardDrive2Line}>
                  الحفظ والتحميل
                </Tab>
                <Tab id="engine" icon={RiCpuLine}>
                  التحميل من يوتيوب
                </Tab>
              </TabList>

              {/* Tab 1: Connected YouTube Channels */}
              <TabPanel id="channels" className="space-y-4 pt-1">
                <div className="flex items-center justify-between gap-2">
                  <div>
                    <h3 className="text-body-medium text-text-primary">قنوات يوتيوب المربوطة</h3>
                    <p className="text-caption-1-regular text-text-secondary">
                      اربط قناتك للنشر المباشر أو المجدول تلقائياً بعد التجهيز.
                    </p>
                  </div>
                  <Chip variant="caption" color={accounts.length > 0 ? "lime" : "neutral"}>
                    {accounts.length} {accounts.length === 1 ? "قناة" : "قنوات"}
                  </Chip>
                </div>

                {accounts.length === 0 ? (
                  <div className="rounded-xl border border-dashed border-border-button-default bg-background-secondary-default p-5 text-center text-body-2-regular text-text-tertiary">
                    لا توجد قنوات مربوطة حتى الآن.
                  </div>
                ) : (
                  <div className="space-y-2">
                    {accounts.map((acc) => (
                      <div
                        key={acc.id}
                        className="flex items-center justify-between gap-2 rounded-xl border border-border-button-default bg-background-secondary-default px-3.5 py-2.5"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <RiYoutubeLine className="size-4 shrink-0 text-status-rose-text" aria-hidden />
                          <span className="truncate text-body-2-medium text-text-primary">
                            {acc.channelTitle}
                          </span>
                        </div>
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
                  size="medium"
                  leadingIcon={RiYoutubeLine}
                  disabled={connecting || busy}
                  onClick={onConnectYoutube}
                  className="w-full"
                >
                  {connecting ? "جاري فتح صفحة Google…" : "ربط قناة يوتيوب جديدة"}
                </Button>
              </TabPanel>

              {/* Tab 2: Output Directory & Parallel Downloads */}
              <TabPanel id="storage" className="space-y-5 pt-1">
                <section className="space-y-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <h3 className="text-body-medium text-text-primary">مجلد حفظ المقاطع</h3>
                      <p className="text-caption-1-regular text-text-secondary">
                        تُحفظ الفيديوهات النهائية داخل هذا المسار تلقائياً.
                      </p>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        type="button"
                        variant="secondary"
                        size="small"
                        leadingIcon={RiFolderOpenLine}
                        disabled={busy}
                        onClick={async () => {
                          setBusy(true);
                          try {
                            const res = await api.pickLocalFolder();
                            if (!res.cancelled && res.path) {
                              const saved = await api.saveSettings({
                                ...settings,
                                outputDir: res.path,
                              });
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
                        variant="secondary"
                        size="small"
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
                      variant="primary"
                      size="medium"
                      leadingIcon={RiSaveLine}
                      disabled={busy}
                      onClick={async () => {
                        setBusy(true);
                        try {
                          const saved = await api.saveSettings({
                            ...settings,
                            outputDir: outputDirDraft,
                          });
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

                <section className="space-y-2.5">
                  <div>
                    <h3 className="text-body-medium text-text-primary">التحميل المتوازي</h3>
                    <p className="text-caption-1-regular text-text-secondary">
                      عدد المقاطع التي تُحمَّل في وقت واحد حسب سرعة اتصالك.
                    </p>
                  </div>
                  <SegmentedControl
                    aria-label="عدد التحميلات المتوازية"
                    selectedKeys={[String(settings.maxConcurrentDownloads)]}
                    onSelectionChange={async (keys) => {
                      const next = Number([...(keys as Set<string>)][0]);
                      if (!Number.isFinite(next) || next === settings.maxConcurrentDownloads) return;
                      setBusy(true);
                      try {
                        const saved = await api.saveSettings({
                          ...settings,
                          maxConcurrentDownloads: next,
                        });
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
              </TabPanel>

              {/* Tab 3: yt-dlp Engine & Cookies */}
              <TabPanel id="engine" className="space-y-5 pt-1">
                <section className="space-y-2.5">
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <h3 className="text-body-medium text-text-primary">كوكيز يوتيوب</h3>
                      <p className="text-caption-1-regular text-text-secondary">
                        مطلوب فقط إذا طلب يوتيوب تأكيد تسجيل الدخول على شبكتك.
                      </p>
                    </div>
                    <Chip variant="caption" color={settings.cookiesFile ? "lime" : "neutral"}>
                      {settings.cookiesFile ? "مفعّل" : "اختياري"}
                    </Chip>
                  </div>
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
                            onSettingsMsg({
                              text: "تم استيراد ملف الكوكيز من مجلد التنزيلات.",
                              tone: "success",
                            });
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
                      استيراد من مجلد التنزيلات
                    </Button>
                    <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-button-default bg-background-primary-default px-3 text-body-2-medium text-text-primary transition-colors hover:bg-background-primary-hover">
                      <RiUpload2Line className="size-4 shrink-0" aria-hidden />
                      <span>اختيار ملف يدوياً</span>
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

                <section className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border-button-default bg-background-secondary-default p-4">
                  <div className="min-w-0 flex-1 space-y-0.5">
                    <h3 className="text-body-medium text-text-primary">محرك يوتيوب (yt-dlp)</h3>
                    <p className="text-caption-1-regular text-text-secondary">
                      جميع المحركات مدمجة مسبقاً. حدّث المحرك عند تغيّر قيود يوتيوب ويعمل فوراً بدون إعادة تشغيل.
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
              </TabPanel>
            </Tabs>
          </>
        )}
      </ModalBody>
      <ModalFooter className="border-t border-separator-border pt-3">
        <Button type="button" variant="secondary" disabled={busy} onClick={onClose}>
          إغلاق
        </Button>
      </ModalFooter>
    </Modal>
  );
};

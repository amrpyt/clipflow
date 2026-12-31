import { useEffect, useState } from "react";
import { api, type UpdateInfo } from "@/shared/api";
import { localizeError } from "@/shared/lib/errorLocalization";
import { useUnmountedRef } from "@/shared/lib/useUnmountedRef";

export interface UpdateBannerState {
  tone: "info" | "error";
  text: string;
  technical?: string | null;
  canReload?: boolean;
}

/** App version, "is there a newer one", and the download-verify-restart flow. */
export function useAppUpdate(notify: (msg: string, tone?: "success" | "error") => void) {
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateBanner, setUpdateBanner] = useState<UpdateBannerState | null>(null);
  const [appVersion, setAppVersion] = useState<string>("");
  const [isDesktop, setIsDesktop] = useState<boolean>(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updatingApp, setUpdatingApp] = useState(false);
  const unmountedRef = useUnmountedRef();

  useEffect(() => {
    api
      .health()
      .then((h) => {
        if (h?.version) setAppVersion(h.version);
        if (typeof h?.desktop === "boolean") setIsDesktop(h.desktop);
      })
      .catch(() => {});
    api.checkUpdate().then(setUpdateInfo).catch(() => {});
  }, []);

  async function handleCheckUpdate(manual = false) {
    setCheckingUpdate(true);
    try {
      const info = await api.checkUpdate();
      setUpdateInfo(info);
      if (manual) {
        setUpdateBanner(null);
        notify(
          info.updateAvailable
            ? `تحديث جديد متاح: v${info.latestVersion}`
            : `أنت على أحدث إصدار (v${info.currentVersion})`,
        );
      }
    } catch (err) {
      if (manual) {
        const loc = localizeError(
          err instanceof Error ? err.message : "تعذر الاتصال بـ GitHub لفحص التحديثات",
        );
        notify(loc.friendly, "error");
      }
    } finally {
      setCheckingUpdate(false);
    }
  }

  async function handleApplyUpdate() {
    setUpdatingApp(true);
    setUpdateBanner({
      tone: "info",
      text: "جاري تنزيل التحديث والتحقق من التوقيع الرقمي وإعادة التشغيل تلقائياً…",
    });
    const prevVersion = appVersion;
    try {
      const res = await api.applyUpdate();
      if (!res.restarting) {
        setUpdatingApp(false);
        setUpdateBanner(null);
        notify(`أنت بالفعل على أحدث إصدار (v${res.latestVersion})`);
        return;
      }
      const targetVer = res.latestVersion;
      setUpdateBanner({
        tone: "info",
        text: `تم التحقق من التحديث v${targetVer} — جاري إعادة تشغيل ClipFlow…`,
      });
      const deadline = Date.now() + 65_000;
      let sawDisconnect = false;
      let oldVersionHits = 0;
      await new Promise((r) => setTimeout(r, 1200));
      while (Date.now() < deadline && !unmountedRef.current) {
        try {
          const h = await fetch("/api/health", {
            signal: AbortSignal.timeout(2000),
            cache: "no-store",
          }).then((r) => (r.ok ? r.json() : null));
          if (h?.ok) {
            if (!targetVer || h.version === targetVer) {
              window.location.reload();
              return;
            }
            if (sawDisconnect && prevVersion && h.version === prevVersion) {
              oldVersionHits += 1;
              if (oldVersionHits >= 3) {
                setUpdatingApp(false);
                setUpdateBanner({
                  tone: "error",
                  text: `تراجع التحديث التلقائي إلى الإصدار السابق (v${prevVersion}) لحماية البرنامج. يمكنك تنزيل الإصدار الجديد من GitHub مباشرة.`,
                });
                return;
              }
            }
          }
        } catch {
          sawDisconnect = true;
        }
        await new Promise((r) => setTimeout(r, 800));
      }
      setUpdatingApp(false);
      setUpdateBanner({
        tone: "error",
        text: "انتهت مهلة انتظار إعادة التشغيل التلقائي. اضغط «إعادة تحميل الصفحة» أو افتح ClipFlow مرة أخرى.",
        canReload: true,
      });
    } catch (err) {
      setUpdatingApp(false);
      const loc = localizeError(err instanceof Error ? err.message : "تعذر تطبيق التحديث التلقائي");
      setUpdateBanner({
        tone: "error",
        text: loc.friendly,
        technical: loc.technical,
      });
    }
  }

  return {
    appVersion,
    isDesktop,
    updateInfo,
    updateBanner,
    setUpdateBanner,
    checkingUpdate,
    updatingApp,
    handleCheckUpdate,
    handleApplyUpdate,
  };
}

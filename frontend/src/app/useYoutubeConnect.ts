import { useState } from "react";
import { api } from "@/shared/api";
import type { PublicYoutubeAccount } from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";
import { useUnmountedRef } from "@/shared/lib/useUnmountedRef";

/** Opens Google sign-in and waits until the new channel shows up in the account list. */
export function useYoutubeConnect({
  accounts,
  setAccounts,
  isDesktop,
  notify,
}: {
  accounts: PublicYoutubeAccount[];
  setAccounts: (accounts: PublicYoutubeAccount[]) => void;
  isDesktop: boolean;
  notify: (msg: string, tone?: "success" | "error") => void;
}) {
  const [connecting, setConnecting] = useState(false);
  const unmountedRef = useUnmountedRef();

  async function handleConnectYoutube() {
    setConnecting(true);
    try {
      const { url } = await api.getYoutubeAuthUrl();
      const popup = window.open(url, "_blank", "width=560,height=700");
      if (!popup && !isDesktop) {
        notify("منع المتصفح فتح نافذة Google. اسمح بالنوافذ المنبثقة ثم حاول مرة أخرى.", "error");
        return;
      }
      if (!popup && isDesktop) {
        notify("تم فتح تسجيل الدخول في متصفحك. أكمل ربط القناة وسنحدّث القائمة تلقائياً.");
      }
      const deadline = Date.now() + 90_000;
      const beforeSig = accounts.map((a) => `${a.id}:${a.channelTitle}`).join("|");
      let linked = false;
      while (Date.now() < deadline && !unmountedRef.current) {
        await new Promise((r) => setTimeout(r, 1500));
        if (unmountedRef.current) return;
        const fresh = await api.listAccounts().catch(() => null);
        if (fresh) {
          const freshSig = fresh.map((a) => `${a.id}:${a.channelTitle}`).join("|");
          if (fresh.length > accounts.length || freshSig !== beforeSig) {
            setAccounts(fresh);
            notify("تم ربط قناة يوتيوب.");
            linked = true;
            break;
          }
        }
        if (popup?.closed) break;
      }
      if (!linked && !unmountedRef.current) {
        const fresh = await api.listAccounts().catch(() => null);
        const freshSig = fresh?.map((a) => `${a.id}:${a.channelTitle}`).join("|") ?? "";
        if (fresh && (fresh.length > accounts.length || freshSig !== beforeSig)) {
          setAccounts(fresh);
          notify("تم ربط قناة يوتيوب.");
        }
      }
    } catch (err) {
      notify(
        localizeError(err instanceof Error ? err.message : "تعذر بدء ربط قناة يوتيوب").friendly,
        "error",
      );
    } finally {
      if (!unmountedRef.current) setConnecting(false);
    }
  }

  return { connecting, handleConnectYoutube };
}

import React, { useEffect, useRef, useState } from "react";
import {
  RiCheckboxCircleLine,
  RiExternalLinkLine,
  RiShieldKeyholeLine,
  RiUpload2Line,
} from "@remixicon/react";
import { api } from "@/shared/api";
import { Button } from "@/shared/ui/base/buttons/button";
import { Spinner } from "@/shared/ui/base/spinner/spinner";

interface Props {
  onResolved: () => void | Promise<void>;
  onNotify?: (msg: string) => void;
  actionLabel?: string;
}

/**
 * Shared 1-click YouTube bot-check & cookies recovery helper used on both DiscoverPage and QueuePage.
 */
export const CookiesRecoveryCard: React.FC<Props> = ({
  onResolved,
  onNotify,
  actionLabel = "إعادة المحاولة تلقائياً",
}) => {
  const [watching, setWatching] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const cancelledRef = useRef(false);

  useEffect(() => {
    cancelledRef.current = false;
    return () => {
      cancelledRef.current = true;
    };
  }, []);

  async function handleAutoWatch() {
    setWatching(true);
    setStatusMsg("صدّر الملف من إضافة كروم، وسيستورده البرنامج تلقائياً من مجلد Downloads.");
    try {
      const immediate = await api.autoImportCookies();
      if (cancelledRef.current) return;
      if (immediate.found) {
        onNotify?.("تم استيراد كوكيز يوتيوب تلقائياً.");
        setWatching(false);
        setStatusMsg(null);
        await onResolved();
        return;
      }
      for (let i = 0; i < 45; i++) {
        await new Promise((r) => setTimeout(r, 2000));
        if (cancelledRef.current) return;
        const res = await api.autoImportCookies().catch(() => ({ found: false }));
        if (cancelledRef.current) return;
        if (res.found) {
          onNotify?.("تم استيراد كوكيز يوتيوب تلقائياً.");
          setWatching(false);
          setStatusMsg(null);
          await onResolved();
          return;
        }
      }
      if (!cancelledRef.current) {
        setStatusMsg("لم يُعثر على cookies.txt في Downloads خلال 90 ثانية. يمكنك رفعه يدوياً.");
      }
    } catch (err) {
      if (!cancelledRef.current) {
        setStatusMsg(err instanceof Error ? err.message : "تعذر استيراد الكوكيز تلقائياً.");
      }
    } finally {
      if (!cancelledRef.current) {
        setWatching(false);
      }
    }
  }

  async function handleManualUpload(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setUploading(true);
    setStatusMsg(null);
    try {
      await api.uploadCookies(file);
      onNotify?.("تم حفظ ملف الكوكيز.");
      await onResolved();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "تعذر رفع ملف الكوكيز.");
    } finally {
      setUploading(false);
    }
  }

  return (
    <div
      role="region"
      aria-label="تجاوز التحقق الأمني من يوتيوب"
      className="space-y-3 rounded-2xl border border-border-button-default bg-status-yellow-background p-4 text-status-yellow-text"
    >
      <div className="flex items-start gap-2.5">
        <RiShieldKeyholeLine className="mt-0.5 size-4 shrink-0" aria-hidden />
        <div className="space-y-1">
          <p className="text-body-2-semibold text-text-primary">
            مطلوب كوكيز يوتيوب لتأكيد الهوية (مرة واحدة على هذا الجهاز)
          </p>
          <p className="text-caption-1-regular leading-relaxed text-text-secondary">
            ثبّت إضافة{" "}
            <a
              href="https://chromewebstore.google.com/detail/get-cookiestxt-locally/cclelndahbckbenkjhflpdbgdldlbecc"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-0.5 font-semibold text-text-primary underline underline-offset-2 hover:text-accent-600"
            >
              Get cookies.txt LOCALLY
              <RiExternalLinkLine className="size-3" aria-hidden />
            </a>{" "}
            في كروم وافتح يوتيوب واضغط <strong>Export</strong>، وسيستورد البرنامج الملف تلقائياً لإكمال{" "}
            <strong>{actionLabel}</strong>.
          </p>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="primary"
          size="small"
          leadingIcon={watching ? undefined : RiCheckboxCircleLine}
          disabled={watching || uploading}
          onClick={handleAutoWatch}
        >
          {watching && <Spinner size="xs" className="text-current" />}
          {watching ? "جاري انتظار ملف الكوكيز…" : `التقاط تلقائي + ${actionLabel}`}
        </Button>

        <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-button-default bg-background-primary-default px-3 text-body-2-medium text-text-primary transition-colors hover:bg-background-primary-hover">
          {uploading ? <Spinner size="xs" /> : <RiUpload2Line className="size-4" aria-hidden />}
          <span>رفع cookies.txt يدوياً</span>
          <input type="file" accept=".txt" className="hidden" onChange={handleManualUpload} />
        </label>
      </div>

      {statusMsg && <p className="text-caption-1-medium text-text-secondary">{statusMsg}</p>}
    </div>
  );
};

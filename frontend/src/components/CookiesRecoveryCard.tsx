import React, { useEffect, useRef, useState } from "react";
import { CheckCircle2, ExternalLink, Loader2, ShieldAlert, Upload } from "lucide-react";
import { api } from "../api";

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
    setStatusMsg("اضغط Export من الإضافة في كروم — البرنامج هيستورده تلقائياً من التنزيلات...");
    try {
      const immediate = await api.autoImportCookies();
      if (cancelledRef.current) return;
      if (immediate.found) {
        onNotify?.("تم استيراد كوكيز يوتيوب تلقائياً بنجاح!");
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
          onNotify?.("تم استيراد كوكيز يوتيوب تلقائياً بنجاح!");
          setWatching(false);
          setStatusMsg(null);
          await onResolved();
          return;
        }
      }
      if (!cancelledRef.current) {
        setStatusMsg("لم نجد ملف cookies.txt في التنزيلات خلال 90 ثانية — تقدر ترفعه يدوياً من الزر المجاور.");
      }
    } catch (err) {
      if (!cancelledRef.current) {
        setStatusMsg(err instanceof Error ? err.message : "تعذر استيراد الكوكيز تلقائياً");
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
      onNotify?.("تم حفظ ملف الكوكيز بنجاح!");
      await onResolved();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "فشل رفع ملف الكوكيز");
    } finally {
      setUploading(false);
    }
  }

  return (
    <div className="space-y-3 rounded-2xl border border-amber-200 bg-amber-50/90 p-3.5 text-xs text-amber-950">
      <div className="flex items-start gap-2.5">
        <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-amber-600" />
        <div className="space-y-1">
          <p className="font-bold text-amber-900">
            تخطّي حماية يوتيوب (مرة واحدة فقط على هذا الجهاز)
          </p>
          <p className="leading-relaxed text-amber-800">
            ثبّت إضافة{" "}
            <a
              href="https://chromewebstore.google.com/detail/get-cookiestxt-locally/cclelndahbckbenkjhflpdbgdldlbecc"
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-0.5 font-bold underline decoration-amber-500 hover:text-amber-950"
            >
              Get cookies.txt LOCALLY
              <ExternalLink className="h-3 w-3" />
            </a>{" "}
            في كروم وافتح يوتيوب واضغط <strong>Export</strong> — والبرنامج هيلقط الملف تلقائياً ويكمّل{" "}
            <strong>{actionLabel}</strong>.
          </p>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={watching || uploading}
          onClick={handleAutoWatch}
          className="inline-flex items-center gap-1.5 rounded-xl bg-amber-600 px-3.5 py-2 text-xs font-bold text-white shadow-sm hover:bg-amber-700 disabled:opacity-60"
        >
          {watching ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <CheckCircle2 className="h-3.5 w-3.5" />}
          {watching ? "جاري انتظار ملف الكوكيز..." : `التقاط تلقائي + ${actionLabel}`}
        </button>

        <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-amber-300 bg-white px-3 py-2 text-xs font-semibold text-amber-900 hover:bg-amber-100">
          {uploading ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Upload className="h-3.5 w-3.5" />}
          رفع cookies.txt يدوياً
          <input type="file" accept=".txt" className="hidden" onChange={handleManualUpload} />
        </label>
      </div>

      {statusMsg && <p className="text-[11px] font-medium text-amber-800">{statusMsg}</p>}
    </div>
  );
};

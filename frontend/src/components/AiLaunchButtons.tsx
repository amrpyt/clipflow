import React, { useState } from "react";
import { Check, Copy, ExternalLink, Loader2, Sparkles } from "lucide-react";
import { cx } from "@/utils/cx";

interface Props {
  /** Async factory returning the full prompt string to copy/send. */
  getPrompt: () => Promise<string>;
  onNotify: (msg: string) => void;
  compact?: boolean;
  labelPrefix?: string;
}

/**
 * 1-Click ChatGPT & Gemini workflow launcher:
 * Copies the full structured prompt to clipboard AND opens ChatGPT or Gemini immediately.
 */
export const AiLaunchButtons: React.FC<Props> = ({
  getPrompt,
  onNotify,
  compact = false,
  labelPrefix = "",
}) => {
  const [busy, setBusy] = useState<"chatgpt" | "gemini" | "copy" | null>(null);
  const [copied, setCopied] = useState(false);

  async function launch(target: "chatgpt" | "gemini" | "copy") {
    setBusy(target);
    try {
      const prompt = await getPrompt();
      await navigator.clipboard.writeText(prompt);
      if (target === "chatgpt") {
        // Pass ?q= directly when short enough for URL, otherwise clipboard is already ready for Ctrl+V
        const url =
          prompt.length <= 1800
            ? `https://chatgpt.com/?q=${encodeURIComponent(prompt)}`
            : "https://chatgpt.com/";
        window.open(url, "_blank", "noopener,noreferrer");
        onNotify("تم نسخ البرومبت وفتح ChatGPT — اضغط Ctrl+V لو النص طويل!");
      } else if (target === "gemini") {
        window.open("https://gemini.google.com/app", "_blank", "noopener,noreferrer");
        onNotify("تم نسخ البرومبت وفتح Gemini — اضغط Ctrl+V للإرسال!");
      } else {
        setCopied(true);
        onNotify("تم نسخ البرومبت للحافظة!");
        setTimeout(() => setCopied(false), 2200);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تجهيز البرومبت");
    } finally {
      setBusy(null);
    }
  }

  const baseCls = compact
    ? "inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 text-[11px] font-bold transition-colors disabled:opacity-50"
    : "inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-bold transition-colors disabled:opacity-50";

  return (
    <div className="inline-flex flex-wrap items-center gap-1.5">
      <button
        type="button"
        data-testid="open-chatgpt-btn"
        disabled={busy !== null}
        onClick={() => launch("chatgpt")}
        className={cx(baseCls, "bg-emerald-600 text-white shadow-xs hover:bg-emerald-700")}
      >
        {busy === "chatgpt" ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <ExternalLink className="h-3.5 w-3.5" />}
        {labelPrefix ? `${labelPrefix} ChatGPT` : "افتح في ChatGPT"}
      </button>

      <button
        type="button"
        data-testid="open-gemini-btn"
        disabled={busy !== null}
        onClick={() => launch("gemini")}
        className={cx(baseCls, "bg-indigo-600 text-white shadow-xs hover:bg-indigo-700")}
      >
        {busy === "gemini" ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Sparkles className="h-3.5 w-3.5" />}
        {labelPrefix ? `${labelPrefix} Gemini` : "افتح في Gemini"}
      </button>

      <button
        type="button"
        data-testid="copy-prompt-only-btn"
        disabled={busy !== null}
        onClick={() => launch("copy")}
        title="نسخ البرومبت فقط"
        className={cx(
          baseCls,
          "border border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-secondary-default hover:text-text-primary",
        )}
      >
        {copied ? <Check className="h-3.5 w-3.5 text-emerald-600" /> : <Copy className="h-3.5 w-3.5" />}
        {copied ? "تم النسخ" : "نسخ"}
      </button>
    </div>
  );
};

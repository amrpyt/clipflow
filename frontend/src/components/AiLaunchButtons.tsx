import React, { useState } from "react";
import {
  RiCheckLine,
  RiExternalLinkLine,
  RiFileCopyLine,
  RiLoader4Line,
  RiRobot2Line,
  RiSparkling2Line,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { cx } from "@/utils/cx";

interface Props {
  /** Async factory returning the full prompt string to copy/send. */
  getPrompt: () => Promise<string>;
  onNotify: (msg: string) => void;
  compact?: boolean;
  labelPrefix?: string;
  className?: string;
}

type AiTarget = "deepseek" | "chatgpt" | "gemini" | "copy";

/**
 * One-click DeepSeek, ChatGPT & Gemini workflow launcher built with BoardUI Button.
 * Copies the structured prompt to clipboard and opens the selected assistant in the default browser.
 */
export const AiLaunchButtons: React.FC<Props> = ({
  getPrompt,
  onNotify,
  compact = false,
  labelPrefix = "",
  className,
}) => {
  const [busy, setBusy] = useState<AiTarget | null>(null);
  const [copied, setCopied] = useState(false);

  async function launch(target: AiTarget) {
    setBusy(target);
    try {
      const prompt = await getPrompt();
      await navigator.clipboard.writeText(prompt);
      if (target === "deepseek") {
        window.open("https://chat.deepseek.com/", "_blank", "noopener,noreferrer");
        onNotify("تم نسخ البرومبت وفتح DeepSeek. اضغط Ctrl+V للإرسال.");
      } else if (target === "chatgpt") {
        const url =
          prompt.length <= 1800
            ? `https://chatgpt.com/?q=${encodeURIComponent(prompt)}`
            : "https://chatgpt.com/";
        window.open(url, "_blank", "noopener,noreferrer");
        onNotify("تم نسخ البرومبت وفتح ChatGPT. اضغط Ctrl+V عند الحاجة.");
      } else if (target === "gemini") {
        window.open("https://gemini.google.com/app", "_blank", "noopener,noreferrer");
        onNotify("تم نسخ البرومبت وفتح Gemini. اضغط Ctrl+V للإرسال.");
      } else {
        setCopied(true);
        onNotify("تم نسخ البرومبت.");
        window.setTimeout(() => setCopied(false), 2200);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تجهيز البرومبت. حاول مرة أخرى.");
    } finally {
      setBusy(null);
    }
  }

  const size = compact ? "small" : "medium";

  return (
    <div className={cx("inline-flex flex-wrap items-center gap-2", className)}>
      <Button
        type="button"
        variant="primary"
        size={size}
        data-testid="open-deepseek-btn"
        disabled={busy !== null}
        leadingIcon={busy === "deepseek" ? RiLoader4Line : RiRobot2Line}
        onClick={() => launch("deepseek")}
      >
        {labelPrefix ? `${labelPrefix} DeepSeek` : "فتح في DeepSeek"}
      </Button>

      <Button
        type="button"
        variant="secondary"
        size={size}
        data-testid="open-chatgpt-btn"
        disabled={busy !== null}
        leadingIcon={busy === "chatgpt" ? RiLoader4Line : RiExternalLinkLine}
        onClick={() => launch("chatgpt")}
      >
        {labelPrefix ? `${labelPrefix} ChatGPT` : "فتح في ChatGPT"}
      </Button>

      <Button
        type="button"
        variant="secondary"
        size={size}
        data-testid="open-gemini-btn"
        disabled={busy !== null}
        leadingIcon={busy === "gemini" ? RiLoader4Line : RiSparkling2Line}
        onClick={() => launch("gemini")}
      >
        {labelPrefix ? `${labelPrefix} Gemini` : "فتح في Gemini"}
      </Button>

      <Button
        type="button"
        variant="ghost"
        size={size}
        data-testid="copy-prompt-only-btn"
        disabled={busy !== null}
        leadingIcon={copied ? RiCheckLine : RiFileCopyLine}
        onClick={() => launch("copy")}
      >
        {copied ? "تم النسخ" : "نسخ البرومبت"}
      </Button>
    </div>
  );
};

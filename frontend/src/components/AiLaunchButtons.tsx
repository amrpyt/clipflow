import React, { useState } from "react";
import { RiCheckLine, RiFileCopyLine } from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Spinner } from "@/components/base/spinner/spinner";

interface Props {
  getPrompt: () => Promise<string> | string;
  onNotify: (msg: string) => void;
  compact?: boolean;
  label?: string;
  variant?: "primary" | "secondary";
}

/**
 * Single 1-click "Copy Prompt" button using BoardUI Button.
 */
export const AiLaunchButtons: React.FC<Props> = ({
  getPrompt,
  onNotify,
  compact = false,
  label = "نسخ البرومبت",
  variant = "primary",
}) => {
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    setBusy(true);
    try {
      const prompt = await getPrompt();
      if (!prompt || !prompt.trim()) {
        onNotify("لا يوجد محتوى جاهز للنسخ حالياً.");
        return;
      }
      let clipboardOk = true;
      try {
        await navigator.clipboard.writeText(prompt);
      } catch {
        clipboardOk = false;
      }
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
      onNotify(
        clipboardOk
          ? "تم نسخ البرومبت إلى الحافظة."
          : "تعذر النسخ التلقائي. انسخ النص يدوياً بـ Ctrl+C.",
      );
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تجهيز البرومبت.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <Button
      type="button"
      variant={variant}
      size={compact ? "small" : "medium"}
      leadingIcon={busy ? undefined : copied ? RiCheckLine : RiFileCopyLine}
      disabled={busy}
      onClick={handleCopy}
      data-testid="copy-prompt-btn"
    >
      {busy && <Spinner size="xs" className="text-current" />}
      {copied ? "تم النسخ" : label}
    </Button>
  );
};

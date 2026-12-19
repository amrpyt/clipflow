import React, { useState } from "react";
import {
  RiCheckLine,
  RiExternalLinkLine,
  RiFileCopyLine,
  RiRobot2Line,
  RiSparkling2Line,
} from "@remixicon/react";
import { Button } from "@/components/base/buttons/button";
import { Spinner } from "@/components/base/spinner/spinner";

interface Props {
  getPrompt: () => Promise<string> | string;
  onNotify: (msg: string) => void;
  compact?: boolean;
  labelPrefix?: string;
}

type ProviderKey = "deepseek" | "chatgpt" | "gemini" | "copy";

const PROVIDER_URLS: Record<Exclude<ProviderKey, "copy">, { name: string; url: string }> = {
  deepseek: { name: "DeepSeek", url: "https://chat.deepseek.com/" },
  chatgpt: { name: "ChatGPT", url: "https://chatgpt.com/" },
  gemini: { name: "Gemini", url: "https://gemini.google.com/app" },
};

/**
 * Unified 1-click AI launch controls (DeepSeek / ChatGPT / Gemini + Copy) using BoardUI Button.
 */
export const AiLaunchButtons: React.FC<Props> = ({
  getPrompt,
  onNotify,
  compact = false,
  labelPrefix,
}) => {
  const [busy, setBusy] = useState<ProviderKey | null>(null);
  const [copied, setCopied] = useState(false);

  async function launch(provider: ProviderKey) {
    setBusy(provider);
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

      if (provider === "copy") {
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
        onNotify(
          clipboardOk
            ? "تم نسخ البرومبت إلى الحافظة."
            : "تعذر النسخ التلقائي. انسخ النص يدوياً بـ Ctrl+C.",
        );
        return;
      }

      const target = PROVIDER_URLS[provider];
      window.open(target.url, "_blank", "noopener,noreferrer");
      onNotify(
        clipboardOk
          ? `تم نسخ البرومبت وفتح ${target.name}. الصق بـ Ctrl+V وأرسل.`
          : `تم فتح ${target.name}. انسخ البرومبت والصقه هناك.`,
      );
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تجهيز البرومبت.");
    } finally {
      setBusy(null);
    }
  }

  const size = compact ? "small" : "medium";
  const prefix = labelPrefix ? `${labelPrefix} ` : "فتح في ";

  return (
    <div className="flex flex-wrap items-center gap-2">
      <Button
        type="button"
        variant="primary"
        size={size}
        leadingIcon={busy === "deepseek" ? undefined : RiRobot2Line}
        disabled={busy !== null}
        onClick={() => launch("deepseek")}
        data-testid="open-deepseek-btn"
      >
        {busy === "deepseek" && <Spinner size="xs" className="text-current" />}
        {prefix}DeepSeek
      </Button>

      <Button
        type="button"
        variant="secondary"
        size={size}
        leadingIcon={busy === "chatgpt" ? undefined : RiExternalLinkLine}
        disabled={busy !== null}
        onClick={() => launch("chatgpt")}
        data-testid="open-chatgpt-btn"
      >
        {busy === "chatgpt" && <Spinner size="xs" />}
        {prefix}ChatGPT
      </Button>

      <Button
        type="button"
        variant="secondary"
        size={size}
        leadingIcon={busy === "gemini" ? undefined : RiSparkling2Line}
        disabled={busy !== null}
        onClick={() => launch("gemini")}
        data-testid="open-gemini-btn"
      >
        {busy === "gemini" && <Spinner size="xs" />}
        {prefix}Gemini
      </Button>

      <Button
        type="button"
        variant="secondary"
        size={size}
        leadingIcon={copied ? RiCheckLine : RiFileCopyLine}
        disabled={busy !== null}
        onClick={() => launch("copy")}
        data-testid="copy-prompt-btn"
      >
        {copied ? "تم النسخ" : "نسخ البرومبت"}
      </Button>
    </div>
  );
};

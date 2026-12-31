import { RiClipboardLine, RiMagicLine } from "@remixicon/react";
import { api } from "@/shared/api";
import { AiLaunchButtons } from "@/shared/ui/AiLaunchButtons";
import { Button } from "@/shared/ui/base/buttons/button";
import { Textarea } from "@/shared/ui/base/textarea/textarea";
import type { HookMoments } from "./useHookMoments";

interface Props {
  hooks: HookMoments;
  videoTitle: string;
  clipStartSec: number;
  clipEndSec: number;
  onNotify: (msg: string) => void;
}

/** Copy the AI prompt or auto-suggest, then paste the reply. */
export function HookExtractor({ hooks, videoTitle, clipStartSec, clipEndSec, onNotify }: Props) {
  const {
    aiPasteText,
    setAiPasteText,
    parsing,
    suggesting,
    ensureSegments,
    handleAutoSuggest,
    handleParseAiReply,
    handlePaste,
  } = hooks;

  return (
    <>
      <Button
        type="button"
        variant="primary"
        size="small"
        leadingIcon={RiMagicLine}
        disabled={suggesting}
        onClick={handleAutoSuggest}
      >
        {suggesting ? "جاري التحليل…" : "اقترح اللقطات"}
      </Button>

      <details>
        <summary className="cursor-pointer text-body-medium text-text-secondary">
          أو اختار بمساعدة برنامج ذكاء اصطناعي
        </summary>
        <div className="mt-2 space-y-2">
          <AiLaunchButtons
            compact
            label="نسخ برومبت الهوك"
            onNotify={onNotify}
            getPrompt={async () => {
              const segs = await ensureSegments();
              const { prompt } = await api.buildHookPrompt(
                videoTitle || "فيديو يوتيوب",
                clipStartSec,
                clipEndSec,
                3,
                segs,
              );
              return prompt;
            }}
          />
      {/* Step 2: Paste AI reply */}
      <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
        <Textarea
          label="الصق الرد هنا"
          rows={2}
          resize="none"
          data-testid="hook-ai-paste-input"
          value={aiPasteText}
          onChange={(val) => setAiPasteText(val)}
          onPaste={(e) => handlePaste(e.clipboardData.getData("text"))}
          placeholder={"HOOK: 12 | لحظة الاعتراف\nHOOK: 31-32 | الرد القاضي"}
          className="min-w-0 flex-1 font-mono"
        />
        <Button
          type="button"
          variant="secondary"
          size="medium"
          leadingIcon={RiClipboardLine}
          data-testid="hook-ai-parse-btn"
          disabled={parsing || !aiPasteText.trim()}
          onClick={handleParseAiReply}
        >
          تطبيق
        </Button>
      </div>
        </div>
      </details>
    </>
  );
}

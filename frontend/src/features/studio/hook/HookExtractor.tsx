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
      {/* Step 1: AI Hook Extractor */}
      <div className="space-y-2">
        <span className="block text-caption-1-semibold text-text-secondary">
          1. استخرج أقوى لقطات الهوك من هذا المقطع:
        </span>
        <div className="flex flex-wrap items-center gap-2">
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
          <Button
            type="button"
            variant="secondary"
            size="small"
            leadingIcon={RiMagicLine}
            disabled={suggesting}
            onClick={handleAutoSuggest}
          >
            {suggesting ? "جاري التحليل…" : "اقتراح تلقائي"}
          </Button>
        </div>
      </div>

      {/* Step 2: Paste AI reply */}
      <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
        <Textarea
          label="2. الصق رد الذكاء الاصطناعي هنا"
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
          variant="primary"
          size="medium"
          leadingIcon={RiClipboardLine}
          data-testid="hook-ai-parse-btn"
          disabled={parsing || !aiPasteText.trim()}
          onClick={handleParseAiReply}
        >
          تطبيق
        </Button>
      </div>
    </>
  );
}

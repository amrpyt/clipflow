import React, { useState } from "react";
import {
  RiEyeLine,
  RiEyeOffLine,
  RiMagicLine,
  RiSparkling2Line,
} from "@remixicon/react";
import { api } from "@/api";
import { AiLaunchButtons } from "@/components/AiLaunchButtons";
import { Chip } from "@/components/base/badges/chip";
import { Button } from "@/components/base/buttons/button";
import { Divider } from "@/components/base/divider/divider";
import { Input } from "@/components/base/input/input";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@/components/base/segmented-control/segmented-control";
import { Switch } from "@/components/base/switch/switch";
import { Textarea } from "@/components/base/textarea/textarea";
import type {
  ClipPromptOptions,
  ParsedClipRange,
  PromptVideoFormat,
  TranscriptSegment,
} from "@/types";

interface Props {
  videoTitle: string;
  segments: TranscriptSegment[];
  onImportClips: (clips: ParsedClipRange[]) => void;
  onNotify: (msg: string) => void;
}

const DEFAULT_GOAL = "أقوى الحوارات واللحظات ذات الاحتفاظ العالي بالمشاهد";

const DURATION_PLACEHOLDERS: Record<PromptVideoFormat, string> = {
  long: "مثال: 10-20 دقيقة",
  shorts: "مثال: 30-55 ثانية",
  mixed: "مثال: طويل 12 دقيقة + شورتس 45 ثانية",
};

/**
 * All-in-One Dynamic AI Prompt Studio ("الزتونة"):
 * Configures Long/Shorts/Mixed format, duration, hooks-per-clip, and SEO in one place,
 * launches DeepSeek / ChatGPT / Gemini, and parses the full structured reply back into ready cards.
 */
export const AiPromptStudio: React.FC<Props> = ({
  videoTitle,
  segments,
  onImportClips,
  onNotify,
}) => {
  const [options, setOptions] = useState<ClipPromptOptions>({
    videoFormat: "long",
    durationHint: "",
    clipCount: 5,
    includeHooks: true,
    hookCountPerClip: 3,
    includeSeo: true,
    extraNotes: "",
  });
  const [goal, setGoal] = useState(DEFAULT_GOAL);
  const [previewPrompt, setPreviewPrompt] = useState<string | null>(null);
  const [aiReply, setAiReply] = useState("");
  const [parsing, setParsing] = useState(false);

  async function buildCurrentPrompt(): Promise<string> {
    const { prompt } = await api.buildClipPrompt(videoTitle, goal.trim() || DEFAULT_GOAL, segments, options);
    return prompt;
  }

  async function togglePreview() {
    if (previewPrompt !== null) {
      setPreviewPrompt(null);
      return;
    }
    try {
      const prompt = await buildCurrentPrompt();
      setPreviewPrompt(prompt);
    } catch {
      onNotify("تعذر معاينة البرومبت. حاول مرة أخرى.");
    }
  }

  async function handleApplyAiReply() {
    if (!aiReply.trim()) {
      onNotify("الصق رد DeepSeek أو ChatGPT أو Gemini أولاً.");
      return;
    }
    setParsing(true);
    try {
      const { clips } = await api.parseBulk(aiReply.trim());
      if (clips.length === 0) {
        onNotify("لم يُعثر على توقيتات صالحة في النص. انسخ بلوك المقاطع من رد الذكاء الاصطناعي.");
        return;
      }
      onImportClips(clips);
      setAiReply("");
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تحليل رد الذكاء الاصطناعي.");
    } finally {
      setParsing(false);
    }
  }

  return (
    <section
      data-testid="ai-prompt-studio"
      className="space-y-4 rounded-2xl border border-border-button-default bg-background-primary-default p-4 shadow-xs"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <RiSparkling2Line className="size-4 shrink-0 text-accent-600" aria-hidden />
          <h4 className="text-body-medium text-text-primary">
            برومبت استخراج المقاطع والهوكس (خطوة واحدة)
          </h4>
        </div>
        <div className="flex items-center gap-2">
          <Chip variant="caption" color="purple">
            {options.includeHooks ? "مقاطع + هوكس" : "مقاطع فقط"}
            {options.includeSeo ? " + SEO" : ""}
          </Chip>
          <Button
            type="button"
            variant="ghost"
            size="xs"
            leadingIcon={previewPrompt !== null ? RiEyeOffLine : RiEyeLine}
            onClick={togglePreview}
          >
            {previewPrompt !== null ? "إخفاء المعاينة" : "معاينة البرومبت"}
          </Button>
        </div>
      </div>

      {/* Format Selector: Long vs Shorts vs Mixed */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="text-caption-1-semibold text-text-secondary">صيغة المقاطع المطلوبة</span>
        <SegmentedControl
          aria-label="صيغة المقاطع المطلوبة"
          data-testid="prompt-format-control"
          selectedKeys={[options.videoFormat]}
          onSelectionChange={(keys) => {
            const next = [...(keys as Set<string>)][0] as PromptVideoFormat | undefined;
            if (next) setOptions((prev) => ({ ...prev, videoFormat: next }));
          }}
        >
          <SegmentedControlItem id="long">فيديو طويل 16:9</SegmentedControlItem>
          <SegmentedControlItem id="shorts">شورتس 9:16</SegmentedControlItem>
          <SegmentedControlItem id="mixed">مختلط</SegmentedControlItem>
        </SegmentedControl>
      </div>

      {/* Dynamic Controls Grid */}
      <div className="grid gap-3 sm:grid-cols-3">
        <Input
          label="المدة المستهدفة"
          placeholder={DURATION_PLACEHOLDERS[options.videoFormat]}
          value={options.durationHint}
          onChange={(val) => setOptions((prev) => ({ ...prev, durationHint: val }))}
          data-testid="prompt-duration-input"
        />
        <Input
          label="عدد المقاطع المطلوبة"
          type="number"
          min={0}
          max={20}
          placeholder="5 (أو 0 لكل المقاطع)"
          value={String(options.clipCount)}
          onChange={(val) => {
            const parsed = Number.parseInt(val, 10);
            setOptions((prev) => ({
              ...prev,
              clipCount: Number.isFinite(parsed) ? Math.max(0, Math.min(20, parsed)) : 5,
            }));
          }}
          data-testid="prompt-count-input"
        />
        <Input
          label="الهدف والأسلوب"
          placeholder="مثال: أقوى المناظرات والردود"
          value={goal}
          onChange={(val) => setGoal(val)}
          data-testid="prompt-goal-input"
        />
      </div>

      {/* Interactive Switches: Include Hooks + Include SEO */}
      <div className="flex flex-wrap items-center gap-5 rounded-xl bg-background-secondary-default px-3.5 py-2.5">
        <Switch
          size="sm"
          isSelected={options.includeHooks}
          onChange={(val) => setOptions((prev) => ({ ...prev, includeHooks: val }))}
          data-testid="prompt-include-hooks-switch"
        >
          <span className="text-caption-1-semibold text-text-primary">
            تضمين {options.hookCountPerClip} لقطات هوك داخل كل مقطع
          </span>
        </Switch>

        <Switch
          size="sm"
          isSelected={options.includeSeo}
          onChange={(val) => setOptions((prev) => ({ ...prev, includeSeo: val }))}
          data-testid="prompt-include-seo-switch"
        >
          <span className="text-caption-1-semibold text-text-primary">
            تضمين الوصف والوسوم (SEO)
          </span>
        </Switch>
      </div>

      <Input
        label="توجيهات إضافية (اختياري)"
        placeholder="مثال: تجنّب المقدمات الطويلة وركّز على الأسئلة الصادمة"
        value={options.extraNotes}
        onChange={(val) => setOptions((prev) => ({ ...prev, extraNotes: val }))}
      />

      {/* Step 1: Launch DeepSeek / ChatGPT / Gemini */}
      <div className="space-y-2">
        <p className="text-caption-1-semibold text-text-secondary">
          1. انسخ البرومبت وافتح المساعد المفضل:
        </p>
        <AiLaunchButtons
          compact
          getPrompt={buildCurrentPrompt}
          onNotify={onNotify}
        />
      </div>

      {previewPrompt !== null && (
        <pre
          dir="auto"
          className="max-h-48 overflow-y-auto overscroll-contain rounded-xl border border-separator-border bg-background-secondary-default p-3 text-caption-1-regular whitespace-pre-wrap text-text-secondary"
        >
          {previewPrompt.slice(0, 2200)}
          {previewPrompt.length > 2200 ? "\n… (يستكمل باقي الترانسكريبت عند النسخ)" : ""}
        </pre>
      )}

      <Divider />

      {/* Step 2: One-Shot Paste Back -> Ready Clip Cards with Hooks + SEO */}
      <div className="space-y-2">
        <Textarea
          label="2. الصق رد الذكاء الاصطناعي هنا للتحويل الفوري إلى بطاقات جاهزة"
          rows={3}
          resize="none"
          placeholder={"=== CLIP 1 ===\nCLIP: 01:10:00 - 01:25:00 | عنوان المقطع\nHOOK: 01:12:10 - 01:12:16 | أقوى لحظة"}
          value={aiReply}
          onChange={(val) => setAiReply(val)}
          data-testid="ai-reply-paste-textarea"
        />
        <div className="flex justify-end">
          <Button
            type="button"
            variant="primary"
            size="small"
            leadingIcon={RiMagicLine}
            disabled={parsing || !aiReply.trim()}
            onClick={handleApplyAiReply}
            data-testid="apply-ai-reply-btn"
          >
            تحويل إلى بطاقات بالهوكس والوصف
          </Button>
        </div>
      </div>
    </section>
  );
};

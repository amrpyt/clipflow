import React, { useState } from "react";
import {
  RiArrowLeftLine,
  RiArrowRightLine,
  RiCheckLine,
  RiEyeLine,
  RiEyeOffLine,
  RiMagicLine,
  RiSparkling2Line,
} from "@remixicon/react";
import { api } from "@/shared/api";
import { AiLaunchButtons } from "@/shared/ui/AiLaunchButtons";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { Modal, ModalBody, ModalFooter, ModalHeader } from "@/shared/ui/base/modal/modal";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@/shared/ui/base/segmented-control/segmented-control";
import { Switch } from "@/shared/ui/base/switch/switch";
import { Textarea } from "@/shared/ui/base/textarea/textarea";
import type {
  ClipPromptOptions,
  ParsedClipRange,
  PromptVideoFormat,
  TranscriptSegment,
} from "@/shared/types";
import { cx } from "@/shared/lib/cx";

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

const WIZARD_STEPS = [
  { id: 1, title: "1. الإعدادات" },
  { id: 2, title: "2. نسخ البرومبت" },
  { id: 3, title: "3. لصق الرد" },
] as const;

/**
 * Clean 3-Step AI Prompt Wizard:
 * Renders a compact launcher card inline inside the clip row so the main Studio screen stays
 * ultra-clean, and opens a focused 3-step BoardUI Modal Wizard (Configure -> Copy -> Paste & Apply).
 */
export const AiPromptStudio: React.FC<Props> = ({
  videoTitle,
  segments,
  onImportClips,
  onNotify,
}) => {
  const [open, setOpen] = useState(false);
  const [step, setStep] = useState<1 | 2 | 3>(1);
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
    const { prompt } = await api.buildClipPrompt(
      videoTitle,
      goal.trim() || DEFAULT_GOAL,
      segments,
      options,
    );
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
      onNotify("الصق رد الذكاء الاصطناعي أولاً.");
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
      setOpen(false);
      setStep(1);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تحليل رد الذكاء الاصطناعي.");
    } finally {
      setParsing(false);
    }
  }

  return (
    <>
      {/* Compact inline launcher so the Studio card stays clean and uncluttered */}
      <section
        data-testid="ai-prompt-studio"
        className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border-button-default bg-background-secondary-default px-4 py-3"
      >
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex size-9 shrink-0 items-center justify-center rounded-xl bg-accent-600/12 text-accent-600">
            <RiSparkling2Line className="size-4.5" aria-hidden />
          </div>
          <div className="min-w-0">
            <h4 className="text-body-2-semibold text-text-primary">
              ويزرد استخراج المقاطع والهوكس تلقائياً
            </h4>
            <p className="text-caption-1-regular text-text-secondary">
              اضبط الصيغة ← انسخ البرومبت ← الصق الرد لتحويله فوراً لبطاقات جاهزة بالهوكس والوصف.
            </p>
          </div>
        </div>

        <Button
          type="button"
          variant="primary"
          size="small"
          leadingIcon={RiMagicLine}
          data-testid="open-prompt-wizard-btn"
          onClick={() => {
            setStep(1);
            setPreviewPrompt(null);
            setOpen(true);
          }}
        >
          فتح الويزرد
        </Button>
      </section>

      {/* Focused 3-Step BoardUI Modal Wizard */}
      <Modal
        isOpen={open}
        onOpenChange={(next) => {
          setOpen(next);
          if (!next) setPreviewPrompt(null);
        }}
        size="lg"
        aria-label="ويزرد استخراج المقاطع والهوكس"
      >
        <ModalHeader
          title="ويزرد استخراج المقاطع والهوكس"
          description="ثلاث خطوات سريعة لاستخراج أقوى المقاطع ولقطات الهوك والوصف دفعة واحدة."
        />
        <ModalBody className="space-y-4">
          {/* Stepper Bar */}
          <div
            data-testid="ai-prompt-wizard-modal"
            className="grid grid-cols-3 gap-2 rounded-xl border border-separator-border bg-background-secondary-default p-1.5"
          >
            {WIZARD_STEPS.map((s) => {
              const active = step === s.id;
              const done = step > s.id;
              return (
                <button
                  key={s.id}
                  type="button"
                  onClick={() => setStep(s.id)}
                  className={cx(
                    "flex cursor-pointer items-center justify-center gap-1.5 rounded-lg px-2.5 py-2 text-caption-1-semibold transition-colors",
                    active
                      ? "bg-background-primary-default text-accent-600 shadow-xs"
                      : done
                        ? "text-status-lime-text hover:bg-background-primary-hover"
                        : "text-text-secondary hover:text-text-primary",
                  )}
                >
                  {done && <RiCheckLine className="size-3.5 shrink-0" aria-hidden />}
                  <span>{s.title}</span>
                </button>
              );
            })}
          </div>

          {/* STEP 1: Configure Format, Duration, Goal, Hooks & SEO */}
          {step === 1 && (
            <div className="space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <span className="text-caption-1-semibold text-text-secondary">
                  صيغة المقاطع المطلوبة
                </span>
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
            </div>
          )}

          {/* STEP 2: Copy Prompt */}
          {step === 2 && (
            <div className="space-y-4">
              <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-separator-border bg-background-secondary-default p-6 text-center">
                <p className="text-body-2-medium text-text-primary">
                  البرومبت جاهز ومعه كامل نص الفيديو بالتوقيت الدقيق.
                </p>
                <p className="max-w-md text-caption-1-regular text-text-secondary">
                  اضغط «نسخ البرومبت» ثم الصقه في أي أداة ذكاء اصطناعي تفضلها، وبعدها انتقل للخطوة
                  التالية للصق الرد.
                </p>
                <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                  <AiLaunchButtons
                    label="نسخ البرومبت"
                    getPrompt={buildCurrentPrompt}
                    onNotify={onNotify}
                  />
                  <Button
                    type="button"
                    variant="secondary"
                    size="medium"
                    leadingIcon={previewPrompt !== null ? RiEyeOffLine : RiEyeLine}
                    onClick={togglePreview}
                  >
                    {previewPrompt !== null ? "إخفاء المعاينة" : "معاينة البرومبت"}
                  </Button>
                </div>
              </div>

              {previewPrompt !== null && (
                <pre
                  dir="auto"
                  className="max-h-52 overflow-y-auto overscroll-contain rounded-xl border border-separator-border bg-background-secondary-default p-3 text-caption-1-regular whitespace-pre-wrap text-text-secondary"
                >
                  {previewPrompt.slice(0, 2200)}
                  {previewPrompt.length > 2200 ? "\n… (يستكمل باقي الترانسكريبت عند النسخ)" : ""}
                </pre>
              )}
            </div>
          )}

          {/* STEP 3: Paste AI Reply -> Create Ready Cards */}
          {step === 3 && (
            <div className="space-y-3">
              <Textarea
                label="الصق رد الذكاء الاصطناعي هنا"
                rows={6}
                resize="none"
                placeholder={
                  "=== CLIP 1 ===\nCLIP: 01:10:00 - 01:25:00 | عنوان المقطع\nHOOK: 01:12:10 - 01:12:16 | أقوى لحظة"
                }
                value={aiReply}
                onChange={(val) => setAiReply(val)}
                data-testid="ai-reply-paste-textarea"
              />
              <p className="text-caption-1-regular text-text-secondary">
                سيتم استخراج كل المقاطع مع توقيتاتها ولقطات الهوك والوصف والوسوم وإضافتها تلقائياً
                كبطاقات جاهزة في الاستوديو.
              </p>
            </div>
          )}
        </ModalBody>
        <ModalFooter className="flex items-center justify-between border-t border-separator-border pt-3">
          <div>
            {step > 1 ? (
              <Button
                type="button"
                variant="secondary"
                size="small"
                leadingIcon={RiArrowRightLine}
                onClick={() => setStep((s) => (s === 3 ? 2 : 1))}
              >
                السابق
              </Button>
            ) : (
              <Button type="button" variant="secondary" size="small" onClick={() => setOpen(false)}>
                إغلاق
              </Button>
            )}
          </div>

          <div className="flex items-center gap-2">
            {step === 1 && (
              <Button
                type="button"
                variant="primary"
                size="small"
                trailingIcon={RiArrowLeftLine}
                data-testid="wizard-next-step-btn"
                onClick={() => setStep(2)}
              >
                التالي: نسخ البرومبت
              </Button>
            )}
            {step === 2 && (
              <Button
                type="button"
                variant="primary"
                size="small"
                trailingIcon={RiArrowLeftLine}
                data-testid="wizard-next-step-btn"
                onClick={() => setStep(3)}
              >
                التالي: لصق الرد
              </Button>
            )}
            {step === 3 && (
              <Button
                type="button"
                variant="primary"
                size="small"
                leadingIcon={RiMagicLine}
                disabled={parsing || !aiReply.trim()}
                onClick={handleApplyAiReply}
                data-testid="apply-ai-reply-btn"
              >
                {parsing ? "جاري التحويل…" : "تحويل إلى بطاقات"}
              </Button>
            )}
          </div>
        </ModalFooter>
      </Modal>
    </>
  );
};

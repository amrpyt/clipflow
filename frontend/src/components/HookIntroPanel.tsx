import React, { useRef, useState } from "react";
import { ClipboardPaste, Plus, Trash2, Wand2, Zap } from "lucide-react";
import { api } from "@/api";
import { AiLaunchButtons } from "@/components/AiLaunchButtons";
import {
  fmtTime,
  type CornerPosition,
  type HookIntroConfig,
  type HookTransition,
  type HookVisualFilter,
  type TranscriptSegment,
} from "@/types";

interface Props {
  config: HookIntroConfig;
  videoTitle: string;
  videoUrl?: string;
  clipStartSec: number;
  clipEndSec: number;
  segments: TranscriptSegment[];
  onChange: (next: HookIntroConfig) => void;
  onNotify: (msg: string) => void;
}

export function createDefaultHookIntro(): HookIntroConfig {
  return {
    enabled: false,
    moments: [],
    badgeText: "تشاهدون في هذه الحلقة 🔥",
    badgePosition: "topRight",
    visualFilter: "cinematicContrast",
    transition: "whiteFlash",
  };
}

/**
 * Modular Progressive-Disclosure Hook Intro Panel ("تشاهدون في هذه الحلقة 🔥")
 * Supports 1-click ChatGPT/Gemini Round-Trip (auto-fetching transcript scoped to clip range),
 * instant local auto-suggestion, and full manual editing.
 */
export const HookIntroPanel: React.FC<Props> = ({
  config,
  videoTitle,
  videoUrl,
  clipStartSec,
  clipEndSec,
  segments,
  onChange,
  onNotify,
}) => {
  const [aiPasteText, setAiPasteText] = useState("");
  const [parsing, setParsing] = useState(false);
  const [suggesting, setSuggesting] = useState(false);
  const transcriptCacheRef = useRef<{ url: string; promise: Promise<TranscriptSegment[]> } | null>(null);
  const pasteTokenRef = useRef(0);
  const configRef = useRef(config);
  configRef.current = config;
  const scopeRef = useRef("");
  scopeRef.current = `${videoUrl?.trim() || ""}|${clipStartSec}|${clipEndSec}`;

  async function ensureSegments(): Promise<TranscriptSegment[]> {
    if (segments.length > 0) return segments;
    const url = videoUrl?.trim();
    if (url) {
      if (transcriptCacheRef.current?.url === url) return transcriptCacheRef.current.promise;
      onNotify("جاري سحب ترانسكريبت المقطع المحدد تلقائياً...");
      const promise = api.fetchTranscript(url).then((res) => res.segments ?? []);
      transcriptCacheRef.current = { url, promise };
      try {
        return await promise;
      } catch (err) {
        if (transcriptCacheRef.current?.promise === promise) transcriptCacheRef.current = null;
        throw err;
      }
    }
    return [];
  }

  async function handleAutoSuggest() {
    const scope = scopeRef.current;
    setSuggesting(true);
    try {
      const segs = await ensureSegments();
      if (segs.length === 0) {
        onNotify("لا يوجد ترانسكريبت لهذا الفيديو — تقدر تضيف لقطات الهوك يدوياً.");
        return;
      }
      const { moments } = await api.suggestHooks(segs, clipStartSec, clipEndSec, 3);
      if (scopeRef.current !== scope) return;
      if (moments.length === 0) {
        onNotify("لم يتم العثور على لقطات كافية داخل هذا النطاق — جرب إضافتها يدوياً أو عبر ChatGPT.");
      } else {
        onChange({ ...configRef.current, enabled: true, moments });
        onNotify(`تم اقتراح ${moments.length} لقطات هوك من داخل نطاق المقطع فقط!`);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر اقتراح الهوكات");
    } finally {
      setSuggesting(false);
    }
  }

  async function handleParseAiReply() {
    if (!aiPasteText.trim()) return;
    const scope = scopeRef.current;
    ++pasteTokenRef.current;
    setParsing(true);
    try {
      const { moments } = await api.parseHooks(aiPasteText.trim(), clipStartSec, clipEndSec);
      if (scopeRef.current !== scope) return;
      if (moments.length === 0) {
        onNotify("لم يتم العثور على توقيتات داخل نطاق المقطع المحدد — تأكد إن التوقيتات بين البداية والنهاية.");
      } else {
        onChange({ ...configRef.current, enabled: true, moments });
        setAiPasteText("");
        onNotify(`تم استخراج ${moments.length} لقطات هوك من داخل نطاق المقطع بنجاح!`);
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : "تعذر تحليل الرد");
    } finally {
      setParsing(false);
    }
  }

  function addManualMoment() {
    const base = Math.max(clipStartSec + 10, (config.moments.at(-1)?.endSec ?? clipStartSec + 10) + 15);
    onChange({
      ...config,
      enabled: true,
      moments: [...config.moments, { startSec: base, endSec: base + 4, label: `لقطة هوك #${config.moments.length + 1}` }],
    });
  }

  return (
    <div className="rounded-2xl border border-border-button-default bg-background-secondary-default/50 p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label className="inline-flex cursor-pointer items-center gap-2 text-xs font-bold text-text-primary">
          <input
            type="checkbox"
            data-testid="hook-intro-toggle"
            checked={config.enabled}
            onChange={(e) => onChange({ ...config, enabled: e.target.checked })}
            className="h-4 w-4 accent-accent-600"
          />
          <Zap className="h-3.5 w-3.5 text-amber-500" />
          <span>انترو هوك (تشاهدون في هذا الفيديو)</span>
          {config.enabled && config.moments.length > 0 && (
            <span className="rounded-full bg-accent-100 px-2 py-0.5 text-[10px] font-bold text-accent-700">
              {config.moments.length} لقطات
            </span>
          )}
        </label>
        <span className="text-[11px] text-text-tertiary">فلتر سينمائي + شارة + فلاش ترانزيشن</span>
      </div>

      {config.enabled && (
        <div className="mt-3 space-y-3 border-t border-separator-border pt-3">
          {/* Step 1: Send to ChatGPT / Gemini OR Auto-Suggest locally */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[11px] font-bold text-text-secondary">
              1) استخرج أقوى لقطات الهوك:
            </span>
            <div className="flex flex-wrap items-center gap-1.5">
              <AiLaunchButtons
                compact
                labelPrefix="هوكات بـ"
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
              <button
                type="button"
                disabled={suggesting}
                onClick={handleAutoSuggest}
                className="inline-flex items-center gap-1 rounded-xl border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[11px] font-bold text-amber-800 hover:bg-amber-100 disabled:opacity-50"
              >
                <Wand2 className="h-3.5 w-3.5" />
                {suggesting ? "جاري التحليل..." : "اقتراح تلقائي"}
              </button>
            </div>
          </div>

          {/* Step 2: Paste ChatGPT/Gemini reply back */}
          <div className="space-y-1.5">
            <label className="text-[11px] font-bold text-text-secondary">
              2) الصق رد ChatGPT / Gemini هنا (البرنامج هيفهم التوقيتات تلقائياً):
            </label>
            <div className="flex gap-2">
              <textarea
                rows={2}
                data-testid="hook-ai-paste-input"
                value={aiPasteText}
                onChange={(e) => setAiPasteText(e.target.value)}
                onPaste={(e) => {
                  const pasted = e.clipboardData.getData("text");
                  if (pasted && /\d{1,2}:\d{2}/.test(pasted)) {
                    const token = ++pasteTokenRef.current;
                    const scope = scopeRef.current;
                    setTimeout(async () => {
                      try {
                        const { moments } = await api.parseHooks(pasted.trim(), clipStartSec, clipEndSec);
                        if (moments.length > 0 && scopeRef.current === scope && pasteTokenRef.current === token) {
                          onChange({ ...configRef.current, enabled: true, moments });
                          setAiPasteText("");
                          onNotify(`تم استخراج وتطبيق ${moments.length} لقطات هوك من داخل نطاق المقطع تلقائياً!`);
                        }
                      } catch {
                        // user can still click تطبيق manually
                      }
                    }, 50);
                  }
                }}
                placeholder={"HOOK: 03:12 - 03:17 | لحظة الاعتراف\nHOOK: 08:45 - 08:50 | الرد القاضي"}
                className="flex-1 rounded-xl border border-border-button-default bg-background-primary-default p-2 font-mono text-[11px] text-text-primary outline-none focus:border-accent-500"
              />
              <button
                type="button"
                data-testid="hook-ai-parse-btn"
                disabled={parsing || !aiPasteText.trim()}
                onClick={handleParseAiReply}
                className="inline-flex shrink-0 items-center gap-1 rounded-xl bg-accent-600 px-3 py-2 text-xs font-bold text-white hover:bg-accent-700 disabled:opacity-40"
              >
                <ClipboardPaste className="h-3.5 w-3.5" />
                تطبيق
              </button>
            </div>
          </div>

          {/* Active Hook Moments List */}
          <div className="space-y-1.5">
            <div className="flex items-center justify-between">
              <span className="text-[11px] font-bold text-text-secondary">
                لقطات الانترو ({config.moments.length}):
              </span>
              <button
                type="button"
                onClick={addManualMoment}
                className="inline-flex items-center gap-1 rounded-lg border border-border-button-default bg-background-primary-default px-2 py-1 text-[11px] font-semibold text-accent-700 hover:bg-accent-50"
              >
                <Plus className="h-3 w-3" />
                إضافة لقطة يدوياً
              </button>
            </div>

            {config.moments.length > 0 && (
              <div className="space-y-1.5">
                {config.moments.map((m, idx) => (
                  <div
                    key={idx}
                    className="flex flex-wrap items-center gap-2 rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs"
                  >
                    <span className="rounded-md bg-accent-50 px-1.5 py-0.5 font-mono text-[10px] font-bold text-accent-700">
                      #{idx + 1}
                    </span>
                    <span dir="ltr" className="font-mono text-[11px] font-semibold text-text-primary">
                      {fmtTime(m.startSec)} → {fmtTime(m.endSec)}
                    </span>
                    <span className="flex-1 truncate text-[11px] text-text-tertiary">
                      {m.label || "لقطة هوك"}
                    </span>
                    <button
                      type="button"
                      onClick={() =>
                        onChange({
                          ...config,
                          moments: config.moments.filter((_, i) => i !== idx),
                        })
                      }
                      className="rounded-lg p-1 text-text-placeholder hover:bg-rose-50 hover:text-rose-600"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* Dynamic Style Controls (Badge Text, Corner, Visual Filter, Transition) */}
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-4">
            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              نص الشارة
              <input
                type="text"
                value={config.badgeText}
                onChange={(e) => onChange({ ...config, badgeText: e.target.value })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              />
            </label>

            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              مكان الشارة
              <select
                value={config.badgePosition}
                onChange={(e) => onChange({ ...config, badgePosition: e.target.value as CornerPosition })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              >
                <option value="topRight">أعلى اليمين</option>
                <option value="topLeft">أعلى اليسار</option>
                <option value="bottomRight">أسفل اليمين</option>
                <option value="bottomLeft">أسفل اليسار</option>
              </select>
            </label>

            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              فلتر الهوك
              <select
                value={config.visualFilter}
                onChange={(e) => onChange({ ...config, visualFilter: e.target.value as HookVisualFilter })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              >
                <option value="cinematicContrast">سينمائي حاد</option>
                <option value="dramaticNoir">درامي غامق</option>
                <option value="warmHighlight">دافئ ذهبي</option>
                <option value="none">بدون فلتر</option>
              </select>
            </label>

            <label className="space-y-1 text-[11px] font-semibold text-text-secondary">
              حركة الانتقال
              <select
                value={config.transition}
                onChange={(e) => onChange({ ...config, transition: e.target.value as HookTransition })}
                className="w-full rounded-xl border border-border-button-default bg-background-primary-default px-2.5 py-1.5 text-xs text-text-primary"
              >
                <option value="whiteFlash">فلاش أبيض ⚡</option>
                <option value="fastDipToBlack">ومضة سوداء سريعة</option>
                <option value="crossfade">تلاشي ناعم</option>
              </select>
            </label>
          </div>
        </div>
      )}
    </div>
  );
};

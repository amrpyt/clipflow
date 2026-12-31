import { Input } from "@/shared/ui/base/input/input";
import { Switch } from "@/shared/ui/base/switch/switch";
import type { CaptionStyle, CompositionDocument } from "@/shared/types";
import { DEFAULT_CAPTION_STYLE } from "@/features/editor/captionCues";
import { opacityToPct, pctToOpacity } from "@/features/editor/geometry";
import { CaptionCueEditor } from "@/features/editor/CaptionCueEditor";

interface Props {
  doc: CompositionDocument;
  onUpdateCaptions: (patch: Partial<CaptionStyle>) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
}

/** Caption style and timed cues. */
export function CaptionsTab({
  doc,
  onUpdateCaptions,
  onBeginInteraction,
  onCommitInteraction,
}: Props) {
  const rangeGesture = {
    onPointerDown: onBeginInteraction,
    onPointerUp: onCommitInteraction,
    onPointerCancel: onCommitInteraction,
    onFocus: onBeginInteraction,
    onBlur: onCommitInteraction,
  };
  const textGesture = { onFocus: onBeginInteraction, onBlur: onCommitInteraction };

  const cap: CaptionStyle = doc.captions ?? { ...DEFAULT_CAPTION_STYLE, cues: [] };
  return (
    <div className="flex flex-col gap-3">
      <div className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2.5">
        <Switch
          size="sm"
          data-testid="captions-enabled-toggle"
          isSelected={cap.enabled}
          onChange={(checked) => onUpdateCaptions({ enabled: checked })}
          className="w-full justify-between"
        >
          <span className="text-caption-1-semibold text-text-primary">
            حرق الترجمة داخل الفيديو
          </span>
        </Switch>
      </div>

      <Input
        label="نص تجريبي لمعاينة الشكل فقط"
        size="small"
        data-testid="caption-sample-input"
        onFocus={onBeginInteraction}
        onBlur={onCommitInteraction}
        value={cap.sampleText}
        onChange={(val) => onUpdateCaptions({ sampleText: val })}
        placeholder="مثال لشكل الخط والخلفية..."
      />

      <div className="flex flex-col gap-1">
        <div className="flex justify-between text-caption-1-semibold text-text-primary">
          <span>حجم الخط</span>
          <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
            {cap.fontSize}px
          </span>
        </div>
        <input
          type="range"
          {...rangeGesture}
          min={24}
          max={76}
          step={2}
          value={cap.fontSize}
          onChange={(e) => onUpdateCaptions({ fontSize: Number(e.target.value) })}
          className="w-full accent-accent-600"
        />
      </div>

      <div className="flex flex-col gap-1">
        <div className="flex justify-between text-caption-1-semibold text-text-primary">
          <span>الموضع الرأسي</span>
          <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
            {Math.round(cap.positionY * 100)}%
          </span>
        </div>
        <input
          type="range"
          {...rangeGesture}
          min={15}
          max={92}
          step={1}
          value={Math.round(cap.positionY * 100)}
          onChange={(e) => onUpdateCaptions({ positionY: Number(e.target.value) / 100 })}
          className="w-full accent-accent-600"
        />
      </div>

      <div className="flex flex-col gap-1">
        <div className="flex justify-between text-caption-1-semibold text-text-primary">
          <span>شفافية خلفية الترجمة</span>
          <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
            {opacityToPct(cap.bgOpacity)}%
          </span>
        </div>
        <input
          type="range"
          {...rangeGesture}
          min={0}
          max={100}
          step={5}
          value={opacityToPct(cap.bgOpacity)}
          onChange={(e) => onUpdateCaptions({ bgOpacity: pctToOpacity(Number(e.target.value)) })}
          className="w-full accent-accent-600"
        />
      </div>

      <div className="grid grid-cols-2 gap-2">
        <label className="flex items-center justify-between rounded-xl border border-separator-border bg-background-secondary-default px-2.5 py-1.5 text-caption-1-semibold text-text-primary">
          <span>لون النص</span>
          <input
            type="color"
            {...textGesture}
            value={cap.textColor}
            onChange={(e) => onUpdateCaptions({ textColor: e.target.value })}
            className="h-6 w-8 cursor-pointer rounded border border-border-button-default bg-background-primary-default"
          />
        </label>
        <label className="flex items-center justify-between rounded-xl border border-separator-border bg-background-secondary-default px-2.5 py-1.5 text-caption-1-semibold text-text-primary">
          <span>لون الخلفية</span>
          <input
            type="color"
            {...textGesture}
            value={cap.bgColor}
            onChange={(e) => onUpdateCaptions({ bgColor: e.target.value })}
            className="h-6 w-8 cursor-pointer rounded border border-border-button-default bg-background-primary-default"
          />
        </label>
      </div>

      <CaptionCueEditor
        cues={cap.cues ?? []}
        onChange={(cues) => onUpdateCaptions({ cues })}
      />
    </div>
  );

}

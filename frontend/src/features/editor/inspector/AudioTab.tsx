import { Switch } from "@/shared/ui/base/switch/switch";
import type { AudioPolicy, CompositionDocument, SilenceConfig } from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import {
  detectSilencePresetId,
  SILENCE_PRESET_CONFIGS,
  SILENCE_PRESET_OPTIONS,
} from "@/shared/lib/silencePresets";

interface Props {
  doc: CompositionDocument;
  onUpdateAudio: (patch: Partial<AudioPolicy>) => void;
  onUpdateSilence: (patch: Partial<SilenceConfig>) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
}

/** Volume and dead-air removal. */
export function AudioTab({
  doc,
  onUpdateAudio,
  onUpdateSilence,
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
  const activeSilenceId = detectSilencePresetId(doc.silence);

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-col gap-1.5">
        <div className="text-caption-1-semibold text-text-primary">قص السكتات تلقائياً</div>
        <div className="grid grid-cols-3 gap-1">
          {SILENCE_PRESET_OPTIONS.map((p) => {
            const active = activeSilenceId === p.id;
            return (
              <button
                key={p.id}
                type="button"
                onClick={() => onUpdateSilence(SILENCE_PRESET_CONFIGS[p.id])}
                className={cx(
                  "cursor-pointer rounded-lg border px-2 py-1.5 text-[14px] font-semibold transition-colors",
                  active
                    ? "border-accent-500 bg-accent-600 text-white"
                    : "border-border-button-default bg-background-primary-default text-text-secondary hover:bg-background-primary-hover",
                )}
              >
                {p.label}
              </button>
            );
          })}
        </div>
      </div>

      <div className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2.5">
        <Switch
          size="sm"
          isSelected={doc.audioPolicy.normalize}
          onChange={(checked) => onUpdateAudio({ normalize: checked })}
          className="w-full justify-between"
        >
          <span className="text-caption-1-semibold text-text-primary">
            توحيد مستوى الصوت (dynaudnorm)
          </span>
        </Switch>
      </div>

      <div className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2.5">
        <Switch
          size="sm"
          isSelected={doc.audioPolicy.mute}
          onChange={(checked) => onUpdateAudio({ mute: checked })}
          className="w-full justify-between"
        >
          <span className="text-caption-1-semibold text-text-primary">كتم الصوت (Mute)</span>
        </Switch>
      </div>

      <div className="flex flex-col gap-1">
        <div className="flex justify-between text-caption-1-semibold text-text-primary">
          <span>تضخيم الصوت (Gain)</span>
          <span dir="ltr" className="font-mono tabular-nums text-text-secondary">
            {doc.audioPolicy.gainDb > 0 ? `+${doc.audioPolicy.gainDb}` : doc.audioPolicy.gainDb} dB
          </span>
        </div>
        <input
          type="range"
          {...rangeGesture}
          min={-18}
          max={18}
          step={1}
          value={doc.audioPolicy.gainDb}
          onChange={(e) => onUpdateAudio({ gainDb: Number(e.target.value) })}
          className="w-full accent-accent-600"
        />
      </div>
    </div>

  );
}

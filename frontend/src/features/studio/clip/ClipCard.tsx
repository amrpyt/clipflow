import { parseTimeInput } from "@/features/studio/discoverModel";
import type { ClipRow } from "@/features/studio/clipRow";
import type { ClipContext } from "./clipContext";
import { ClipHeader } from "./ClipHeader";
import { ClipSourceInput } from "./ClipSourceInput";
import { ClipFields, ClipShape } from "./ClipFields";
import { TranscriptPanel } from "./TranscriptPanel";
import { ClipTimeline } from "./ClipTimeline";
import { ClipOutput } from "./ClipOutput";

export function ClipCard({
  row,
  idx,
  studio,
}: {
  row: ClipRow;
  idx: number;
  studio: ClipContext;
}) {
  const folded = studio.rowCount > 1 && !!row.folded;
  const parsedFrom = parseTimeInput(row.fromText);
  const parsedTo = parseTimeInput(row.toText);
  const part = { row, idx, parsedFrom, parsedTo, studio };
  // Shown on the closed panel, so a profile cannot switch something on unseen.
  const chosen = [
    studio.compositions.find((c) => c.templateId === row.templateId)?.name,
    studio.accounts.find((a) => a.id === row.targetAccountId)?.channelTitle,
    row.hookIntro.enabled && "هوك",
    row.autoPublish.enabled && "نشر تلقائي",
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <article
      data-testid={`clip-row-${idx}`}
      className="space-y-4 rounded-3xl border border-border-button-default bg-background-primary-default p-5 shadow-xs"
    >
      <ClipHeader {...part} />

      {folded && (
        <p className="text-caption-1-regular text-text-secondary">
          {studio.accounts.find((a) => a.id === row.targetAccountId)?.channelTitle || "بدون قناة"} ·{" "}
          {studio.compositions.find((c) => c.templateId === row.templateId)?.name || "بدون قالب"} ·{" "}
          {row.autoPublish.enabled ? "نشر تلقائي" : "نشر يدوي"}
        </p>
      )}

      <div hidden={folded} className="space-y-4">
        <ClipSourceInput {...part} />
        <ClipFields {...part} />
        <ClipTimeline {...part} />
        <details className="rounded-2xl border border-separator-border px-4 py-3">
          <summary className="cursor-pointer text-body-medium text-text-primary">
            إضافات
            <span className="ms-2 text-body-2-medium text-text-secondary">
              {chosen || "قالب، هوك، نشر"}
            </span>
          </summary>
          <div className="mt-4 space-y-4">
            <ClipShape {...part} />
            {row.sourceKind === "youtube" && row.meta && <TranscriptPanel {...part} />}
            <ClipOutput {...part} />
          </div>
        </details>
      </div>
    </article>
  );
}

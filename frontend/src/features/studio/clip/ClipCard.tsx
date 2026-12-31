import { parseTimeInput } from "@/features/studio/discoverModel";
import type { ClipRow } from "@/features/studio/clipRow";
import type { ClipContext } from "./clipContext";
import { ClipHeader } from "./ClipHeader";
import { ClipSourceInput } from "./ClipSourceInput";
import { ClipFields } from "./ClipFields";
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
        <h3 className="text-body-medium text-text-primary">١. المصدر</h3>
        <ClipSourceInput {...part} />
        <ClipFields {...part}>
          <ClipTimeline {...part} />
        </ClipFields>
        <ClipOutput {...part} />
      </div>
    </article>
  );
}

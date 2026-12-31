import { AutoPublishPanel } from "@/features/studio/AutoPublishPanel";
import { HookIntroPanel } from "@/features/studio/hook/HookIntroPanel";
import { Button } from "@/shared/ui/base/buttons/button";
import { validateClipRange } from "@/features/studio/discoverModel";
import type { ClipPartProps } from "./clipContext";

/** Editor preview, hook intro and auto publish. */
export function ClipOutput({ row, idx, parsedFrom, parsedTo, studio }: ClipPartProps) {
  const { updateRow, handleSelectRowChannel, accounts, compositions, onNotify, onConnectYoutube, onEditFrame } = studio;
  if (row.downloadOnly) return null;
  return (
    <>
      {/* Template Preview Strip */}
      {row.sourceKind === "youtube" && row.url.trim() && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-separator-border bg-background-secondary-default px-3.5 py-2.5 text-caption-1-semibold">
          <span className="text-text-primary">
            {compositions.find((c) => c.templateId === row.templateId)?.name || "بدون قالب"}
            {row.templateId &&
              (row.templateSource === "manual" ? " · اختيار يدوي" : " · ربط القناة")}
            {row.hookIntro.enabled && " · مقدمة"}
            {row.autoPublish.enabled && " · نشر تلقائي"}
          </span>
          {row.mode === "range" &&
          (parsedFrom == null ||
            parsedTo == null ||
            !validateClipRange(parsedFrom, parsedTo, row.meta?.durationSec || null)) ? (
            <span className="text-status-rose-text">حدّد بداية ونهاية صحيحة للمعاينة</span>
          ) : (
            <Button
              type="button"
              variant="secondary"
              size="xs"
              data-testid={`edit-frame-${idx}`}
              onClick={() => onEditFrame(row.id)}
            >
              معاينة المقطع في المحرر
            </Button>
          )}
        </div>
      )}

      <div
        className={
          row.hookIntro.enabled || row.autoPublish.enabled
            ? "grid gap-3"
            : "grid items-start gap-3 lg:grid-cols-2"
        }
      >
        <HookIntroPanel
          config={row.hookIntro}
          videoTitle={row.title || row.meta?.title || row.localFileName || `مقطع #${idx + 1}`}
          videoUrl={row.sourceKind === "youtube" ? row.url : undefined}
          localFilePath={row.sourceKind === "local" ? row.localFilePath : undefined}
          clipStartSec={row.mode === "range" ? parsedFrom ?? 0 : 0}
          clipEndSec={
            row.mode === "range"
              ? parsedTo ??
                (row.sourceKind === "local"
                  ? row.localDurationSec
                  : row.meta?.durationSec ?? 0)
              : row.sourceKind === "local"
                ? row.localDurationSec
                : row.meta?.durationSec ?? 0
          }
          segments={row.segments ?? []}
          onChange={(nextHook) => updateRow(row.id, { hookIntro: nextHook })}
          onNotify={onNotify}
        />

        <AutoPublishPanel
          draft={row.autoPublish}
          accounts={accounts}
          selectedAccountId={row.targetAccountId}
          onSelectAccount={(accId) => handleSelectRowChannel(row, accId)}
          onConnectYoutube={onConnectYoutube}
          onChange={(nextAp) => updateRow(row.id, { autoPublish: nextAp })}
        />
      </div>
    </>
  );
}

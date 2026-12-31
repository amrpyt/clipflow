import { RiFilmLine, RiScissorsLine, RiYoutubeLine } from "@remixicon/react";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@/shared/ui/base/segmented-control/segmented-control";
import type { ClipPartProps } from "./clipContext";

/** Which part of the video to take. */
export function ClipFields({ row, idx, studio }: ClipPartProps) {
  const { updateRow, handleSmartPasteIntoRow } = studio;
  return (
    <>
      <div className="grid gap-3 sm:grid-cols-12">
        <div className="space-y-1 sm:col-span-6">
          <span className="block text-body-2-medium text-text-secondary">نوع القص</span>
          <SegmentedControl
            aria-label={`نوع القص للمقطع ${idx + 1}`}
            selectedKeys={[row.mode]}
            onSelectionChange={(keys) => {
              const next = [...(keys as Set<string>)][0] as "range" | "full" | undefined;
              if (next) updateRow(row.id, { mode: next });
            }}
            className="w-full"
          >
            <SegmentedControlItem
              id="range"
              data-testid={`row-mode-range-${idx}`}
              className="flex-1"
            >
              <span className="inline-flex items-center gap-1 text-caption-1-semibold">
                <RiScissorsLine className="size-3.5" aria-hidden />
                جزء محدد
              </span>
            </SegmentedControlItem>
            <SegmentedControlItem
              id="full"
              data-testid={`row-mode-full-${idx}`}
              className="flex-1"
            >
              <span className="inline-flex items-center gap-1 text-caption-1-semibold">
                <RiFilmLine className="size-3.5" aria-hidden />
                الفيديو كامل
              </span>
            </SegmentedControlItem>
          </SegmentedControl>
        </div>

        {row.mode === "range" && (
          <div className="grid grid-cols-2 gap-2.5 sm:col-span-6">
            <Input
              label="من (البداية)"
              inputDir="ltr"
              data-testid={`row-from-${idx}`}
              value={row.fromText}
              onChange={(val) => updateRow(row.id, { fromText: val })}
              onPaste={(e) => handleSmartPasteIntoRow(row, e)}
              placeholder="00:00"
              inputClassName="text-center font-mono tabular-nums"
            />
            <Input
              label="إلى (النهاية)"
              inputDir="ltr"
              data-testid={`row-to-${idx}`}
              value={row.toText}
              onChange={(val) => updateRow(row.id, { toText: val })}
              onPaste={(e) => handleSmartPasteIntoRow(row, e)}
              placeholder="10:00"
              inputClassName="text-center font-mono tabular-nums"
            />
          </div>
        )}

      </div>
    </>
  );
}

/** Title, template and target channel: the settings most clips leave alone. */
export function ClipShape({ row, idx, studio }: ClipPartProps) {
  const { updateRow, handleSmartPasteIntoRow, handleSelectRowChannel, accounts, compositions, onConnectYoutube } = studio;
  return (
    <>
      <Input
        label="عنوان المقطع (اختياري)"
        data-testid={`row-title-${idx}`}
        value={row.title}
        onChange={(val) => updateRow(row.id, { title: val })}
        onPaste={(e) => handleSmartPasteIntoRow(row, e)}
        placeholder="أدخل عنواناً أو الصق توقيتاً جاهزاً"
      />
      <div className="grid gap-3 sm:grid-cols-2">
        <FormSelect
          label="قالب هذا الفيديو"
          data-testid={`row-template-${idx}`}
          value={row.templateId}
          onChange={(val) =>
            updateRow(row.id, { templateId: val, templateSource: "manual" })
          }
          options={[
            { value: "", label: "زي ما هو (من غير قالب)" },
            ...compositions.map((c) => ({ value: c.templateId, label: c.name })),
          ]}
        />

        {row.templateId && compositions.length > 1 && (
          <div className="space-y-1.5">
            <span className="block text-caption-1-semibold text-text-secondary">
              ونسخة كمان بكل قالب تختاره (النشر التلقائي للأولى بس)
            </span>
            <div className="flex flex-wrap gap-1.5">
              {compositions
                .filter((c) => c.templateId !== row.templateId)
                .map((c) => {
                  const chosen = row.extraTemplateIds ?? [];
                  const on = chosen.includes(c.templateId);
                  return (
                    <Button
                      key={c.templateId}
                      type="button"
                      size="xs"
                      variant={on ? "primary" : "secondary"}
                      aria-pressed={on}
                      data-testid={`row-extra-template-${idx}-${c.templateId}`}
                      onClick={() =>
                        updateRow(row.id, {
                          extraTemplateIds: on
                            ? chosen.filter((id) => id !== c.templateId)
                            : [...chosen, c.templateId],
                        })
                      }
                    >
                      {c.name}
                    </Button>
                  );
                })}
            </div>
          </div>
        )}

        <div className="space-y-1">
          {accounts.length > 0 ? (
            <FormSelect
              label="قناة النشر (اختياري)"
              data-testid={`row-channel-${idx}`}
              value={row.targetAccountId}
              onChange={(val) => handleSelectRowChannel(row, val)}
              options={[
                { value: "", label: "تحديد عند النشر" },
                ...accounts.map((acc) => ({ value: acc.id, label: acc.channelTitle })),
              ]}
            />
          ) : (
            <>
              <span className="block text-body-2-medium text-text-secondary">
                قناة النشر (اختياري)
              </span>
              <Button
                type="button"
                variant="secondary"
                size="medium"
                leadingIcon={RiYoutubeLine}
                data-testid={`row-connect-channel-${idx}`}
                onClick={onConnectYoutube}
                className="w-full"
              >
                ربط قناة يوتيوب للنشر المباشر
              </Button>
            </>
          )}
        </div>
      </div>
    </>
  );
}

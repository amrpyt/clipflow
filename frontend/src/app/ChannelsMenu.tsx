import { useState } from "react";
import { RiAddLine, RiCheckboxCircleLine, RiDeleteBinLine, RiYoutubeLine } from "@remixicon/react";
import { api } from "@/shared/api";
import { Button } from "@/shared/ui/base/buttons/button";
import { Popover, PopoverHeader, PopoverTrigger } from "@/shared/ui/base/popover/popover";
import type { PublicYoutubeAccount } from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";

/** Header popover listing the linked YouTube channels. */
export function ChannelsMenu({
  accounts,
  connecting,
  onConnect,
  onRemoved,
  notify,
}: {
  accounts: PublicYoutubeAccount[];
  connecting: boolean;
  onConnect: () => void;
  onRemoved: (id: string) => void;
  notify: (msg: string, tone?: "success" | "error") => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <PopoverTrigger isOpen={open} onOpenChange={setOpen}>
      <Button
        type="button"
        variant={accounts.length > 0 ? "secondary" : "primary"}
        size="small"
        leadingIcon={accounts.length > 0 ? RiCheckboxCircleLine : RiYoutubeLine}
        data-testid="channels-menu-btn"
        disabled={connecting}
      >
        {accounts.length > 0 ? `قنواتي (${accounts.length})` : "ربط قناة يوتيوب"}
      </Button>
      <Popover placement="bottom end" showArrow className="w-80">
        <div data-testid="channels-menu" className="space-y-3">
          <PopoverHeader
            title={`قنوات يوتيوب المربوطة (${accounts.length})`}
            description={
              accounts.length === 0
                ? "اربط قناة واحدة أو أكثر لاختيار قناة النشر لكل مقطع."
                : "اختر القناة المناسبة لكل مقطع من داخل الاستوديو."
            }
          />

          {accounts.length > 0 && (
            <div className="max-h-48 space-y-1.5 overflow-y-auto overscroll-contain">
              {accounts.map((acc) => (
                <div
                  key={acc.id}
                  className="flex items-center justify-between gap-2 rounded-xl border border-separator-border bg-background-secondary-default px-2.5 py-2"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <RiYoutubeLine
                      className="size-4 shrink-0 text-status-rose-text"
                      aria-hidden
                    />
                    <span className="truncate text-body-2-medium text-text-primary">
                      {acc.channelTitle}
                    </span>
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="xs"
                    iconOnly
                    leadingIcon={RiDeleteBinLine}
                    aria-label={`فصل قناة ${acc.channelTitle}`}
                    onClick={async () => {
                      try {
                        await api.deleteAccount(acc.id);
                        onRemoved(acc.id);
                        notify(`تم فصل قناة «${acc.channelTitle}».`);
                      } catch (err) {
                        notify(
                          localizeError(
                            err instanceof Error ? err.message : "تعذر فصل القناة",
                          ).friendly,
                          "error",
                        );
                      }
                    }}
                  />
                </div>
              ))}
            </div>
          )}

          <Button
            type="button"
            variant="primary"
            size="small"
            leadingIcon={RiAddLine}
            data-testid="connect-new-channel-btn"
            disabled={connecting}
            onClick={() => {
              setOpen(false);
              onConnect();
            }}
            className="w-full"
          >
            ربط قناة يوتيوب جديدة
          </Button>

          <p className="rounded-lg bg-background-secondary-default px-2.5 py-2 text-caption-1-regular leading-relaxed text-text-tertiary">
            إذا ظهرت شاشة تحذير من Google اختر <strong>إعدادات متقدمة ← المتابعة</strong>{" "}
            (سلوك معتاد للتطبيقات المحلية).
          </p>
        </div>
      </Popover>
    </PopoverTrigger>
  );
}

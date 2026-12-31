import {
  RiAddCircleLine,
  RiFilmLine,
  RiLayoutMasonryLine,
  RiSettings3Line,
  RiStackLine,
} from "@remixicon/react";
import { Counter } from "@/shared/ui/base/badges/counter";
import { cx } from "@/shared/lib/cx";

export type Place = "studio" | "production" | "library" | "templates" | "settings";

const ITEMS: { id: Place; label: string; Icon: typeof RiFilmLine }[] = [
  { id: "studio", label: "فيديو جديد", Icon: RiAddCircleLine },
  { id: "production", label: "الطابور", Icon: RiStackLine },
  { id: "library", label: "مكتبتي", Icon: RiFilmLine },
  { id: "templates", label: "القوالب", Icon: RiLayoutMasonryLine },
  { id: "settings", label: "الإعدادات", Icon: RiSettings3Line },
];

/** The one place to move around the app. */
export function AppSidebar({
  current,
  queueCount,
  onGo,
}: {
  current: Place;
  queueCount: number;
  onGo: (place: Place) => void;
}) {
  return (
    <nav
      aria-label="التنقل الرئيسي"
      className="sticky top-16 flex h-[calc(100vh-4rem)] w-24 shrink-0 flex-col gap-1 border-e border-separator-border p-2"
    >
      {ITEMS.map(({ id, label, Icon }) => {
        const selected = current === id;
        return (
          <button
            key={id}
            type="button"
            data-testid={`nav-${id}`}
            aria-current={selected ? "page" : undefined}
            onClick={() => onGo(id)}
            className={cx(
              "relative flex cursor-pointer flex-col items-center gap-1 rounded-xl px-1 py-3 text-body-2-medium transition-colors outline-none",
              "focus-visible:ring-2 focus-visible:ring-border-focus-ring",
              id === "settings" && "mt-auto",
              selected
                ? "bg-accent-600 text-white"
                : "text-text-secondary hover:bg-background-primary-hover hover:text-text-primary",
            )}
          >
            <Icon className="size-5" aria-hidden />
            {label}
            {id === "production" && queueCount > 0 && (
              <span className="absolute end-1 top-1">
                <Counter color="neutral" className="tabular-nums">
                  {queueCount}
                </Counter>
              </span>
            )}
          </button>
        );
      })}
    </nav>
  );
}

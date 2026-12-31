import { RiAddLine, RiEqualizer2Line, RiStarFill } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import type { AutomationProfile } from "@/shared/types";

/** One-click automation profiles above the cards. */
export function ProfileStrip({
  profiles,
  selectedProfileId,
  applyProfileToAllRows,
  onOpenProfiles,
}: {
  profiles: AutomationProfile[];
  selectedProfileId: string;
  applyProfileToAllRows: (profile: AutomationProfile) => void;
  onOpenProfiles: (editId?: string | null) => void;
}) {
  if (profiles.length === 0) return null;
  const selectedProfile = profiles.find((p) => p.id === selectedProfileId) ?? null;
  return (
    <>
      {/* Automation Profile Strip */}
      <section
        data-testid="automation-profile-strip"
        className="flex flex-wrap items-center justify-between gap-2.5 rounded-2xl border border-border-button-default bg-background-primary-default px-4 py-3 shadow-xs"
      >
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1.5 text-caption-1-semibold text-text-secondary">
            <RiEqualizer2Line className="size-4 text-accent-600" aria-hidden />
            بروفايل الأوتوميشن:
          </span>
          {profiles.length === 0 ? (
            <span className="text-caption-1-regular text-text-secondary">
              أنشئ بروفايلاً لحفظ القناة والقالب والسكتات والنشر التلقائي بضغطة واحدة
            </span>
          ) : (
            profiles.map((p) => {
              const active = selectedProfileId === p.id;
              return (
                <Button
                  key={p.id}
                  type="button"
                  variant={active ? "primary" : "secondary"}
                  size="xs"
                  data-testid={`profile-pill-${p.id}`}
                  onClick={() => applyProfileToAllRows(p)}
                >
                  {p.isDefault && <RiStarFill className="size-3.5 text-status-yellow-text" aria-hidden />}
                  <span>{p.name}</span>
                </Button>
              );
            })
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {selectedProfile && (
            <Button
              type="button"
              variant="secondary"
              size="xs"
              data-testid="apply-profile-all-btn"
              onClick={() => applyProfileToAllRows(selectedProfile)}
            >
              تطبيق على الكل
            </Button>
          )}
          <Button
            type="button"
            variant="primary"
            size="xs"
            leadingIcon={RiAddLine}
            data-testid="new-profile-btn"
            onClick={() => onOpenProfiles(null)}
          >
            {profiles.length > 0 ? "إدارة / جديد" : "بروفايل جديد"}
          </Button>
        </div>
      </section>
    </>
  );
}

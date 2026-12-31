import { useState } from "react";
import {
  RiCommandLine,
  RiDownloadLine,
  RiEqualizerLine,
  RiFlashlightLine,
  RiMore2Fill,
  RiRefreshLine,
  RiSettings3Line,
  RiShutDownLine,
  RiSparkling2Line,
  RiStackLine,
} from "@remixicon/react";
import { api, type UpdateInfo } from "@/shared/api";
import { BrandLogo } from "./BrandLogo";
import { ThemeToggle } from "./theme-toggle";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Counter } from "@/shared/ui/base/badges/counter";
import { Button } from "@/shared/ui/base/buttons/button";
import {
  Dropdown,
  DropdownGroup,
  DropdownItem,
  DropdownPopover,
  DropdownTrigger,
} from "@/shared/ui/base/dropdown/dropdown";
import { Kbd } from "@/shared/ui/base/kbd/kbd";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import type { PublicYoutubeAccount } from "@/shared/types";
import { cx } from "@/shared/lib/cx";
import { localizeError } from "@/shared/lib/errorLocalization";
import { ChannelsMenu } from "./ChannelsMenu";

export type Tab = "studio" | "production";

export function AppHeader({
  tab,
  onSelectTab,
  appVersion,
  updateInfo,
  updatingApp,
  onApplyUpdate,
  checkingUpdate,
  onCheckUpdate,
  activeJobsCount,
  readyJobsCount,
  leadActivePct,
  accounts,
  connecting,
  onConnectYoutube,
  onAccountRemoved,
  profilesCount,
  onOpenProfiles,
  onOpenPalette,
  onOpenSettings,
  notify,
}: {
  tab: Tab;
  onSelectTab: (tab: Tab) => void;
  appVersion: string;
  updateInfo: UpdateInfo | null;
  updatingApp: boolean;
  onApplyUpdate: () => void;
  checkingUpdate: boolean;
  onCheckUpdate: () => void;
  activeJobsCount: number;
  readyJobsCount: number;
  leadActivePct: number;
  accounts: PublicYoutubeAccount[];
  connecting: boolean;
  onConnectYoutube: () => void;
  onAccountRemoved: (id: string) => void;
  profilesCount: number;
  onOpenProfiles: () => void;
  onOpenPalette: () => void;
  onOpenSettings: () => void;
  notify: (msg: string, tone?: "success" | "error") => void;
}) {
  const [moreMenuOpen, setMoreMenuOpen] = useState(false);

  async function handleShutdownApp() {
    if (activeJobsCount > 0) {
      const ok = window.confirm(
        `يوجد حالياً ${activeJobsCount} مهمة نشطة — هل تريد إغلاق ClipFlow وإيقافها؟`,
      );
      if (!ok) return;
    }
    try {
      await api.shutdownApp();
      notify("تم إغلاق ClipFlow. يمكنك إغلاق النافذة الآن.");
      setTimeout(() => window.close(), 350);
    } catch (err) {
      notify(
        localizeError(err instanceof Error ? err.message : "تعذر إغلاق البرنامج الآن").friendly,
        "error",
      );
    }
  }

  const navItems: {
    id: Tab;
    testId: string;
    label: string;
    Icon: typeof RiSparkling2Line;
    badge?: number;
  }[] = [
    { id: "studio", testId: "nav-studio", label: "الاستوديو", Icon: RiSparkling2Line },
    {
      id: "production",
      testId: "nav-production",
      label: "الإنتاج والنشر",
      Icon: RiStackLine,
      badge: activeJobsCount > 0 ? activeJobsCount : readyJobsCount > 0 ? readyJobsCount : undefined,
    },
  ];

  return (
    <header className="sticky top-0 z-30 border-b border-separator-border bg-background-primary-default/95 backdrop-blur">
      <div className="mx-auto flex max-w-7xl items-center justify-between gap-4 px-4 py-2.5">
        {/* Start: Brand + Primary 2-workspace navigation */}
        <div className="flex items-center gap-4">
          <div className="flex items-center gap-2.5">
            <BrandLogo size={32} className="shrink-0" />
            <div className="flex items-center gap-2">
              <span className="text-title-2-semibold text-text-primary">ClipFlow</span>
              {appVersion && (
                <Chip variant="caption" color="soft" dir="ltr" className="font-mono tabular-nums">
                  v{appVersion}
                </Chip>
              )}
            </div>
          </div>

          <nav
            aria-label="التنقل الرئيسي"
            className="flex items-center gap-1 rounded-2lg bg-segmented-control-background p-1"
          >
            {navItems.map((item) => {
              const selected = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  data-testid={item.testId}
                  aria-current={selected ? "page" : undefined}
                  onClick={() => {
                    onSelectTab(item.id);
                  }}
                  className={cx(
                    "inline-flex cursor-pointer items-center gap-2 rounded-md px-3.5 py-1.5 text-body-medium transition-colors outline-none",
                    "focus-visible:ring-2 focus-visible:ring-border-focus-ring",
                    selected
                      ? "bg-segmented-control-selected-background text-text-primary shadow-2xs"
                      : "text-text-secondary hover:text-text-primary",
                  )}
                >
                  <item.Icon
                    className={cx(
                      "size-4 shrink-0",
                      selected ? "text-accent-600" : "text-foreground-icon-secondary",
                    )}
                    aria-hidden
                  />
                  <span>{item.label}</span>
                  {item.badge !== undefined && (
                    <Counter color={selected ? "primary" : "neutral"} className="tabular-nums">
                      {item.badge}
                    </Counter>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* End: Focused utility bar (6 clean controls max) */}
        <div className="flex items-center gap-2">
          {updateInfo?.updateAvailable && (
            <Button
              type="button"
              variant="primary"
              size="small"
              leadingIcon={updatingApp ? undefined : RiDownloadLine}
              data-testid="auto-update-btn"
              disabled={updatingApp}
              onClick={onApplyUpdate}
            >
              {updatingApp && <Spinner size="xs" className="text-current" />}
              {updatingApp ? "جاري التحديث…" : `تحديث v${updateInfo.latestVersion}`}
            </Button>
          )}

          {activeJobsCount > 0 && tab !== "production" && (
            <Button
              type="button"
              variant="secondary"
              size="small"
              leadingIcon={RiFlashlightLine}
              onClick={() => onSelectTab("production")}
              className="font-mono tabular-nums"
            >
              {leadActivePct}%
            </Button>
          )}

          <Button
            type="button"
            variant="secondary"
            size="small"
            leadingIcon={RiCommandLine}
            onClick={onOpenPalette}
            aria-label="فتح لوحة الأوامر السريعة"
            className="hidden md:inline-flex"
          >
            <Kbd dir="ltr">Ctrl+K</Kbd>
          </Button>

          <ChannelsMenu
            accounts={accounts}
            connecting={connecting}
            onConnect={onConnectYoutube}
            onRemoved={onAccountRemoved}
            notify={notify}
          />

          <ThemeToggle appearance="segmented" size="small" />

          <Button
            type="button"
            variant="secondary"
            size="small"
            iconOnly
            leadingIcon={RiSettings3Line}
            aria-label="الإعدادات"
            title="الإعدادات"
            onClick={onOpenSettings}
          />

          {/* Secondary app actions tucked cleanly into BoardUI Dropdown */}
          <Dropdown isOpen={moreMenuOpen} onOpenChange={setMoreMenuOpen}>
            <DropdownTrigger
              data-testid="header-more-btn"
              aria-label="المزيد من الخيارات"
              className="inline-flex size-8 cursor-pointer items-center justify-center rounded-lg border border-border-button-default bg-background-primary-default text-text-secondary shadow-xs transition-colors hover:bg-background-primary-hover hover:text-text-primary outline-none focus-visible:ring-2 focus-visible:ring-border-focus-ring"
            >
              <RiMore2Fill className="size-4" aria-hidden />
            </DropdownTrigger>
            <DropdownPopover aria-label="خيارات التطبيق" placement="bottom end" className="w-56 p-1.5">
              <DropdownGroup>
                <DropdownItem
                  onSelect={() => {
                    setMoreMenuOpen(false);
                    onOpenProfiles();
                  }}
                >
                  <RiEqualizerLine className="size-4 shrink-0 text-foreground-icon-secondary" aria-hidden />
                  <span className="flex-1 text-body-2-medium text-text-primary">إدارة البروفايلات</span>
                  {profilesCount > 0 && (
                    <Counter color="neutral" className="tabular-nums">
                      {profilesCount}
                    </Counter>
                  )}
                </DropdownItem>
                <DropdownItem
                  onSelect={() => {
                    setMoreMenuOpen(false);
                    onCheckUpdate();
                  }}
                >
                  <RiRefreshLine
                    className={cx(
                      "size-4 shrink-0 text-foreground-icon-secondary",
                      checkingUpdate && "animate-spin",
                    )}
                    aria-hidden
                  />
                  <span className="flex-1 text-body-2-medium text-text-primary">فحص التحديثات</span>
                </DropdownItem>
                <DropdownItem
                  onSelect={() => {
                    setMoreMenuOpen(false);
                    void handleShutdownApp();
                  }}
                >
                  <RiShutDownLine className="size-4 shrink-0 text-status-rose-text" aria-hidden />
                  <span className="flex-1 text-body-2-medium text-status-rose-text">إغلاق ClipFlow</span>
                </DropdownItem>
              </DropdownGroup>
            </DropdownPopover>
          </Dropdown>
        </div>
      </div>
    </header>
  );
}

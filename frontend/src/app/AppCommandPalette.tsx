import {
  RiArrowDownLine,
  RiArrowUpLine,
  RiCornerDownLeftLine,
  RiEqualizerLine,
  RiMoonLine,
  RiPaletteLine,
  RiRefreshLine,
  RiSettings3Line,
  RiSparkling2Line,
  RiStackLine,
  RiSunLine,
  RiYoutubeLine,
} from "@remixicon/react";
import { applyTheme, useThemeMode } from "./theme-toggle";
import {
  CommandPalette,
  CommandPaletteItem,
  CommandPaletteSection,
} from "@/shared/ui/base/command-palette/command-palette";
import { Kbd } from "@/shared/ui/base/kbd/kbd";

/** Ctrl+K quick actions. */
export function AppCommandPalette({
  isOpen,
  onOpenChange,
  onGoStudio,
  onGoProduction,
  onOpenTemplates,
  onOpenProfiles,
  onOpenSettings,
  onConnectYoutube,
  onCheckUpdate,
}: {
  isOpen: boolean;
  onOpenChange: (open: boolean) => void;
  onGoStudio: () => void;
  onGoProduction: () => void;
  onOpenTemplates: () => void;
  onOpenProfiles: () => void;
  onOpenSettings: () => void;
  onConnectYoutube: () => void;
  onCheckUpdate: () => void;
}) {
  const themeMode = useThemeMode();
  return (
    <CommandPalette
      isOpen={isOpen}
      onOpenChange={onOpenChange}
      aria-label="لوحة الأوامر السريعة"
      placeholder="ابحث عن شاشة أو إجراء…"
      emptyState="لا توجد نتائج مطابقة"
      footer={
        <>
          <span className="flex items-center gap-1.5">
            <Kbd aria-label="سهم لأعلى">
              <RiArrowUpLine className="size-3" aria-hidden />
            </Kbd>
            <Kbd aria-label="سهم لأسفل">
              <RiArrowDownLine className="size-3" aria-hidden />
            </Kbd>
            تنقل
          </span>
          <span className="flex items-center gap-1.5">
            <Kbd aria-label="إدخال">
              <RiCornerDownLeftLine className="size-3" aria-hidden />
            </Kbd>
            اختيار
          </span>
        </>
      }
      onAction={(key) => {
        if (key === "studio") onGoStudio();
        else if (key === "production") onGoProduction();
        else if (key === "templates") onOpenTemplates();
        else if (key === "profiles") onOpenProfiles();
        else if (key === "settings") onOpenSettings();
        else if (key === "youtube") onConnectYoutube();
        else if (key === "theme") applyTheme(themeMode === "dark" ? "light" : "dark");
        else if (key === "update") onCheckUpdate();
      }}
    >
      <CommandPaletteSection title="التنقل">
        <CommandPaletteItem id="studio" icon={RiSparkling2Line}>
          الانتقال إلى الاستوديو
        </CommandPaletteItem>
        <CommandPaletteItem id="production" icon={RiStackLine}>
          الانتقال إلى الإنتاج والنشر
        </CommandPaletteItem>
        <CommandPaletteItem id="templates" icon={RiPaletteLine}>
          فتح محرر القوالب المرئي
        </CommandPaletteItem>
      </CommandPaletteSection>
      <CommandPaletteSection title="إجراءات سريعة">
        <CommandPaletteItem id="profiles" icon={RiEqualizerLine}>
          إدارة بروفايلات الأوتوميشن
        </CommandPaletteItem>
        <CommandPaletteItem id="settings" icon={RiSettings3Line}>
          فتح الإعدادات والحسابات
        </CommandPaletteItem>
        <CommandPaletteItem id="youtube" icon={RiYoutubeLine}>
          ربط قناة يوتيوب جديدة
        </CommandPaletteItem>
        <CommandPaletteItem id="theme" icon={themeMode === "dark" ? RiSunLine : RiMoonLine}>
          {themeMode === "dark" ? "التبديل إلى الوضع الفاتح" : "التبديل إلى الوضع الداكن"}
        </CommandPaletteItem>
        <CommandPaletteItem id="update" icon={RiRefreshLine}>
          فحص التحديثات
        </CommandPaletteItem>
      </CommandPaletteSection>
    </CommandPalette>
  );
}

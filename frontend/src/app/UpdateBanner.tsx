import type { UpdateInfo } from "@/shared/api";
import { Notification } from "@/shared/ui/base/notification/notification";
import type { UpdateBannerState } from "./useAppUpdate";

export function UpdateBanner({
  updateBanner,
  updateInfo,
  updatingApp,
  onDismiss,
}: {
  updateBanner: UpdateBannerState | null;
  updateInfo: UpdateInfo | null;
  updatingApp: boolean;
  onDismiss: () => void;
}) {
  if (!updateBanner) return null;
  return (
    <div className="mb-5">
      <Notification
        status={updateBanner.tone === "error" ? "error" : "information"}
        title={updateBanner.text}
        dismissible={!updatingApp}
        onDismiss={onDismiss}
        actions={[
          ...(updateBanner.canReload
            ? [
                {
                  label: "إعادة تحميل الصفحة",
                  onClick: () => window.location.reload(),
                  variant: "primary" as const,
                },
              ]
            : []),
          ...(updateBanner.tone === "error" && updateInfo?.releaseUrl
            ? [
                {
                  label: "تنزيل يدوي من GitHub",
                  onClick: () => window.open(updateInfo.releaseUrl!, "_blank", "noreferrer"),
                  variant: "secondary" as const,
                },
              ]
            : []),
        ]}
      />
      {updateBanner.technical && (
        <details className="mt-2 rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2 text-caption-1-regular">
          <summary className="cursor-pointer font-semibold text-text-secondary">
            التفاصيل التقنية
          </summary>
          <pre
            dir="ltr"
            className="mt-1.5 overflow-x-auto rounded-lg bg-background-primary-default p-2 font-mono text-caption-1-regular text-text-secondary"
          >
            {updateBanner.technical}
          </pre>
        </details>
      )}
    </div>
  );
}

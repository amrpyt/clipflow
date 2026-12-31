import { useEffect, useState } from "react";
import { api, type BootstrapState } from "@/shared/api";
import { Chip } from "@/shared/ui/base/badges/chip";
import { Notification } from "@/shared/ui/base/notification/notification";
import { ProgressBar } from "@/shared/ui/base/progress/progress";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { localizeError } from "@/shared/lib/errorLocalization";

/** First run only: shows the video engine download until the tools are ready. */
export function BootstrapBanner({
  notify,
}: {
  notify: (msg: string, tone?: "success" | "error") => void;
}) {
  const [bootstrap, setBootstrap] = useState<BootstrapState | null>(null);
  const [bootstrapPollEpoch, setBootstrapPollEpoch] = useState(0);
  const [retryingBootstrap, setRetryingBootstrap] = useState(false);

  useEffect(() => {
    let active = true;
    let timer: number | undefined;
    async function poll() {
      try {
        const st = await api.getBootstrap();
        if (!active) return;
        setBootstrap(st);
        if (!st.ready && (st.downloading || !st.error)) {
          timer = window.setTimeout(poll, 800);
        }
      } catch {
        if (active) {
          timer = window.setTimeout(poll, 2500);
        }
      }
    }
    poll();
    return () => {
      active = false;
      if (timer) window.clearTimeout(timer);
    };
  }, [bootstrapPollEpoch]);

  if (!bootstrap || bootstrap.ready) return null;
  const isFailed = !bootstrap.downloading && !!bootstrap.error;
              const locBootErr = bootstrap.error ? localizeError(bootstrap.error) : null;
              const pct = Math.round(bootstrap.progress * 100);
              return (
                <div className="mb-5 space-y-3 rounded-2xl border border-border-button-default bg-background-primary-default p-5 shadow-xs">
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <div className="flex items-center gap-2.5">
                      {bootstrap.downloading ? (
                        <Spinner size="sm" />
                      ) : (
                        <Chip variant="caption" color="rose">
                          متوقف
                        </Chip>
                      )}
                      <div>
                        <h3 className="text-body-medium text-text-primary">
                          {bootstrap.downloading
                            ? "جاري تجهيز محرك الفيديو تلقائياً (للمرة الأولى فقط)"
                            : "توقف تجهيز محرك الفيديو — اضغط «إعادة المحاولة»"}
                        </h3>
                        <p className="text-caption-1-regular text-text-secondary">{bootstrap.step}</p>
                      </div>
                    </div>
                    <Chip
                      variant="bold"
                      color={isFailed ? "rose" : "purple"}
                      dir="ltr"
                      className="font-mono tabular-nums"
                    >
                      {pct}%
                    </Chip>
                  </div>

                  {bootstrap.missing.length > 0 && (
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-caption-1-semibold text-text-tertiary">الأدوات المطلوبة:</span>
                      {bootstrap.missing.map((tool) => (
                        <Chip key={tool} variant="caption" color="soft" dir="ltr" className="font-mono">
                          {tool}
                        </Chip>
                      ))}
                    </div>
                  )}

                  <ProgressBar
                    aria-label="تقدم تجهيز محرك الفيديو"
                    value={Math.max(4, pct)}
                    size="lg"
                    showValueLabel={false}
                  />

                  {!bootstrap.downloading && (
                    <div className="space-y-2">
                      <Notification
                        status="error"
                        title={
                          locBootErr?.friendly ??
                          "لم يكتمل تنزيل بعض الأدوات الأساسية. اضغط «إعادة المحاولة»."
                        }
                        dismissible={false}
                        actions={[
                          {
                            label: retryingBootstrap ? "جاري البدء…" : "إعادة المحاولة",
                            variant: "primary",
                            onClick: async () => {
                              setRetryingBootstrap(true);
                              try {
                                const next = await api.startBootstrap();
                                setBootstrap(next);
                                setBootstrapPollEpoch((n) => n + 1);
                              } catch (err) {
                                notify(
                                  localizeError(
                                    err instanceof Error ? err.message : "تعذر إعادة تحميل الأدوات",
                                  ).friendly,
                                  "error",
                                );
                              } finally {
                                setRetryingBootstrap(false);
                              }
                            },
                          },
                        ]}
                      />
                      {locBootErr?.technical && (
                        <details className="rounded-xl border border-separator-border bg-background-secondary-default px-3 py-2 text-caption-1-regular">
                          <summary className="cursor-pointer font-semibold text-text-secondary">
                            التفاصيل التقنية
                          </summary>
                          <pre
                            dir="ltr"
                            className="mt-1.5 overflow-x-auto rounded-lg bg-background-primary-default p-2 font-mono text-caption-1-regular text-text-secondary"
                          >
                            {locBootErr.technical}
                          </pre>
                        </details>
                      )}
                    </div>
                  )}
                </div>
              );
}

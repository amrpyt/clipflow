import { useCallback, useEffect, useRef, useState } from "react";
import {
  RiAddLine,
  RiArrowDownLine,
  RiArrowUpLine,
  RiCheckboxCircleLine,
  RiCommandLine,
  RiCornerDownLeftLine,
  RiDeleteBinLine,
  RiDownloadLine,
  RiEqualizerLine,
  RiFlashlightLine,
  RiMoonLine,
  RiMore2Fill,
  RiPaletteLine,
  RiRefreshLine,
  RiSettings3Line,
  RiShutDownLine,
  RiSparkling2Line,
  RiStackLine,
  RiSunLine,
  RiYoutubeLine,
} from "@remixicon/react";
import { api, type BootstrapState, type UpdateInfo } from "@/api";
import { AutomationProfileDrawer } from "@/components/AutomationProfileDrawer";
import { BrandLogo } from "@/components/BrandLogo";
import { LiveProductionDock } from "@/components/LiveProductionDock";
import { SettingsModal, type SettingsFeedback } from "@/components/SettingsModal";
import { ThemeToggle, applyTheme, useThemeMode } from "@/components/application/theme/theme-toggle";
import { Chip } from "@/components/base/badges/chip";
import { Counter } from "@/components/base/badges/counter";
import { Button } from "@/components/base/buttons/button";
import {
  CommandPalette,
  CommandPaletteItem,
  CommandPaletteSection,
} from "@/components/base/command-palette/command-palette";
import {
  Dropdown,
  DropdownGroup,
  DropdownItem,
  DropdownPopover,
  DropdownTrigger,
} from "@/components/base/dropdown/dropdown";
import { Kbd } from "@/components/base/kbd/kbd";
import { Notification } from "@/components/base/notification/notification";
import { Popover, PopoverHeader, PopoverTrigger } from "@/components/base/popover/popover";
import { ProgressBar } from "@/components/base/progress/progress";
import { Spinner } from "@/components/base/spinner/spinner";
import { toast } from "@/components/base/toast/toast";
import { DiscoverPage } from "@/pages/DiscoverPage";
import { QueuePage } from "@/pages/QueuePage";
import { TemplateStudioPage } from "@/pages/TemplateStudioPage";
import type {
  AppSettings,
  AutomationProfile,
  BulkJob,
  ChannelBinding,
  CompositionDocument,
  FrameSource,
  JobProgressEvent,
  MediaAsset,
  PublicYoutubeAccount,
} from "@/types";
import { cx } from "@/utils/cx";
import { localizeError } from "@/utils/errorLocalization";
import { formatQueueProgress, isActiveJobStage } from "@/utils/jobProgress";

function applyProgress(job: BulkJob, ev: JobProgressEvent): BulkJob {
  return {
    ...job,
    stage: ev.stage,
    progress: ev.progress,
    statusMessage: ev.statusMessage,
    outputFilePath: ev.outputFilePath ?? job.outputFilePath,
    youtubeVideoId: ev.youtubeVideoId ?? job.youtubeVideoId,
    youtubeUrl: ev.youtubeUrl ?? job.youtubeUrl,
    error: ev.error,
    warnings: ev.warnings ?? job.warnings,
  };
}

type Tab = "studio" | "production";
type StudioView = "clips" | "template";

export default function App() {
  const [sources, setSources] = useState<FrameSource[]>([]);
  const [studio, setStudio] = useState<{ sourceId: string; key: number } | null>(null);
  const editorDirty = useRef(false);
  const [tab, setTab] = useState<Tab>("studio");
  const [studioView, setStudioView] = useState<StudioView>("clips");
  const [compositions, setCompositions] = useState<CompositionDocument[]>([]);
  const [bindings, setBindings] = useState<ChannelBinding[]>([]);
  const [profiles, setProfiles] = useState<AutomationProfile[]>([]);
  const [profilesDrawerOpen, setProfilesDrawerOpen] = useState(false);
  const [editingProfileId, setEditingProfileId] = useState<string | null>(null);
  const [applyProfileSignal, setApplyProfileSignal] = useState<{
    profile: AutomationProfile;
    nonce: number;
  } | null>(null);
  const [assets, setAssets] = useState<MediaAsset[]>([]);
  const [jobs, setJobs] = useState<BulkJob[]>([]);
  const [accounts, setAccounts] = useState<PublicYoutubeAccount[]>([]);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [channelsMenuOpen, setChannelsMenuOpen] = useState(false);
  const [moreMenuOpen, setMoreMenuOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [settingsMsg, setSettingsMsg] = useState<SettingsFeedback | null>(null);
  const [settingsLoadError, setSettingsLoadError] = useState<string | null>(null);
  const [bootstrap, setBootstrap] = useState<BootstrapState | null>(null);
  const [bootstrapPollEpoch, setBootstrapPollEpoch] = useState(0);
  const [retryingBootstrap, setRetryingBootstrap] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateBanner, setUpdateBanner] = useState<{
    tone: "info" | "error";
    text: string;
    technical?: string | null;
    canReload?: boolean;
  } | null>(null);
  const [appVersion, setAppVersion] = useState<string>("");
  const [isDesktop, setIsDesktop] = useState<boolean>(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updatingApp, setUpdatingApp] = useState(false);
  const unmountedRef = useRef(false);
  const jobsRef = useRef<BulkJob[]>([]);
  const themeMode = useThemeMode();

  useEffect(() => {
    unmountedRef.current = false;
    return () => {
      unmountedRef.current = true;
    };
  }, []);

  const [jobLoad, setJobLoad] = useState<"loading" | "ready" | "error">("loading");
  const pendingEvents = useRef<Map<string, JobProgressEvent> | null>(null);
  const refreshAgain = useRef(false);

  const refreshJobs = useCallback(async () => {
    if (pendingEvents.current) {
      refreshAgain.current = true;
      return;
    }
    do {
      refreshAgain.current = false;
      const events = new Map<string, JobProgressEvent>();
      pendingEvents.current = events;
      try {
        const snapshot = await api.listJobs();
        const latest = snapshot.map((job) => {
          const event = events.get(job.id);
          return event ? applyProgress(job, event) : job;
        });
        jobsRef.current = latest;
        setJobs(latest);
        setJobLoad("ready");
      } catch {
        setJobLoad("error");
      } finally {
        pendingEvents.current = null;
      }
    } while (refreshAgain.current && !unmountedRef.current);
  }, []);

  useEffect(() => {
    api
      .health()
      .then((h) => {
        if (h?.version) setAppVersion(h.version);
        if (typeof h?.desktop === "boolean") setIsDesktop(h.desktop);
      })
      .catch(() => {});
    api.checkUpdate().then(setUpdateInfo).catch(() => {});
  }, []);

  const notify = useCallback((msg: string, tone: "success" | "error" = "success") => {
    if (tone === "error") {
      toast.error(msg, { duration: 5500 });
    } else {
      toast.success(msg, { duration: 3600 });
    }
  }, []);

  function openSettingsModal() {
    setSettingsMsg(null);
    setSettingsLoadError(null);
    setSettingsOpen(true);
    if (!settings) {
      api
        .getSettings()
        .then(setSettings)
        .catch((err) =>
          setSettingsLoadError(
            localizeError(err instanceof Error ? err.message : "تعذر تحميل الإعدادات").friendly,
          ),
        );
    }
  }

  function openTemplateStudio() {
    setStudio((current) => current ?? { sourceId: "", key: 0 });
    setTab("studio");
    setStudioView("template");
  }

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

  async function handleCheckUpdate(manual = false) {
    setCheckingUpdate(true);
    try {
      const info = await api.checkUpdate();
      setUpdateInfo(info);
      if (manual) {
        setUpdateBanner(null);
        notify(
          info.updateAvailable
            ? `تحديث جديد متاح: v${info.latestVersion}`
            : `أنت على أحدث إصدار (v${info.currentVersion})`,
        );
      }
    } catch (err) {
      if (manual) {
        const loc = localizeError(
          err instanceof Error ? err.message : "تعذر الاتصال بـ GitHub لفحص التحديثات",
        );
        notify(loc.friendly, "error");
      }
    } finally {
      setCheckingUpdate(false);
    }
  }

  async function handleApplyUpdate() {
    setUpdatingApp(true);
    setUpdateBanner({
      tone: "info",
      text: "جاري تنزيل التحديث والتحقق من التوقيع الرقمي وإعادة التشغيل تلقائياً…",
    });
    const prevVersion = appVersion;
    try {
      const res = await api.applyUpdate();
      if (!res.restarting) {
        setUpdatingApp(false);
        setUpdateBanner(null);
        notify(`أنت بالفعل على أحدث إصدار (v${res.latestVersion})`);
        return;
      }
      const targetVer = res.latestVersion;
      setUpdateBanner({
        tone: "info",
        text: `تم التحقق من التحديث v${targetVer} — جاري إعادة تشغيل ClipFlow…`,
      });
      const deadline = Date.now() + 65_000;
      let sawDisconnect = false;
      let oldVersionHits = 0;
      await new Promise((r) => setTimeout(r, 1200));
      while (Date.now() < deadline && !unmountedRef.current) {
        try {
          const h = await fetch("/api/health", {
            signal: AbortSignal.timeout(2000),
            cache: "no-store",
          }).then((r) => (r.ok ? r.json() : null));
          if (h?.ok) {
            if (!targetVer || h.version === targetVer) {
              window.location.reload();
              return;
            }
            if (sawDisconnect && prevVersion && h.version === prevVersion) {
              oldVersionHits += 1;
              if (oldVersionHits >= 3) {
                setUpdatingApp(false);
                setUpdateBanner({
                  tone: "error",
                  text: `تراجع التحديث التلقائي إلى الإصدار السابق (v${prevVersion}) لحماية البرنامج. يمكنك تنزيل الإصدار الجديد من GitHub مباشرة.`,
                });
                return;
              }
            }
          }
        } catch {
          sawDisconnect = true;
        }
        await new Promise((r) => setTimeout(r, 800));
      }
      setUpdatingApp(false);
      setUpdateBanner({
        tone: "error",
        text: "انتهت مهلة انتظار إعادة التشغيل التلقائي. اضغط «إعادة تحميل الصفحة» أو افتح ClipFlow مرة أخرى.",
        canReload: true,
      });
    } catch (err) {
      setUpdatingApp(false);
      const loc = localizeError(err instanceof Error ? err.message : "تعذر تطبيق التحديث التلقائي");
      setUpdateBanner({
        tone: "error",
        text: loc.friendly,
        technical: loc.technical,
      });
    }
  }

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

  const loadAll = useCallback(async () => {
    if (!pendingEvents.current) void refreshJobs();
    const [c, b, a, acc, st, prof] = await Promise.allSettled([
      api.listCompositions(),
      api.listBindings(),
      api.listAssets(),
      api.listAccounts(),
      api.getSettings(),
      api.listProfiles(),
    ]);
    if (c.status === "fulfilled") setCompositions(c.value);
    if (b.status === "fulfilled") setBindings(b.value);
    if (a.status === "fulfilled") setAssets(a.value);
    if (acc.status === "fulfilled") setAccounts(acc.value);
    if (st.status === "fulfilled") setSettings(st.value);
    if (prof.status === "fulfilled") setProfiles(prof.value);
  }, [refreshJobs]);

  useEffect(() => {
    loadAll();
  }, [loadAll]);

  useEffect(() => {
    const unsub = api.subscribeJobEvents(
      (ev) => {
        pendingEvents.current?.set(ev.jobId, ev);
        const current = jobsRef.current;
        const existingIdx = current.findIndex((j) => j.id === ev.jobId);
        if (existingIdx === -1) {
          refreshJobs();
          return;
        }
        const prevJob = current[existingIdx];
        if (ev.stage === "ready" && prevJob.stage !== "ready") {
          if (ev.warnings?.length) notify(`راجع قبل النشر: ${prevJob.title}`, "error");
          else notify(`جاهز للنشر: ${prevJob.title}`);
        }
        const next = [...current];
        next[existingIdx] = applyProgress(prevJob, ev);
        jobsRef.current = next;
        setJobs(next);
      },
      () => {
        refreshJobs();
      },
    );
    return unsub;
  }, [notify, refreshJobs]);

  async function handleConnectYoutube() {
    setConnecting(true);
    try {
      const { url } = await api.getYoutubeAuthUrl();
      const popup = window.open(url, "_blank", "width=560,height=700");
      if (!popup && !isDesktop) {
        notify("منع المتصفح فتح نافذة Google. اسمح بالنوافذ المنبثقة ثم حاول مرة أخرى.", "error");
        return;
      }
      if (!popup && isDesktop) {
        notify("تم فتح تسجيل الدخول في متصفحك. أكمل ربط القناة وسنحدّث القائمة تلقائياً.");
      }
      const deadline = Date.now() + 90_000;
      const beforeSig = accounts.map((a) => `${a.id}:${a.channelTitle}`).join("|");
      let linked = false;
      while (Date.now() < deadline && !unmountedRef.current) {
        await new Promise((r) => setTimeout(r, 1500));
        if (unmountedRef.current) return;
        const fresh = await api.listAccounts().catch(() => null);
        if (fresh) {
          const freshSig = fresh.map((a) => `${a.id}:${a.channelTitle}`).join("|");
          if (fresh.length > accounts.length || freshSig !== beforeSig) {
            setAccounts(fresh);
            notify("تم ربط قناة يوتيوب.");
            linked = true;
            break;
          }
        }
        if (popup?.closed) break;
      }
      if (!linked && !unmountedRef.current) {
        const fresh = await api.listAccounts().catch(() => null);
        const freshSig = fresh?.map((a) => `${a.id}:${a.channelTitle}`).join("|") ?? "";
        if (fresh && (fresh.length > accounts.length || freshSig !== beforeSig)) {
          setAccounts(fresh);
          notify("تم ربط قناة يوتيوب.");
        }
      }
    } catch (err) {
      notify(
        localizeError(err instanceof Error ? err.message : "تعذر بدء ربط قناة يوتيوب").friendly,
        "error",
      );
    } finally {
      if (!unmountedRef.current) setConnecting(false);
    }
  }

  const activeJobs = jobs.filter((j) => isActiveJobStage(j.stage));
  const activeJobsCount = activeJobs.length;
  const readyJobsCount = jobs.filter((j) => j.stage === "ready").length;
  const hasLiveDock =
    tab === "studio" && studioView === "clips" && (activeJobsCount > 0 || readyJobsCount > 0);
  const leadActivePct = activeJobs.length > 0 ? formatQueueProgress(activeJobs[0]).overallPct : 0;

  useEffect(() => {
    if (activeJobs.length > 0) {
      document.title = `(${leadActivePct}%) ClipFlow Studio`;
    } else if (readyJobsCount > 0) {
      document.title = "جاهز للنشر — ClipFlow Studio";
    } else {
      document.title = "ClipFlow Studio";
    }
  }, [activeJobs.length, leadActivePct, readyJobsCount]);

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

  const showingClips = tab === "studio" && studioView === "clips";
  const showingTemplate = tab === "studio" && studioView === "template";

  return (
    <div className="min-h-screen bg-background-full text-text-primary">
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
                      if (item.id === "studio" && tab === "studio") setStudioView("clips");
                      setTab(item.id);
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
                onClick={handleApplyUpdate}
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
                onClick={() => setTab("production")}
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
              onClick={() => setPaletteOpen(true)}
              aria-label="فتح لوحة الأوامر السريعة"
              className="hidden md:inline-flex"
            >
              <Kbd dir="ltr">Ctrl+K</Kbd>
            </Button>

            {/* Connected YouTube Channels Popover — anchored cleanly below trigger */}
            <PopoverTrigger isOpen={channelsMenuOpen} onOpenChange={setChannelsMenuOpen}>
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
                                setAccounts((prev) => prev.filter((a) => a.id !== acc.id));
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
                      setChannelsMenuOpen(false);
                      handleConnectYoutube();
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

            <ThemeToggle appearance="segmented" size="small" />

            <Button
              type="button"
              variant="secondary"
              size="small"
              iconOnly
              leadingIcon={RiSettings3Line}
              aria-label="الإعدادات"
              title="الإعدادات"
              onClick={openSettingsModal}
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
                      setEditingProfileId(null);
                      setProfilesDrawerOpen(true);
                    }}
                  >
                    <RiEqualizerLine className="size-4 shrink-0 text-foreground-icon-secondary" aria-hidden />
                    <span className="flex-1 text-body-2-medium text-text-primary">إدارة البروفايلات</span>
                    {profiles.length > 0 && (
                      <Counter color="neutral" className="tabular-nums">
                        {profiles.length}
                      </Counter>
                    )}
                  </DropdownItem>
                  <DropdownItem
                    onSelect={() => {
                      setMoreMenuOpen(false);
                      void handleCheckUpdate(true);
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

      <main className="mx-auto max-w-7xl px-4 py-5">
        {updateBanner && (
          <div className="mb-5">
            <Notification
              status={updateBanner.tone === "error" ? "error" : "information"}
              title={updateBanner.text}
              dismissible={!updatingApp}
              onDismiss={() => setUpdateBanner(null)}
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
        )}

        {bootstrap &&
          !bootstrap.ready &&
          (() => {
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
          })()}

        <div className={showingClips ? undefined : "hidden"} aria-hidden={!showingClips}>
          <DiscoverPage
            compositions={compositions}
            bindings={bindings}
            accounts={accounts}
            profiles={profiles}
            hasLiveDock={hasLiveDock}
            applyProfileSignal={applyProfileSignal}
            onOpenProfiles={(editId) => {
              setEditingProfileId(editId ?? null);
              setProfilesDrawerOpen(true);
            }}
            onOpenTemplateStudio={openTemplateStudio}
            onConnectYoutube={handleConnectYoutube}
            onNotify={notify}
            onSources={setSources}
            onEditFrame={(id) => {
              if (
                editorDirty.current &&
                !window.confirm("توجد تعديلات غير محفوظة. هل تريد الاحتفاظ بمسودة وفتح المقطع؟")
              ) {
                return;
              }
              setStudio((current) => ({ sourceId: id, key: (current?.key ?? 0) + 1 }));
              setTab("studio");
              setStudioView("template");
            }}
            onJobsQueued={() => {
              refreshJobs();
              notify("تمت الإضافة إلى خط الإنتاج. تابع التقدم من الشريط السفلي أو افتح الإنتاج.");
            }}
          />
        </div>

        {studio && (
          <div className={showingTemplate ? undefined : "hidden"} aria-hidden={!showingTemplate}>
            <TemplateStudioPage
              key={studio.key}
              active={showingTemplate}
              dirtyRef={editorDirty}
              sources={sources}
              sourceId={studio.sourceId}
              compositions={compositions}
              assets={assets}
              onBackToStudio={() => setStudioView("clips")}
              onNotify={notify}
              onRefresh={loadAll}
            />
          </div>
        )}

        {tab === "production" && (
          <QueuePage
            jobs={jobs}
            loadState={jobLoad}
            accounts={accounts}
            onGoToStudio={() => {
              setTab("studio");
              setStudioView("clips");
            }}
            onNotify={notify}
            onConnectYoutube={handleConnectYoutube}
            onRefresh={refreshJobs}
          />
        )}
      </main>

      {hasLiveDock && (
        <LiveProductionDock jobs={jobs} onOpenProduction={() => setTab("production")} />
      )}

      {/* BoardUI Command Palette (Ctrl+K) — 100% Arabic including footer */}
      <CommandPalette
        isOpen={paletteOpen}
        onOpenChange={setPaletteOpen}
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
          if (key === "studio") {
            setTab("studio");
            setStudioView("clips");
          } else if (key === "production") {
            setTab("production");
          } else if (key === "templates") {
            openTemplateStudio();
          } else if (key === "profiles") {
            setEditingProfileId(null);
            setProfilesDrawerOpen(true);
          } else if (key === "settings") {
            openSettingsModal();
          } else if (key === "youtube") {
            void handleConnectYoutube();
          } else if (key === "theme") {
            applyTheme(themeMode === "dark" ? "light" : "dark");
          } else if (key === "update") {
            void handleCheckUpdate(true);
          }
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

      <AutomationProfileDrawer
        open={profilesDrawerOpen}
        profiles={profiles}
        compositions={compositions}
        accounts={accounts}
        initialEditId={editingProfileId}
        onClose={() => setProfilesDrawerOpen(false)}
        onProfilesChanged={setProfiles}
        onApplyProfile={(profile) => {
          setTab("studio");
          setStudioView("clips");
          setApplyProfileSignal({ profile, nonce: Date.now() });
        }}
        onNotify={notify}
      />

      <SettingsModal
        open={settingsOpen}
        settings={settings}
        loadError={settingsLoadError}
        settingsMsg={settingsMsg}
        accounts={accounts}
        connecting={connecting}
        onClose={() => setSettingsOpen(false)}
        onRetryLoad={() => {
          setSettingsLoadError(null);
          api
            .getSettings()
            .then(setSettings)
            .catch((err) =>
              setSettingsLoadError(
                localizeError(err instanceof Error ? err.message : "تعذر تحميل الإعدادات").friendly,
              ),
            );
        }}
        onSettingsChange={setSettings}
        onSettingsMsg={setSettingsMsg}
        onAccountRemoved={(id) => setAccounts((prev) => prev.filter((a) => a.id !== id))}
        onConnectYoutube={handleConnectYoutube}
      />
    </div>
  );
}

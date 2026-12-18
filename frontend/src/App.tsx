import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  AlertCircle,
  ArrowRight,
  CheckCircle2,
  ChevronDown,
  Download,
  ExternalLink,
  Layers,
  Loader2,
  Palette,
  Plus,
  Power,
  RefreshCw,
  Settings,
  Sliders,
  Sparkles,
  Trash2,
  X,
  Youtube,
  Zap,
} from "lucide-react";
import { api, type BootstrapState, type UpdateInfo } from "./api";
import { AutomationProfileDrawer } from "./components/AutomationProfileDrawer";
import { BrandLogo } from "./components/BrandLogo";
import { LiveProductionDock } from "./components/LiveProductionDock";
import { SettingsModal, type SettingsFeedback } from "./components/SettingsModal";
import { DiscoverPage } from "./pages/DiscoverPage";
import { QueuePage } from "./pages/QueuePage";
import { TemplateStudioPage } from "./pages/TemplateStudioPage";
import { localizeError } from "./utils/errorLocalization";
import { formatQueueProgress, isActiveJobStage } from "./utils/jobProgress";
import type {
  AppSettings,
  AutomationProfile,
  BulkJob,
  FrameSource,
  JobProgressEvent,
  ChannelBinding,
  CompositionDocument,
  MediaAsset,
  PublicYoutubeAccount,
} from "./types";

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
  const channelsMenuRef = useRef<HTMLDivElement | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);

  useEffect(() => {
    function onDocClick(e: MouseEvent) {
      if (channelsMenuRef.current && !channelsMenuRef.current.contains(e.target as Node)) {
        setChannelsMenuOpen(false);
      }
    }
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, []);
  const [connecting, setConnecting] = useState(false);
  const [settingsMsg, setSettingsMsg] = useState<SettingsFeedback | null>(null);
  const [settingsLoadError, setSettingsLoadError] = useState<string | null>(null);
  const [toast, setToast] = useState<{ text: string; tone: "success" | "error" } | null>(null);
  const toastTimerRef = useRef<number | undefined>(undefined);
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

  useEffect(() => {
    unmountedRef.current = false;
    return () => {
      unmountedRef.current = true;
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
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
        const latest = snapshot.map(job => {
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
    api.health().then((h) => {
      if (h?.version) setAppVersion(h.version);
      if (typeof h?.desktop === "boolean") setIsDesktop(h.desktop);
    }).catch(() => {});
    api.checkUpdate().then(setUpdateInfo).catch(() => {});
  }, []);

  async function handleShutdownApp() {
    if (activeJobsCount > 0) {
      const ok = window.confirm(
        `يوجد حالياً ${activeJobsCount} مهمة شغالة — هل أنت متأكد من إغلاق ClipFlow وإيقافها؟`,
      );
      if (!ok) return;
    }
    try {
      await api.shutdownApp();
      notify("تم إغلاق ClipFlow — يمكنك إغلاق النافذة الآن.");
      setTimeout(() => window.close(), 350);
    } catch (err) {
      notify(localizeError(err instanceof Error ? err.message : "تعذر إغلاق البرنامج الآن").friendly, "error");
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
            ? `تحديث جديد متاح: v${info.latestVersion}!`
            : `أنت على أحدث إصدار (v${info.currentVersion}) ✓`,
        );
      }
    } catch (err) {
      if (manual) {
        const loc = localizeError(err instanceof Error ? err.message : "تعذر الاتصال بـ GitHub لفحص التحديثات");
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
      text: "جاري تحميل التحديث والتحقق من التوقيع الرقمي وإعادة التشغيل تلقائياً...",
    });
    const prevVersion = appVersion;
    try {
      const res = await api.applyUpdate();
      if (!res.restarting) {
        setUpdatingApp(false);
        setUpdateBanner(null);
        notify(`أنت بالفعل على أحدث إصدار (v${res.latestVersion}) ✓`);
        return;
      }
      const targetVer = res.latestVersion;
      setUpdateBanner({
        tone: "info",
        text: `تم التحقق من التحديث v${targetVer} — جاري إعادة تشغيل ClipFlow...`,
      });
      // Poll /api/health up to 65s (matches watchdog restart + Windows Defender scan window).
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
                  text: `تراجع التحديث التلقائي تلقائياً للنسخة السابقة (v${prevVersion}) لحماية البرنامج — تقدر تحمّل النسخة الجديدة من GitHub مباشرة.`,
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
        text: "انتهت مهلة انتظار إعادة التشغيل التلقائي — اضغط «إعادة تحميل الصفحة» أو افتح ClipFlow مرة أخرى.",
        canReload: true,
      });
    } catch (err) {
      setUpdatingApp(false);
      const loc = localizeError(err instanceof Error ? err.message : "فشل التحديث التلقائي");
      setUpdateBanner({
        tone: "error",
        text: loc.friendly,
        technical: loc.technical,
      });
    }
  }

  // Poll first-run auto-bootstrapper while downloading or before first error; stop polling on failure until Retry.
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

  const notify = useCallback((msg: string, tone: "success" | "error" = "success") => {
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    setToast({ text: msg, tone });
    toastTimerRef.current = window.setTimeout(
      () => setToast((cur) => (cur?.text === msg ? null : cur)),
      tone === "error" ? 5500 : 3200,
    );
  }, []);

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
          notify(`جاهز للنشر: ${prevJob.title}`);
        }
        const next = [...current];
        next[existingIdx] = applyProgress(prevJob, ev);
        jobsRef.current = next;
        setJobs(next);
      },
      () => {
        // Resync full jobs list after SSE reconnect so no progress event is ever missed.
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
        notify("المتصفح منع فتح نافذة Google — اسمح بالنوافذ المنبثقة وحاول تاني.", "error");
        return;
      }
      if (!popup && isDesktop) {
        notify("تم فتح تسجيل الدخول في متصفحك — أكمل ربط القناة هناك وسنحدث قائمتك تلقائياً.");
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
            notify("تم ربط قناة يوتيوب بنجاح!");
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
          notify("تم ربط قناة يوتيوب بنجاح!");
        }
      }
    } catch (err) {
      notify(localizeError(err instanceof Error ? err.message : "تعذر بدء ربط قناة يوتيوب").friendly, "error");
    } finally {
      if (!unmountedRef.current) setConnecting(false);
    }
  }

  const activeJobs = jobs.filter((j) => isActiveJobStage(j.stage));
  const activeJobsCount = activeJobs.length;
  const readyJobsCount = jobs.filter((j) => j.stage === "ready").length;
  const hasLiveDock = tab === "studio" && studioView === "clips" && (activeJobsCount > 0 || readyJobsCount > 0);
  const leadActivePct = activeJobs.length > 0 ? formatQueueProgress(activeJobs[0]).overallPct : 0;

  useEffect(() => {
    if (activeJobs.length > 0) {
      document.title = `(${leadActivePct}%) ClipFlow Studio`;
    } else if (readyJobsCount > 0) {
      document.title = "✓ جاهز للنشر — ClipFlow Studio";
    } else {
      document.title = "ClipFlow Studio";
    }
  }, [activeJobs.length, leadActivePct, readyJobsCount]);

  const navItems: { id: Tab; testId: string; label: string; icon: React.ReactNode; badge?: number }[] = [
    { id: "studio", testId: "nav-studio", label: "الاستوديو", icon: <Sparkles className="h-4 w-4" /> },
    {
      id: "production",
      testId: "nav-production",
      label: "الإنتاج والنشر",
      icon: <Layers className="h-4 w-4" />,
      badge: activeJobsCount > 0 ? activeJobsCount : readyJobsCount > 0 ? readyJobsCount : undefined,
    },
  ];

  return (
    <div className="min-h-screen bg-slate-50 text-slate-900">
      <header className="sticky top-0 z-30 border-b border-slate-200/80 bg-white/95 backdrop-blur">
        <div className="mx-auto flex max-w-7xl flex-wrap items-center justify-between gap-3 px-4 py-3">
          <div className="flex items-center gap-2.5">
            <BrandLogo size={36} className="shrink-0 drop-shadow-xs" />
            <div className="flex items-center gap-1.5">
              <span className="text-lg font-bold tracking-tight text-slate-900">ClipFlow</span>
              {appVersion && (
                <span
                  dir="ltr"
                  className="rounded-md bg-slate-100 px-1.5 py-0.5 font-mono text-[10px] font-bold text-slate-500"
                >
                  v{appVersion}
                </span>
              )}
            </div>
          </div>
          <nav className="flex items-center gap-1 rounded-full border border-slate-200 bg-slate-100/80 p-1">
            {navItems.map((item) => (
              <button
                key={item.id}
                type="button"
                data-testid={item.testId}
                onClick={() => {
                  if (item.id === "studio" && tab === "studio") setStudioView("clips");
                  setTab(item.id);
                }}
                className={`inline-flex items-center gap-2 rounded-full px-4 py-1.5 text-sm font-semibold transition ${
                  tab === item.id
                    ? "bg-white text-violet-700 shadow-sm"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                {item.icon}
                <span>{item.label}</span>
                {item.badge !== undefined && (
                  <span
                    className={`rounded-full px-1.5 py-0.5 text-[11px] font-bold ${
                      tab === item.id ? "bg-violet-100 text-violet-700" : "bg-slate-200 text-slate-700"
                    }`}
                  >
                    {item.badge}
                  </span>
                )}
              </button>
            ))}
          </nav>
          <div className="flex items-center gap-2">
            <button
              type="button"
              data-testid="open-profiles-btn"
              onClick={() => {
                setEditingProfileId(null);
                setProfilesDrawerOpen(true);
              }}
              className="inline-flex items-center gap-1.5 rounded-full border border-violet-200 bg-violet-50/70 px-3 py-1.5 text-xs font-bold text-violet-700 transition hover:bg-violet-100"
            >
              <Sliders className="h-3.5 w-3.5" />
              <span className="hidden md:inline">البروفايلات</span>
              {profiles.length > 0 && (
                <span className="rounded-full bg-violet-600 px-1.5 py-0.2 text-[10px] text-white">
                  {profiles.length}
                </span>
              )}
            </button>
            {updateInfo?.updateAvailable ? (
              <button
                type="button"
                data-testid="auto-update-btn"
                disabled={updatingApp}
                onClick={handleApplyUpdate}
                className="inline-flex items-center gap-1.5 rounded-full bg-emerald-600 px-3 py-1.5 text-xs font-bold text-white shadow-sm transition hover:bg-emerald-700 disabled:opacity-60"
              >
                {updatingApp ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Download className="h-3.5 w-3.5" />}
                {updatingApp ? "جاري التحديث..." : `تحديث v${updateInfo.latestVersion}`}
              </button>
            ) : (
              <button
                type="button"
                data-testid="check-update-btn"
                disabled={checkingUpdate}
                onClick={() => handleCheckUpdate(true)}
                title={updateInfo ? `الإصدار الحالي v${updateInfo.currentVersion} — فحص التحديثات` : "فحص التحديثات"}
                className="inline-flex items-center gap-1 rounded-full border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 hover:text-slate-900 disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${checkingUpdate ? "animate-spin" : ""}`} />
                <span className="hidden sm:inline">تحديث</span>
              </button>
            )}
            {activeJobsCount > 0 && tab !== "production" && (
              <button
                type="button"
                onClick={() => setTab("production")}
                className="inline-flex items-center gap-1.5 rounded-full border border-violet-200 bg-violet-50 px-3 py-1.5 text-xs font-bold text-violet-700 hover:bg-violet-100"
              >
                <Zap className="h-3.5 w-3.5 animate-pulse text-amber-500" />
                <span>{leadActivePct}%</span>
              </button>
            )}
            <div ref={channelsMenuRef} className="relative">
              {accounts.length > 0 ? (
                <button
                  type="button"
                  data-testid="channels-menu-btn"
                  onClick={() => setChannelsMenuOpen((v) => !v)}
                  className="inline-flex items-center gap-1.5 rounded-full border border-emerald-200 bg-emerald-50 px-3.5 py-1.5 text-xs font-semibold text-emerald-800 hover:bg-emerald-100"
                >
                  <CheckCircle2 className="h-3.5 w-3.5 text-emerald-600" />
                  <span>قنواتي ({accounts.length})</span>
                  <ChevronDown className="h-3.5 w-3.5 text-emerald-600" />
                </button>
              ) : (
                <button
                  type="button"
                  data-testid="channels-menu-btn"
                  onClick={() => setChannelsMenuOpen((v) => !v)}
                  disabled={connecting}
                  className="inline-flex items-center gap-1.5 rounded-full bg-red-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-sm transition hover:bg-red-700 disabled:opacity-60"
                >
                  {connecting ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Youtube className="h-4 w-4" />}
                  ربط قناة يوتيوب
                </button>
              )}

              {channelsMenuOpen && (
                <div
                  data-testid="channels-menu"
                  className="absolute end-0 top-full z-40 mt-2 w-72 rounded-2xl border border-slate-200 bg-white p-2 shadow-xl"
                >
                  <div className="mb-1.5 px-2 pt-1 text-xs font-bold text-slate-800">
                    قنوات يوتيوب المربوطة ({accounts.length})
                  </div>

                  {accounts.length > 0 ? (
                    <div className="mb-2 max-h-48 space-y-1 overflow-y-auto">
                      {accounts.map((acc) => (
                        <div
                          key={acc.id}
                          className="flex items-center justify-between gap-2 rounded-xl bg-slate-50 px-2.5 py-2 text-xs"
                        >
                          <div className="flex min-w-0 items-center gap-2">
                            <Youtube className="h-3.5 w-3.5 shrink-0 text-red-600" />
                            <span className="truncate font-semibold text-slate-900">{acc.channelTitle}</span>
                          </div>
                          <button
                            type="button"
                            title="فصل القناة"
                            onClick={async () => {
                              try {
                                await api.deleteAccount(acc.id);
                                setAccounts((prev) => prev.filter((a) => a.id !== acc.id));
                                notify(`تم فصل قناة "${acc.channelTitle}"`);
                              } catch (err) {
                                notify(
                                  localizeError(err instanceof Error ? err.message : "تعذر فصل القناة").friendly,
                                  "error",
                                );
                              }
                            }}
                            className="rounded-lg p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      ))}
                    </div>
                  ) : (
                    <p className="mb-2 px-2 text-[11px] text-slate-500">
                      اربط قناة واحدة أو أكتر عشان تختار لكل فيديو القناة اللي هينزل عليها.
                    </p>
                  )}

                  <button
                    type="button"
                    data-testid="connect-new-channel-btn"
                    disabled={connecting}
                    onClick={() => {
                      setChannelsMenuOpen(false);
                      handleConnectYoutube();
                    }}
                    className="flex w-full items-center justify-center gap-1.5 rounded-xl bg-red-600 px-3 py-2 text-xs font-bold text-white transition hover:bg-red-700 disabled:opacity-60"
                  >
                    {connecting ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Plus className="h-3.5 w-3.5" />}
                    ربط قناة يوتيوب جديدة
                  </button>

                  <p className="mt-2 rounded-xl bg-slate-50 px-2.5 py-1.5 text-[10px] leading-relaxed text-slate-500">
                    لو ظهرت شاشة تحذير من Google اضغط <strong>إعدادات متقدمة ← المتابعة</strong> (طبيعي للتطبيقات المحلية).
                  </p>
                </div>
              )}
            </div>
            <button
              type="button"
              onClick={() => {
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
              }}
              aria-label="الإعدادات"
              title="الإعدادات"
              className="rounded-full border border-slate-200 bg-white p-2 text-slate-600 hover:bg-slate-100 hover:text-slate-900"
            >
              <Settings className="h-4 w-4" />
            </button>
            <button
              type="button"
              data-testid="quit-app-btn"
              onClick={handleShutdownApp}
              aria-label="إغلاق البرنامج"
              title="إغلاق ClipFlow من الخلفية"
              className="rounded-full border border-slate-200 bg-white p-2 text-slate-500 hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
            >
              <Power className="h-4 w-4" />
            </button>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-7xl px-4 py-6">
        {updateBanner && (
          <div
            className={`mb-5 rounded-2xl border p-4 text-xs shadow-sm ${
              updateBanner.tone === "error"
                ? "border-rose-200 bg-rose-50 text-rose-800"
                : "border-violet-200 bg-violet-50 text-violet-900"
            }`}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2 font-semibold">
                {updateBanner.tone === "info" ? (
                  <Loader2 className="h-4 w-4 animate-spin text-violet-600" />
                ) : (
                  <AlertCircle className="h-4 w-4 text-rose-600" />
                )}
                <span>{updateBanner.text}</span>
              </div>
              <div className="flex items-center gap-2">
                {updateBanner.canReload && (
                  <button
                    type="button"
                    onClick={() => window.location.reload()}
                    className="rounded-lg bg-slate-900 px-3 py-1 font-semibold text-white hover:bg-slate-800"
                  >
                    إعادة تحميل الصفحة
                  </button>
                )}
                {updateBanner.tone === "error" && updateInfo?.releaseUrl && (
                  <a
                    href={updateInfo.releaseUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 rounded-lg border border-rose-300 bg-white px-2.5 py-1 font-semibold text-rose-700 hover:bg-rose-100"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    تحميل يدوي من GitHub
                  </a>
                )}
                {!updatingApp && (
                  <button
                    type="button"
                    onClick={() => setUpdateBanner(null)}
                    aria-label="إغلاق"
                    className="rounded-lg p-1 hover:bg-black/5"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            </div>
            {updateBanner.technical && (
              <details className="mt-2">
                <summary className="cursor-pointer font-semibold opacity-80">التفاصيل التقنية</summary>
                <pre dir="ltr" className="mt-1 overflow-x-auto rounded-lg bg-white/80 p-2 font-mono text-[11px] text-slate-700">
                  {updateBanner.technical}
                </pre>
              </details>
            )}
          </div>
        )}
        {bootstrap && !bootstrap.ready && (() => {
          const isFailed = !bootstrap.downloading && !!bootstrap.error;
          const locBootErr = bootstrap.error ? localizeError(bootstrap.error) : null;
          return (
            <div
              className={`mb-5 rounded-2xl border bg-white p-5 shadow-sm ${
                isFailed ? "border-rose-200" : "border-indigo-200"
              }`}
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2.5">
                  {bootstrap.downloading ? (
                    <Loader2 className="h-5 w-5 animate-spin text-indigo-600" />
                  ) : (
                    <AlertCircle className="h-5 w-5 text-rose-600" />
                  )}
                  <div>
                    <h3 className="text-sm font-bold text-slate-900">
                      {bootstrap.downloading
                        ? "جاري تجهيز محرك الفيديو تلقائياً (لأول مرة فقط)"
                        : "توقف تجهيز محرك الفيديو — اضغط «إعادة المحاولة»"}
                    </h3>
                    <p className="text-xs text-slate-600">{bootstrap.step}</p>
                  </div>
                </div>
                <span
                  dir="ltr"
                  className={`rounded-xl px-3 py-1 font-mono text-sm font-bold ${
                    isFailed ? "bg-rose-50 text-rose-700" : "bg-indigo-50 text-indigo-700"
                  }`}
                >
                  {Math.round(bootstrap.progress * 100)}%
                </span>
              </div>
              {bootstrap.missing.length > 0 && (
                <div className="mt-2.5 flex flex-wrap items-center gap-1.5 text-[11px]">
                  <span className="font-semibold text-slate-500">الأدوات المطلوبة:</span>
                  {bootstrap.missing.map((tool) => (
                    <span
                      key={tool}
                      dir="ltr"
                      className="rounded-lg border border-slate-200 bg-slate-50 px-2 py-0.5 font-mono font-semibold text-slate-700"
                    >
                      {tool}
                    </span>
                  ))}
                </div>
              )}
              <div className="mt-3 h-2 w-full overflow-hidden rounded-full bg-slate-100">
                <div
                  style={{ width: `${Math.max(4, Math.round(bootstrap.progress * 100))}%` }}
                  className={`h-full rounded-full transition-all duration-300 ${
                    isFailed ? "bg-rose-500" : "bg-indigo-600"
                  }`}
                />
              </div>
              {!bootstrap.downloading && (
                <div className="mt-3 space-y-2 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <span>{locBootErr?.friendly ?? "بعض الأدوات الأساسية لم تكتمل بعد — اضغط إعادة المحاولة."}</span>
                    <button
                      type="button"
                      disabled={retryingBootstrap}
                      onClick={async () => {
                        setRetryingBootstrap(true);
                        try {
                          const next = await api.startBootstrap();
                          setBootstrap(next);
                          setBootstrapPollEpoch((n) => n + 1);
                        } catch (err) {
                          notify(
                            localizeError(err instanceof Error ? err.message : "تعذر إعادة تحميل الأدوات").friendly,
                            "error",
                          );
                        } finally {
                          setRetryingBootstrap(false);
                        }
                      }}
                      className="rounded-lg bg-rose-600 px-3 py-1 font-semibold text-white hover:bg-rose-700 disabled:opacity-50"
                    >
                      {retryingBootstrap ? "جاري البدء..." : "إعادة المحاولة"}
                    </button>
                  </div>
                  {locBootErr?.technical && (
                    <details>
                      <summary className="cursor-pointer font-semibold opacity-80">التفاصيل التقنية</summary>
                      <pre dir="ltr" className="mt-1 overflow-x-auto rounded-lg bg-white/80 p-2 font-mono text-[11px] text-slate-700">
                        {locBootErr.technical}
                      </pre>
                    </details>
                  )}
                </div>
              )}
            </div>
          );
        })()}
        <div
          className={tab === "studio" && studioView === "clips" ? undefined : "hidden"}
          aria-hidden={tab !== "studio" || studioView !== "clips"}
        >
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
            onOpenTemplateStudio={() => {
              setStudio((current) => current ?? { sourceId: "", key: 0 });
              setTab("studio");
              setStudioView("template");
            }}
            onConnectYoutube={handleConnectYoutube}
            onNotify={notify}
            onSources={setSources}
            onEditFrame={(id) => {
              if (editorDirty.current && !window.confirm("في تعديلات مش محفوظة. نحتفظ بمسودة ونفتح المقطع؟")) return;
              setStudio(current => ({ sourceId: id, key: (current?.key ?? 0) + 1 }));
              setTab("studio");
              setStudioView("template");
            }}
            onJobsQueued={() => {
              refreshJobs();
              notify("تمت الإضافة لخط الإنتاج — تابع التقدم من الشريط السفلي أو افتح الإنتاج!");
            }}
          />
        </div>
        {studio && (
          <div hidden={!(tab === "studio" && studioView === "template")}>
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-violet-200/80 bg-white px-4 py-2.5 shadow-xs">
              <div className="flex items-center gap-2.5">
                <button
                  type="button"
                  data-testid="back-to-studio-btn"
                  onClick={() => setStudioView("clips")}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3 py-1.5 text-xs font-bold text-white hover:bg-slate-800"
                >
                  <ArrowRight className="h-3.5 w-3.5" />
                  رجوع للاستوديو
                </button>
                <span className="inline-flex items-center gap-1.5 text-xs font-bold text-slate-700">
                  <Palette className="h-3.5 w-3.5 text-violet-600" />
                  محرر القوالب المرئي
                </span>
              </div>
              <span className="text-[11px] text-slate-500">
                بطاقات المقاطع محفوظة في الاستوديو كما تركتها ✓
              </span>
            </div>
            <TemplateStudioPage
              key={studio.key}
              active={tab === "studio" && studioView === "template"}
              dirtyRef={editorDirty}
              sources={sources}
              sourceId={studio.sourceId}
              compositions={compositions}
              assets={assets}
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
            onNotify={notify}
            onConnectYoutube={handleConnectYoutube}
            onRefresh={refreshJobs}
          />
        )}
      </main>

      {hasLiveDock && (
        <LiveProductionDock
          jobs={jobs}
          onOpenProduction={() => setTab("production")}
        />
      )}

      {toast && (
        <div
          className={`fixed left-5 z-50 flex items-center gap-2 rounded-2xl px-4 py-3 text-xs font-semibold text-white shadow-xl transition-all ${
            hasLiveDock ? "bottom-24" : "bottom-5"
          } ${toast.tone === "error" ? "bg-rose-700" : "bg-slate-900"}`}
        >
          {toast.tone === "error" ? (
            <AlertCircle className="h-4 w-4 shrink-0 text-rose-200" />
          ) : (
            <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
          )}
          <span>{toast.text}</span>
        </div>
      )}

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

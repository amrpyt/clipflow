import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  Download,
  Layers,
  Loader2,
  Palette,
  Plus,
  Power,
  RefreshCw,
  Settings,
  Sparkles,
  Trash2,
  Youtube,
  Zap,
} from "lucide-react";
import { api, type BootstrapState, type UpdateInfo } from "./api";
import { BrandLogo } from "./components/BrandLogo";
import { SettingsModal } from "./components/SettingsModal";
import { DiscoverPage } from "./pages/DiscoverPage";
import { QueuePage } from "./pages/QueuePage";
import { TemplateStudioPage } from "./pages/TemplateStudioPage";
import { formatQueueProgress, isActiveJobStage } from "./utils/jobProgress";
import type {
  AppSettings,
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

type Tab = "discover" | "templates" | "queue";

export default function App() {
  const [sources, setSources] = useState<FrameSource[]>([]);
  const [studio, setStudio] = useState<{ sourceId: string; key: number } | null>(null);
  const editorDirty = useRef(false);
  const [tab, setTab] = useState<Tab>("discover");
  const [compositions, setCompositions] = useState<CompositionDocument[]>([]);
  const [bindings, setBindings] = useState<ChannelBinding[]>([]);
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
  const [settingsMsg, setSettingsMsg] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [bootstrap, setBootstrap] = useState<BootstrapState | null>(null);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [appVersion, setAppVersion] = useState<string>("");
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updatingApp, setUpdatingApp] = useState(false);
  const unmountedRef = useRef(false);
  const jobsRef = useRef<BulkJob[]>([]);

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
    notify("تم إغلاق ClipFlow — يمكنك إغلاق النافذة الآن.");
    try {
      await api.shutdownApp();
      setTimeout(() => window.close(), 350);
    } catch {
      // ignore
    }
  }

  async function handleCheckUpdate(manual = false) {
    setCheckingUpdate(true);
    try {
      const info = await api.checkUpdate();
      setUpdateInfo(info);
      if (manual) {
        notify(
          info.updateAvailable
            ? `تحديث جديد متاح: v${info.latestVersion}!`
            : `أنت على أحدث إصدار (v${info.currentVersion}) ✓`,
        );
      }
    } catch {
      if (manual) notify("تعذر الاتصال بـ GitHub لفحص التحديثات");
    } finally {
      setCheckingUpdate(false);
    }
  }

  async function handleApplyUpdate() {
    setUpdatingApp(true);
    notify("جاري تحميل التحديث وإعادة تشغيل ClipFlow تلقائياً...");
    try {
      const res = await api.applyUpdate();
      const targetVer = res.latestVersion;
      // Poll /api/health until the restarted binary comes back online (up to 30s)
      const deadline = Date.now() + 30_000;
      await new Promise((r) => setTimeout(r, 1200));
      while (Date.now() < deadline && !unmountedRef.current) {
        try {
          const h = await api.health();
          if (h?.ok && (!targetVer || h.version === targetVer)) {
            window.location.reload();
            return;
          }
        } catch {
          // Server is restarting; keep polling
        }
        await new Promise((r) => setTimeout(r, 700));
      }
      window.location.reload();
    } catch (err) {
      setUpdatingApp(false);
      notify(err instanceof Error ? err.message : "فشل التحديث التلقائي");
    }
  }

  // Poll first-run auto-bootstrapper only if tools are not ready yet (resilient to transient errors)
  useEffect(() => {
    let active = true;
    let timer: number | undefined;
    async function poll() {
      try {
        const st = await api.getBootstrap();
        if (!active) return;
        setBootstrap(st);
        if (!st.ready) {
          timer = window.setTimeout(poll, 800);
        }
      } catch {
        if (active) {
          timer = window.setTimeout(poll, 2000);
        }
      }
    }
    poll();
    return () => {
      active = false;
      if (timer) window.clearTimeout(timer);
    };
  }, []);

  const notify = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3200);
  }, []);

  const loadAll = useCallback(async () => {
    if (!pendingEvents.current) void refreshJobs();
    const [c, b, a, acc, st] = await Promise.allSettled([
      api.listCompositions(),
      api.listBindings(),
      api.listAssets(),
      api.listAccounts(),
      api.getSettings(),
    ]);
    if (c.status === "fulfilled") setCompositions(c.value);
    if (b.status === "fulfilled") setBindings(b.value);
    if (a.status === "fulfilled") setAssets(a.value);
    if (acc.status === "fulfilled") setAccounts(acc.value);
    if (st.status === "fulfilled") setSettings(st.value);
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
      window.open(url, "_blank", "width=560,height=700");
      const deadline = Date.now() + 90_000;
      const beforeSig = accounts.map((a) => `${a.id}:${a.channelTitle}`).join("|");
      while (Date.now() < deadline && !unmountedRef.current) {
        await new Promise((r) => setTimeout(r, 2000));
        if (unmountedRef.current) return;
        const fresh = await api.listAccounts().catch(() => null);
        if (!fresh) continue;
        const freshSig = fresh.map((a) => `${a.id}:${a.channelTitle}`).join("|");
        if (fresh.length > accounts.length || freshSig !== beforeSig) {
          setAccounts(fresh);
          notify("تم ربط قناة يوتيوب بنجاح!");
          break;
        }
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : "تعذر بدء ربط قناة يوتيوب");
    } finally {
      if (!unmountedRef.current) setConnecting(false);
    }
  }

  const activeJobs = jobs.filter((j) => isActiveJobStage(j.stage));
  const activeJobsCount = activeJobs.length;
  const leadActivePct = activeJobs.length > 0 ? formatQueueProgress(activeJobs[0]).overallPct : 0;

  useEffect(() => {
    if (activeJobs.length > 0) {
      document.title = `(${leadActivePct}%) ClipFlow`;
    } else if (jobs.some((j) => j.stage === "ready")) {
      document.title = "✓ جاهز للنشر — ClipFlow";
    } else {
      document.title = "ClipFlow — YouTube Clipping & Automation Studio";
    }
  }, [activeJobs.length, leadActivePct, jobs]);

  const navItems: { id: Tab; label: string; icon: React.ReactNode; badge?: number }[] = [
    { id: "discover", label: "الكليبس", icon: <Sparkles className="h-4 w-4" /> },
    { id: "templates", label: "شكل الفيديو", icon: <Palette className="h-4 w-4" /> },
    {
      id: "queue",
      label: "المهام والنشر",
      icon: <Layers className="h-4 w-4" />,
      badge: activeJobsCount > 0 ? activeJobsCount : undefined,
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
                onClick={() => {
                  if (item.id === "templates") setStudio(current => current ?? { sourceId: "", key: 0 });
                  setTab(item.id);
                }}
                className={`inline-flex items-center gap-2 rounded-full px-4 py-1.5 text-sm font-medium transition ${
                  tab === item.id
                    ? "bg-white text-violet-700 shadow-sm"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                {item.icon}
                <span>{item.label}</span>
                {item.badge !== undefined && (
                  <span
                    className={`rounded-full px-1.5 py-0.5 text-[11px] font-semibold ${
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
            {activeJobsCount > 0 && tab !== "queue" && (
              <button
                type="button"
                onClick={() => setTab("queue")}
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
                              await api.deleteAccount(acc.id);
                              setAccounts((prev) => prev.filter((a) => a.id !== acc.id));
                              notify(`تم فصل قناة "${acc.channelTitle}"`);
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
                setSettingsOpen(true);
                if (!settings) {
                  api.getSettings().then(setSettings).catch(() => {});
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
        {bootstrap && !bootstrap.ready && (
          <div className="mb-5 rounded-2xl border border-indigo-200 bg-white p-5 shadow-sm">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <Loader2 className="h-5 w-5 animate-spin text-indigo-600" />
                <div>
                  <h3 className="text-sm font-bold text-slate-900">
                    جاري تجهيز محرك الفيديو تلقائياً (لأول مرة فقط)
                  </h3>
                  <p className="text-xs text-slate-600">{bootstrap.step}</p>
                </div>
              </div>
              <span dir="ltr" className="rounded-xl bg-indigo-50 px-3 py-1 font-mono text-sm font-bold text-indigo-700">
                {Math.round(bootstrap.progress * 100)}%
              </span>
            </div>
            <div className="mt-3 h-2 w-full overflow-hidden rounded-full bg-slate-100">
              <div
                style={{ width: `${Math.max(4, Math.round(bootstrap.progress * 100))}%` }}
                className="h-full rounded-full bg-indigo-600 transition-all duration-300"
              />
            </div>
            {bootstrap.error && (
              <div className="mt-3 flex items-center justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
                <span>{bootstrap.error}</span>
                <button
                  type="button"
                  onClick={() => api.startBootstrap().then(setBootstrap).catch(() => {})}
                  className="rounded-lg bg-rose-600 px-3 py-1 font-semibold text-white hover:bg-rose-700"
                >
                  إعادة المحاولة
                </button>
              </div>
            )}
          </div>
        )}
        <div className={tab === "discover" ? undefined : "hidden"} aria-hidden={tab !== "discover"}>
          <DiscoverPage
            compositions={compositions}
            bindings={bindings}
            accounts={accounts}
            onConnectYoutube={handleConnectYoutube}
            onNotify={notify}
            onRefreshBindings={() => api.listBindings().then(setBindings).catch(() => {})}
            onSources={setSources}
            onEditFrame={(id) => {
              if (editorDirty.current && !window.confirm("في تعديلات مش محفوظة. نحتفظ بمسودة ونفتح المقطع؟")) return;
              setStudio(current => ({ sourceId: id, key: (current?.key ?? 0) + 1 }));
              setTab("templates");
            }}
            onJobsQueued={() => {
              refreshJobs();
              notify("تمت الإضافة للطابور — جاري التحميل والتجهيز!");
              setTab("queue");
            }}
          />
        </div>
        {studio && (
          <div hidden={tab !== "templates"}>
            <TemplateStudioPage key={studio.key} active={tab === "templates"} dirtyRef={editorDirty}
              sources={sources} sourceId={studio.sourceId} compositions={compositions}
              assets={assets} onNotify={notify} onRefresh={loadAll} />
          </div>
        )}
        {tab === "queue" && (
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

      {toast && (
        <div className="fixed bottom-5 left-5 z-50 flex items-center gap-2 rounded-2xl bg-slate-900 px-4 py-3 text-xs font-semibold text-white shadow-xl">
          <CheckCircle2 className="h-4 w-4 text-emerald-400" />
          <span>{toast}</span>
        </div>
      )}

      <SettingsModal
        open={settingsOpen}
        settings={settings}
        settingsMsg={settingsMsg}
        accounts={accounts}
        connecting={connecting}
        onClose={() => setSettingsOpen(false)}
        onSettingsChange={setSettings}
        onSettingsMsg={setSettingsMsg}
        onAccountRemoved={(id) => setAccounts((prev) => prev.filter((a) => a.id !== id))}
        onConnectYoutube={handleConnectYoutube}
      />
    </div>
  );
}

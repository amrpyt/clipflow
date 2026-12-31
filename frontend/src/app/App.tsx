import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "@/shared/api";
import { AutomationProfileDrawer } from "@/features/profiles/AutomationProfileDrawer";
import { LiveProductionDock } from "@/features/queue/LiveProductionDock";
import { SettingsModal, type SettingsFeedback } from "@/features/settings/SettingsModal";
import { toast } from "@/shared/ui/base/toast/toast";
import { DiscoverPage } from "@/features/studio/DiscoverPage";
import { QueuePage } from "@/features/queue/QueuePage";
import { TemplateStudioPage } from "@/features/editor/TemplateStudioPage";
import type {
  AppSettings,
  AutomationProfile,
  ChannelBinding,
  CompositionDocument,
  FrameSource,
  MediaAsset,
  PublicYoutubeAccount,
} from "@/shared/types";
import { localizeError } from "@/shared/lib/errorLocalization";
import { formatQueueProgress, isActiveJobStage } from "@/shared/lib/jobProgress";
import { AppHeader, type Tab } from "./AppHeader";
import { AppSidebar, type Place } from "./AppSidebar";
import { LibraryPage } from "@/features/queue/LibraryPage";
import { AppCommandPalette } from "./AppCommandPalette";
import { BootstrapBanner } from "./BootstrapBanner";
import { UpdateBanner } from "./UpdateBanner";
import { useAppUpdate } from "./useAppUpdate";
import { useYoutubeConnect } from "./useYoutubeConnect";
import { useJobs } from "@/features/queue/useJobs";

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
  const [accounts, setAccounts] = useState<PublicYoutubeAccount[]>([]);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [settingsMsg, setSettingsMsg] = useState<SettingsFeedback | null>(null);
  const [settingsLoadError, setSettingsLoadError] = useState<string | null>(null);

  const notify = useCallback((msg: string, tone: "success" | "error" = "success") => {
    if (tone === "error") {
      toast.error(msg, { duration: 5500 });
    } else {
      toast.success(msg, { duration: 3600 });
    }
  }, []);

  const { jobs, jobLoad, refreshJobs, refreshIfIdle } = useJobs(notify);
  const {
    appVersion,
    isDesktop,
    updateInfo,
    updateBanner,
    setUpdateBanner,
    checkingUpdate,
    updatingApp,
    handleCheckUpdate,
    handleApplyUpdate,
  } = useAppUpdate(notify);
  const { connecting, handleConnectYoutube } = useYoutubeConnect({
    accounts,
    setAccounts,
    isDesktop,
    notify,
  });

  const removeAccount = (id: string) => setAccounts((prev) => prev.filter((a) => a.id !== id));

  function goToClips() {
    setTab("studio");
    setStudioView("clips");
  }

  function openProfiles() {
    setEditingProfileId(null);
    setProfilesDrawerOpen(true);
  }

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

  const loadAll = useCallback(async () => {
    refreshIfIdle();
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
  }, [refreshIfIdle]);

  useEffect(() => {
    loadAll();
  }, [loadAll]);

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

  const showingClips = tab === "studio" && studioView === "clips";
  const showingTemplate = tab === "studio" && studioView === "template";
  const place: Place = settingsOpen
    ? "settings"
    : showingTemplate
      ? "templates"
      : tab;

  function goTo(next: Place) {
    if (next === "settings") openSettingsModal();
    else if (next === "templates") openTemplateStudio();
    else if (next === "studio") goToClips();
    else setTab(next);
  }

  return (
    <div className="min-h-screen bg-background-full text-text-primary">
      <AppHeader
        tab={tab}
        onSelectTab={(next) => {
          if (next === "studio" && tab === "studio") setStudioView("clips");
          setTab(next);
        }}
        appVersion={appVersion}
        updateInfo={updateInfo}
        updatingApp={updatingApp}
        onApplyUpdate={handleApplyUpdate}
        checkingUpdate={checkingUpdate}
        onCheckUpdate={() => void handleCheckUpdate(true)}
        activeJobsCount={activeJobsCount}
        leadActivePct={leadActivePct}
        accounts={accounts}
        connecting={connecting}
        onConnectYoutube={handleConnectYoutube}
        onAccountRemoved={removeAccount}
        profilesCount={profiles.length}
        onOpenProfiles={openProfiles}
        onOpenPalette={() => setPaletteOpen(true)}
        notify={notify}
      />

      <div className="flex">
        <AppSidebar current={place} queueCount={activeJobsCount} onGo={goTo} />

      <main className="mx-auto min-w-0 max-w-7xl flex-1 px-4 py-5">
        <UpdateBanner
          updateBanner={updateBanner}
          updateInfo={updateInfo}
          updatingApp={updatingApp}
          onDismiss={() => setUpdateBanner(null)}
        />

        <BootstrapBanner notify={notify} />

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
        {tab === "library" && (
          <LibraryPage
            jobs={jobs}
            accounts={accounts}
            onNotify={notify}
            onConnectYoutube={handleConnectYoutube}
            onRefresh={refreshJobs}
            onGoToStudio={goToClips}
          />
        )}
      </main>
      </div>

      {hasLiveDock && (
        <LiveProductionDock jobs={jobs} onOpenProduction={() => setTab("production")} />
      )}

      <AppCommandPalette
        isOpen={paletteOpen}
        onOpenChange={setPaletteOpen}
        onGoStudio={goToClips}
        onGoProduction={() => setTab("production")}
        onOpenTemplates={openTemplateStudio}
        onOpenProfiles={openProfiles}
        onOpenSettings={openSettingsModal}
        onConnectYoutube={() => void handleConnectYoutube()}
        onCheckUpdate={() => void handleCheckUpdate(true)}
      />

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
        onAccountRemoved={removeAccount}
        onConnectYoutube={handleConnectYoutube}
      />
    </div>
  );
}

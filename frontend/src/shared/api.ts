import type {
  AppSettings,
  AutomationProfile,
  BulkJob,
  ChannelBinding,
  ClipPromptOptions,
  CompositionDocument,
  HealthResponse,
  HookIntroConfig,
  HookMoment,
  JobProgressEvent,
  MediaAsset,
  ParsedClipRange,
  PublicYoutubeAccount,
  PublishRequest,
  QualityPreset,
  SilenceConfig,
  TranscriptSegment,
  VideoMetadata,
} from "./types";

async function responseError(res: Response, fallback: string): Promise<Error> {
  const text = await res.text().catch(() => "");
  let message = fallback;
  try {
    const body = JSON.parse(text);
    if (typeof body?.error === "string" && body.error) message = body.error;
    else if (text && typeof body === "string") message = body;
  } catch {
    if (text) message = text;
  }
  return new Error(message);
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  if (!(init?.body instanceof FormData) && !headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }
  const res = await fetch(path, {
    ...init,
    headers,
  });
  if (!res.ok) {
    throw await responseError(res, `HTTP ${res.status}`);
  }
  if (res.status === 204) return undefined as T;
  return res.json();
}

export interface BootstrapState {
  ready: boolean;
  downloading: boolean;
  progress: number;
  step: string;
  missing: string[];
  error: string | null;
}

export interface LocalVideoInfo {
  previewId?: string;
  cancelled: boolean;
  filePath?: string;
  fileName?: string;
  durationSec?: number;
  peaks?: number[];
}

export interface UpdateInfo {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  downloadUrl: string | null;
  releaseUrl: string;
  notes: string;
}

export const api = {
  health: () => request<HealthResponse>("/api/health"),
  checkUpdate: () => request<UpdateInfo>("/api/app/update"),
  applyUpdate: () =>
    request<{ restarting: boolean; latestVersion: string }>("/api/app/update", { method: "POST" }),
  shutdownApp: () => request<{ ok: boolean }>("/api/app/shutdown", { method: "POST" }),
  getBootstrap: () => request<BootstrapState>("/api/tools/bootstrap"),
  startBootstrap: () => request<BootstrapState>("/api/tools/bootstrap", { method: "POST" }),
  updateYtDlp: () =>
    request<{ ok: boolean; path: string }>("/api/tools/update-ytdlp", { method: "POST" }),

  getSettings: () => request<AppSettings>("/api/settings"),
  saveSettings: (s: AppSettings) =>
    request<AppSettings>("/api/settings", { method: "PUT", body: JSON.stringify(s) }),
  uploadCookies: async (file: File): Promise<AppSettings> => {
    const fd = new FormData();
    fd.append("file", file);
    return request<AppSettings>("/api/settings/cookies", { method: "POST", body: fd });
  },
  autoImportCookies: () =>
    request<{ found: boolean; sourceFile?: string; settings?: AppSettings }>(
      "/api/settings/cookies/auto-import",
      { method: "POST" },
    ),

  waveform: (url: string) =>
    request<{durationSec: number; peaks: number[]}>("/api/videos/waveform", {
      method: "POST", body: JSON.stringify({url}),
    }),
  analyzeVideo: (url: string) =>
    request<{ metadata: VideoMetadata; transcript: TranscriptSegment[]; transcriptError?: string | null }>("/api/videos/analyze", {
      method: "POST",
      body: JSON.stringify({ url }),
    }),

  fetchTranscript: (url: string) =>
    request<{ segments: TranscriptSegment[]; text: string }>("/api/videos/transcript", {
      method: "POST",
      body: JSON.stringify({ url }),
    }),

  buildClipPrompt: (
    videoTitle: string,
    goal: string,
    segments: TranscriptSegment[],
    options?: Partial<ClipPromptOptions>,
  ) =>
    request<{ prompt: string }>("/api/videos/prompt/clips", {
      method: "POST",
      body: JSON.stringify({ videoTitle, goal, segments, options }),
    }),

  buildSeoPrompt: (clipTitle: string, clipTranscript: string) =>
    request<{ prompt: string }>("/api/videos/prompt/seo", {
      method: "POST",
      body: JSON.stringify({ clipTitle, clipTranscript }),
    }),
  buildHookPrompt: (
    videoTitle: string,
    clipStartSec: number,
    clipEndSec: number,
    hookCount: number,
    segments: TranscriptSegment[],
  ) =>
    request<{ prompt: string }>("/api/videos/prompt/hooks", {
      method: "POST",
      body: JSON.stringify({ videoTitle, clipStartSec, clipEndSec, hookCount, segments }),
    }),
  parseHooks: (
    text: string,
    clipStartSec?: number,
    clipEndSec?: number,
    segments: TranscriptSegment[] = [],
  ) => {
    const hasRange = clipStartSec != null && clipEndSec != null
      && Number.isFinite(clipStartSec) && Number.isFinite(clipEndSec)
      && clipStartSec >= 0 && clipEndSec > clipStartSec;
    return request<{ moments: HookMoment[] }>("/api/videos/parse-hooks", {
      method: "POST",
      body: JSON.stringify({
        text,
        segments,
        clipStartSec: hasRange ? clipStartSec : null,
        clipEndSec: hasRange ? clipEndSec : null,
      }),
    });
  },
  suggestHooks: (
    segments: TranscriptSegment[],
    clipStartSec: number,
    clipEndSec: number,
    count = 3,
  ) =>
    request<{ moments: HookMoment[] }>("/api/videos/suggest-hooks", {
      method: "POST",
      body: JSON.stringify({ segments, clipStartSec, clipEndSec, count }),
    }),

  parseBulk: (text: string) =>
    request<{ clips: ParsedClipRange[] }>("/api/videos/parse-bulk", {
      method: "POST",
      body: JSON.stringify({ text }),
    }),

  exportSrt: (segments: TranscriptSegment[], startSec?: number, endSec?: number) =>
    request<{ srt: string; cueCount: number }>("/api/videos/srt", {
      method: "POST",
      body: JSON.stringify({ segments, startSec, endSec }),
    }),

  pickLocalVideo: () =>
    request<LocalVideoInfo>("/api/local/pick-video", { method: "POST" }),
  pickLocalFolder: () =>
    request<{ cancelled: boolean; path?: string }>("/api/local/pick-folder", { method: "POST" }),
  openLocalFolder: (path: string) =>
    request<{ ok: boolean }>("/api/local/open-folder", {
      method: "POST",
      body: JSON.stringify({ path }),
    }),
  inspectLocalVideo: (filePath: string) =>
    request<LocalVideoInfo>("/api/local/inspect", {
      method: "POST",
      body: JSON.stringify({ filePath }),
    }),

  jobWaveform: (id: string) =>
    request<{ durationSec: number; peaks: number[] }>(`/api/jobs/${id}/waveform`),

  listCompositions: () => request<CompositionDocument[]>("/api/compositions"),
  saveComposition: (doc: CompositionDocument) =>
    request<CompositionDocument>("/api/compositions", {
      method: "POST",
      body: JSON.stringify(doc),
    }),
  listCompositionRevisions: (templateId: string) =>
    request<CompositionDocument[]>(`/api/compositions/${templateId}/revisions`),
  deleteComposition: (templateId: string) =>
    request<void>(`/api/compositions/${templateId}`, { method: "DELETE" }),

  previewComposition: async (
    composition: CompositionDocument,
    sampleUrl?: string,
    atSec?: number,
    signal?: AbortSignal,
    raw = false,
  ): Promise<string> => {
    const res = await fetch("/api/editor/preview", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      signal,
      body: JSON.stringify({
        composition,
        sampleUrl: sampleUrl?.trim() || null,
        atSec: atSec ?? 5,
        raw,
      }),
    });
    if (!res.ok) {
      throw await responseError(res, `Preview failed (${res.status})`);
    }
    const blob = await res.blob();
    return URL.createObjectURL(blob);
  },

  listBindings: () => request<ChannelBinding[]>("/api/template-bindings"),
  saveBinding: (channelKey: string, templateId: string) =>
    request<ChannelBinding>("/api/template-bindings", {
      method: "PUT",
      body: JSON.stringify({ channelKey, templateId }),
    }),
  deleteBinding: (channelKey: string) =>
    request<void>(`/api/template-bindings/${encodeURIComponent(channelKey)}`, {
      method: "DELETE",
    }),

  listProfiles: () => request<AutomationProfile[]>("/api/profiles"),
  saveProfile: (profile: AutomationProfile) =>
    request<AutomationProfile>("/api/profiles", {
      method: "POST",
      body: JSON.stringify(profile),
    }),
  deleteProfile: (id: string) =>
    request<void>(`/api/profiles/${encodeURIComponent(id)}`, { method: "DELETE" }),

  listAssets: () => request<MediaAsset[]>("/api/assets"),
  uploadAsset: async (kind: "logo" | "background" | "thumbnail" | "video" | "audio", file: File): Promise<MediaAsset> => {
    const fd = new FormData();
    fd.append("kind", kind);
    fd.append("file", file);
    return request<MediaAsset>("/api/assets", { method: "POST", body: fd });
  },
  deleteAsset: (id: string) => request<void>(`/api/assets/${id}`, { method: "DELETE" }),
  assetFileUrl: (id: string) => `/api/assets/${id}/file`,
  localPreviewUrl: (id: string) => `/api/local/preview/${id}`,
  hookPreviewUrl: (query: URLSearchParams) => `/api/videos/hook-preview?${query.toString()}`,

  listJobs: () => request<BulkJob[]>("/api/jobs"),
  enqueueBulk: (
    clips: {
      url: string;
      localSourcePath?: string | null;
      templateId?: string | null;
      forceNeutral?: boolean;
      downloadOnly?: boolean;
      targetAccountId?: string | null;
      hookIntro?: HookIntroConfig | null;
      autoPublish?: PublishRequest | null;
      title: string;
      startSec: number;
      endSec: number;
    }[],
    quality: QualityPreset,
    templateId: string | null,
    silenceOverride?: SilenceConfig | null,
    requestId?: string,
  ) =>
    request<BulkJob[]>("/api/jobs/bulk", {
      method: "POST",
      body: JSON.stringify({ clips, quality, templateId, silenceOverride: silenceOverride ?? null, requestId }),
    }),
  cancelJob: (id: string) => request<void>(`/api/jobs/${id}/cancel`, { method: "POST" }),
  retryJob: (id: string) => request<BulkJob>(`/api/jobs/${id}/retry`, { method: "POST" }),
  deleteJob: (id: string) => request<void>(`/api/jobs/${id}`, { method: "DELETE" }),
  revealJobFile: (id: string) => request<{ ok: boolean; path: string }>(`/api/jobs/${id}/reveal`, { method: "POST" }),
  clearFinishedJobs: () => request<{ removed: number }>("/api/jobs/clear-finished", { method: "POST" }),
  jobVideoUrl: (id: string) => `/api/jobs/${id}/video`,
  publishJob: (id: string, req: PublishRequest) =>
    request<{ videoId: string; url: string }>(`/api/jobs/${id}/publish`, {
      method: "POST",
      body: JSON.stringify(req),
    }),
  resolveUpload: (id: string, resolution: { videoId: string } | { confirmedNotUploaded: true }) =>
    request<BulkJob>(`/api/jobs/${id}/resolve-upload`, {
      method: "POST",
      body: JSON.stringify(resolution),
    }),

  listAccounts: () => request<PublicYoutubeAccount[]>("/api/accounts"),
  deleteAccount: (id: string) => request<void>(`/api/accounts/${id}`, { method: "DELETE" }),
  getYoutubeAuthUrl: () => request<{ url: string; redirectUri: string }>("/api/auth/youtube/url"),

  subscribeJobEvents: (
    onEvent: (ev: JobProgressEvent) => void,
    onReconnect?: () => void,
  ): (() => void) => {
    const es = new EventSource("/api/jobs/events");
    let hadError = false;
    es.onopen = () => {
      if (hadError) {
        hadError = false;
        onReconnect?.();
      }
    };
    es.onerror = () => {
      hadError = true;
    };
    es.onmessage = (e) => {
      try {
        const data = JSON.parse(e.data);
        if (data.resync) onReconnect?.();
        else onEvent(data as JobProgressEvent);
      } catch {
        // ignore malformed keepalive
      }
    };
    return () => es.close();
  },
};

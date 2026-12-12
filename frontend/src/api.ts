import type {
  AppSettings,
  BulkJob,
  ChannelBinding,
  CompositionDocument,
  HealthResponse,
  JobProgressEvent,
  MediaAsset,
  ParsedClipRange,
  PublicYoutubeAccount,
  PublishRequest,
  QualityPreset,
  SilenceConfig,
  TranscriptSegment,
  VideoMetadata,
  VideoTemplate,
} from "./types";

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    headers: { "Content-Type": "application/json", ...(init?.headers ?? {}) },
    ...init,
  });
  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const body = await res.json();
      if (body?.error) msg = body.error;
    } catch {
      const text = await res.text().catch(() => "");
      if (text) msg = text;
    }
    throw new Error(msg);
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

  getSettings: () => request<AppSettings>("/api/settings"),
  saveSettings: (s: AppSettings) =>
    request<AppSettings>("/api/settings", { method: "PUT", body: JSON.stringify(s) }),
  uploadCookies: async (file: File): Promise<AppSettings> => {
    const fd = new FormData();
    fd.append("file", file);
    const res = await fetch("/api/settings/cookies", { method: "POST", body: fd });
    if (!res.ok) {
      const j = await res.json().catch(() => ({}));
      throw new Error(j?.error || `Upload failed (${res.status})`);
    }
    return res.json();
  },
  autoImportCookies: () =>
    request<{ found: boolean; sourceFile?: string; settings?: AppSettings }>(
      "/api/settings/cookies/auto-import",
      { method: "POST" },
    ),

  analyzeVideo: (url: string) =>
    request<{ metadata: VideoMetadata; transcript: TranscriptSegment[] }>("/api/videos/analyze", {
      method: "POST",
      body: JSON.stringify({ url }),
    }),

  fetchTranscript: (url: string) =>
    request<{ segments: TranscriptSegment[]; text: string }>("/api/videos/transcript", {
      method: "POST",
      body: JSON.stringify({ url }),
    }),

  buildClipPrompt: (videoTitle: string, goal: string, segments: TranscriptSegment[]) =>
    request<{ prompt: string }>("/api/videos/prompt/clips", {
      method: "POST",
      body: JSON.stringify({ videoTitle, goal, segments }),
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
  parseHooks: (text: string, clipStartSec?: number, clipEndSec?: number) =>
    request<{ moments: import("./types").HookMoment[] }>("/api/videos/parse-hooks", {
      method: "POST",
      body: JSON.stringify({
        text,
        clipStartSec: clipStartSec && clipEndSec && clipEndSec > clipStartSec ? clipStartSec : null,
        clipEndSec: clipStartSec && clipEndSec && clipEndSec > clipStartSec ? clipEndSec : null,
      }),
    }),
  suggestHooks: (
    segments: TranscriptSegment[],
    clipStartSec: number,
    clipEndSec: number,
    count = 3,
  ) =>
    request<{ moments: import("./types").HookMoment[] }>("/api/videos/suggest-hooks", {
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
  inspectLocalVideo: (filePath: string) =>
    request<LocalVideoInfo>("/api/local/inspect", {
      method: "POST",
      body: JSON.stringify({ filePath }),
    }),

  jobWaveform: (id: string) =>
    request<{ durationSec: number; peaks: number[] }>(`/api/jobs/${id}/waveform`),

  listTemplates: () => request<VideoTemplate[]>("/api/templates"),
  saveTemplate: (tpl: VideoTemplate) =>
    request<VideoTemplate>(tpl.id ? `/api/templates/${tpl.id}` : "/api/templates", {
      method: tpl.id ? "PUT" : "POST",
      body: JSON.stringify(tpl),
    }),
  deleteTemplate: (id: string) =>
    request<void>(`/api/templates/${id}`, { method: "DELETE" }),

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
  ): Promise<string> => {
    const res = await fetch("/api/editor/preview", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      signal,
      body: JSON.stringify({
        composition,
        sampleUrl: sampleUrl?.trim() || null,
        atSec: atSec ?? 5,
      }),
    });
    if (!res.ok) {
      let msg = `Preview failed (${res.status})`;
      try {
        const j = await res.json();
        if (j?.error) msg = j.error;
      } catch {
        // ignore
      }
      throw new Error(msg);
    }
    const blob = await res.blob();
    return URL.createObjectURL(blob);
  },

  listBindings: () => request<ChannelBinding[]>("/api/template-bindings"),
  saveBinding: (channelKey: string, templateId: string) =>
    request<ChannelBinding>("/api/template-bindings", {
      method: "POST",
      body: JSON.stringify({ channelKey, templateId }),
    }),
  deleteBinding: (channelKey: string) =>
    request<void>(`/api/template-bindings/${encodeURIComponent(channelKey)}`, {
      method: "DELETE",
    }),

  previewTemplate: async (template: VideoTemplate, sampleUrl?: string, atSec?: number): Promise<string> => {
    const res = await fetch("/api/templates/preview", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        template,
        sampleUrl: sampleUrl?.trim() || null,
        atSec: atSec ?? 5,
      }),
    });
    if (!res.ok) {
      let msg = `Preview failed (${res.status})`;
      try {
        const j = await res.json();
        if (j?.error) msg = j.error;
      } catch {
        // ignore
      }
      throw new Error(msg);
    }
    const blob = await res.blob();
    return URL.createObjectURL(blob);
  },

  listAssets: () => request<MediaAsset[]>("/api/assets"),
  uploadAsset: async (kind: "logo" | "background" | "thumbnail", file: File): Promise<MediaAsset> => {
    const fd = new FormData();
    fd.append("kind", kind);
    fd.append("file", file);
    const res = await fetch("/api/assets", { method: "POST", body: fd });
    if (!res.ok) {
      const j = await res.json().catch(() => ({}));
      throw new Error(j?.error || `Upload failed (${res.status})`);
    }
    return res.json();
  },
  deleteAsset: (id: string) => request<void>(`/api/assets/${id}`, { method: "DELETE" }),
  assetFileUrl: (id: string) => `/api/assets/${id}/file`,

  listJobs: () => request<BulkJob[]>("/api/jobs"),
  enqueueBulk: (
    clips: {
      url: string;
      localSourcePath?: string | null;
      templateId?: string | null;
      targetAccountId?: string | null;
      hookIntro?: import("./types").HookIntroConfig | null;
      autoPublish?: PublishRequest | null;
      title: string;
      startSec: number;
      endSec: number;
    }[],
    quality: QualityPreset,
    templateId: string | null,
    silenceOverride?: SilenceConfig | null,
  ) =>
    request<BulkJob[]>("/api/jobs/bulk", {
      method: "POST",
      body: JSON.stringify({ clips, quality, templateId, silenceOverride: silenceOverride ?? null }),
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
        onEvent(JSON.parse(e.data) as JobProgressEvent);
      } catch {
        // ignore malformed keepalive
      }
    };
    return () => es.close();
  },
};

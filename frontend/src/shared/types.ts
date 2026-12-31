export type QualityPreset = "mp41080" | "mp4720" | "mp4480" | "best";

export interface ToolsStatus {
  ytDlp: string | null;
  ffmpeg: string | null;
  ffprobe: string | null;
  autoEditor: string | null;
}

export interface HealthResponse {
  ok: boolean;
  version: string;
  desktop?: boolean;
  encoder: string;
  encoderLabel: string;
  tools: ToolsStatus;
}

export interface AppSettings {
  cookiesFile: string;
  outputDir: string;
  maxConcurrentDownloads: number;
  maxConcurrentRenders: number;
  googleClientId: string;
  googleClientSecret: string;
}

export interface TranscriptSegment {
  startSec: number;
  endSec: number;
  text: string;
  /** Present for YouTube auto captions; sent back to the server to build sentences. */
  words?: { startSec: number; text: string }[];
}

export interface VideoMetadata {
  isLive?: boolean;
  url: string;
  videoId: string;
  title: string;
  channel: string;
  durationSec: number;
  thumbnailUrl: string | null;
  streamUrl: string | null;
}

export interface ParsedClipRange {
  url?: string | null;
  title: string;
  startSec: number;
  endSec: number;
  hooks?: HookMoment[];
  description?: string | null;
  tags?: string[];
}

export type PromptVideoFormat = "long" | "shorts" | "mixed";

export interface ClipPromptOptions {
  videoFormat: PromptVideoFormat;
  durationHint: string;
  clipCount: number;
  includeHooks: boolean;
  hookCountPerClip: number;
  includeSeo: boolean;
  extraNotes: string;
}

export interface SilenceConfig {
  enabled: boolean;
  thresholdDb: number;
  marginBefore: number;
  marginAfter: number;
  minCut: number;
  minClip: number;
}

// ─── CompositionDocument v2 ─────────────────────────────────────────────────

export interface RationalFps {
  num: number;
  den: number;
}

export type CanvasBackground =
  | { kind: "solid"; color: string }
  | { kind: "image"; assetId: string }
  | { kind: "video"; assetId: string }
  | { kind: "blurredSource"; sigma: number };

export interface CanvasSpec {
  width: number;
  height: number;
  fpsMode: "source" | "fixed" | string;
  fixedFps?: RationalFps | null;
  background: CanvasBackground;
}

export interface CropRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface LayerTransform {
  x: number;
  y: number;
  width: number;
  height?: number | null;
  anchorX: number;
  anchorY: number;
  rotationDeg: number;
  flipH: boolean;
  flipV: boolean;
  fit: "contain" | "cover" | "fill" | string;
}

export interface BorderStyle {
  widthPx: number;
  color: string;
}

export interface SourceVideoLayer {
  kind: "sourceVideo";
  id: string;
  visible: boolean;
  locked: boolean;
  crop: CropRect;
  transform: LayerTransform;
  opacity: number;
  cornerRadius: number;
  border?: BorderStyle | null;
}

export interface ImageLayer {
  kind: "image";
  id: string;
  assetId: string;
  visible: boolean;
  locked: boolean;
  transform: LayerTransform;
  /** Canonical opacity in 0.0..=1.0 (0.0 = invisible, 0.5 = 50%, 1.0 = 100%). */
  opacity: number;
}

export type LayerSpec = SourceVideoLayer | ImageLayer;

export interface AudioPolicy {
  normalize: boolean;
  gainDb: number;
  mute: boolean;
}

export interface ExportPolicy {
  codec: string;
  resolutionMode: string;
  allowUpscale: boolean;
  qualityMode: string;
}

export interface CaptionStyle {
  enabled: boolean;
  fontSize: number;
  textColor: string;
  bgColor: string;
  bgOpacity: number;
  positionY: number;
  maxCharsPerLine: number;
  rtl: boolean;
  /** Style-only canvas sample. It is not exported as a timed subtitle cue. */
  sampleText: string;
  /** Manually authored/imported source-timeline cues; timestamps are integer microseconds. */
  cues?: CaptionCue[];
}

export interface CaptionCue {
  startUs: number;
  endUs: number;
  text: string;
}

export interface CompositionDocument {
  schemaVersion: number;
  templateId: string;
  revisionId: string;
  name: string;
  canvas: CanvasSpec;
  layers: LayerSpec[];
  audioPolicy: AudioPolicy;
  silence: SilenceConfig;
  exportPolicy: ExportPolicy;
  captions?: CaptionStyle;
  createdAt: string;
}

export interface ChannelBinding {
  channelKey: string;
  templateId: string;
  updatedAt: string;
}

export interface MediaAsset {
  id: string;
  name: string;
  kind: "logo" | "background" | string;
  filePath: string;
  createdAt: string;
}

export type JobStage =
  | "queued"
  | "downloading"
  | "analyzingSilence"
  | "rendering"
  | "ready"
  | "uploading"
  | "uploadUncertain"
  | "done"
  | "failed"
  | "cancelled";

export interface HookMoment {
  startSec: number;
  endSec: number;
  label: string;
}

export type CornerPosition = "topRight" | "topLeft" | "bottomRight" | "bottomLeft";
export type HookVisualFilter = "cinematicContrast" | "monochrome" | "dramaticNoir" | "warmHighlight" | "none";
export type HookTransition = "whiteFlash" | "fastDipToBlack" | "crossfade" | "glitch" | "lightPulse" | "smoothLeft";
export type HookBackgroundAudioPreset = "none" | "clockTick" | "heartbeat" | "suspenseDrone" | "tensionPulse" | "custom";

export interface HookBackgroundAudioConfig {
  preset: HookBackgroundAudioPreset;
  volume: number;
  assetId?: string | null;
}

export interface HookIntroConfig {
  /** Move cuts into pauses so sentences stay whole. Defaults to on. */
  snapToSpeech?: boolean;
  enabled: boolean;
  moments: HookMoment[];
  badgeText: string;
  badgePosition: CornerPosition;
  visualFilter: HookVisualFilter;
  transition: HookTransition;
  openingImpact?: boolean;
  silence: SilenceConfig;
  backgroundAudio?: HookBackgroundAudioConfig;
}

export interface BulkJob {
  id: string;
  url: string;
  title: string;
  startSec: number;
  endSec: number;
  quality: QualityPreset;
  templateId: string | null;
  compositionSnapshot?: CompositionDocument | null;
  targetAccountId?: string | null;
  hookIntro?: HookIntroConfig | null;
  autoPublish?: PublishRequest | null;
  stage: JobStage;
  progress: number;
  statusMessage: string;
  rawFilePath: string | null;
  outputFilePath: string | null;
  youtubeVideoId: string | null;
  youtubeUrl: string | null;
  error: string | null;
  /** Requested steps that failed while the video was still produced. */
  warnings?: string[];
  createdAt: string;
}

export interface JobProgressEvent {
  jobId: string;
  stage: JobStage;
  progress: number;
  statusMessage: string;
  outputFilePath: string | null;
  youtubeVideoId: string | null;
  youtubeUrl: string | null;
  error: string | null;
  warnings?: string[];
}

export interface PublicYoutubeAccount {
  id: string;
  channelId: string;
  channelTitle: string;
}

export interface PublishRequest {
  accountId: string;
  title: string;
  description: string;
  tags: string[];
  privacyStatus: "unlisted" | "private" | "public";
  publishAt: string | null;
  deleteLocalAfterUpload: boolean;
  thumbnailAssetId?: string | null;
}

export function fmtTime(secs: number): string {
  const total = Math.max(0, Math.floor(secs));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

/** Editable cut points retain millisecond precision; whole-second display stays compact. */
export function fmtClipTime(secs: number): string {
  if (!Number.isFinite(secs)) return "00:00";
  const millis = Math.round(Math.max(0, secs) * 1000);
  const remainder = millis % 1000;
  return `${fmtTime(Math.floor(millis / 1000))}${remainder
    ? `.${String(remainder).padStart(3, "0").replace(/0+$/, "")}` : ""}`;
}

export interface FrameSource {
  id: string;
  title: string;
  url: string;
  start: number;
  end?: number;
  templateId: string;
}

export type SilencePresetKind = "auto" | "fast" | "off";
export type ScheduleMode = "now" | "dailySlot";

export interface ProfileAutoPublish {
  enabled: boolean;
  privacyStatus: "unlisted" | "private" | "public";
  scheduleMode: ScheduleMode;
  dailyHour: string;
  defaultDescription: string;
  defaultTags: string[];
  deleteLocalAfterUpload: boolean;
}

export interface AutomationProfile {
  id: string;
  name: string;
  isDefault: boolean;
  accountId: string | null;
  templateId: string | null;
  quality: QualityPreset;
  silencePreset: SilencePresetKind;
  hookIntro: HookIntroConfig;
  autoPublish: ProfileAutoPublish;
  updatedAt: string;
}

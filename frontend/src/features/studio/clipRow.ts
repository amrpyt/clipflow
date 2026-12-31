import { createDefaultAutoPublish, type AutoPublishDraft } from "./AutoPublishPanel";
import { createDefaultHookIntro } from "@/features/studio/hook/defaultHookIntro";
import type { HookIntroConfig, TranscriptSegment, VideoMetadata } from "@/shared/types";

/** One clip card: what the user typed plus what we fetched for it. */
export interface ClipRow {
  id: string;
  sourceKind: "youtube" | "local";
  url: string;
  localFilePath: string;
  localFileName: string;
  localDurationSec: number;
  localPeaks: number[];
  localPreviewId?: string;
  pickingLocal?: boolean;
  folded?: boolean;
  mode: "range" | "full";
  fromText: string;
  toText: string;
  title: string;
  templateId: string;
  templateSource: "manual" | "auto";
  /** Keep the clip as it is: source size, no template, no hook, no auto publish. */
  downloadOnly?: boolean;
  targetAccountId: string;
  hookIntro: HookIntroConfig;
  autoPublish: AutoPublishDraft;
  analyzing?: boolean;
  meta?: VideoMetadata | null;
  segments?: TranscriptSegment[];
  transcriptError?: string | null;
  transcriptOpen?: boolean;
  fetchingTranscript?: boolean;
  timelineOpen?: boolean;
}

export function makeRow(url = "", defaultTemplateId = "", defaultAccountId = ""): ClipRow {
  return {
    id: `row-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
    sourceKind: "youtube",
    url,
    localFilePath: "",
    localFileName: "",
    localDurationSec: 0,
    localPeaks: [],
    mode: "range",
    fromText: "",
    toText: "",
    title: "",
    templateId: defaultTemplateId,
    templateSource: "auto",
    targetAccountId: defaultAccountId,
    hookIntro: createDefaultHookIntro(),
    autoPublish: createDefaultAutoPublish(),
  };
}

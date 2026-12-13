import type { ChannelBinding, CompositionDocument, PublicYoutubeAccount } from "../types";

/** Stable channel ID first, then old channel-title records for backwards compatibility. */
export function resolveBoundTemplateId(
  account: PublicYoutubeAccount,
  bindings: ChannelBinding[],
  compositions: CompositionDocument[],
): string | null {
  const matches = (key: string) =>
    bindings.find((binding) => binding.channelKey.trim().toLowerCase() === key.trim().toLowerCase());
  const valid = (binding: ChannelBinding | undefined) =>
    binding && compositions.some((doc) => doc.templateId === binding.templateId)
      ? binding.templateId : null;
  return (account.channelId ? valid(matches(account.channelId)) : null)
    ?? valid(matches(account.channelTitle));
}

export function isCurrentAnalysis(
  requestUrl: string,
  currentUrl: string,
  sourceKind: "youtube" | "local",
): boolean {
  return sourceKind === "youtube" && requestUrl.trim() === currentUrl.trim();
}

export function validateClipRange(start: number, end: number, sourceDuration: number | null): boolean {
  return Number.isFinite(start) && Number.isFinite(end) && start >= 0 && end > start
    && (sourceDuration == null || !Number.isFinite(sourceDuration) || sourceDuration <= 0
      || end <= sourceDuration + 0.001);
}

export function parsePublishTags(text: string): string[] {
  return text.split(/[,،\n]/).map((tag) => tag.trim()).filter(Boolean);
}

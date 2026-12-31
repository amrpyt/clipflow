import type { ChannelBinding, CompositionDocument, PublicYoutubeAccount } from "@/shared/types";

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

export interface SmartParsedClipLine {
  url?: string;
  fromText: string;
  toText: string;
  title: string;
}

const SMART_URL_RE = /https?:\/\/[^\s|]+/;
const SMART_TS_RE =
  /(\d{1,2}:\d{2}(?::\d{2})?(?:\.\d{1,3})?)\s*(?:-|–|—|→|->|to|إلى|الى)\s*(\d{1,2}:\d{2}(?::\d{2})?(?:\.\d{1,3})?)/i;

function normalizeArabicDigits(raw: string): string {
  return raw
    .replace(/[٠-٩]/g, (d) => String("٠١٢٣٤٥٦٧٨٩".indexOf(d)))
    .replace(/[۰-۹]/g, (d) => String("۰۱۲۳۴۵۶۷۸۹".indexOf(d)));
}

function parseHmsToSec(raw: string): number | null {
  const parts = raw.trim().split(":").map(Number);
  if (parts.some((n) => !Number.isFinite(n) || n < 0)) return null;
  if (parts.length === 2) return parts[0] * 60 + parts[1];
  if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
  return null;
}

export function parseTimeInput(raw: string): number | null {
  const s = normalizeArabicDigits(raw).trim();
  if (!s) return null;
  if (/^\d+(?:\.\d+)?$/.test(s)) return Number(s);
  return parseHmsToSec(s);
}

/**
 * Parse one or more pasted lines like:
 * `01:43:27 - 02:00:10 | هل أمر النبي بشرب بول الإبل؟ متصلة بالألمانية تسأل والشيخ يرد`
 * into structured `{ url?, fromText, toText, title }` entries.
 */
export function parseSmartClipLines(raw: string): SmartParsedClipLine[] {
  const out: SmartParsedClipLine[] = [];
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const normalized = normalizeArabicDigits(trimmed);
    const urlMatch = normalized.match(SMART_URL_RE);
    const url = urlMatch ? urlMatch[0].replace(/[,)\]]+$/, "") : undefined;
    const withoutUrl = urlMatch
      ? `${normalized.slice(0, urlMatch.index)} ${normalized.slice((urlMatch.index ?? 0) + urlMatch[0].length)}`
      : normalized;
    const tsMatch = withoutUrl.match(SMART_TS_RE);
    if (!tsMatch) continue;
    const fromText = tsMatch[1].trim();
    const toText = tsMatch[2].trim();
    const startSec = parseHmsToSec(fromText);
    const endSec = parseHmsToSec(toText);
    if (startSec == null || endSec == null || endSec <= startSec) continue;

    const matchStart = tsMatch.index ?? 0;
    const matchEnd = matchStart + tsMatch[0].length;
    const after = withoutUrl
      .slice(matchEnd)
      .trim()
      .replace(/^[\s|\-–—:\])]+/, "")
      .trim();
    const before = withoutUrl
      .slice(0, matchStart)
      .trim()
      .replace(/[\s|\-–—:[(]+$/, "")
      .replace(/^\d+[.)\-]\s*/, "")
      .trim();
    const title = (after || before).slice(0, 120);
    out.push({ url, fromText, toText, title });
  }
  return out;
}

import { describe, expect, spyOn, test } from "bun:test";
import { api } from "@/shared/api";
import { localizeError } from "@/shared/lib/errorLocalization";
import { createDefaultComposition, createInitialEditorState, editorReducer, getLastEditorSelection, loadEditorDraft, persistSavedEditorDraft, rememberEditorSelection, selectInitialEditorDocument } from "@/features/editor/editorState";
import { validateImportedComposition } from "@/features/editor/validateComposition";
import {
  isCurrentAnalysis,
  parseSmartClipLines,
  parseTimeInput,
  resolveBoundTemplateId,
  validateClipRange,
} from "@/features/studio/discoverModel";
import { parsePublishTags, validateScheduleInput } from "@/shared/lib/publishInput";
import { singleFlight } from "@/shared/lib/singleFlight";
import { detectSilencePresetId, SILENCE_PRESET_CONFIGS } from "@/shared/lib/silencePresets";
import { createDefaultHookIntro } from "@/features/studio/hook/defaultHookIntro";
import {
  advanceChannelScheduledMs,
  applyProfileToDraft,
  computeDailySlotForChannel,
} from "@/features/studio/profileModel";
import { fmtClipTime, type AutomationProfile } from "@/shared/types";

function withMockLocalStorage(fn: () => void) {
  const original = globalThis.localStorage;
  const values = new Map<string, string>();
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => { values.set(key, value); },
      removeItem: (key: string) => { values.delete(key); },
    },
  });
  try {
    fn();
  } finally {
    if (original) Object.defineProperty(globalThis, "localStorage", { configurable: true, value: original });
    else Reflect.deleteProperty(globalThis, "localStorage");
  }
}

describe("safe composition imports", () => {
  test("accepts valid version 2 documents", () => {
    const doc = createDefaultComposition("قالب");
    expect(validateImportedComposition(doc)).toEqual(doc);
  });

  test("rejects incomplete and invalid documents before loading React", () => {
    const doc = createDefaultComposition();
    expect(() => validateImportedComposition({ schemaVersion: 2, layers: [] })).toThrow();
    expect(() => validateImportedComposition({ ...doc, canvas: undefined })).toThrow();
    expect(() => validateImportedComposition({ ...doc, layers: [] })).toThrow();
    expect(() => validateImportedComposition({ ...doc, layers: [{ kind: "unsupported" }] })).toThrow();
    expect(() => validateImportedComposition({ ...doc, layers: [{ ...doc.layers[0], opacity: 1.5 }] })).toThrow();
  });
});

describe("editor drafts and grouped history", () => {
  test("restores last selected template including a new unsaved one", () => {
    withMockLocalStorage(() => {
      const saved = { ...createDefaultComposition("موجود"), templateId: "saved", revisionId: "rev" };
      rememberEditorSelection(saved.templateId);
      expect(getLastEditorSelection()).toBe("saved");
      expect(selectInitialEditorDocument([saved])).toEqual(saved);
      rememberEditorSelection("");
      expect(getLastEditorSelection()).toBe("");
      expect(selectInitialEditorDocument([saved]).templateId).toBe("");
    });
  });

  test("combines repeated slider updates and naming in a single undo step", () => {
    const initial = createInitialEditorState(createDefaultComposition("أصل"));
    let state = editorReducer(initial, { type: "BEGIN_INTERACTION" });
    state = editorReducer(state, { type: "SET_NAME", name: "ق" });
    state = editorReducer(state, { type: "SET_NAME", name: "قالب" });
    state = editorReducer(state, { type: "UPDATE_AUDIO", patch: { gainDb: 3 } });
    state = editorReducer(state, { type: "COMMIT_INTERACTION" });
    expect(state.past).toHaveLength(1);
    state = editorReducer(state, { type: "UNDO" });
    expect(state.doc.name).toBe("أصل");
    expect(state.doc.audioPolicy.gainDb).toBe(0);
  });

  test("a slow save does not overwrite edits made while it was in flight", () => {
    const source = createDefaultComposition("أول اسم");
    let state = createInitialEditorState(source);
    state = editorReducer(state, { type: "SET_NAME", name: "تعديل أحدث" });
    const saved = { ...source, templateId: "saved-id", revisionId: "rev-1" };
    state = editorReducer(state, { type: "MARK_SAVED", doc: saved, sourceDoc: source });
    expect(state.doc.name).toBe("تعديل أحدث");
    expect(state.doc.templateId).toBe("saved-id");
    expect(state.dirty).toBe(true);
  });

  test("a save preserves the newer draft for the same saved template ID", () => {
    withMockLocalStorage(() => {
      const submitted = { ...createDefaultComposition("قديم"), templateId: "abc", revisionId: "rev1" };
      const latest = { ...submitted, name: "جديد" };
      const saved = { ...submitted, revisionId: "rev2" };
      const nextDraft = persistSavedEditorDraft(submitted, latest, saved);
      expect(nextDraft?.name).toBe("جديد");
      expect(nextDraft?.revisionId).toBe("rev2");
      expect(loadEditorDraft("abc")?.name).toBe("جديد");
      const flushed = persistSavedEditorDraft(nextDraft!, nextDraft!, { ...nextDraft!, revisionId: "rev3" });
      expect(flushed).toBeNull();
      expect(loadEditorDraft("abc")).toBeNull();
    });
  });

  test("an old save never assigns its server revision to an unrelated newly opened template", () => {
    withMockLocalStorage(() => {
      const submitted = { ...createDefaultComposition("قديم"), templateId: "first", revisionId: "old" };
      const other = { ...createDefaultComposition("مستقل"), templateId: "second", revisionId: "second-rev" };
      const saved = { ...submitted, revisionId: "new" };
      expect(persistSavedEditorDraft(submitted, other, saved)).toBeNull();
      expect(loadEditorDraft("first")).toBeNull();
      expect(loadEditorDraft("second")).toBeNull();
    });
  });
});

describe("discover card correctness", () => {
  test("formats editable millisecond cuts without changing whole-second time displays", () => {
    expect(fmtClipTime(0)).toBe("00:00");
    expect(fmtClipTime(0.25)).toBe("00:00.25");
    expect(fmtClipTime(62.075)).toBe("01:02.075");
    expect(fmtClipTime(1.9999)).toBe("00:02");
  });
  test("channel IDs have priority; old title bindings remain readable", () => {
    const account = { id: "account", channelId: "UC_123", channelTitle: "عنوان قديم" };
    const docs = [{ ...createDefaultComposition(), templateId: "old" }, { ...createDefaultComposition(), templateId: "new" }];
    const legacy = [{ channelKey: "عنوان قديم", templateId: "old", updatedAt: "" }];
    expect(resolveBoundTemplateId(account, legacy, docs)).toBe("old");
    expect(resolveBoundTemplateId(account, [...legacy, { channelKey: "UC_123", templateId: "new", updatedAt: "" }], docs)).toBe("new");
    expect(resolveBoundTemplateId(account, [...legacy, { channelKey: "UC_123", templateId: "deleted", updatedAt: "" }], docs)).toBe("old");
    expect(resolveBoundTemplateId(account, [], docs)).toBeNull();
  });

  test("stale metadata is rejected and short clips stay within duration", () => {
    expect(isCurrentAnalysis("url A", "url B", "youtube")).toBe(false);
    expect(isCurrentAnalysis(" url A ", "url A", "youtube")).toBe(true);
    expect(isCurrentAnalysis("url A", "url A", "local")).toBe(false);
    expect(validateClipRange(0, 8, 7)).toBe(false);
    expect(validateClipRange(0, 7, 7)).toBe(true);
    expect(parsePublishTags("one, اتنين،three\nfour")).toEqual(["one", "اتنين", "three", "four"]);
  });
  test("parses smart clip lines, Arabic/Persian timestamps, and schedule validation", () => {
    const parsed = parseSmartClipLines("01:43:27 - 02:00:10 | عنوان المقطع\nhttps://youtu.be/abc ٠١:٠٠ - ٠٢:٣٠ | اختبار");
    expect(parsed).toEqual([
      { url: undefined, fromText: "01:43:27", toText: "02:00:10", title: "عنوان المقطع" },
      { url: "https://youtu.be/abc", fromText: "01:00", toText: "02:30", title: "اختبار" },
    ]);
    expect(parseTimeInput("٠١:٣٠")).toBe(90);
    expect(parseTimeInput("45.5")).toBe(45.5);
    expect(parseTimeInput("")).toBeNull();

    const now = Date.parse("2026-12-16T10:00:00.000Z");
    expect(validateScheduleInput("now", "", "public", now)).toEqual({
      ok: true,
      publishAtIso: undefined,
      effectivePrivacy: "public",
    });
    expect(validateScheduleInput("schedule", "2026-12-16T10:00:30.000Z", "public", now).ok).toBe(false);
    const future = validateScheduleInput("schedule", "2026-12-16T11:00:00.000Z", "public", now);
    expect(future).toEqual({
      ok: true,
      publishAtIso: "2026-12-16T11:00:00.000Z",
      effectivePrivacy: "private",
    });
  });
});

test("duplicate submit attempts share the first asynchronous action only", async () => {
  const run = singleFlight();
  let release!: () => void;
  let count = 0;
  const first = run(async () => {
    count++;
    await new Promise<void>((resolve) => { release = resolve; });
    return 10;
  });
  const duplicate = await run(async () => { count++; return 20; });
  expect(duplicate).toBeUndefined();
  expect(count).toBe(1);
  release();
  expect(await first).toBe(10);
  expect(await run(async () => ++count)).toBe(2);
});

test("all screens detect and share identical automatic, fast, and disabled silence policies", () => {
  expect(detectSilencePresetId(SILENCE_PRESET_CONFIGS.auto)).toBe("auto");
  expect(detectSilencePresetId(SILENCE_PRESET_CONFIGS.fast)).toBe("fast");
  expect(detectSilencePresetId(SILENCE_PRESET_CONFIGS.off)).toBe("off");
  expect(detectSilencePresetId({ ...SILENCE_PRESET_CONFIGS.fast, enabled: false })).toBe("off");
});

test("multipart uploads retain the original text error without forcing JSON content type", async () => {
  const fetchSpy = spyOn(globalThis, "fetch").mockResolvedValue(new Response("رفض الملف", { status: 413 }));
  try {
    await expect(api.uploadCookies(new File(["test"], "cookies.txt"))).rejects.toThrow("رفض الملف");
    const init = fetchSpy.mock.calls[0][1]!;
    expect(init.method).toBe("POST");
    expect(new Headers(init.headers).has("Content-Type")).toBe(false);
  } finally {
    fetchSpy.mockRestore();
  }
});

test("composition preview surfaces a plain-text backend error", async () => {
  const fetchSpy = spyOn(globalThis, "fetch").mockResolvedValue(new Response("FFmpeg probe failed", { status: 502 }));
  try {
    await expect(api.previewComposition(createDefaultComposition())).rejects.toThrow("FFmpeg probe failed");
  } finally {
    fetchSpy.mockRestore();
  }
});

test("bulk API carries stable request ID and explicit no-template intent", async () => {
  const fetchSpy = spyOn(globalThis, "fetch").mockResolvedValue(new Response("[]", { headers: { "Content-Type": "application/json" } }));
  try {
    await api.enqueueBulk([
      { url: "https://youtube.com/watch?v=123", title: "اختبار", startSec: 0, endSec: 0, templateId: null, forceNeutral: true },
    ], "mp41080", null, null, "client-id-123");
    const body = JSON.parse(String(fetchSpy.mock.calls[0][1]?.body));
    expect(body.requestId).toBe("client-id-123");
    expect(body.clips[0].forceNeutral).toBe(true);
  } finally {
    fetchSpy.mockRestore();
  }
});

test("localizeError does not misclassify FFmpeg Option not found as missing file", () => {
  const res = localizeError("external tool error: Error splitting the argument list: Option not found");
  expect(res.friendly).toContain("FFmpeg");
  expect(res.friendly).not.toContain("العثور على الملف");
});

test("localizeError classifies DNS/network, transcript, GitHub 403, permission, disk, and Arabic errors accurately", () => {
  const dns = localizeError(
    "external tool error: ERROR: [youtube] bJl5L8LqPlc: Unable to download API page: Failed to resolve 'www.youtube.com' ([Errno 11001] getaddrinfo failed)",
  );
  expect(dns.friendly).toContain("الإنترنت");
  expect(dns.isBotCheck).toBe(false);

  const noSub = localizeError("not found: No Arabic or English transcript/auto-captions found for this video yet.");
  expect(noSub.friendly).toContain("ترانسكريبت");
  expect(noSub.friendly).not.toContain("الملف");

  const gh403 = localizeError("external tool error: GitHub API HTTP 403 Forbidden (rate limit exceeded)");
  expect(gh403.isBotCheck).toBe(false);
  expect(gh403.friendly).toContain("Rate Limit");

  const perm = localizeError("storage error: Access is denied. (os error 5)");
  expect(perm.friendly).toContain("صلاحية");

  const disk = localizeError("io error: There is not enough space on the disk. (os error 112)");
  expect(disk.friendly).toContain("مساحة");

  const arabicPrefixed = localizeError("storage error: لا توجد صلاحية كتابة في مجلد البرنامج");
  expect(arabicPrefixed.friendly).toBe("لا توجد صلاحية كتابة في مجلد البرنامج");
});

test("applying_neutral_profile_overrides_legacy_channel_binding", () => {
  const profile: AutomationProfile = {
    id: "p1",
    name: "قص نظيف",
    isDefault: true,
    accountId: "acc1",
    templateId: null,
    quality: "mp41080",
    silencePreset: "fast",
    hookIntro: { ...createDefaultHookIntro(), enabled: true, badgeText: "لقطات نارية" },
    autoPublish: {
      enabled: true,
      privacyStatus: "public",
      scheduleMode: "now",
      dailyHour: "20:00",
      defaultDescription: "وصف",
      defaultTags: ["تاج"],
      deleteLocalAfterUpload: true,
    },
    updatedAt: "",
  };
  const applied = applyProfileToDraft(profile, 0);
  expect(applied.templateId).toBe("");
  expect(applied.templateSource).toBe("manual");
  expect(applied.targetAccountId).toBe("acc1");
  expect(applied.hookIntro.enabled).toBe(true);
  expect(applied.hookIntro.moments).toEqual([]);
  expect(applied.autoPublish.enabled).toBe(true);
});

test("daily_slot_staggering_is_isolated_per_channel", () => {
  withMockLocalStorage(() => {
    const baseNow = Date.parse("2026-12-18T12:00:00");
    const a0 = computeDailySlotForChannel("chanA", "20:00", 0, baseNow);
    const a1 = computeDailySlotForChannel("chanA", "20:00", 1, baseNow);
    const b0 = computeDailySlotForChannel("chanB", "20:00", 0, baseNow);
    expect(a0).not.toBe(a1);
    expect(b0).toBe(a0);
    advanceChannelScheduledMs("chanA", new Date(a1).getTime());
    const aNext = computeDailySlotForChannel("chanA", "20:00", 0, baseNow);
    const bStillFirst = computeDailySlotForChannel("chanB", "20:00", 0, baseNow);
    expect(aNext).not.toBe(a0);
    expect(bStillFirst).toBe(a0);

    // Midnight rollover: at 23:59:30 with dailyHour 00:00, slot must be > nowMs + 60s
    const lateNight = Date.parse("2026-12-18T23:59:30");
    const midnightSlot = computeDailySlotForChannel("chanC", "00:00", 0, lateNight);
    expect(new Date(midnightSlot).getTime()).toBeGreaterThan(lateNight + 60_000);
  });
});

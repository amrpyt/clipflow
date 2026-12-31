import { describe, expect, test } from "bun:test";
import {
  formatCaptionTime,
  MAX_CAPTION_CUES,
  MAX_CAPTION_TEXT_BYTES,
  MAX_CAPTION_TIME_US,
  parseCaptionTime,
  parseSrt,
  sortCaptionCues,
  validCaptionCue,
} from "@/features/editor/captionCues";
import { createDefaultComposition, createInitialEditorState, editorReducer } from "@/features/editor/editorState";
import { validateImportedComposition } from "@/features/editor/validateComposition";

describe("timed caption cues", () => {
  test("parses exact zero, fractional and SRT timecodes into integer microseconds", () => {
    expect(parseCaptionTime("00:00:00,000")).toBe(0);
    expect(parseCaptionTime("00:00.250")).toBe(250_000);
    expect(parseCaptionTime("01:02.500")).toBe(62_500_000);
    expect(parseCaptionTime("01:02:03,004")).toBe(3_723_004_000);
    expect(parseCaptionTime("00:00:01,123456")).toBe(1_123_456);
    expect(parseCaptionTime("00:60:00,000")).toBeNull();
    expect(parseCaptionTime("24:00:00,001")).toBeNull();
    expect(parseCaptionTime("00:00:00,0000000")).toBeNull();
    expect(formatCaptionTime(3_723_004_000)).toBe("01:02:03,004");
    expect(formatCaptionTime(1_123_456)).toBe("00:00:01,123456");
  });

  test("imports UTF-8 SRT with BOM, CRLF, multiline text and overlapping cues", () => {
    const srt = "\uFEFF1\r\n00:00:00,500 --> 00:00:02,000\r\nأهلاً بكم\r\nفي القناة\r\n\r\n2\r\n00:00:01,500 --> 00:00:03,250\r\nمقطع متداخل\r\n";
    expect(parseSrt(srt)).toEqual([
      { startUs: 500_000, endUs: 2_000_000, text: "أهلاً بكم\nفي القناة" },
      { startUs: 1_500_000, endUs: 3_250_000, text: "مقطع متداخل" },
    ]);
  });

  test("rejects malformed, empty, reversed and out-of-range SRT blocks", () => {
    expect(() => parseSrt("  ")).toThrow("فارغ");
    expect(() => parseSrt("1\n00:00:02,000 --> 00:00:01,000\nنص")).toThrow("غير صحيحة");
    expect(() => parseSrt("1\n00:00:00,000 --> 00:00:01,000\n")).toThrow("غير صحيحة");
    expect(() => parseSrt("1\nnot-a-time --> 00:00:01,000\nنص")).toThrow("غير صحيحة");
    expect(() => parseSrt("1\n24:00:00,001 --> 24:00:01,000\nنص")).toThrow("غير صحيحة");
  });

  test("sorts cues chronologically but preserves overlaps", () => {
    const sorted = sortCaptionCues([
      { startUs: 2_000_000, endUs: 4_000_000, text: "ثان" },
      { startUs: 1_000_000, endUs: 3_000_000, text: "أول" },
      { startUs: 1_000_000, endUs: 2_000_000, text: "أول أقصر" },
    ]);
    expect(sorted.map((cue) => cue.text)).toEqual(["أول أقصر", "أول", "ثان"]);
    expect(sorted[0].endUs).toBeGreaterThan(sorted[1].startUs);
  });

  test("matches backend cue count, UTF-8 byte and 24-hour timestamp caps", () => {
    expect(validCaptionCue({ startUs: 0, endUs: MAX_CAPTION_TIME_US, text: "نص" })).toBe(true);
    expect(validCaptionCue({ startUs: 0, endUs: MAX_CAPTION_TIME_US + 1, text: "x" })).toBe(false);
    expect(validCaptionCue({ startUs: 0.5, endUs: 1, text: "x" })).toBe(false);
    expect(validCaptionCue({ startUs: 1, endUs: 1, text: "x" })).toBe(false);
    expect(validCaptionCue({ startUs: 0, endUs: 1, text: "  " })).toBe(false);
    expect(validCaptionCue({ startUs: 0, endUs: 1, text: "\u0000" })).toBe(false);
    expect(validCaptionCue({ startUs: 0, endUs: 1, text: "ع".repeat(MAX_CAPTION_TEXT_BYTES / 2 + 1) })).toBe(false);
    expect(MAX_CAPTION_CUES).toBe(10_000);
  });

  test("composition import validates cue schema but remains backward compatible with old projects", () => {
    const doc = createDefaultComposition("قالب ترجمة");
    const old = { ...doc, captions: { ...doc.captions } };
    delete old.captions.cues;
    expect(validateImportedComposition(old).captions?.cues).toBeUndefined();
    const withCue = { ...doc, captions: { ...doc.captions, cues: [{ startUs: 250_000, endUs: 1_500_000, text: "مرحباً" }] } };
    expect(validateImportedComposition(withCue).captions?.cues).toEqual(withCue.captions.cues);
    expect(() => validateImportedComposition({ ...withCue, captions: { ...withCue.captions, cues: [{ startUs: -1, endUs: 1, text: "خطأ" }] } })).toThrow("مقاطع الترجمة");
    expect(() => validateImportedComposition({ ...withCue, captions: { ...withCue.captions, cues: [null] } })).toThrow("مقاطع الترجمة");
    expect(() => validateImportedComposition({ ...withCue, captions: { ...withCue.captions, cues: Array.from({ length: MAX_CAPTION_CUES + 1 }, () => ({ startUs: 0, endUs: 1, text: "" })) } })).toThrow("مقاطع الترجمة");
  });

  test("cue edits participate in undo/redo and stay in the saved project document", () => {
    const cue = { startUs: 250_000, endUs: 1_500_000, text: "أهلاً" };
    let state = createInitialEditorState(createDefaultComposition("قالب ترجمة"));
    state = editorReducer(state, { type: "UPDATE_CAPTIONS", patch: { enabled: true, cues: [cue] } });
    expect(state.doc.captions?.cues).toEqual([cue]);
    state = editorReducer(state, { type: "UNDO" });
    expect(state.doc.captions?.cues).toEqual([]);
    state = editorReducer(state, { type: "REDO" });
    expect(state.doc.captions?.cues).toEqual([cue]);
    expect(JSON.parse(JSON.stringify(state.doc)).captions.cues).toEqual([cue]);
  });
});

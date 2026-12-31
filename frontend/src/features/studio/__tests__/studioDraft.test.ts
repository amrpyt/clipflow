import { beforeEach, describe, expect, test } from "bun:test";
import { loadStudioDraft, saveStudioDraft } from "@/features/studio/studioDraft";

const values = new Map<string, string>();
let quota = Infinity;
globalThis.localStorage = {
  getItem: (key: string) => values.get(key) ?? null,
  setItem: (key: string, value: string) => {
    if (value.length > quota) throw new Error("quota");
    values.set(key, value);
  },
  removeItem: (key: string) => void values.delete(key),
} as Storage;

const draft = (segments?: unknown[]) => ({
  rows: [
    {
      url: "u",
      localFilePath: "",
      title: "",
      analyzing: true,
      segments,
      autoPublish: { thumbFile: {} as File },
    },
  ],
  quality: "mp4720",
  silenceModeId: "auto",
  selectedProfileId: "",
});

describe("studio draft", () => {
  beforeEach(() => {
    values.clear();
    quota = Infinity;
  });

  test("restores cards without in-flight state", () => {
    saveStudioDraft(draft());
    const restored = loadStudioDraft<any, string>()!;
    expect(restored.rows[0]).toMatchObject({ url: "u", analyzing: false });
    expect(restored.rows[0].autoPublish.thumbFile).toBeNull();
    expect(restored.quality).toBe("mp4720");
  });

  test("drops transcripts rather than losing the cards when storage is full", () => {
    quota = 400;
    saveStudioDraft(draft(Array(100).fill({ text: "x" })));
    const restored = loadStudioDraft<any, string>()!;
    expect(restored.rows[0].url).toBe("u");
    expect(restored.rows[0].segments).toBeUndefined();
  });

  test("forgets the draft once the studio is empty again", () => {
    saveStudioDraft(draft());
    const empty = draft();
    empty.rows[0].url = "";
    saveStudioDraft(empty);
    expect(loadStudioDraft()).toBeNull();
  });

  test("ignores a damaged draft", () => {
    values.set("clipflow_studio_draft_v1", "{not json");
    expect(loadStudioDraft()).toBeNull();
  });
});

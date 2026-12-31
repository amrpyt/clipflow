import { expect, test } from "bun:test";
import { buildClipRequests } from "../buildClipRequests";
import { makeRow } from "../clipRow";

const templates = [
  { templateId: "a", name: "أزرق" },
  { templateId: "b", name: "أحمر" },
];

test("each extra template adds one copy of the clip", () => {
  const row = { ...makeRow("https://youtu.be/abc", "a"), mode: "full" as const, title: "حلقة", extraTemplateIds: ["a", "b", "gone"] };
  const built = buildClipRequests([row], [], templates);
  expect("clips" in built && built.clips.map((c) => [c.templateId, c.title])).toEqual([
    ["a", "حلقة"],
    ["b", "حلقة · أحمر"],
  ]);
});

test("without a main template there are no copies", () => {
  const row = { ...makeRow("https://youtu.be/abc"), mode: "full" as const, extraTemplateIds: ["b"] };
  const built = buildClipRequests([row], [], templates);
  expect("clips" in built && built.clips.length).toBe(1);
});

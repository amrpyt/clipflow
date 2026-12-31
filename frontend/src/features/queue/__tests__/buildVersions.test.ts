import { expect, test } from "bun:test";
import type { BulkJob, CompositionDocument } from "@/shared/types";
import { buildVersions } from "../buildVersions";

test("one request per template, each reading the finished file", () => {
  const job = { title: "clip", outputFilePath: "C:/out/clip.mp4" } as BulkJob;
  const templates = [
    { templateId: "a", name: "one" },
    { templateId: "b", name: "two" },
  ] as CompositionDocument[];
  const versions = buildVersions(job, templates);
  expect(versions.map((v) => [v.templateId, v.title])).toEqual([
    ["a", "clip · one"],
    ["b", "clip · two"],
  ]);
  expect(versions.every((v) => v.localSourcePath === "C:/out/clip.mp4")).toBe(true);
});

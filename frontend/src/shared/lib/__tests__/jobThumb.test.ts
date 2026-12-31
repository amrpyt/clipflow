import { expect, test } from "bun:test";
import { jobThumbUrl } from "../jobThumb";

test("a finished file wins, a running YouTube job uses the video picture", () => {
  const job = { id: "a b", url: "https://www.youtube.com/live/NPI_mymorB8", outputFilePath: null };
  expect(jobThumbUrl(job)).toBe("https://i.ytimg.com/vi/NPI_mymorB8/mqdefault.jpg");
  expect(jobThumbUrl({ ...job, outputFilePath: "C:/x.mp4" })).toBe("/api/jobs/a%20b/thumb");
  expect(jobThumbUrl({ ...job, url: "" })).toBeNull();
});

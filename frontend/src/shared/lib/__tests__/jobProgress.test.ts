import { describe, expect, test } from "bun:test";
import { formatQueueProgress, isActiveJobStage } from "@/shared/lib/jobProgress";

describe("formatQueueProgress", () => {
  test("never shows 6% when queued at 0%", () => {
    const res = formatQueueProgress({ stage: "queued", progress: 0, statusMessage: "في الطابور" });
    expect(res.overallPct).toBe(0);
    expect(res.activeStepIndex).toBe(-1);
  });

  test("computes stage percentage cleanly without contradicting overall percentage", () => {
    const res = formatQueueProgress({
      stage: "downloading",
      progress: 0.2,
      statusMessage: "جاري التحميل... 50%",
    });
    expect(res.overallPct).toBe(20);
    expect(res.stagePct).toBe(50);
    expect(res.cleanStatus).not.toContain("50%");
  });

  test("maps rendering 0.50..0.99 into stagePct 0..100", () => {
    const res = formatQueueProgress({
      stage: "rendering",
      progress: 0.745,
      statusMessage: "جاري الرندر... 50%",
    });
    expect(res.overallPct).toBe(75);
    expect(res.stagePct).toBe(50);
  });

  test("classifies active vs terminal job stages consistently", () => {
    expect(isActiveJobStage("queued")).toBe(true);
    expect(isActiveJobStage("downloading")).toBe(true);
    expect(isActiveJobStage("analyzingSilence")).toBe(true);
    expect(isActiveJobStage("rendering")).toBe(true);
    expect(isActiveJobStage("uploading")).toBe(true);
    expect(isActiveJobStage("ready")).toBe(false);
    expect(isActiveJobStage("done")).toBe(false);
    expect(isActiveJobStage("failed")).toBe(false);
    expect(isActiveJobStage("cancelled")).toBe(false);
    expect(isActiveJobStage("uploadUncertain")).toBe(false);
  });
});

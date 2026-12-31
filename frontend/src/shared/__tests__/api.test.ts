import { expect, spyOn, test } from "bun:test";
import { api } from "@/shared/api";

test("hook parsing retains a zero start timestamp", async () => {
  const fetchSpy = spyOn(globalThis, "fetch").mockResolvedValue(new Response('{"moments":[]}'));
  try {
    const segments = [{ startSec: 1, endSec: 4, text: "جملة" }];
    await api.parseHooks("HOOK: 1", 0, 12, segments);
    expect(JSON.parse(fetchSpy.mock.calls[0][1]!.body as string)).toEqual({
      text: "HOOK: 1", segments, clipStartSec: 0, clipEndSec: 12,
    });
  } finally { fetchSpy.mockRestore(); }
});

test("channel binding uses the server PUT route", async () => {
  const fetchSpy = spyOn(globalThis, "fetch").mockResolvedValue(new Response('{}'));
  try {
    await api.saveBinding("UC_TEST", "template");
    expect(fetchSpy.mock.calls[0][1]?.method).toBe("PUT");
  } finally { fetchSpy.mockRestore(); }
});

test("API errors retain non-JSON response details", async () => {
  const fetchSpy = spyOn(globalThis, "fetch").mockResolvedValue(new Response("Payload too large", { status: 413 }));
  try {
    await expect(api.health()).rejects.toThrow("Payload too large");
  } finally { fetchSpy.mockRestore(); }
});

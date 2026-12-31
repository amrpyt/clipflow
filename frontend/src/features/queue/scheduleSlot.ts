

/** Next free daily publish time, never before the last one already scheduled. */
export function computeNextSmartSlot(hhmm: string): string {
  const [h, m] = hhmm.split(":").map((x) => Number(x) || 0);
  const lastMs = Number(localStorage.getItem("clipflow_last_scheduled_ms") || "0");
  const base = new Date(Math.max(Date.now(), lastMs));
  const slot = new Date(base);
  slot.setHours(h, m, 0, 0);
  if (slot.getTime() <= Math.max(Date.now() + 5 * 60_000, lastMs)) {
    slot.setDate(slot.getDate() + 1);
  }
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${slot.getFullYear()}-${pad(slot.getMonth() + 1)}-${pad(slot.getDate())}T${pad(slot.getHours())}:${pad(slot.getMinutes())}`;
}

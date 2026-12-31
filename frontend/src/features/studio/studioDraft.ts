/** Keeps unsent studio cards across reloads, app updates and crashes. */

const KEY = "clipflow_studio_draft_v1";

export interface DraftRow {
  url: string;
  localFilePath: string;
  title: string;
  analyzing?: boolean;
  pickingLocal?: boolean;
  fetchingTranscript?: boolean;
  segments?: unknown[];
  autoPublish: { thumbFile: File | null };
}

export interface StudioDraft<Row, Quality> {
  rows: Row[];
  quality: Quality;
  silenceModeId: string;
  selectedProfileId: string;
}

export function loadStudioDraft<Row, Quality>(): StudioDraft<Row, Quality> | null {
  try {
    const draft = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return Array.isArray(draft?.rows) && draft.rows.length > 0 ? draft : null;
  } catch {
    return null;
  }
}

export function saveStudioDraft<Row extends DraftRow, Quality>(draft: StudioDraft<Row, Quality>) {
  // An untouched studio is not a draft: restoring it would block the default profile.
  if (!draft.rows.some((row) => row.url || row.localFilePath || row.title)) {
    localStorage.removeItem(KEY);
    return;
  }
  // In-flight flags and picked thumbnail files cannot survive a reload.
  const rows = draft.rows.map((row) => ({
    ...row,
    analyzing: false,
    pickingLocal: false,
    fetchingTranscript: false,
    autoPublish: { ...row.autoPublish, thumbFile: null },
  }));
  const write = (value: unknown) => localStorage.setItem(KEY, JSON.stringify(value));
  try {
    write({ ...draft, rows });
  } catch {
    try {
      // Over the storage quota: transcripts are large and can be fetched again.
      write({ ...draft, rows: rows.map((row) => ({ ...row, segments: undefined })) });
    } catch {
      // Storage is unavailable; the studio still works without a draft.
    }
  }
}

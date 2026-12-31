import type { CompositionDocument, PublicYoutubeAccount } from "@/shared/types";
import type { ClipRow } from "@/features/studio/clipRow";
import type { ClipRows } from "@/features/studio/useClipRows";
import type { ClipImport } from "@/features/studio/useClipImport";
import type { RowMedia } from "@/features/studio/useRowMedia";

/** Everything a clip card can read or do, built once by the studio page. */
export type ClipContext = Pick<
  ClipRows,
  "updateRow" | "removeRow" | "addClipFromSameVideo" | "handleSelectRowChannel"
> &
  RowMedia &
  Pick<ClipImport, "handleSmartPasteIntoRow" | "applyImportedClips"> & {
    accounts: PublicYoutubeAccount[];
    compositions: CompositionDocument[];
    rowCount: number;
    onNotify: (msg: string) => void;
    onConnectYoutube: () => void;
    onEditFrame: (id: string) => void;
    setError: (error: string | null) => void;
  };

export interface ClipPartProps {
  row: ClipRow;
  idx: number;
  /** Parsed "from" / "to" boxes, null while the text is not a valid time. */
  parsedFrom: number | null;
  parsedTo: number | null;
  studio: ClipContext;
}

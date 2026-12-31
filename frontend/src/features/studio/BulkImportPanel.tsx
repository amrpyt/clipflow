import { RiAddLine, RiSparkling2Line } from "@remixicon/react";
import { Button } from "@/shared/ui/base/buttons/button";
import { Divider } from "@/shared/ui/base/divider/divider";
import { Textarea } from "@/shared/ui/base/textarea/textarea";
import type { ClipImport } from "./useClipImport";

/** "Add another card" and "paste ready-made timings". */
export function BulkImportPanel({
  addNewVideoRow,
  imports,
}: {
  addNewVideoRow: () => void;
  imports: ClipImport;
}) {
  const { importOpen, setImportOpen, importText, setImportText, handleImportBulkText } = imports;
  return (
    <>
      {/* Add Another Clip + Quick Bulk Paste */}
      <div className="grid gap-3 sm:grid-cols-2">
        <Button
          type="button"
          variant="secondary"
          size="medium"
          leadingIcon={RiAddLine}
          data-testid="add-another-row-btn"
          onClick={addNewVideoRow}
          className="h-11 w-full"
        >
          إضافة فيديو أو مقطع آخر
        </Button>

        <Button
          type="button"
          variant={importOpen ? "primary" : "secondary"}
          size="medium"
          leadingIcon={RiSparkling2Line}
          data-testid="toggle-import-bulk-btn"
          onClick={() => setImportOpen((v) => !v)}
          className="h-11 w-full"
        >
          لصق توقيتات وهوكس جاهزة
        </Button>
      </div>

      {importOpen && (
        <div className="space-y-3 rounded-2xl border border-border-button-default bg-background-primary-default p-4 shadow-xs">
          <Textarea
            label="الصق سطراً واحداً أو قائمة توقيتات جاهزة"
            rows={4}
            resize="none"
            dir="auto"
            value={importText}
            onChange={(val) => setImportText(val)}
            placeholder={
              "=== CLIP 1 ===\nCLIP: 01:43:27 - 02:00:10 | عنوان المقطع\nHOOK: 01:45:10 - 01:45:16 | لحظة قوية"
            }
          />
          <Divider />
          <div className="flex justify-end gap-2">
            <Button type="button" variant="secondary" size="small" onClick={() => setImportOpen(false)}>
              إلغاء
            </Button>
            <Button type="button" variant="primary" size="small" onClick={handleImportBulkText}>
              تحويل لبطاقات
            </Button>
          </div>
        </div>
      )}
    </>
  );
}

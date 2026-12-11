import React, { useRef } from "react";
import {
  Camera,
  Download,
  Loader2,
  Plus,
  Redo2,
  Save,
  Trash2,
  Undo2,
  Upload,
} from "lucide-react";
import type { CompositionDocument } from "../types";

export const ASPECT_PRESETS = [
  { id: "16:9", label: "16:9 يوتيوب", width: 1920, height: 1080 },
  { id: "9:16", label: "9:16 شورتس", width: 1080, height: 1920 },
  { id: "1:1", label: "1:1 مربع", width: 1080, height: 1080 },
] as const;

interface Props {
  compositions: CompositionDocument[];
  doc: CompositionDocument;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  saving: boolean;
  previewLoading: boolean;
  onSelectComposition: (templateId: string) => void;
  onNewComposition: () => void;
  onDeleteComposition: () => void;
  onChangeName: (name: string) => void;
  onSelectAspect: (width: number, height: number) => void;
  onUndo: () => void;
  onRedo: () => void;
  onAuthoritativePreview: () => void;
  onSave: () => void;
  onExportJson: () => void;
  onImportJson: (file: File) => void;
}

export const EditorToolbar: React.FC<Props> = ({
  compositions,
  doc,
  dirty,
  canUndo,
  canRedo,
  saving,
  previewLoading,
  onSelectComposition,
  onNewComposition,
  onDeleteComposition,
  onChangeName,
  onSelectAspect,
  onUndo,
  onRedo,
  onAuthoritativePreview,
  onSave,
  onExportJson,
  onImportJson,
}) => {
  const importRef = useRef<HTMLInputElement | null>(null);

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-200 bg-white px-4 py-3 shadow-sm">
      {/* Right side (RTL start): template selector + name */}
      <div className="flex flex-wrap items-center gap-2">
        <select
          data-testid="template-select"
          value={doc.templateId}
          onChange={(e) => onSelectComposition(e.target.value)}
          className="rounded-xl border border-slate-200 bg-slate-50 px-3 py-1.5 text-sm font-medium text-slate-800 outline-none focus:border-indigo-500"
        >
          {!doc.templateId && <option value="">قالب جديد (غير محفوظ)</option>}
          {compositions.map((c) => (
            <option key={c.templateId} value={c.templateId}>
              {c.name}
            </option>
          ))}
        </select>

        <button
          type="button"
          data-testid="new-template-btn"
          onClick={onNewComposition}
          title="قالب جديد"
          className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        >
          <Plus className="h-3.5 w-3.5" />
          جديد
        </button>

        <input
          type="text"
          data-testid="template-name-input"
          value={doc.name}
          onChange={(e) => onChangeName(e.target.value)}
          placeholder="اسم التمبلت..."
          className="w-44 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-sm font-semibold text-slate-900 outline-none focus:border-indigo-500"
        />

        {dirty && (
          <span
            data-testid="unsaved-badge"
            className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2.5 py-0.5 text-xs font-medium text-amber-700 ring-1 ring-amber-200"
          >
            <span className="h-1.5 w-1.5 rounded-full bg-amber-500" />
            تعديلات غير محفوظة
          </span>
        )}
      </div>

      {/* Center: aspect presets + undo/redo */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="flex items-center rounded-xl border border-slate-200 bg-slate-50 p-0.5">
          {ASPECT_PRESETS.map((p) => {
            const active = doc.canvas.width === p.width && doc.canvas.height === p.height;
            return (
              <button
                key={p.id}
                type="button"
                data-testid={`aspect-${p.id}`}
                onClick={() => onSelectAspect(p.width, p.height)}
                className={`rounded-lg px-2.5 py-1 text-xs font-medium transition ${
                  active
                    ? "bg-white text-indigo-700 shadow-sm ring-1 ring-slate-200"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                {p.label}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-1 border-r border-slate-200 pr-2">
          <button
            type="button"
            data-testid="undo-btn"
            disabled={!canUndo}
            onClick={onUndo}
            title="تراجع (Ctrl+Z)"
            className="rounded-lg p-1.5 text-slate-700 hover:bg-slate-100 disabled:opacity-35"
          >
            <Undo2 className="h-4 w-4" />
          </button>
          <button
            type="button"
            data-testid="redo-btn"
            disabled={!canRedo}
            onClick={onRedo}
            title="إعادة (Ctrl+Y)"
            className="rounded-lg p-1.5 text-slate-700 hover:bg-slate-100 disabled:opacity-35"
          >
            <Redo2 className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* Left side (RTL end): JSON, Preview, Save, Delete */}
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          onClick={onExportJson}
          title="تصدير JSON"
          className="rounded-xl border border-slate-200 p-2 text-slate-600 hover:bg-slate-50"
        >
          <Download className="h-4 w-4" />
        </button>
        <button
          type="button"
          onClick={() => importRef.current?.click()}
          title="استيراد JSON"
          className="rounded-xl border border-slate-200 p-2 text-slate-600 hover:bg-slate-50"
        >
          <Upload className="h-4 w-4" />
        </button>
        <input
          ref={importRef}
          type="file"
          accept="application/json,.json"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) onImportJson(f);
            e.target.value = "";
          }}
        />

        <button
          type="button"
          data-testid="authoritative-preview-btn"
          disabled={previewLoading}
          onClick={onAuthoritativePreview}
          className="inline-flex items-center gap-1.5 rounded-xl border border-indigo-200 bg-indigo-50 px-3 py-1.5 text-xs font-semibold text-indigo-700 hover:bg-indigo-100 disabled:opacity-50"
        >
          {previewLoading ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <Camera className="h-3.5 w-3.5" />
          )}
          معاينة FFmpeg
        </button>

        <button
          type="button"
          data-testid="save-template-btn"
          disabled={saving}
          onClick={onSave}
          className="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white shadow-sm hover:bg-slate-800 disabled:opacity-50"
        >
          {saving ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Save className="h-3.5 w-3.5" />}
          حفظ النسخة
        </button>

        {doc.templateId && (
          <button
            type="button"
            onClick={onDeleteComposition}
            title="حذف القالب"
            className="rounded-xl border border-rose-200 p-2 text-rose-600 hover:bg-rose-50"
          >
            <Trash2 className="h-4 w-4" />
          </button>
        )}
      </div>
    </div>
  );
};

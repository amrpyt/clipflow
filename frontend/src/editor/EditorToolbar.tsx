import React, { useEffect, useRef, useState } from "react";
import {
  Camera,
  Check,
  ChevronDown,
  Copy,
  Download,
  FolderOpen,
  Loader2,
  MoreHorizontal,
  Plus,
  Redo2,
  Save,
  Trash2,
  Undo2,
  Upload,
} from "lucide-react";
import type { CompositionDocument } from "../types";

export const ASPECT_PRESETS = [
  { id: "16:9", label: "16:9", title: "يوتيوب أفقي (1920×1080)", width: 1920, height: 1080 },
  { id: "9:16", label: "9:16", title: "شورتس / ريلز (1080×1920)", width: 1080, height: 1920 },
  { id: "1:1", label: "1:1", title: "مربع (1080×1080)", width: 1080, height: 1080 },
] as const;

interface Props {
  compositions: CompositionDocument[];
  doc: CompositionDocument;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  saving: boolean;
  previewLoading: boolean;
  hasSource: boolean;
  blockPreview: boolean;
  nameInputRef?: React.RefObject<HTMLInputElement>;
  onSelectComposition: (templateId: string) => void;
  onNewComposition: () => void;
  onDuplicateComposition: () => void;
  onDeleteComposition: () => void;
  onChangeName: (name: string) => void;
  onBeginInteraction: () => void;
  onCommitInteraction: () => void;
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
  hasSource,
  blockPreview,
  nameInputRef,
  onSelectComposition,
  onNewComposition,
  onDuplicateComposition,
  onDeleteComposition,
  onChangeName,
  onBeginInteraction,
  onCommitInteraction,
  onSelectAspect,
  onUndo,
  onRedo,
  onAuthoritativePreview,
  onSave,
  onExportJson,
  onImportJson,
}) => {
  const importRef = useRef<HTMLInputElement | null>(null);
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const switcherRef = useRef<HTMLDivElement | null>(null);
  const moreRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    function onDocClick(e: MouseEvent) {
      if (switcherRef.current && !switcherRef.current.contains(e.target as Node)) {
        setSwitcherOpen(false);
      }
      if (moreRef.current && !moreRef.current.contains(e.target as Node)) {
        setMoreOpen(false);
      }
    }
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, []);

  return (
    <div
      data-testid="studio-toolbar"
      className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-slate-200/90 bg-white px-4 py-2.5 shadow-sm"
    >
      {/* ZONE 1 (Leading / Right in RTL): Template Switcher + Editable Name + Status */}
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        {/* Saved templates dropdown switcher */}
        <div ref={switcherRef} className="relative">
          <button
            type="button"
            data-testid="template-switcher-btn"
            onClick={() => setSwitcherOpen((v) => !v)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-100"
          >
            <FolderOpen className="h-3.5 w-3.5 text-violet-600" />
            <span>قوالبي ({compositions.length})</span>
            <ChevronDown className="h-3.5 w-3.5 text-slate-400" />
          </button>

          {switcherOpen && (
            <div
              data-testid="template-switcher-menu"
              className="absolute start-0 top-full z-40 mt-2 w-64 rounded-2xl border border-slate-200 bg-white p-1.5 shadow-xl"
            >
              <button
                type="button"
                data-testid="new-template-btn"
                onClick={() => {
                  setSwitcherOpen(false);
                  onNewComposition();
                }}
                className="flex w-full items-center gap-2 rounded-xl bg-violet-50 px-3 py-2 text-xs font-bold text-violet-700 transition hover:bg-violet-100"
              >
                <Plus className="h-4 w-4" />
                إنشاء قالب جديد
              </button>

              {compositions.length > 0 && (
                <div className="mt-1.5 max-h-60 space-y-0.5 overflow-y-auto border-t border-slate-100 pt-1.5">
                  {compositions.map((c) => {
                    const active = c.templateId === doc.templateId;
                    return (
                      <button
                        key={c.templateId}
                        type="button"
                        onClick={() => {
                          setSwitcherOpen(false);
                          onSelectComposition(c.templateId);
                        }}
                        className={`flex w-full items-center justify-between gap-2 rounded-xl px-3 py-2 text-start text-xs transition ${
                          active
                            ? "bg-slate-100 font-bold text-slate-900"
                            : "font-medium text-slate-700 hover:bg-slate-50"
                        }`}
                      >
                        <span className="truncate">{c.name}</span>
                        <span className="flex shrink-0 items-center gap-1.5">
                          <span dir="ltr" className="text-[10px] text-slate-400">
                            {c.canvas.width === 1080 && c.canvas.height === 1920
                              ? "9:16"
                              : c.canvas.width === c.canvas.height
                                ? "1:1"
                                : "16:9"}
                          </span>
                          {active && <Check className="h-3.5 w-3.5 text-violet-600" />}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Direct quick "+ جديد" button */}
        <button
          type="button"
          data-testid="quick-new-template-btn"
          onClick={onNewComposition}
          title="إنشاء قالب جديد"
          className="inline-flex items-center gap-1 rounded-xl border border-violet-200 bg-violet-50/70 px-2.5 py-2 text-xs font-semibold text-violet-700 transition hover:bg-violet-100"
        >
          <Plus className="h-3.5 w-3.5" />
          <span>جديد</span>
        </button>

        {/* Editable template title */}
        <input
          ref={nameInputRef}
          type="text"
          data-testid="template-name-input"
          value={doc.name}
          onFocus={onBeginInteraction}
          onBlur={onCommitInteraction}
          onChange={(e) => onChangeName(e.target.value)}
          placeholder="اكتب اسم القالب..."
          className="w-44 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-sm font-bold text-slate-900 outline-none transition focus:border-violet-500 focus:ring-2 focus:ring-violet-100 sm:w-52"
        />

        {/* Compact status indicator */}
        {dirty ? (
          <span
            data-testid="unsaved-badge"
            className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2.5 py-1 text-[11px] font-semibold text-amber-700 ring-1 ring-amber-200/80"
          >
            <span className="h-1.5 w-1.5 rounded-full bg-amber-500" />
            غير محفوظ
          </span>
        ) : (
          doc.templateId && (
            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2.5 py-1 text-[11px] font-semibold text-emerald-700">
              <Check className="h-3 w-3" />
              محفوظ
            </span>
          )
        )}
      </div>

      {/* ZONE 2 (Center): Aspect Ratio + Undo/Redo */}
      <div className="flex items-center gap-3">
        <div
          dir="ltr"
          className="flex items-center rounded-xl border border-slate-200 bg-slate-100/80 p-0.5"
        >
          {ASPECT_PRESETS.map((p) => {
            const active = doc.canvas.width === p.width && doc.canvas.height === p.height;
            return (
              <button
                key={p.id}
                type="button"
                data-testid={`aspect-${p.id}`}
                title={p.title}
                onClick={() => onSelectAspect(p.width, p.height)}
                className={`rounded-lg px-2.5 py-1 text-xs font-bold transition ${
                  active
                    ? "bg-white text-violet-700 shadow-sm"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                {p.label}
              </button>
            );
          })}
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            data-testid="undo-btn"
            disabled={!canUndo}
            onClick={onUndo}
            title="تراجع (Ctrl+Z)"
            className="rounded-xl border border-slate-200 bg-white p-2 text-slate-700 transition hover:bg-slate-50 disabled:opacity-35"
          >
            <Undo2 className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            data-testid="redo-btn"
            disabled={!canRedo}
            onClick={onRedo}
            title="إعادة (Ctrl+Y)"
            className="rounded-xl border border-slate-200 bg-white p-2 text-slate-700 transition hover:bg-slate-50 disabled:opacity-35"
          >
            <Redo2 className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* ZONE 3 (Trailing / Left in RTL): Preview + Primary Save + Overflow Menu */}
      <div className="flex items-center gap-2">
        <button
          type="button"
          data-testid="authoritative-preview-btn"
          disabled={previewLoading || blockPreview}
          onClick={onAuthoritativePreview}
          className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
        >
          {previewLoading ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin text-violet-600" />
          ) : (
            <Camera className="h-3.5 w-3.5 text-violet-600" />
          )}
          {hasSource ? "معاينة النتيجة النهائية" : "معاينة تجريبية"}
        </button>

        <button
          type="button"
          data-testid="save-template-btn"
          disabled={saving}
          onClick={onSave}
          className="inline-flex items-center gap-1.5 rounded-xl bg-violet-600 px-4 py-2 text-xs font-bold text-white shadow-sm transition hover:bg-violet-700 disabled:opacity-50"
        >
          {saving ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Save className="h-3.5 w-3.5" />}
          حفظ القالب
        </button>

        {/* Secondary Actions Overflow Menu (...) */}
        <div ref={moreRef} className="relative">
          <button
            type="button"
            data-testid="toolbar-more-btn"
            onClick={() => setMoreOpen((v) => !v)}
            title="خيارات إضافية"
            className="rounded-xl border border-slate-200 bg-white p-2 text-slate-600 transition hover:bg-slate-50 hover:text-slate-900"
          >
            <MoreHorizontal className="h-4 w-4" />
          </button>

          {moreOpen && (
            <div
              data-testid="toolbar-more-menu"
              className="absolute end-0 top-full z-40 mt-2 w-48 rounded-2xl border border-slate-200 bg-white p-1.5 shadow-xl"
            >
              <button
                type="button"
                data-testid="duplicate-template-btn"
                onClick={() => {
                  setMoreOpen(false);
                  onDuplicateComposition();
                }}
                className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50"
              >
                <Copy className="h-3.5 w-3.5 text-slate-500" />
                تكرار القالب
              </button>
              <button
                type="button"
                onClick={() => {
                  setMoreOpen(false);
                  onExportJson();
                }}
                className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50"
              >
                <Download className="h-3.5 w-3.5 text-slate-500" />
                تصدير JSON
              </button>
              <button
                type="button"
                onClick={() => {
                  setMoreOpen(false);
                  importRef.current?.click();
                }}
                className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50"
              >
                <Upload className="h-3.5 w-3.5 text-slate-500" />
                استيراد JSON
              </button>
              {doc.templateId && (
                <button
                  type="button"
                  data-testid="delete-template-btn"
                  onClick={() => {
                    setMoreOpen(false);
                    onDeleteComposition();
                  }}
                  className="mt-1 flex w-full items-center gap-2 rounded-xl border-t border-slate-100 px-3 py-2 pt-2.5 text-xs font-semibold text-rose-600 hover:bg-rose-50"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  حذف القالب
                </button>
              )}
            </div>
          )}
        </div>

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
      </div>
    </div>
  );
};

import React, { useEffect, useReducer, useRef, useState } from "react";
import { AlertCircle, CheckCircle2 } from "lucide-react";
import { api } from "../api";
import { EditorCanvas } from "../editor/EditorCanvas";
import { EditorToolbar } from "../editor/EditorToolbar";
import { Inspector } from "../editor/Inspector";
import { LayerPanel } from "../editor/LayerPanel";
import {
  clearEditorDraft,
  createDefaultComposition,
  createInitialEditorState,
  editorReducer,
  loadEditorDraft,
  saveEditorDraft,
} from "../editor/editorState";
import { clamp } from "../editor/geometry";
import type { CompositionDocument, MediaAsset } from "../types";

interface Props {
  compositions: CompositionDocument[];
  assets: MediaAsset[];
  onNotify: (msg: string) => void;
  onRefresh: () => void;
}

export const TemplateStudioPage: React.FC<Props> = ({
  compositions,
  assets,
  onNotify,
  onRefresh,
}) => {
  const [state, dispatch] = useReducer(
    editorReducer,
    compositions[0] ?? createDefaultComposition("قالب قناتي"),
    createInitialEditorState,
  );
  const [saving, setSaving] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [showAuthoritative, setShowAuthoritative] = useState(false);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);
  const [restorableDraft, setRestorableDraft] = useState<CompositionDocument | null>(null);

  const previewAbortRef = useRef<AbortController | null>(null);
  const previewUrlRef = useRef<string | null>(null);
  const nameInputRef = useRef<HTMLInputElement | null>(null);
  const didInitRef = useRef(compositions.length > 0);

  // Sync first composition ONCE on initial load — never overwrite when user clicks "جديد"
  useEffect(() => {
    if (!didInitRef.current && compositions.length > 0) {
      didInitRef.current = true;
      dispatch({ type: "LOAD_DOC", doc: compositions[0] });
    }
  }, [compositions]);

  // Check for autosaved draft when switching templates (only if genuinely different and not a brand-new template)
  useEffect(() => {
    if (!state.doc.templateId) {
      setRestorableDraft(null);
      return;
    }
    const savedDraft = loadEditorDraft(state.doc.templateId);
    if (
      savedDraft &&
      savedDraft.revisionId === state.doc.revisionId &&
      JSON.stringify(savedDraft) !== JSON.stringify(state.doc)
    ) {
      setRestorableDraft(savedDraft);
    } else {
      setRestorableDraft(null);
    }
  }, [state.doc.templateId, state.doc.revisionId]);

  // Autosave dirty changes
  useEffect(() => {
    if (state.dirty) {
      saveEditorDraft(state.doc);
    }
  }, [state.doc, state.dirty]);

  // Revoke preview blob URL on unmount
  useEffect(() => {
    return () => {
      previewAbortRef.current?.abort();
      if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current);
    };
  }, []);

  // Keyboard shortcuts (Ctrl+Z, Ctrl+Y, Ctrl+S — using e.code so they work on Arabic keyboard layouts too!)
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.code === "KeyS") {
        e.preventDefault();
        void handleSave();
        return;
      }

      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;

      if ((e.ctrlKey || e.metaKey) && e.code === "KeyZ") {
        e.preventDefault();
        dispatch({ type: e.shiftKey ? "REDO" : "UNDO" });
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.code === "KeyY") {
        e.preventDefault();
        dispatch({ type: "REDO" });
        return;
      }

      const sel = state.doc.layers.find((l) => l.id === state.selectedLayerId);
      if (!sel || sel.locked) return;

      const step = e.shiftKey ? 0.02 : 0.005;
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        dispatch({
          type: "UPDATE_LAYER",
          layerId: sel.id,
          patch: { transform: { ...sel.transform, x: clamp(sel.transform.x - step, -0.2, 1.2) } },
        });
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        dispatch({
          type: "UPDATE_LAYER",
          layerId: sel.id,
          patch: { transform: { ...sel.transform, x: clamp(sel.transform.x + step, -0.2, 1.2) } },
        });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        dispatch({
          type: "UPDATE_LAYER",
          layerId: sel.id,
          patch: { transform: { ...sel.transform, y: clamp(sel.transform.y - step, -0.2, 1.2) } },
        });
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        dispatch({
          type: "UPDATE_LAYER",
          layerId: sel.id,
          patch: { transform: { ...sel.transform, y: clamp(sel.transform.y + step, -0.2, 1.2) } },
        });
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [state.doc.layers, state.selectedLayerId]);

  const selectedLayer =
    state.doc.layers.find((l) => l.id === state.selectedLayerId) ?? null;

  async function handleSave() {
    if (!state.doc.name.trim()) {
      setError("اكتب اسم للتمبلت الأول.");
      return;
    }
    setSaving(true);
    setError(null);
    setInfo(null);
    try {
      const saved = await api.saveComposition(state.doc);
      clearEditorDraft(state.doc.templateId || "new");
      clearEditorDraft(saved.templateId);
      setRestorableDraft(null);
      dispatch({ type: "MARK_SAVED", doc: saved });
      setInfo(`تم حفظ النسخة بنجاح (${saved.revisionId.slice(0, 8)}).`);
      onNotify(`تم حفظ القالب "${saved.name}" بنجاح!`);
      onRefresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "فشل حفظ القالب");
    } finally {
      setSaving(false);
    }
  }

  async function handleDelete() {
    if (!state.doc.templateId) return;
    if (!window.confirm(`هل أنت متأكد من حذف القالب "${state.doc.name}"؟`)) return;
    setError(null);
    try {
      await api.deleteComposition(state.doc.templateId);
      clearEditorDraft(state.doc.templateId);
      onNotify("تم حذف القالب.");
      const remaining = compositions.filter((c) => c.templateId !== state.doc.templateId);
      dispatch({
        type: "LOAD_DOC",
        doc: remaining[0] ?? createDefaultComposition("قالب جديد"),
      });
      onRefresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "فشل حذف القالب");
    }
  }

  async function handleAuthoritativePreview() {
    previewAbortRef.current?.abort();
    const ctrl = new AbortController();
    previewAbortRef.current = ctrl;
    setPreviewLoading(true);
    setError(null);
    try {
      const url = await api.previewComposition(state.doc, undefined, 5, ctrl.signal);
      if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current);
      previewUrlRef.current = url;
      setPreviewUrl(url);
      setShowAuthoritative(true);
    } catch (err) {
      if ((err as Error).name !== "AbortError") {
        setError(err instanceof Error ? err.message : "فشلت معاينة FFmpeg");
      }
    } finally {
      setPreviewLoading(false);
    }
  }

  async function handleUploadAsset(kind: "logo" | "background", file: File) {
    setUploading(true);
    setError(null);
    try {
      const asset = await api.uploadAsset(kind, file);
      if (kind === "background") {
        dispatch({ type: "UPDATE_CANVAS", patch: { background: { kind: "image", assetId: asset.id } } });
      } else {
        dispatch({ type: "ADD_IMAGE_LAYER", assetId: asset.id, opacity: 1.0 });
      }
      onNotify(`تم رفع "${asset.name}" بنجاح.`);
      onRefresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "فشل رفع الصورة");
    } finally {
      setUploading(false);
    }
  }

  function handleExportJson() {
    const blob = new Blob([JSON.stringify(state.doc, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${state.doc.name || "template"}.clipflow.json`;
    a.click();
    URL.revokeObjectURL(url);
  }

  async function handleImportJson(file: File) {
    try {
      const parsed = JSON.parse(await file.text()) as CompositionDocument;
      if (parsed.schemaVersion !== 2 || !Array.isArray(parsed.layers)) {
        throw new Error("ملف القالب غير متوافق مع الإصدار 2.");
      }
      dispatch({ type: "LOAD_DOC", doc: { ...parsed, templateId: "", revisionId: "" }, dirty: true });
      setInfo("تم استيراد القالب. اضغط «حفظ النسخة» لحفظه.");
    } catch (err) {
      setError(err instanceof Error ? err.message : "فشل قراءة ملف JSON");
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <EditorToolbar
        compositions={compositions}
        doc={state.doc}
        dirty={state.dirty}
        canUndo={state.past.length > 0}
        canRedo={state.future.length > 0}
        saving={saving}
        previewLoading={previewLoading}
        nameInputRef={nameInputRef}
        onSelectComposition={(tid) => {
          const found = compositions.find((c) => c.templateId === tid);
          if (found) {
            setShowAuthoritative(false);
            setError(null);
            setInfo(null);
            dispatch({ type: "LOAD_DOC", doc: found });
          }
        }}
        onNewComposition={() => {
          setShowAuthoritative(false);
          setError(null);
          setInfo(null);
          const nextNum = compositions.length + 1;
          dispatch({
            type: "LOAD_DOC",
            doc: createDefaultComposition(`قالب جديد ${nextNum}`),
            dirty: true,
          });
          onNotify("تم فتح قالب جديد — صممه واضغط «حفظ القالب»");
          requestAnimationFrame(() => {
            nameInputRef.current?.focus();
            nameInputRef.current?.select();
          });
        }}
        onDuplicateComposition={() => {
          setShowAuthoritative(false);
          setError(null);
          setInfo(null);
          dispatch({
            type: "LOAD_DOC",
            doc: {
              ...state.doc,
              templateId: "",
              revisionId: "",
              name: `${state.doc.name || "قالب"} (نسخة)`,
            },
            dirty: true,
          });
          onNotify("تم تكرار القالب كنسخة جديدة — اضغط «حفظ القالب»");
          requestAnimationFrame(() => {
            nameInputRef.current?.focus();
            nameInputRef.current?.select();
          });
        }}
        onDeleteComposition={handleDelete}
        onChangeName={(name) => dispatch({ type: "SET_NAME", name })}
        onSelectAspect={(width, height) => dispatch({ type: "UPDATE_CANVAS", patch: { width, height } })}
        onUndo={() => dispatch({ type: "UNDO" })}
        onRedo={() => dispatch({ type: "REDO" })}
        onAuthoritativePreview={handleAuthoritativePreview}
        onSave={handleSave}
        onExportJson={handleExportJson}
        onImportJson={handleImportJson}
      />

      {restorableDraft && (
        <div className="flex items-center justify-between rounded-xl border border-amber-200 bg-amber-50 px-4 py-2 text-xs text-amber-900">
          <span>توجد مسودة محفوظة تلقائياً لهذا القالب. هل تريد استعادتها؟</span>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => {
                dispatch({ type: "LOAD_DOC", doc: restorableDraft, dirty: true });
                setRestorableDraft(null);
              }}
              className="rounded-lg bg-amber-600 px-3 py-1 font-semibold text-white hover:bg-amber-700"
            >
              استعادة
            </button>
            <button
              type="button"
              onClick={() => {
                clearEditorDraft(state.doc.templateId || "new");
                setRestorableDraft(null);
              }}
              className="rounded-lg border border-amber-300 px-3 py-1 font-semibold text-amber-800"
            >
              تجاهل
            </button>
          </div>
        </div>
      )}

      {error && (
        <div className="flex items-center gap-2 rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs font-medium text-rose-700">
          <AlertCircle className="h-4 w-4 shrink-0" />
          {error}
        </div>
      )}
      {info && (
        <div className="flex items-center gap-2 rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-2.5 text-xs font-medium text-emerald-800">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          {info}
        </div>
      )}

      {/* 3-pane studio layout: Layers | Interactive Stage | Inspector */}
      <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[260px_minmax(0,1fr)_300px]">
        <LayerPanel
          layers={state.doc.layers}
          selectedLayerId={state.selectedLayerId}
          assets={assets}
          uploading={uploading}
          onSelectLayer={(id) => dispatch({ type: "SELECT_LAYER", layerId: id })}
          onToggleVisible={(id, visible) =>
            dispatch({ type: "UPDATE_LAYER", layerId: id, patch: { visible } })
          }
          onToggleLocked={(id, locked) =>
            dispatch({ type: "UPDATE_LAYER", layerId: id, patch: { locked } })
          }
          onReorderLayer={(id, direction) =>
            dispatch({ type: "REORDER_LAYER", layerId: id, direction })
          }
          onDuplicateLayer={(id) => dispatch({ type: "DUPLICATE_LAYER", layerId: id })}
          onDeleteLayer={(id) => dispatch({ type: "DELETE_LAYER", layerId: id })}
          onAddImageAsset={(assetId) =>
            dispatch({ type: "ADD_IMAGE_LAYER", assetId, opacity: 1.0 })
          }
          onUploadAsset={handleUploadAsset}
        />

        <EditorCanvas
          doc={state.doc}
          selectedLayerId={state.selectedLayerId}
          authoritativePreviewUrl={previewUrl}
          showAuthoritative={showAuthoritative}
          onToggleAuthoritative={setShowAuthoritative}
          onSelectLayer={(id) => dispatch({ type: "SELECT_LAYER", layerId: id })}
          onBeginInteraction={() => dispatch({ type: "BEGIN_INTERACTION" })}
          onUpdateLayerTransient={(layerId, patch) =>
            dispatch({ type: "UPDATE_LAYER_TRANSIENT", layerId, patch })
          }
          onCommitInteraction={() => dispatch({ type: "COMMIT_INTERACTION" })}
        />

        <Inspector
          doc={state.doc}
          selectedLayer={selectedLayer}
          assets={assets}
          onUpdateLayer={(layerId, patch) => dispatch({ type: "UPDATE_LAYER", layerId, patch })}
          onUpdateCanvas={(patch) => dispatch({ type: "UPDATE_CANVAS", patch })}
          onUpdateAudio={(patch) => dispatch({ type: "UPDATE_AUDIO", patch })}
          onUpdateSilence={(patch) => dispatch({ type: "UPDATE_SILENCE", patch })}
          onUpdateCaptions={(patch) => dispatch({ type: "UPDATE_CAPTIONS", patch })}
          onUploadBackground={(f) => handleUploadAsset("background", f)}
        />
      </div>
    </div>
  );
};

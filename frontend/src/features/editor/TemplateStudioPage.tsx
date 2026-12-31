import React, { useEffect, useReducer, useRef, useState } from "react";
import { RiCameraLine, RiEqualizerLine, RiStackLine } from "@remixicon/react";
import { api } from "@/shared/api";
import { FormSelect } from "@/shared/ui/FormSelect";
import { Button } from "@/shared/ui/base/buttons/button";
import { Input } from "@/shared/ui/base/input/input";
import { Notification } from "@/shared/ui/base/notification/notification";
import { Spinner } from "@/shared/ui/base/spinner/spinner";
import { EditorCanvas } from "./EditorCanvas";
import { EditorToolbar } from "./EditorToolbar";
import { Inspector, type InspectorTabId } from "./Inspector";
import { LayerPanel } from "./LayerPanel";
import {
  clearEditorDraft,
  createDefaultComposition,
  createInitialEditorState,
  editorReducer,
  loadEditorDraft,
  persistSavedEditorDraft,
  rememberEditorSelection,
  saveEditorDraft,
  selectInitialEditorDocument,
} from "./editorState";
import { clamp } from "./geometry";
import { validateImportedComposition } from "./validateComposition";
import { MAX_CAPTION_CUES, validCaptionCue } from "./captionCues";
import { downloadTextFile } from "@/shared/lib/download";
import { localizeError } from "@/shared/lib/errorLocalization";
import type { CompositionDocument, FrameSource, MediaAsset } from "@/shared/types";
import { AlertDialog } from "@/shared/ui/base/modal/modal";

function midpoint(source?: FrameSource) {
  return String(source?.end == null ? source?.start ?? 0 : (source.start + source.end) / 2);
}

interface Props {
  active: boolean;
  dirtyRef: React.MutableRefObject<boolean>;
  sources: FrameSource[];
  sourceId: string;
  compositions: CompositionDocument[];
  assets: MediaAsset[];
  onBackToStudio?: () => void;
  onNotify: (msg: string) => void;
  onRefresh: () => void;
}

export const TemplateStudioPage: React.FC<Props> = ({
  compositions,
  active,
  dirtyRef,
  sources,
  sourceId,
  assets,
  onBackToStudio,
  onNotify,
  onRefresh,
}) => {
  const initialSource = sources.find(s => s.id === sourceId);
  const [state, dispatch] = useReducer(
    editorReducer,
    compositions,
    (initialCompositions) => createInitialEditorState(initialSource
      ? initialCompositions.find(c => c.templateId === initialSource.templateId) ?? createDefaultComposition()
      : selectInitialEditorDocument(initialCompositions)),
  );
  const [panel, setPanel] = useState<"layers" | "properties" | null>(null);
  const [inspectorTab, setInspectorTab] = useState<InspectorTabId>("appearance");
  const [cropMode, setCropMode] = useState(false);
  const [frameAspect, setFrameAspect] = useState(16 / 9);
  const [saving, setSaving] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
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
  const didInitRef = useRef(!!initialSource || compositions.length > 0);
  const pendingDraftRef = useRef<CompositionDocument | null>(null);
  const savingRef = useRef(false);
  const latestDocRef = useRef(state.doc);
  latestDocRef.current = state.doc;

  // Sync saved preferred composition ONCE when async startup finishes.
  useEffect(() => {
    if (!didInitRef.current && compositions.length > 0) {
      didInitRef.current = true;
      if (!state.dirty) {
        dispatch({ type: "LOAD_DOC", doc: selectInitialEditorDocument(compositions) });
      }
    }
  }, [compositions, state.dirty]);

  // Offer unsaved drafts for both saved compositions and new, unsaved compositions.
  useEffect(() => {
    if (state.dirty) {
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
  }, [state.doc.templateId, state.doc.revisionId, state.dirty]);

  // Coalesce continuous drag/slider changes into one storage write.
  useEffect(() => {
    pendingDraftRef.current = state.dirty ? state.doc : null;
    if (!state.dirty) return;
    const timer = window.setTimeout(() => {
      saveEditorDraft(state.doc);
      if (pendingDraftRef.current === state.doc) pendingDraftRef.current = null;
    }, 350);
    return () => window.clearTimeout(timer);
  }, [state.doc, state.dirty]);

  // Flush pending drafts before tab switches, page refreshes or unmount.
  useEffect(() => {
    const flush = () => {
      if (pendingDraftRef.current) saveEditorDraft(pendingDraftRef.current);
      pendingDraftRef.current = null;
    };
    window.addEventListener("beforeunload", flush);
    return () => {
      window.removeEventListener("beforeunload", flush);
      flush();
      previewAbortRef.current?.abort();
      if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current);
    };
  }, []);

  useEffect(() => { dirtyRef.current = state.dirty; }, [dirtyRef, state.dirty]);

  // Keyboard shortcuts (Ctrl+Z, Ctrl+Y, Ctrl+S — using e.code so they work on Arabic keyboard layouts too!)
  useEffect(() => {
    if (!active || restorableDraft) return;
    function onKeyDown(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.code === "KeyS") {
        e.preventDefault();
        void handleSave();
        return;
      }

      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT"
        || tag === "BUTTON" || (e.target as HTMLElement | null)?.isContentEditable) return;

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
  }, [active, restorableDraft, state.doc, state.selectedLayerId]);

  const selectedLayer =
    state.doc.layers.find((l) => l.id === state.selectedLayerId) ?? null;

  function invalidatePreview() {
    previewAbortRef.current?.abort();
    previewAbortRef.current = null;
    if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current);
    previewUrlRef.current = null;
    setPreviewUrl(null);
    setPreviewLoading(false);
    setShowAuthoritative(false);
  }

  async function handleSave() {
    if (savingRef.current) return;
    if (!state.doc.name.trim()) {
      setError("اكتب اسم للتمبلت الأول.");
      return;
    }
    const captionCues = state.doc.captions?.cues ?? [];
    if (captionCues.length > MAX_CAPTION_CUES || captionCues.some((cue) => !validCaptionCue(cue))) {
      setError("راجع مقاطع الترجمة: كل مقطع لازم يحتوي على نص وتوقيت صحيح قبل حفظ القالب.");
      return;
    }
    const submittedDoc = state.doc;
    savingRef.current = true;
    setSaving(true);
    setError(null);
    setInfo(null);
    try {
      const saved = await api.saveComposition(submittedDoc);
      const hasNewerEdits = latestDocRef.current !== submittedDoc;
      pendingDraftRef.current = persistSavedEditorDraft(submittedDoc, latestDocRef.current, saved);
      rememberEditorSelection(saved.templateId);
      setRestorableDraft(null);
      dispatch({ type: "MARK_SAVED", doc: saved, sourceDoc: submittedDoc });
      setInfo(hasNewerEdits
        ? "اتحفظت نسخة، ولسه فيه تعديلات أحدث محتاجة حفظ."
        : `تم حفظ النسخة بنجاح (${saved.revisionId.slice(0, 8)}).`);
      onNotify(`تم حفظ القالب "${saved.name}" بنجاح!`);
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "فشل حفظ القالب").friendly);
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }

  async function handleDelete() {
    if (savingRef.current) return;
    if (!state.doc.templateId) return;
    savingRef.current = true;
    setSaving(true);
    setError(null);
    try {
      await api.deleteComposition(state.doc.templateId);
      clearEditorDraft(state.doc.templateId);
      invalidatePreview();
      onNotify("تم حذف القالب.");
      const remaining = compositions.filter((c) => c.templateId !== state.doc.templateId);
      rememberEditorSelection(remaining[0]?.templateId ?? "");
      dispatch({
        type: "LOAD_DOC",
        doc: remaining[0] ?? createDefaultComposition("قالب جديد"),
      });
      onRefresh();
    } catch (err) {
      setError(localizeError(err instanceof Error ? err.message : "فشل حذف القالب").friendly);
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }

  const [picked, setPicked] = useState(initialSource?.id ?? sources[0]?.id ?? "");
  const selectedSource = sources.find(s => s.id === picked);
  const [manualUrl, setManualUrl] = useState("");
  const sourceUrl = picked ? selectedSource?.url ?? "" : manualUrl.trim();
  const [time, setTime] = useState(() => midpoint(selectedSource));
  const second = Number(time);
  const validTime = time.trim() !== "" && Number.isFinite(second) &&
    second >= (selectedSource?.start ?? 0) && second < (selectedSource?.end ?? Infinity);
  const [frame, setFrame] = useState<string | null>(null);
  const [capturing, setCapturing] = useState(false);
  const frameRequest = useRef<AbortController | null>(null);

  useEffect(() => () => {
    if (frame) URL.revokeObjectURL(frame);
  }, [frame]);
  useEffect(() => () => frameRequest.current?.abort(), []);
  useEffect(() => { invalidatePreview(); }, [state.doc]);

  function resetFrame() {
    frameRequest.current?.abort();
    frameRequest.current = null;
    setCapturing(false);
    setFrame(null);
    setError(null);
    invalidatePreview();
  }

  useEffect(() => {
    resetFrame();
    if (picked && !selectedSource) {
      setPicked("");
      setManualUrl("");
      setTime("0");
      setError("المقطع السابق اتشال أو توقيته اتغيّر. اختار مصدر المعاينة من جديد.");
    }
  }, [picked, selectedSource?.url, selectedSource?.start, selectedSource?.end]);

  async function requestStill(raw: boolean) {
    if (sourceUrl && !validTime) {
      setError("اختار وقت داخل المقطع");
      return;
    }
    const ref = raw ? frameRequest : previewAbortRef;
    const loading = raw ? setCapturing : setPreviewLoading;
    ref.current?.abort();
    const ctrl = new AbortController();
    ref.current = ctrl;
    loading(true);
    setError(null);
    try {
      const url = await api.previewComposition(state.doc, sourceUrl || undefined, second, ctrl.signal, raw);
      if (ctrl.signal.aborted || ref.current !== ctrl) {
        URL.revokeObjectURL(url);
        return;
      }
      if (raw) {
        setFrame(url);
        setShowAuthoritative(false);
      } else {
        if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current);
        previewUrlRef.current = url;
        setPreviewUrl(url);
        setShowAuthoritative(true);
      }
    } catch (err) {
      if (!ctrl.signal.aborted) {
        const raw = err instanceof Error ? err.message : "";
        const loc = raw ? localizeError(raw) : null;
        const isGeneric = !loc || loc.friendly.startsWith("حصلت مشكلة أثناء المعالجة");
        setError(
          isGeneric
            ? "تعذر تحميل اللقطة. راجع رابط الفيديو والتوقيت وحاول تاني."
            : `تعذر تحميل اللقطة: ${loc.friendly}`,
        );
      }
    } finally {
      if (ref.current === ctrl) loading(false);
    }
  }

  async function handleUploadAsset(kind: "logo" | "background" | "video", file: File) {
    setUploading(true);
    setError(null);
    try {
      const asset = await api.uploadAsset(kind, file);
      if (kind === "background") {
        dispatch({ type: "UPDATE_CANVAS", patch: { background: { kind: "image", assetId: asset.id } } });
      } else if (kind === "video") {
        dispatch({ type: "UPDATE_CANVAS", patch: { background: { kind: "video", assetId: asset.id } } });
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
    downloadTextFile(
      `${state.doc.name || "template"}.clipflow.json`,
      JSON.stringify(state.doc, null, 2),
      "application/json",
    );
  }

  function canReplaceNewDraft() {
    if (state.doc.templateId && state.dirty) saveEditorDraft(state.doc);
    const unsaved = (!state.doc.templateId && state.dirty) || loadEditorDraft("");
    if (!unsaved) return true;
    if (!window.confirm("هتفقد مسودة القالب الجديد. لو محتاجها ارجع واحفظها الأول. نكمل؟")) return false;
    pendingDraftRef.current = null;
    clearEditorDraft("new");
    setRestorableDraft(null);
    return true;
  }

  async function handleImportJson(file: File) {
    if (savingRef.current) return;
    try {
      const parsed = validateImportedComposition(JSON.parse(await file.text()));
      if (!canReplaceNewDraft()) return;
      invalidatePreview();
      rememberEditorSelection("");
      dispatch({ type: "LOAD_DOC", doc: { ...parsed, templateId: "", revisionId: "" }, dirty: true });
      setInfo("تم استيراد القالب. اضغط «حفظ النسخة» لحفظه.");
    } catch (err) {
      setError(err instanceof Error ? err.message : "فشل قراءة ملف JSON");
    }
  }

  // Resolve the previous draft before any edit can overwrite its storage key.
  if (restorableDraft) {
    return (
      <Notification
        status="information"
        title="توجد مسودة محفوظة تلقائياً لهذا القالب. هل تريد استعادتها؟"
        dismissible={false}
        actions={[
          {
            label: "استعادة",
            variant: "primary",
            onClick: () => {
              dispatch({ type: "LOAD_DOC", doc: restorableDraft, dirty: true });
              setRestorableDraft(null);
            },
          },
          {
            label: "تجاهل",
            variant: "secondary",
            onClick: () => {
              clearEditorDraft(state.doc.templateId || "new");
              setRestorableDraft(null);
            },
          },
        ]}
      />
    );
  }

  return (
    <div className="flex flex-col gap-3">
      <EditorToolbar
        compositions={compositions}
        doc={state.doc}
        dirty={state.dirty}
        canUndo={state.past.length > 0}
        canRedo={state.future.length > 0}
        saving={saving}
        previewLoading={previewLoading}
        hasSource={!!sourceUrl}
        blockPreview={capturing || (!!sourceUrl && !validTime)}
        nameInputRef={nameInputRef}
        onBackToStudio={onBackToStudio}
        onSelectComposition={(tid) => {
          if (savingRef.current) return;
          const found = compositions.find((c) => c.templateId === tid);
          if (found) {
            if (state.dirty && !window.confirm("في تعديلات مش محفوظة. نحتفظ بمسودة ونفتح القالب التاني؟")) return;
            if (pendingDraftRef.current) saveEditorDraft(pendingDraftRef.current);
            didInitRef.current = true;
            rememberEditorSelection(tid);
            invalidatePreview();
            setError(null);
            setInfo(null);
            dispatch({ type: "LOAD_DOC", doc: found });
          }
        }}
        onNewComposition={() => {
          if (savingRef.current) return;
          if (!canReplaceNewDraft()) return;
          if (pendingDraftRef.current) saveEditorDraft(pendingDraftRef.current);
          didInitRef.current = true;
          rememberEditorSelection("");
          invalidatePreview();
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
          if (savingRef.current || !canReplaceNewDraft()) return;
          if (pendingDraftRef.current) saveEditorDraft(pendingDraftRef.current);
          didInitRef.current = true;
          rememberEditorSelection("");
          invalidatePreview();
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
        onDeleteComposition={() => setConfirmingDelete(true)}
        onChangeName={(name) => dispatch({ type: "SET_NAME", name })}
        onBeginInteraction={() => dispatch({ type: "BEGIN_INTERACTION" })}
        onCommitInteraction={() => dispatch({ type: "COMMIT_INTERACTION" })}
        onSelectAspect={(width, height) => dispatch({ type: "UPDATE_CANVAS", patch: { width, height } })}
        onUndo={() => dispatch({ type: "UNDO" })}
        onRedo={() => dispatch({ type: "REDO" })}
        onAuthoritativePreview={() => requestStill(false)}
        onSave={handleSave}
        onExportJson={handleExportJson}
        onImportJson={handleImportJson}
      />

      <details className="rounded-2xl border border-border-button-default bg-background-primary-default px-3 py-2">
        <summary className="cursor-pointer text-body-medium text-text-secondary">معاينة على فيديو حقيقي</summary>
        <div
        className="mt-2 flex flex-wrap items-end gap-2.5"
      >
        <div className="min-w-[180px] flex-1">
          <FormSelect
            label="مصدر المعاينة"
            size="sm"
            value={picked}
            onChange={(val) => {
              resetFrame();
              setPicked(val);
              setTime(midpoint(sources.find((s) => s.id === val)));
            }}
            options={[
              ...sources.map((s) => ({
                value: s.id,
                label: `${s.title} · ${s.start} – ${s.end ?? "النهاية"} ث`,
              })),
              { value: "", label: "رابط يوتيوب آخر" },
            ]}
          />
        </div>
        {!picked && (
          <div className="min-w-[200px] flex-1">
            <Input
              aria-label="رابط فيديو المعاينة"
              dir="ltr"
              type="url"
              size="small"
              value={manualUrl}
              placeholder="https://youtube.com/…"
              onChange={(val) => {
                resetFrame();
                setManualUrl(val);
              }}
            />
          </div>
        )}
        <div className="w-32 shrink-0">
          <Input
            label="وقت اللقطة بالثواني"
            type="number"
            dir="ltr"
            size="small"
            value={time}
            onChange={(val) => {
              resetFrame();
              setTime(val);
            }}
            inputClassName="font-mono tabular-nums"
          />
        </div>
        <Button
          type="button"
          variant="primary"
          size="small"
          disabled={!validTime || !sourceUrl || capturing || previewLoading}
          leadingIcon={capturing ? undefined : RiCameraLine}
          onClick={() => requestStill(true)}
        >
          {capturing && <Spinner size="xs" />}
          {capturing ? "جاري تحميل اللقطة…" : "معاينة لقطة من الفيديو"}
        </Button>
        <p role="status" className="w-full text-caption-1-regular text-text-secondary">
          {!validTime
            ? "اختر وقتاً داخل المقطع وقبل نهايته"
            : !sourceUrl
              ? "المعاينة تجريبية · اللقطة الحقيقية متاحة لفيديوهات يوتيوب فقط"
              : showAuthoritative
                ? "النتيجة النهائية للقالب عند التوقيت المختار"
                : frame
                  ? "لقطة حقيقية · عدّل الطبقات ثم عاين النتيجة النهائية للتأكد من القص"
                  : "حمّل لقطة لمعاينة الفيديو الحقيقي بدلاً من الصورة التجريبية"}
        </p>
        </div>
      </details>
      {error && (
        <Notification
          status="error"
          title={error}
          dismissible
          onDismiss={() => setError(null)}
        />
      )}
      {info && (
        <Notification
          status="success"
          title={info}
          dismissible
          onDismiss={() => setInfo(null)}
        />
      )}

      {/* 3-pane studio layout: Layers | Interactive Stage | Inspector */}
      <div className="flex gap-2 min-[1060px]:hidden">
        {(["layers", "properties"] as const).map((key) => {
          const isOpen = panel === key;
          const Icon = key === "layers" ? RiStackLine : RiEqualizerLine;
          return (
            <button
              key={key}
              type="button"
              aria-expanded={isOpen}
              onClick={() => setPanel(isOpen ? null : key)}
              className="flex flex-1 cursor-pointer items-center justify-center gap-2 rounded-xl border border-border-button-default bg-background-primary-default px-3 py-2 text-body-2-semibold text-text-primary transition-colors hover:bg-background-primary-hover aria-expanded:border-accent-500 aria-expanded:bg-accent-600 aria-expanded:text-white"
            >
              <Icon className="size-4" aria-hidden />
              {key === "layers" ? "الطبقات واللوجو" : "خصائص العنصر"}
            </button>
          );
        })}
      </div>
      <div
        data-panel={panel}
        className="studio-grid grid grid-cols-1 items-start gap-3 min-[1060px]:grid-cols-[216px_minmax(0,1fr)_300px]"
      >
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
          frameUrl={frame}
          authoritativePreviewUrl={previewUrl}
          showAuthoritative={showAuthoritative}
          onToggleAuthoritative={(show) => {
            if (show) setCropMode(false);
            setShowAuthoritative(show);
          }}
          onSelectLayer={(id) => {
            const nextLayer = state.doc.layers.find((l) => l.id === id);
            if (!nextLayer || nextLayer.kind !== "sourceVideo") setCropMode(false);
            dispatch({ type: "SELECT_LAYER", layerId: id });
          }}
          onBeginInteraction={() => dispatch({ type: "BEGIN_INTERACTION" })}
          onUpdateLayerTransient={(layerId, patch) =>
            dispatch({ type: "UPDATE_LAYER_TRANSIENT", layerId, patch })
          }
          onCommitInteraction={() => dispatch({ type: "COMMIT_INTERACTION" })}
          cropMode={cropMode}
          onChangeCropMode={(next) => {
            if (next) setInspectorTab("crop");
            setCropMode(next);
          }}
          onFrameAspectChange={setFrameAspect}
        />

        <Inspector
          doc={state.doc}
          selectedLayer={selectedLayer}
          assets={assets}
          activeTab={inspectorTab}
          onTabChange={(next) => {
            setInspectorTab(next);
            if (next === "crop" && selectedLayer?.kind === "sourceVideo" && !selectedLayer.locked && !showAuthoritative) {
              setCropMode(true);
            } else {
              setCropMode(false);
            }
          }}
          frameAspect={frameAspect}
          cropMode={cropMode}
          onToggleCropMode={(next) => {
            if (next) setShowAuthoritative(false);
            setCropMode(next);
          }}
          onUpdateLayer={(layerId, patch) => dispatch({ type: "UPDATE_LAYER", layerId, patch })}
          onUpdateCanvas={(patch) => dispatch({ type: "UPDATE_CANVAS", patch })}
          onUpdateAudio={(patch) => dispatch({ type: "UPDATE_AUDIO", patch })}
          onUpdateSilence={(patch) => dispatch({ type: "UPDATE_SILENCE", patch })}
          onUpdateCaptions={(patch) => dispatch({ type: "UPDATE_CAPTIONS", patch })}
          onBeginInteraction={() => dispatch({ type: "BEGIN_INTERACTION" })}
          onCommitInteraction={() => dispatch({ type: "COMMIT_INTERACTION" })}
          onUploadBackground={(f) => handleUploadAsset("background", f)}
          onUploadVideoBackground={(f) => handleUploadAsset("video", f)}
        />
      </div>
      <AlertDialog
        isOpen={confirmingDelete}
        onOpenChange={setConfirmingDelete}
        title="حذف القالب؟"
        description={`هيتحذف القالب «${state.doc.name}» نهائياً.`}
        confirmLabel="احذف"
        cancelLabel="إلغاء"
        onConfirm={() => void handleDelete()}
      />
    </div>
  );
};

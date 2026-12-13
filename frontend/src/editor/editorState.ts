import type {
  AudioPolicy,
  CanvasSpec,
  CaptionStyle,
  CompositionDocument,
  ImageLayer,
  LayerSpec,
  SilenceConfig,
  SourceVideoLayer,
} from "../types";
import { clamp, clampCrop } from "./geometry";
import { validateImportedComposition } from "./validateComposition";

const MAX_HISTORY = 60;
const DRAFT_KEY_PREFIX = "clipflow_editor_draft_v2_";
const LAST_SELECTION_KEY = "clipflow_editor_last_selected_v2";

export function createDefaultComposition(name = "قالب جديد"): CompositionDocument {
  const sourceLayer: SourceVideoLayer = {
    kind: "sourceVideo",
    id: "source-video",
    visible: true,
    locked: false,
    crop: { left: 0, top: 0, right: 0, bottom: 0 },
    transform: {
      x: 0.5,
      y: 0.5,
      width: 0.88,
      height: 0.88,
      anchorX: 0.5,
      anchorY: 0.5,
      rotationDeg: 0,
      flipH: false,
      flipV: false,
      fit: "contain",
    },
    opacity: 1,
    cornerRadius: 0.028,
    border: null,
  };
  return {
    schemaVersion: 2,
    templateId: "",
    revisionId: "",
    name,
    canvas: {
      width: 1920,
      height: 1080,
      fpsMode: "source",
      fixedFps: null,
      background: { kind: "solid", color: "#101018" },
    },
    layers: [sourceLayer],
    audioPolicy: { normalize: true, gainDb: 0, mute: false },
    silence: {
      enabled: true,
      thresholdDb: -32,
      marginBefore: 0.15,
      marginAfter: 0.15,
      minCut: 0.25,
      minClip: 0.2,
    },
    exportPolicy: {
      codec: "h264",
      resolutionMode: "canvas",
      allowUpscale: false,
      qualityMode: "balanced",
    },
    captions: {
      enabled: false,
      fontSize: 46,
      textColor: "#FFFFFF",
      bgColor: "#0F1018",
      bgOpacity: 0.72,
      positionY: 0.84,
      maxCharsPerLine: 34,
      rtl: true,
      sampleText: "معاينة شكل الترجمة",
      cues: [],
    },
    createdAt: "",
  };
}

export interface EditorState {
  doc: CompositionDocument;
  past: CompositionDocument[];
  future: CompositionDocument[];
  selectedLayerId: string | null;
  dirty: boolean;
  /** Snapshot captured at BEGIN_INTERACTION so a whole drag commits as 1 undo step. */
  interactionBase: CompositionDocument | null;
}

export type EditorAction =
  | { type: "LOAD_DOC"; doc: CompositionDocument; dirty?: boolean }
  | { type: "MARK_SAVED"; doc: CompositionDocument; sourceDoc?: CompositionDocument }
  | { type: "SELECT_LAYER"; layerId: string | null }
  | { type: "SET_NAME"; name: string }
  | { type: "UPDATE_CANVAS"; patch: Partial<CanvasSpec> }
  | { type: "UPDATE_AUDIO"; patch: Partial<AudioPolicy> }
  | { type: "UPDATE_SILENCE"; patch: Partial<SilenceConfig> }
  | { type: "UPDATE_CAPTIONS"; patch: Partial<CaptionStyle> }
  | { type: "BEGIN_INTERACTION" }
  | { type: "UPDATE_LAYER_TRANSIENT"; layerId: string; patch: Partial<LayerSpec> }
  | { type: "COMMIT_INTERACTION" }
  | { type: "UPDATE_LAYER"; layerId: string; patch: Partial<LayerSpec> }
  | { type: "ADD_IMAGE_LAYER"; assetId: string; opacity?: number }
  | { type: "DUPLICATE_LAYER"; layerId: string }
  | { type: "DELETE_LAYER"; layerId: string }
  | { type: "REORDER_LAYER"; layerId: string; direction: "up" | "down" }
  | { type: "UNDO" }
  | { type: "REDO" };

export function createInitialEditorState(doc: CompositionDocument): EditorState {
  return {
    doc,
    past: [],
    future: [],
    selectedLayerId: doc.layers[0]?.id ?? null,
    dirty: false,
    interactionBase: null,
  };
}

function pushHistory(past: CompositionDocument[], snapshot: CompositionDocument): CompositionDocument[] {
  const next = [...past, snapshot];
  return next.length > MAX_HISTORY ? next.slice(next.length - MAX_HISTORY) : next;
}

function recordEdit(state: EditorState, doc: CompositionDocument): EditorState {
  if (state.doc === doc) return state;
  return {
    ...state,
    doc,
    past: state.interactionBase ? state.past : pushHistory(state.past, state.doc),
    future: [],
    dirty: true,
  };
}

function applyLayerPatch(doc: CompositionDocument, layerId: string, patch: Partial<LayerSpec>): CompositionDocument {
  let changed = false;
  const layers = doc.layers.map((layer) => {
    if (layer.id !== layerId) return layer;
    // Allow toggling `locked` or `visible` even when locked; block transform/crop/opacity edits while locked.
    const isUnlockOrVisOnly =
      Object.keys(patch).every((k) => k === "locked" || k === "visible");
    if (layer.locked && !isUnlockOrVisOnly) {
      return layer;
    }
    changed = true;
    const merged = { ...layer, ...patch } as LayerSpec;
    merged.opacity = clamp(merged.opacity, 0, 1);
    if (merged.kind === "sourceVideo") {
      merged.crop = clampCrop(merged.crop);
      merged.cornerRadius = clamp(merged.cornerRadius, 0, 0.5);
    }
    return merged;
  });
  return changed ? { ...doc, layers } : doc;
}

export function editorReducer(state: EditorState, action: EditorAction): EditorState {
  switch (action.type) {
    case "LOAD_DOC":
      return {
        doc: action.doc,
        past: [],
        future: [],
        selectedLayerId: action.doc.layers[0]?.id ?? null,
        dirty: action.dirty ?? false,
        interactionBase: null,
      };

    case "MARK_SAVED": {
      if (action.sourceDoc && state.doc !== action.sourceDoc) {
        // The user kept editing while the server saved an older revision.
        if (state.doc.templateId !== action.sourceDoc.templateId) return state;
        const adoptRevision = (doc: CompositionDocument): CompositionDocument =>
          doc.templateId === action.sourceDoc!.templateId
            ? {
                ...doc,
                templateId: action.doc.templateId,
                revisionId: action.doc.revisionId,
                createdAt: action.doc.createdAt,
              }
            : doc;
        return {
          ...state,
          doc: adoptRevision(state.doc),
          past: state.past.map(adoptRevision),
          future: state.future.map(adoptRevision),
          interactionBase: state.interactionBase ? adoptRevision(state.interactionBase) : null,
          dirty: true,
        };
      }
      return {
        ...state,
        doc: action.doc,
        dirty: false,
        interactionBase: null,
      };
    }

    case "SELECT_LAYER":
      return { ...state, selectedLayerId: action.layerId };

    case "SET_NAME":
      return state.doc.name === action.name
        ? state : recordEdit(state, { ...state.doc, name: action.name });

    case "UPDATE_CANVAS":
      return recordEdit(state, { ...state.doc, canvas: { ...state.doc.canvas, ...action.patch } });

    case "UPDATE_AUDIO":
      return recordEdit(state, { ...state.doc, audioPolicy: { ...state.doc.audioPolicy, ...action.patch } });

    case "UPDATE_SILENCE":
      return recordEdit(state, { ...state.doc, silence: { ...state.doc.silence, ...action.patch } });

    case "UPDATE_CAPTIONS": {
      const current: CaptionStyle = state.doc.captions ?? {
        enabled: false,
        fontSize: 46,
        textColor: "#FFFFFF",
        bgColor: "#0F1018",
        bgOpacity: 0.72,
        positionY: 0.84,
        maxCharsPerLine: 34,
        rtl: true,
        sampleText: "معاينة شكل الترجمة",
        cues: [],
      };
      return recordEdit(state, { ...state.doc, captions: { ...current, ...action.patch } });
    }

    case "BEGIN_INTERACTION":
      return { ...state, interactionBase: state.interactionBase ?? state.doc };

    case "UPDATE_LAYER_TRANSIENT": {
      const nextDoc = applyLayerPatch(state.doc, action.layerId, action.patch);
      if (nextDoc === state.doc) return state;
      return { ...state, doc: nextDoc, dirty: true };
    }

    case "COMMIT_INTERACTION": {
      if (!state.interactionBase || state.interactionBase === state.doc) {
        return { ...state, interactionBase: null };
      }
      return {
        ...state,
        past: pushHistory(state.past, state.interactionBase),
        future: [],
        interactionBase: null,
        dirty: true,
      };
    }

    case "UPDATE_LAYER": {
      const nextDoc = applyLayerPatch(state.doc, action.layerId, action.patch);
      return recordEdit(state, nextDoc);
    }

    case "ADD_IMAGE_LAYER": {
      const id = `logo-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
      const corners = [
        { x: 0.86, y: 0.14 },
        { x: 0.14, y: 0.14 },
        { x: 0.86, y: 0.86 },
        { x: 0.14, y: 0.86 },
      ];
      const existingLogos = state.doc.layers.filter((l) => l.kind === "image").length;
      const pos = corners[existingLogos % corners.length];
      const newLayer: ImageLayer = {
        kind: "image",
        id,
        assetId: action.assetId,
        visible: true,
        locked: false,
        transform: {
          x: pos.x,
          y: pos.y,
          width: 0.14,
          height: null,
          anchorX: 0.5,
          anchorY: 0.5,
          rotationDeg: 0,
          flipH: false,
          flipV: false,
          fit: "contain",
        },
        opacity: clamp(action.opacity ?? 1.0, 0, 1),
      };
      return {
        ...state,
        doc: { ...state.doc, layers: [...state.doc.layers, newLayer] },
        past: pushHistory(state.past, state.doc),
        future: [],
        selectedLayerId: id,
        dirty: true,
      };
    }

    case "DUPLICATE_LAYER": {
      const target = state.doc.layers.find((l) => l.id === action.layerId);
      if (!target || target.kind !== "image") return state;
      const id = `logo-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
      const copy: ImageLayer = {
        ...target,
        id,
        locked: false,
        transform: {
          ...target.transform,
          x: clamp(target.transform.x + 0.03, 0, 1),
          y: clamp(target.transform.y + 0.03, 0, 1),
        },
      };
      return {
        ...state,
        doc: { ...state.doc, layers: [...state.doc.layers, copy] },
        past: pushHistory(state.past, state.doc),
        future: [],
        selectedLayerId: id,
        dirty: true,
      };
    }

    case "DELETE_LAYER": {
      const target = state.doc.layers.find((l) => l.id === action.layerId);
      if (!target || target.kind === "sourceVideo") return state;
      const layers = state.doc.layers.filter((l) => l.id !== action.layerId);
      return {
        ...state,
        doc: { ...state.doc, layers },
        past: pushHistory(state.past, state.doc),
        future: [],
        selectedLayerId: state.selectedLayerId === action.layerId ? layers[0]?.id ?? null : state.selectedLayerId,
        dirty: true,
      };
    }

    case "REORDER_LAYER": {
      const idx = state.doc.layers.findIndex((l) => l.id === action.layerId);
      if (idx < 0) return state;
      const nextIdx = action.direction === "up" ? idx + 1 : idx - 1;
      if (nextIdx < 0 || nextIdx >= state.doc.layers.length) return state;
      const layers = [...state.doc.layers];
      const [item] = layers.splice(idx, 1);
      layers.splice(nextIdx, 0, item);
      return {
        ...state,
        doc: { ...state.doc, layers },
        past: pushHistory(state.past, state.doc),
        future: [],
        dirty: true,
      };
    }

    case "UNDO": {
      if (state.past.length === 0) return state;
      const prev = state.past[state.past.length - 1];
      return {
        ...state,
        doc: prev,
        past: state.past.slice(0, -1),
        future: [state.doc, ...state.future].slice(0, MAX_HISTORY),
        dirty: true,
        interactionBase: null,
      };
    }

    case "REDO": {
      if (state.future.length === 0) return state;
      const next = state.future[0];
      return {
        ...state,
        doc: next,
        past: pushHistory(state.past, state.doc),
        future: state.future.slice(1),
        dirty: true,
        interactionBase: null,
      };
    }
  }
}

export function saveEditorDraft(doc: CompositionDocument): void {
  try {
    const key = DRAFT_KEY_PREFIX + (doc.templateId || "new");
    localStorage.setItem(key, JSON.stringify(doc));
  } catch {
    // ignore quota errors
  }
}

/** Persist unsaved edits after an async save without deleting the replacement draft. */
export function persistSavedEditorDraft(
  submittedDoc: CompositionDocument,
  currentDoc: CompositionDocument,
  savedDoc: CompositionDocument,
): CompositionDocument | null {
  if (submittedDoc.templateId !== currentDoc.templateId) return null;
  if (submittedDoc !== currentDoc) {
    const nextDraft: CompositionDocument = {
      ...currentDoc,
      templateId: savedDoc.templateId,
      revisionId: savedDoc.revisionId,
      createdAt: savedDoc.createdAt,
    };
    saveEditorDraft(nextDraft);
    if (submittedDoc.templateId !== savedDoc.templateId) {
      clearEditorDraft(submittedDoc.templateId || "new");
    }
    return nextDraft;
  }
  clearEditorDraft(submittedDoc.templateId || "new");
  clearEditorDraft(savedDoc.templateId);
  return null;
}

export function loadEditorDraft(templateId: string): CompositionDocument | null {
  try {
    const raw = localStorage.getItem(DRAFT_KEY_PREFIX + (templateId || "new"));
    if (!raw) return null;
    const parsed = validateImportedComposition(JSON.parse(raw));
    if ((parsed.templateId || "") !== (templateId === "new" ? "" : templateId)) return null;
    return parsed;
  } catch {
    return null;
  }
}

export function rememberEditorSelection(templateId: string): void {
  try {
    localStorage.setItem(LAST_SELECTION_KEY, templateId || "new");
  } catch {
    // A blocked storage API must never prevent editing.
  }
}

/** null means no remembered selection; "" is an explicitly selected new template. */
export function getLastEditorSelection(): string | null {
  try {
    const saved = localStorage.getItem(LAST_SELECTION_KEY);
    return saved === null ? null : saved === "new" ? "" : saved;
  } catch {
    return null;
  }
}

export function selectInitialEditorDocument(compositions: CompositionDocument[]): CompositionDocument {
  const preferred = getLastEditorSelection();
  if (preferred === "") return createDefaultComposition("قالب جديد");
  return compositions.find((doc) => doc.templateId === preferred)
    ?? compositions[0] ?? createDefaultComposition("قالب قناتي");
}

export function clearEditorDraft(templateId: string): void {
  try {
    localStorage.removeItem(DRAFT_KEY_PREFIX + (templateId || "new"));
  } catch {
    // ignore
  }
}

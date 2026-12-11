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

const MAX_HISTORY = 60;
const DRAFT_KEY_PREFIX = "clipflow_editor_draft_v2_";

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
      sampleText: "معاينة الترجمة العربية التلقائية",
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
  | { type: "MARK_SAVED"; doc: CompositionDocument }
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

    case "MARK_SAVED":
      return {
        ...state,
        doc: action.doc,
        dirty: false,
        interactionBase: null,
      };

    case "SELECT_LAYER":
      return { ...state, selectedLayerId: action.layerId };

    case "SET_NAME":
      return {
        ...state,
        doc: { ...state.doc, name: action.name },
        past: pushHistory(state.past, state.doc),
        future: [],
        dirty: true,
      };

    case "UPDATE_CANVAS":
      return {
        ...state,
        doc: { ...state.doc, canvas: { ...state.doc.canvas, ...action.patch } },
        past: pushHistory(state.past, state.doc),
        future: [],
        dirty: true,
      };

    case "UPDATE_AUDIO":
      return {
        ...state,
        doc: { ...state.doc, audioPolicy: { ...state.doc.audioPolicy, ...action.patch } },
        past: pushHistory(state.past, state.doc),
        future: [],
        dirty: true,
      };

    case "UPDATE_SILENCE":
      return {
        ...state,
        doc: { ...state.doc, silence: { ...state.doc.silence, ...action.patch } },
        past: pushHistory(state.past, state.doc),
        future: [],
        dirty: true,
      };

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
        sampleText: "معاينة الترجمة العربية التلقائية",
      };
      return {
        ...state,
        doc: { ...state.doc, captions: { ...current, ...action.patch } },
        past: pushHistory(state.past, state.doc),
        future: [],
        dirty: true,
      };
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
      if (nextDoc === state.doc) return state;
      return {
        ...state,
        doc: nextDoc,
        past: pushHistory(state.past, state.doc),
        future: [],
        dirty: true,
      };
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

export function loadEditorDraft(templateId: string): CompositionDocument | null {
  try {
    const raw = localStorage.getItem(DRAFT_KEY_PREFIX + (templateId || "new"));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as CompositionDocument;
    if (parsed?.schemaVersion === 2 && Array.isArray(parsed.layers)) return parsed;
    return null;
  } catch {
    return null;
  }
}

export function clearEditorDraft(templateId: string): void {
  try {
    localStorage.removeItem(DRAFT_KEY_PREFIX + (templateId || "new"));
  } catch {
    // ignore
  }
}

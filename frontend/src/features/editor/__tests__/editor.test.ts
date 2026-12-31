import { describe, expect, test } from "bun:test";
import {
  canvasToViewport,
  clampCrop,
  computeAspectCrop,
  computeSourceVideoLayout,
  getContainedImageRect,
  getCroppedAspect,
  layerRectInCanvas,
  mapLocalPointToImageUv,
  opacityToPct,
  pctToOpacity,
  pointInRotatedRect,
  snapToGuides,
  viewportDeltaToNormalized,
} from "@/features/editor/geometry";
import {
  createDefaultComposition,
  createInitialEditorState,
  editorReducer,
} from "@/features/editor/editorState";

describe("editor geometry", () => {
  test("maps canvas coordinates to viewport and back at arbitrary zoom", () => {
    const rect = canvasToViewport(
      { x: 0.5, y: 0.5, width: 0.5, height: 0.5, anchorX: 0.5, anchorY: 0.5 },
      1920,
      1080,
      960,
      540,
    );
    expect(rect.left).toBeCloseTo(240, 3);
    expect(rect.top).toBeCloseTo(135, 3);
    expect(rect.width).toBeCloseTo(480, 3);
    expect(rect.height).toBeCloseTo(270, 3);

    const delta = viewportDeltaToNormalized(96, -54, 960, 540);
    expect(delta.dx).toBeCloseTo(0.1, 4);
    expect(delta.dy).toBeCloseTo(-0.1, 4);
  });

  test("preserves top-left anchor (0,0) vs center anchor (0.5,0.5)", () => {
    const topLeft = layerRectInCanvas(
      { x: 0.05, y: 0.1, width: 0.2, height: 0.15, anchorX: 0, anchorY: 0 },
      1000,
      1000,
    );
    expect(topLeft.left).toBeCloseTo(50, 3);
    expect(topLeft.top).toBeCloseTo(100, 3);
  });

  test("clamps crop so left+right <= 0.95 and top+bottom <= 0.95", () => {
    const c = clampCrop({ left: 0.6, top: -0.2, right: 0.6, bottom: 0.99 });
    expect(c.left + c.right).toBeLessThanOrEqual(0.9501);
    expect(c.top).toBe(0);
    expect(c.top + c.bottom).toBeLessThanOrEqual(0.9501);
  });

  test("snaps near center and safe-area guides within threshold", () => {
    const snapped = snapToGuides(0.506, 0.494, 0.015);
    expect(snapped.x).toBe(0.5);
    expect(snapped.y).toBe(0.5);
    expect(snapped.guidesX).toContain(0.5);
    expect(snapped.guidesY).toContain(0.5);

    const unsnapped = snapToGuides(0.32, 0.77, 0.015);
    expect(unsnapped.x).toBeCloseTo(0.32, 4);
    expect(unsnapped.guidesX.length).toBe(0);
  });

  test("converts exact 0-100% opacity without clamping 0% upward", () => {
    expect(pctToOpacity(0)).toBe(0);
    expect(pctToOpacity(50)).toBe(0.5);
    expect(pctToOpacity(100)).toBe(1);
    expect(pctToOpacity(-10)).toBe(0);
    expect(pctToOpacity(150)).toBe(1);

    expect(opacityToPct(0)).toBe(0);
    expect(opacityToPct(0.5)).toBe(50);
    expect(opacityToPct(1)).toBe(100);
  });

  test("contain layout shrinks visible frame tightly around cropped video with zero letterbox", () => {
    const crop = { left: 0.1, right: 0.1, top: 0.25, bottom: 0.25 };
    const layout = computeSourceVideoLayout(crop, "contain", 16 / 9, 800, 450);
    // Cropped aspect = (16/9) * 0.8 / 0.5 = 2.8444 -> fits width=800, height=281.25 centered vertically
    expect(layout.croppedAspect).toBeCloseTo((16 / 9) * (0.8 / 0.5), 3);
    expect(layout.visibleRect.width).toBeCloseTo(800, 2);
    expect(layout.visibleRect.height).toBeCloseTo(800 / layout.croppedAspect, 2);
    expect(layout.visibleRect.top).toBeCloseTo((450 - layout.visibleRect.height) / 2, 2);
    expect(layout.mediaRect.left).toBeCloseTo(-0.1 * (800 / 0.8), 2);
    expect(layout.mediaRect.top).toBeCloseTo(-0.25 * (layout.visibleRect.height / 0.5), 2);
  });

  test("cover and fill layouts fill the entire box and crop offsets stay centered", () => {
    const crop = { left: 0.1, right: 0.1, top: 0.25, bottom: 0.25 };
    const cover = computeSourceVideoLayout(crop, "cover", 16 / 9, 800, 450);
    expect(cover.visibleRect).toEqual({ left: 0, top: 0, width: 800, height: 450 });
    expect(cover.mediaRect.width).toBeGreaterThan(800);
    expect(cover.mediaRect.height).toBeCloseTo(900, 2);

    const fill = computeSourceVideoLayout(crop, "fill", 16 / 9, 800, 450);
    expect(fill.visibleRect).toEqual({ left: 0, top: 0, width: 800, height: 450 });
    expect(fill.mediaRect.width).toBeCloseTo(1000, 2);
    expect(fill.mediaRect.height).toBeCloseTo(900, 2);
  });

  test("computeAspectCrop produces symmetric safe crop matching requested aspect", () => {
    const square = computeAspectCrop(16 / 9, 1);
    expect(square.top).toBe(0);
    expect(square.bottom).toBe(0);
    expect(square.left).toBeCloseTo(square.right, 4);
    expect(getCroppedAspect(square, 16 / 9)).toBeCloseTo(1, 2);

    const wide = computeAspectCrop(9 / 16, 16 / 9);
    expect(wide.left).toBe(0);
    expect(wide.right).toBe(0);
    expect(wide.top + wide.bottom).toBeLessThanOrEqual(0.9501);
  });

  test("pointInRotatedRect handles unrotated and rotated hit testing accurately", () => {
    const rect = { left: 100, top: 100, width: 200, height: 100 };
    expect(pointInRotatedRect(150, 150, rect, 0)).toEqual({ x: 50, y: 50 });
    expect(pointInRotatedRect(90, 150, rect, 0)).toBeNull();
    // Center stays hit under 90deg rotation; point at (200, 70) enters rotated tall bounds.
    const hitRot = pointInRotatedRect(200, 70, rect, 90);
    expect(hitRot).not.toBeNull();
    expect(pointInRotatedRect(120, 150, rect, 90)).toBeNull();
  });

  test("mapLocalPointToImageUv respects object-contain padding and flips", () => {
    // 16:9 image inside a 100x100 square box occupies height ~56.25 centered at y ~21.875
    const drawn = getContainedImageRect(100, 100, 16 / 9);
    expect(drawn.top).toBeCloseTo((100 - 100 / (16 / 9)) / 2, 2);
    expect(mapLocalPointToImageUv(50, 5, 100, 100, 16 / 9, false, false)).toBeNull();
    const uv = mapLocalPointToImageUv(25, 50, 100, 100, 16 / 9, false, false);
    expect(uv?.u).toBeCloseTo(0.25, 2);
    expect(uv?.v).toBeCloseTo(0.5, 2);
    const uvFlip = mapLocalPointToImageUv(25, 50, 100, 100, 16 / 9, true, false);
    expect(uvFlip?.u).toBeCloseTo(0.75, 2);
  });
});

describe("editor command-history state", () => {
  test("batches continuous drag into a single undo step and supports redo", () => {
    const doc = createDefaultComposition("قالب اختبار");
    let state = createInitialEditorState(doc);
    const srcId = doc.layers[0].id;

    state = editorReducer(state, { type: "BEGIN_INTERACTION" });
    state = editorReducer(state, {
      type: "UPDATE_LAYER_TRANSIENT",
      layerId: srcId,
      patch: { transform: { ...doc.layers[0].transform, x: 0.55 } },
    });
    state = editorReducer(state, {
      type: "UPDATE_LAYER_TRANSIENT",
      layerId: srcId,
      patch: { transform: { ...doc.layers[0].transform, x: 0.62 } },
    });
    state = editorReducer(state, { type: "COMMIT_INTERACTION" });

    expect(state.doc.layers[0].transform.x).toBeCloseTo(0.62, 4);
    expect(state.past.length).toBe(1);
    expect(state.dirty).toBe(true);

    // One undo reverts the whole drag
    state = editorReducer(state, { type: "UNDO" });
    expect(state.doc.layers[0].transform.x).toBeCloseTo(0.5, 4);
    expect(state.past.length).toBe(0);
    expect(state.future.length).toBe(1);

    // Redo restores 0.62
    state = editorReducer(state, { type: "REDO" });
    expect(state.doc.layers[0].transform.x).toBeCloseTo(0.62, 4);
  });

  test("adds logo layers with exact 0% and 50% opacity, respects locked guard, and reorders", () => {
    const doc = createDefaultComposition("اختبار لوجو");
    let state = createInitialEditorState(doc);

    state = editorReducer(state, { type: "ADD_IMAGE_LAYER", assetId: "asset-a", opacity: 0.5 });
    state = editorReducer(state, { type: "ADD_IMAGE_LAYER", assetId: "asset-b", opacity: 0.0 });
    expect(state.doc.layers.length).toBe(3);

    const logoA = state.doc.layers[1];
    const logoB = state.doc.layers[2];
    expect(logoA.opacity).toBe(0.5);
    expect(logoB.opacity).toBe(0);

    // Lock logoA and verify transform edit is blocked
    state = editorReducer(state, { type: "UPDATE_LAYER", layerId: logoA.id, patch: { locked: true } });
    const beforeX = state.doc.layers[1].transform.x;
    state = editorReducer(state, {
      type: "UPDATE_LAYER",
      layerId: logoA.id,
      patch: { transform: { ...logoA.transform, x: 0.9 } },
    });
    expect(state.doc.layers[1].transform.x).toBe(beforeX);

    // Reorder logoB down by 1 (swap with logoA)
    state = editorReducer(state, { type: "REORDER_LAYER", layerId: logoB.id, direction: "down" });
    expect(state.doc.layers[1].id).toBe(logoB.id);
    expect(state.doc.layers[2].id).toBe(logoA.id);
  });

  test("updates Arabic captions state and supports undo/redo", () => {
    const doc = createDefaultComposition("قالب ترجمة");
    let state = createInitialEditorState(doc);
    expect(state.doc.captions?.enabled).toBe(false);

    state = editorReducer(state, {
      type: "UPDATE_CAPTIONS",
      patch: { enabled: true, sampleText: "أهلاً بكم في كليب فلو", fontSize: 54 },
    });
    expect(state.doc.captions?.enabled).toBe(true);
    expect(state.doc.captions?.sampleText).toBe("أهلاً بكم في كليب فلو");
    expect(state.doc.captions?.fontSize).toBe(54);

    state = editorReducer(state, { type: "UNDO" });
    expect(state.doc.captions?.enabled).toBe(false);
  });
});

# Plan 3: Visual Template Studio Editor, Channel Reuse & Mandatory Browser Visual QA (Tasks E, F & I)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the form-based Template Studio with a real interactive visual editor (drag/resize/crop/rotate/z-order/0–100% opacity/undo-redo/authoritative FFmpeg preview), add channel-binding bulk reuse, and pass a real Chromium E2E + visual screenshot/frame inspection gate with evidence stored in `docs/superpowers/reviews/`.

**Architecture:** Separate pure geometry (`frontend/src/editor/geometry.ts`) and command-history reducer (`frontend/src/editor/editorState.ts`) from interactive React components (`EditorCanvas`, `LayerPanel`, `Inspector`, `EditorToolbar`). Test pure logic with `bun test` and full stack with Playwright against an isolated `clipflow` instance on an alternate port.

**Tech Stack:** React 18, TypeScript, Tailwind CSS, Vite, Bun test, Playwright (Chromium), Rust backend.

**Spec:** `docs/superpowers/specs/2026-12-11-template-studio-design.md`

## Global Constraints
- Arabic RTL UI with Google Sans + Noto Sans Arabic; editor zoom/pan must never mutate export scale.
- One drag/resize gesture = one undo step (`Ctrl+Z` / `Ctrl+Y`); autosave draft recovery in `localStorage`.
- Every logo/image layer has BOTH a `0–100%` opacity slider AND a numeric `%` input (exact `0%`, `50%`, `100%`), updating preview immediately and persisting across reloads.
- Mandatory visual QA: open real browser, inspect screenshots AND decoded output frames visually, store redacted evidence in `docs/superpowers/reviews/`. Never overwrite live `dist-portable\clipflow.exe` without explicit owner approval.

## Review Focus
- Pointer dragging under scaled viewport (e.g. 1280px vs 800px width) and portrait 9:16 canvas must map accurately without drift.
- Stale `/api/editor/preview` responses arriving out of order must be aborted (`AbortController`) and old `blob:` URLs revoked.
- Two logos on the same template at `50%` and `100%` opacity must persist independently after reload and produce matching rendered frames.
- Editing a channel template while jobs are queued must not change queued/in-flight jobs.
- Narrow viewports and RTL Arabic labels must not clip or overlap controls.

---

### Task E1: Pure Geometry & Undo/Redo Editor State (`bun test`)

**Files:**
- Create: `frontend/src/editor/geometry.ts`
- Create: `frontend/src/editor/editorState.ts`
- Create: `frontend/src/editor/__tests__/editor.test.ts`
- Modify: `frontend/src/types.ts`, `frontend/src/api.ts`

**Interfaces:**
- Produces:
  - `geometry.ts`: `canvasToViewport`, `viewportDeltaToNormalized`, `clampCrop`, `snapToGuides`, `pctToOpacity`, `opacityToPct`.
  - `editorState.ts`: `editorReducer`, `createInitialEditorState`, actions (`SELECT_LAYER`, `UPDATE_LAYER_TRANSIENT`, `COMMIT_GESTURE`, `REORDER_LAYER`, `TOGGLE_VISIBILITY`, `TOGGLE_LOCK`, `DUPLICATE_LAYER`, `DELETE_LAYER`, `UNDO`, `REDO`, `SET_CANVAS_PRESET`, `LOAD_DOCUMENT`).

- [ ] **Step 1: Write failing unit tests** in `frontend/src/editor/__tests__/editor.test.ts`:
  - `pctToOpacity(0) === 0`, `pctToOpacity(50) === 0.5`, `pctToOpacity(100) === 1`.
  - Drag gesture (`UPDATE_LAYER_TRANSIENT` × 5 then `COMMIT_GESTURE`) creates exactly 1 undo history entry; `UNDO` restores pre-drag state; `REDO` re-applies.
  - `clampCrop` enforces `left + right <= 0.94` and `top + bottom <= 0.94`.
  - Locked layer ignores drag/resize updates.
- [ ] **Step 2: Run test to verify RED** (`Set-Location frontend; bun test`).
- [ ] **Step 3: Implement `geometry.ts`, `editorState.ts`, and v2 TS types/API calls**.
- [ ] **Step 4: Run test to verify GREEN** (`Set-Location frontend; bun test`).
- [ ] **Step 5: Commit** (`feat(editor): add pure geometry math and undo/redo reducer with unit tests`).

### Task E2: Interactive Visual Template Studio UI

**Files:**
- Create: `frontend/src/editor/EditorToolbar.tsx`
- Create: `frontend/src/editor/LayerPanel.tsx`
- Create: `frontend/src/editor/EditorCanvas.tsx`
- Create: `frontend/src/editor/Inspector.tsx`
- Modify: `frontend/src/pages/TemplateStudioPage.tsx`

- [ ] **Step 1: Implement `EditorToolbar.tsx`** (template name, 16:9 / 9:16 / 1:1 presets, Undo/Redo, unsaved badge, draft restore, Save Revision, Authoritative FFmpeg Preview, Import/Export JSON).
- [ ] **Step 2: Implement `LayerPanel.tsx`** (layer stack reorder, eye/lock/duplicate/delete, PNG/JPEG/WebP upload).
- [ ] **Step 3: Implement `EditorCanvas.tsx`** (DOM/SVG interactive handles for drag, aspect-locked resize, rotate, independent crop handles, safe-area guides, snap lines, keyboard arrow nudging, zoom/pan of editor only, Original/Processed toggle, `AbortController` + `URL.revokeObjectURL` on preview).
- [ ] **Step 4: Implement `Inspector.tsx`** (contextual tabs: Transform, Crop, Appearance with exact `0–100%` opacity slider + numeric `%` input, Audio & Silence) and wire into `TemplateStudioPage.tsx`.
- [ ] **Step 5: Run `bun test` and `bun run build`** -> Expected: 0 TS/Vite errors, all unit tests PASS.
- [ ] **Step 6: Commit** (`feat(editor): build visual Template Studio canvas, layer stack, and inspector`).

### Task F1: Channel Binding & Bulk Snapshot Workflow

**Files:**
- Modify: `frontend/src/pages/DiscoverPage.tsx`
- Modify: `frontend/src/pages/QueuePage.tsx`
- Modify: `backend/src/services/worker_pool.rs`

- [ ] **Step 1: Write failing backend test** verifying 2 queued jobs keep their original `revision_id` & asset hashes even after the channel's template is updated, and duplicate publish calls are idempotent.
- [ ] **Step 2: Run test to verify RED** (`cargo test snapshot_isolation --release`).
- [ ] **Step 3: Update `DiscoverPage.tsx` (resolved-template indicator + channel binding selector + per-job override)**, `QueuePage.tsx` (show revision badge & prevent duplicate publish), and `worker_pool.rs`.
- [ ] **Step 4: Run `cargo test --release` and `bun run build`** -> Expected: ALL PASS.
- [ ] **Step 5: Commit** (`feat(bulk): add channel bindings, resolved template indicator, and immutable job snapshots`).

### Task I1: Real Chromium Playwright E2E, Mandatory Visual Inspection & Staged Release

**Files:**
- Create: `frontend/e2e/template-studio.spec.ts` (Playwright E2E against isolated backend on port `3899`)
- Create: `docs/superpowers/reviews/2026-12-11-p0-visual-qa.md` + redacted screenshots & decoded exported frames (`0%` & `50%` opacity).

- [ ] **Step 1: Build embedded frontend + Rust release binary into staging** (`staging/clipflow.exe`, never touching live `dist-portable\clipflow.exe`).
- [ ] **Step 2: Run full automated gates:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --release`, `bun test`, `bun run build`, and Playwright Chromium E2E on isolated port `3899` (create template, upload transparent PNGs at `50%` and `100%`, drag/crop/undo/redo, save, reload, render 2 clips, verify opacity & A/V sync).
- [ ] **Step 3: Mandatory Visual Inspection:** Open running UI in real browser, inspect screenshots at desktop & narrow widths, visually inspect decoded exported PNG frames at `0%` and `50%` logo opacity, crop edges, and Arabic RTL layout; write full evidence report to `docs/superpowers/reviews/2026-12-11-p0-visual-qa.md`.
- [ ] **Step 4: Commit evidence & present staged binary hash + benchmark for owner release approval.**

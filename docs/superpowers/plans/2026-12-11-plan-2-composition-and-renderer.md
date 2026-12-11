# Plan 2: Versioned Composition v2 & Deterministic RenderPlan Compiler (Tasks C & D)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Introduce the validated `CompositionDocument` v2 schema with lossless v1 migration, immutable revisions, SHA-256 content-addressed assets, channel bindings, and one deterministic `RenderPlan` compiler that guarantees exact 0–100% logo opacity parity between preview and export.

**Architecture:** Pure domain models in `backend/src/domain/composition.rs`, transactional SQLite tables in `sqlite_store.rs`, and a single compiler in `backend/src/adapters/render_plan.rs` consumed by both `/api/editor/preview` and `ffmpeg_compositor.rs`.

**Tech Stack:** Rust (Serde, Rusqlite, SHA-2, Image, FFmpeg/ffprobe), TypeScript.

**Spec:** `docs/superpowers/specs/2026-12-11-template-studio-design.md`

## Global Constraints
- `opacity == 0.0` is valid and invisible (never clamped to 5%); `opacity == 0.5` is exact 50% alpha multiplication preserving transparent PNG backgrounds.
- V1 templates must migrate losslessly (preserving top-left logo placement, scale, padding, opacity) while backing up v1 JSON; unknown `schemaVersion > 2` must be rejected.
- Deleting an asset referenced by any saved revision or active job is forbidden.
- No raw filesystem paths accepted as asset IDs; validate MIME + magic bytes + max 15 MB + max 8192×8192 px.

## Review Focus
- Logo opacity 0%, 25%, 50%, 75%, 100% over transparent PNGs must not leak transparency into the base video.
- Source crop (`left/top/right/bottom`) must crop the source BEFORE scaling/corner-radius/rotation, distinct from layer resize.
- Portrait `9:16` (1080×1920) and square `1:1` (1080×1080) canvases must enforce even encoded dimensions and never accidentally upscale when `allowUpscale: false`.
- Editing a channel's template after jobs are queued must NOT alter existing jobs' immutable `JobSnapshot`.
- Missing asset hash must fail validation visibly before FFmpeg starts.

---

### Task C1: `CompositionDocument` v2 Domain Model, Validation & V1 Migration

**Files:**
- Create: `backend/src/domain/composition.rs`
- Modify: `backend/src/domain/mod.rs`
- Modify: `backend/src/domain/job.rs`
- Test: `backend/src/tests.rs`

**Interfaces:**
- Produces:
  - `pub struct CompositionDocument { pub schema_version: u32, pub template_id: String, pub revision_id: String, pub name: String, pub canvas: CanvasSpec, pub layers: Vec<LayerSpec>, pub audio_policy: AudioPolicy, pub silence_policy: SilencePolicy, pub export_policy: ExportPolicy }`
  - `pub enum LayerSpec { SourceVideo(SourceVideoLayer), Image(ImageLayer) }`
  - `impl CompositionDocument { pub fn validate(&self) -> AppResult<()>; pub fn from_v1(v1: &VideoTemplate, asset_hash_map: &HashMap<String, String>) -> Self; }`
  - `pub struct JobSnapshot { pub revision_id: Option<String>, pub composition: Option<CompositionDocument>, pub asset_hashes: Vec<String>, pub requested_start_us: i64, pub requested_end_us: i64 }`

- [ ] **Step 1: Write failing tests** in `backend/src/tests.rs`:
  - Rejects `schemaVersion: 99`, odd canvas dimensions (`1921x1080`), invalid crop (`left + right >= 0.95`), out-of-range opacity (`-0.1`, `1.2`), missing `sourceVideo` layer, and non-64-hex `assetHash`.
  - Accepts `opacity: 0.0` and `opacity: 0.5` without clamping.
  - Golden v1 -> v2 migration test verifying exact top-left logo anchor (`0.0, 0.0`) and centered video (`0.5, 0.5`).
- [ ] **Step 2: Run test to verify RED** (`cargo test composition_v2 --release`).
- [ ] **Step 3: Implement `backend/src/domain/composition.rs`** and add `snapshot: Option<JobSnapshot>` to `BulkJob`.
- [ ] **Step 4: Run test to verify GREEN** (`cargo test composition_v2 --release`).
- [ ] **Step 5: Commit** (`feat(domain): add versioned CompositionDocument v2, validation, and lossless v1 migration`).

### Task C2: Transactional Revisions, SHA-256 Assets & Channel Bindings in SQLite + API

**Files:**
- Modify: `backend/Cargo.toml` (add `sha2 = "0.10"` if not direct — already in Cargo.lock!)
- Modify: `backend/src/ports/repository.rs`
- Modify: `backend/src/adapters/sqlite_store.rs`
- Modify: `backend/src/api/mod.rs`
- Test: `backend/src/tests.rs`

**Interfaces:**
- Produces:
  - `StorePort` methods: `save_revision`, `list_revisions`, `get_revision`, `upsert_channel_binding`, `resolve_template_for_channel`, `asset_is_referenced`.
  - API routes: `GET/POST /api/templates/{id}/revisions`, `GET /api/templates/{id}/export`, `POST /api/templates/import`, `GET/PUT /api/template-bindings`, same-origin check + image validation (magic bytes, 15 MB, 8192×8192).

- [ ] **Step 1: Write failing persistence & security tests** in `backend/src/tests.rs`:
  - Creating 2 revisions preserves revision 1 immutably.
  - Deleting an asset referenced by a revision fails with `DomainError::InvalidInput`.
  - Channel binding precedence resolves `explicit > channel binding > neutral`.
  - Invalid/oversized upload or non-hex path traversal asset ID is rejected.
- [ ] **Step 2: Run test to verify RED** (`cargo test revisions_and_bindings --release`).
- [ ] **Step 3: Implement SQLite tables, migrations, asset SHA-256 hashing, and API endpoints**.
- [ ] **Step 4: Run test to verify GREEN** (`cargo test --release`).
- [ ] **Step 5: Commit** (`feat(storage): transactional revisions, SHA-256 immutable assets, and channel bindings`).

### Task D1: Deterministic `RenderPlan` Compiler & Pixel-Verified 0–100% Logo Opacity

**Files:**
- Create: `backend/src/adapters/render_plan.rs`
- Modify: `backend/src/adapters/mod.rs`
- Modify: `backend/src/adapters/ffmpeg_compositor.rs`
- Modify: `backend/src/api/mod.rs` (`POST /api/editor/preview`)
- Test: `backend/src/tests.rs`

**Interfaces:**
- Produces:
  - `pub struct SourceProbe { pub width: u32, pub height: u32, pub fps: RationalFps, pub has_audio: bool }`
  - `pub fn compile_render_plan(doc: &CompositionDocument, probe: &SourceProbe, edit_plan: Option<&EditPlan>, assets: &HashMap<String, PathBuf>, is_still_preview: bool) -> AppResult<BuiltFiltergraph>`

- [ ] **Step 1: Write failing pixel-verification tests** in `backend/src/tests.rs`:
  - Synthetic dark canvas + opaque red transparent-background PNG logo rendered at `0%`, `25%`, `50%`, `75%`, `100%`:
    - `0%`: logo region pixels equal background within codec tolerance (`<= 3`).
    - `50%`: logo center pixels equal `~50%` blend (`R in 115..155`) while transparent PNG border pixels equal untouched background!
    - `100%`: logo center pixels equal full red (`R >= 220`).
  - Independent crop (`left=0.25, right=0.25`) + portrait `9:16` canvas + z-order of 2 overlapping logos + preview-vs-export frame parity within 2px + codec tolerance.
  - Missing asset hash returns `Err(DomainError::InvalidInput)`.
- [ ] **Step 2: Run test to verify RED** (`cargo test render_plan_pixel_parity --release`).
- [ ] **Step 3: Implement `backend/src/adapters/render_plan.rs`**, wire into `ffmpeg_compositor.rs` and `POST /api/editor/preview`.
- [ ] **Step 4: Run full test suite + clippy** (`cargo test --release; cargo clippy --all-targets -- -D warnings`).
- [ ] **Step 5: Commit** (`feat(renderer): deterministic RenderPlan compiler with pixel-verified 0-100% logo opacity`).

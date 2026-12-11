# ClipFlow 2.0 — P0 Template Studio & Deterministic Media Pipeline Spec

- **Date:** 2026-12-11
- **Status:** Draft for owner review (implementation blocked until explicit approval)
- **Scope:** P0 (Tasks A–F + Section 10 Mandatory Engineering, Logo Opacity, and Browser Visual QA Gates). P1 (Task G: Waveform/Timeline/Arabic Captions; Task H: VPS Hybrid Worker) is deferred to Phase 2.
- **Baseline Snapshot:**
  - Repository root: `D:\clipflow`
  - Live executable (untouched): `D:\clipflow\dist-portable\clipflow.exe` (SHA256: `BA33C4003AAED0553F4DFF754D65DEA34BB94AD0EAF0A9BC0D1B9F1D584734FD`)
  - Stack retained: Rust (Axum + Tokio + SQLite), React + TypeScript + Vite + Tailwind, FFmpeg/ffprobe, Auto-Editor 31.11.0, yt-dlp.

---

## 1. Architecture & SOLID Boundaries

ClipFlow remains a **modular monolith** using **Ports & Adapters (Hexagonal Architecture)**:

```text
backend/src/
├── domain/
│   ├── composition.rs   # NEW: v2 CompositionDocument, validation, v1->v2 migration, normalized geometry
│   ├── edit_plan.rs     # NEW: integer microsecond time, rational FPS, shared A/V retained intervals, source->output mapping
│   ├── template.rs      # Kept for v1 compatibility + conversion into CompositionDocument v2
│   ├── clip.rs          # Transcript, bulk parser, prompt builders
│   ├── job.rs           # BulkJob + immutable JobSnapshot (revision, asset hashes, interval, policies)
│   ├── auth.rs          # YouTube OAuth account & publish request
│   └── error.rs         # Typed DomainError (Validation, NotFound, Tool, Storage, Youtube, Cancelled)
├── ports/               # Pure traits; zero Axum/SQLite/FFmpeg/UI dependencies
│   ├── media_source.rs  # AcquisitionResult { file_path, media_origin_us, requested_start_us, requested_end_us, exact_trimmed }
│   ├── silence.rs       # SilenceAnalyzerPort -> integer microsecond KeptInterval
│   ├── compositor.rs    # VideoCompositorPort -> RenderPlan compilation + preview + export
│   ├── repository.rs    # StorePort -> transactional revisions, asset hashes, channel bindings, snapshots
│   └── youtube_publisher.rs
├── adapters/
│   ├── hls.rs           # NEW: RFC 8216 subset parser, bounded adaptive scheduler, atomic .part writes, structured cancellation
│   ├── yt_dlp.rs        # Uses hls.rs fast path when strictly supported (clear muxed VOD MPEG-TS), falls back cleanly with reason
│   ├── auto_editor.rs   # Auto-Editor v3 silence analysis -> integer microsecond intervals
│   ├── render_plan.rs   # NEW: Single deterministic RenderPlan compiler shared by preview & final export
│   ├── ffmpeg_compositor.rs # Executes RenderPlan (QSV/NVENC/AMF/x264), caches static masks/assets
│   ├── sqlite_store.rs  # Transactional SQLite schema (revisions, immutable SHA-256 assets, bindings, tombstones)
│   ├── youtube_api.rs   # OAuth 2.0 + 8MB chunked resumable upload + thumbnail upload
│   └── tool_locator.rs
├── services/
│   └── worker_pool.rs   # Bounded download/render worker pool, silence runs even with no template, retry keeps original snapshot
└── api/
    └── mod.rs           # Typed REST/SSE endpoints, same-origin protection, asset path containment, abort-safe preview
```

Frontend (`frontend/src/`):
- `editor/geometry.ts`: Pure math for canvas-to-viewport scaling, crop clamping, anchor transforms, snapping, and 0–100% ↔ `0.0–1.0` opacity conversion.
- `editor/editorState.ts`: Single reducer + command-based undo/redo history (one drag gesture = one undo step; ephemeral UI selection/zoom separated from persisted `CompositionDocument`).
- `editor/{EditorCanvas,LayerPanel,Inspector,EditorToolbar}.tsx`: Focused presentational/interactive components replacing the monolithic `TemplateStudioPage.tsx`.

---

## 2. Exact Contracts & Design Decisions

### 2.1 Task A — Exact Download Interval & Structured Cancellation (`adapters/hls.rs`, `adapters/yt_dlp.rs`)

1. **Strict Fast-Path Gate (RFC 8216 subset):**
   - Native parallel HLS fast path runs **only** for clear (unencrypted), muxed VOD MPEG-TS media playlists (`#EXT-X-ENDLIST` present, no `#EXT-X-KEY`, no `#EXT-X-MAP`, no `#EXT-X-BYTERANGE`, no `#EXT-X-DISCONTINUITY`, no `#EXT-X-MEDIA` separate audio).
   - Resolves relative segment URIs against the playlist URL.
   - Any unsupported feature (master playlist requiring recursion beyond 1 hop, encryption, live window, non-TS) immediately returns a typed `FallbackReason` and delegates cleanly to `yt-dlp`.
2. **Exact Overlap & Origin Preservation:**
   - Overlap predicate: `seg_end_us > req_start_us && seg_start_us < req_end_us` (half-open intervals; rejects edge-only segments).
   - Records `media_origin_us` = start timestamp of the first downloaded segment in source time.
   - Returns `AcquisitionResult { file_path, media_origin_us, requested_start_us, requested_end_us, fallback_reason }`.
   - The renderer trims the exact requested `[requested_start_us - media_origin_us, requested_end_us - media_origin_us)` boundary during render (no extra leading/trailing seconds from keyframe/segment boundaries).
3. **Bounded Admission & Structured Cancellation:**
   - Uses a bounded worker-pool loop (`worker_count` dynamically adjustable between `4..=16`, initial default `8`, adaptive backoff on `429`/`5xx` respecting `Retry-After` + bounded exponential backoff with jitter). Never spawns all tasks upfront; workers pull next segment index only while not cancelled.
   - Streams each segment to `<seg>.part`, validates HTTP 2xx, non-HTML content, and MPEG-TS sync byte (`0x47`), then atomically renames to `<seg>.ts`.
   - On cancellation or unrecoverable error: signals `CancellationToken`, awaits (`join_all`) every active worker to exit cleanly **before** removing the temporary directory. Zero orphaned tasks or temp files.

### 2.2 Task B — Shared Timeline & Independent Silence Policy (`domain/edit_plan.rs`, `worker_pool.rs`)

1. **Integer Microsecond Time & Rational FPS:**
   - All timestamps and intervals use `i64` microseconds (`TimeUs`) and `RationalFps { num: u32, den: u32 }`.
   - Intervals are half-open `[start_us, end_us)`, sorted, non-overlapping, and validated (`start_us >= 0`, `end_us > start_us`).
2. **Silence Without Visual Template:**
   - `worker_pool.rs` resolves the effective `SilencePolicy` independently of whether a visual template is selected. When `template_id` is `None`, neutral framing is used while silence cutting still runs according to the resolved `SilencePolicy`.
3. **Shared A/V Edit Plan:**
   - Single `EditPlan` computes retained `[start_us, end_us)` intervals in downloaded-media time (already intersected with exact requested `[start, end)` trim bounds!).
   - Explicit handling for:
     - Missing audio stream → skip silence analysis cleanly, keep full trimmed range.
     - All-silent audio (Auto-Editor returns 0 segments) → surface clear validation warning/error with option to keep original (never silently output a 0-second file).
     - Quiet callers / background noise → configurable `SilencePolicy` + `dynaudnorm` audio policy.
   - Both audio and video cut from the **same** retained intervals with timestamp-aware PTS reset, validated with synthetic A/V marker fixtures (drift ≤ 50 ms at start, middle, and end).

### 2.3 Task C — Versioned `CompositionDocument` v2 & Transactional Persistence (`domain/composition.rs`, `sqlite_store.rs`)

1. **Schema v2 (`schemaVersion: 2`):**
   - `canvas`: `{ width, height, fpsMode: "source" | "fixed", fixedFps?: { num, den }, background: Solid | ImageAsset(sha256) | BlurredSource(sigma) }`. Enforces even encoded dimensions (`width % 2 == 0`, `height % 2 == 0`).
   - `layers`: ordered array (back-to-front); exactly one required `sourceVideo` layer + zero or more `image` layers.
     - `sourceVideo`: `id`, `visible`, `locked`, `crop: { left, top, right, bottom }` (normalized `0.0..1.0`, `left + right < 0.95`, `top + bottom < 0.95`), `transform: { x, y, width, height, anchorX, anchorY, rotationDeg, flipH, flipV, fit: "contain" | "cover" | "fill" }`, `opacity: 0.0..=1.0`, `cornerRadius` (normalized to canvas min dimension), `border?: { widthPx, color }`, `shadow?: { blurPx, offsetX, offsetY, color }`.
     - `image`: `id`, `assetHash` (`64` lowercase hex SHA-256), `visible`, `locked`, `transform`, `opacity: 0.0..=1.0` (**0.0 is valid, never clamped to 0.05; 0.50 is exact 50%**).
   - `audioPolicy`: `{ normalize: bool, gainDb: f32, mute: bool }`.
   - `silencePolicy`: `{ mode: "inherit" | "enabled" | "disabled", thresholdDb, marginBeforeUs, marginAfterUs, minCutUs, minClipUs }`.
   - `exportPolicy`: `{ codec: "h264", resolutionMode: "canvas" | "source", allowUpscale: bool, qualityMode: "fast" | "balanced" | "high" }`.
2. **Lossless V1 → V2 Migration:**
   - Existing v1 templates are preserved in a backup column/table before migration.
   - Maps v1 `frame.scale_pct` → centered `sourceVideo` layer (`anchorX=0.5, anchorY=0.5, width=scale_pct/100, height=scale_pct/100, fit="contain"`).
   - Maps v1 `LogoOverlay { x_pct, y_pct, width_pct, opacity }` → `image` layer with `anchorX=0.0, anchorY=0.0, x=x_pct/100, y=y_pct/100, width=width_pct/100, opacity` (preserving exact top-left v1 placement!).
   - Rejects unknown future `schemaVersion > 2` with a clear validation error.
3. **Immutable Revisions, Asset Hashes & Channel Bindings:**
   - Assets are content-addressed by SHA-256 (`asset_hash`); bytes are immutable while display names can change. Deleting an asset referenced by any template revision or active job is forbidden (or tombstoned until unreferenced).
   - Every template save creates an immutable `revision_id` row transactionally.
   - Channel bindings map `(source_channel_id?, destination_channel_id?) → template_id`. Precedence: `explicit job override > channel binding > neutral template`.
   - Every queued `BulkJob` stores an immutable `JobSnapshot` (exact `revision_id`, resolved `CompositionDocument`, asset hashes, requested `[start_us, end_us)`). Editing a template or retrying a job never mutates existing snapshots.

### 2.4 Task D — Deterministic `RenderPlan` Compiler & Exact Logo Opacity (`adapters/render_plan.rs`, `ffmpeg_compositor.rs`)

1. **Single Compiler for Preview & Export:**
   - `compile_render_plan(doc: &CompositionDocument, source_probe: &SourceProbe, edit_plan: &EditPlan, assets: &HashMap<String, PathBuf>, mode: RenderMode) -> AppResult<RenderPlan>`
   - Validates all referenced asset hashes exist on disk; missing assets or out-of-range values return a visible `DomainError::InvalidInput` (never silently dropped).
2. **Exact Geometry & Crop:**
   - Source crop (`crop=iw*(1-L-R):ih*(1-T-B):iw*L:ih*T`) executes **before** scaling/fit/rotation/rounded-corner masking.
   - Supports `flipH` (`hflip`), `flipV` (`vflip`), `rotationDeg` (`rotate=...:fillcolor=none`), border, and corner-radius alpha mask (precomputed and cached by `(w, h, radius)`).
3. **Exact 0–100% Logo Opacity Blending (Section 10.1 Gate):**
   - For `opacity == 0.0` or `!visible`: layer is omitted from the filtergraph (guaranteed 0% visible).
   - For `0.0 < opacity <= 1.0`: `[logo_in]format=rgba,scale=...,colorchannelmixer=aa={opacity:.4}` multiplies each pixel's existing alpha by `opacity` (preserving transparent PNG backgrounds without affecting the base video). At `opacity == 0.5`, an opaque red logo (`rgb(255,0,0)`) over a dark background (`rgb(16,16,24)`) blends to `~rgb(135,8,12)` within documented YUV420p codec tolerance.
   - Both `POST /api/editor/preview` and final MP4 export execute the **exact same `RenderPlan` filtergraph**.

### 2.5 Task E & F — Visual Template Studio & Channel Bulk Workflow (`frontend/src/editor/`, `DiscoverPage.tsx`, `QueuePage.tsx`)

1. **Visual Editor (`TemplateStudioPage.tsx` refactored into `frontend/src/editor/`):**
   - **Header (`EditorToolbar.tsx`):** template selector/name, preset switcher (16:9, 9:16, 1:1), Undo/Redo buttons (`Ctrl+Z` / `Ctrl+Y`), Unsaved indicator + autosave draft restore banner, "معاينة حقيقية" (authoritative FFmpeg frame), Save Revision, Import/Export JSON.
   - **Left (`LayerPanel.tsx`):** layer stack (drag/button reorder, visibility eye, lock, duplicate, delete) + asset library upload (PNG/JPEG/WebP).
   - **Center (`EditorCanvas.tsx`):** real source frame monitor (from local file, authorized YouTube frame, or studio grid) with DOM/SVG interactive handles for drag, resize (aspect-locked by default), rotate, independent crop handles, safe-area guides, snap-to-center/edges, keyboard arrow nudging (`Shift` for 10px), and editor-only zoom/pan (distinct from export scale). Clearly labels fast interactive preview vs authoritative FFmpeg render; aborts stale preview fetches (`AbortController`) and revokes old `blob:` URLs.
   - **Right (`Inspector.tsx`):** contextual tabs (`Transform`, `Crop`, `Appearance`, `Audio & Silence`) with exact numeric inputs + sliders, including **0–100% logo opacity slider + numeric `%` field** (supporting exact `0%`, `50%`, `100%`).
2. **Channel Binding & Bulk Reuse (`DiscoverPage.tsx`, `QueuePage.tsx`):**
   - Shows resolved template + reason (`ربط القناة` / `تحديد يدوي` / `قالب محايد`) before enqueue.
   - Explicit "تطبيق على كل الكليبس" + per-job override without mutating the saved channel template.
   - Idempotent enqueue/publish guard preventing duplicate execution or duplicate YouTube publish.

### 2.6 API & Security Hardening (`api/mod.rs`)

- **Endpoints:**
  - Existing `/api/templates`, `/api/assets`, `/api/jobs/bulk`, `/api/jobs/{id}/video`, `/api/jobs/{id}/publish` retained for backwards compatibility.
  - New: `GET/POST /api/templates/{id}/revisions`, `GET /api/templates/{id}/export`, `POST /api/templates/import`, `GET/PUT /api/template-bindings`, `POST /api/editor/preview`.
- **Security:**
  - Strict same-origin check on state-changing requests (replace permissive CORS); reject non-loopback `Origin` headers.
  - Asset IDs validated as SHA-256 hex or UUID; zero raw filesystem paths accepted from the client; path containment verified against `assets_dir`.
  - Uploaded image validation: MIME + magic bytes check, max file size (`15 MB`), max pixel dimensions (`8192×8192`).
  - SSRF guard on any preview URL fetch (reject private/link-local/metadata IPs and redirect pivots).
  - Never expose OAuth tokens, client secrets, or `cookies.txt` contents in any API response.

---

## 3. Verification & Mandatory Visual QA Gates

1. **Automated Tests (TDD Red → Green):**
   - Rust (`cargo test --release`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`):
     - Local HTTP HLS fixture tests (5s segments, target 3–12s, edge rejection, relative URI, 429/Retry-After, HTML error body, cancellation with zero orphaned tasks/files).
     - Silence & shared timeline fixtures (no-template job, 29.97/60/VFR, missing audio, all-silent, 250-cut stress test, A/V drift ≤ 50ms).
     - V1 → V2 golden migration, malformed/future version rejection, transactional rollback, immutable snapshot isolation.
     - Pixel-level compositor tests: `0%`, `25%`, `50%`, `75%`, `100%` transparent PNG logo opacity, crop, rotate, portrait 9:16, z-order, preview-vs-export parity within 2px + codec tolerance.
   - Frontend (`bun test` for `geometry.ts` and `editorState.ts` pure logic + `tsc --noEmit` + `bun run build`).
2. **Real Chromium E2E + Mandatory Visual Inspection:**
   - Playwright suite running against the real built `clipflow` binary + isolated temp SQLite/data dir on an alternate port (never touching live port `3845` or PID `17600`).
   - Exercises full P0 flow: create template, upload transparent PNG, set logo opacity to `50%` via slider & numeric input, drag/crop/reorder, undo/redo, save, reload, bind channel, enqueue two clips, verify rendered frames visually.
   - Visually inspect captured screenshots and decoded exported frames (`0%` and `50%` opacity, crop edges, RTL Arabic layout, no overflow) and store redacted evidence + exact commands + timings + hashes under `docs/superpowers/reviews/`.

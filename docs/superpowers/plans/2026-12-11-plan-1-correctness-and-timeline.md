# Plan 1: Downloader Correctness & Shared Silence Timeline (Tasks A & B)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver exact-boundary HLS downloading with structured cancellation, plus an integer-microsecond shared A/V edit plan that runs silence cutting even when no visual template is selected.

**Architecture:** Extract RFC 8216 subset HLS parsing and bounded adaptive downloading into `backend/src/adapters/hls.rs`, return `AcquisitionResult` with `media_origin_us` through `MediaSourcePort`, and compile exact `[start_us, end_us)` retained intervals in `backend/src/domain/edit_plan.rs` for `worker_pool.rs` and `ffmpeg_compositor.rs`.

**Tech Stack:** Rust (Tokio, Reqwest, Axum), FFmpeg/ffprobe, Auto-Editor 31.11.0, yt-dlp.

**Spec:** `docs/superpowers/specs/2026-12-11-template-studio-design.md`

## Global Constraints
- Never touch or overwrite the live `D:\clipflow\dist-portable\clipflow.exe` (PID 17600) during development; use an isolated Git worktree and alternate ports.
- No silent fallbacks that alter requested content; every fallback records an explicit `FallbackReason`.
- No new dependencies without rationale; preserve Windows portable distribution.
- Strict TDD (Red → Green → Refactor) and `cargo test --release` + `cargo clippy --all-targets -- -D warnings`.

## Review Focus
- Edge-only HLS segments (`seg_end == req_start` or `seg_start == req_end`) must be excluded; first-segment `media_origin_us` must be preserved so exact trim removes leading/trailing keyframe spillover.
- Unsupported HLS playlists (`#EXT-X-KEY`, `#EXT-X-DISCONTINUITY`, `#EXT-X-MAP`, `#EXT-X-BYTERANGE`, missing `#EXT-X-ENDLIST`) must cleanly fall back with a typed reason.
- Cancellation mid-download must await (`join_all`) all spawned workers before deleting temp directories (zero orphaned tasks or `.part` files).
- Jobs with `template_id = None` must still run silence analysis according to the resolved `SilencePolicy`.
- Missing audio stream and all-silent audio must be handled explicitly without producing a 0-second corrupt MP4.

---

### Task A1: RFC 8216 Subset Parser & Strict Fast-Path Validator

**Files:**
- Create: `backend/src/adapters/hls.rs`
- Modify: `backend/src/adapters/mod.rs`
- Test: `backend/src/tests.rs`

**Interfaces:**
- Produces:
  - `pub struct HlsSegment { pub sequence: u64, pub url: String, pub start_us: i64, pub duration_us: i64 }`
  - `pub enum HlsFallbackReason { Encrypted, LivePlaylist, Discontinuity, ByteRange, InitMap, SeparateAudio, EmptyOrInvalid, FetchFailed(String) }`
  - `pub fn parse_vod_ts_playlist(playlist_url: &str, body: &str) -> Result<Vec<HlsSegment>, HlsFallbackReason>`
  - `pub fn select_overlapping_segments(segs: &[HlsSegment], req_start_us: i64, req_end_us: i64) -> (Vec<HlsSegment>, i64)`

- [ ] **Step 1: Write failing tests** in `backend/src/tests.rs` for `parse_vod_ts_playlist` and `select_overlapping_segments`:
  - 5-second segments `[0..5, 5..10, 10..15, 15..20]`, request `[5_000_000, 10_000_000)` selects ONLY segment 1 (`media_origin_us == 5_000_000`), rejecting edge-only segments 0 and 2.
  - Relative URIs (`seg1.ts`, `/v/seg2.ts`) resolve against `playlist_url`.
  - Playlists containing `#EXT-X-KEY`, `#EXT-X-DISCONTINUITY`, `#EXT-X-MAP`, `#EXT-X-BYTERANGE`, or missing `#EXT-X-ENDLIST` return the matching `Err(HlsFallbackReason::...)`.
- [ ] **Step 2: Run test to verify RED**
  Run: `cargo test parses_strict_hls --release` -> Expected: FAIL (missing `adapters::hls`).
- [ ] **Step 3: Implement `parse_vod_ts_playlist` and `select_overlapping_segments`** in `backend/src/adapters/hls.rs` and export in `adapters/mod.rs`.
- [ ] **Step 4: Run test to verify GREEN**
  Run: `cargo test parses_strict_hls --release` -> Expected: PASS.
- [ ] **Step 5: Commit** (`feat(hls): add strict RFC 8216 VOD MPEG-TS parser and exact overlap selector`).

### Task A2: Bounded Adaptive HLS Downloader, Media Validation & Structured Cancellation

**Files:**
- Modify: `backend/src/adapters/hls.rs`
- Modify: `backend/src/ports/media_source.rs`
- Modify: `backend/src/adapters/yt_dlp.rs`
- Test: `backend/src/tests.rs`

**Interfaces:**
- Produces:
  - `pub struct AcquisitionResult { pub file_path: PathBuf, pub media_origin_us: i64, pub requested_start_us: i64, pub requested_end_us: i64, pub fallback_reason: Option<String> }`
  - `pub async fn download_hls_segments(playlist_url: &str, segs: Vec<HlsSegment>, out_dir: &Path, ffmpeg: &Path, cancel: Arc<AtomicBool>, on_progress: Arc<dyn Fn(f32, String) + Send + Sync>) -> AppResult<PathBuf>`

- [ ] **Step 1: Write failing local HTTP fixture tests** in `backend/src/tests.rs` (spinning up a real `axum` test server on `127.0.0.1:0`):
  - Serves valid MPEG-TS packets (starting with sync byte `0x47`), verifies atomic `.part` -> `.ts` rename, ordered concat, and zero temp files left behind.
  - Simulates HTTP `429` with `Retry-After: 1` (verifies backoff and retry succeeds), HTML error body (`<html>...`) rejected as non-TS, and mid-flight cancellation (verifies all workers exit before temp dir removal and zero `.part` files remain).
- [ ] **Step 2: Run test to verify RED**
  Run: `cargo test hls_bounded_downloader --release` -> Expected: FAIL.
- [ ] **Step 3: Implement `download_hls_segments`** with bounded worker pool (pulling next index under atomic counter, respecting `Retry-After`, MPEG-TS `0x47` sync-byte validation, `.part` atomic rename, structured join before cleanup) and wire `AcquisitionResult` into `MediaSourcePort` & `YtDlpAdapter`.
- [ ] **Step 4: Run test to verify GREEN**
  Run: `cargo test --release` -> Expected: ALL PASS.
- [ ] **Step 5: Commit** (`feat(hls): bounded adaptive downloader with MPEG-TS validation and structured cancellation`).

### Task B1: Integer-Microsecond `EditPlan` & Shared A/V Trimming

**Files:**
- Create: `backend/src/domain/edit_plan.rs`
- Modify: `backend/src/domain/mod.rs`
- Modify: `backend/src/ports/silence.rs`
- Modify: `backend/src/adapters/auto_editor.rs`
- Test: `backend/src/tests.rs`

**Interfaces:**
- Produces:
  - `pub struct RationalFps { pub num: u32, pub den: u32 }`
  - `pub struct TimeIntervalUs { pub start_us: i64, pub end_us: i64 }`
  - `pub struct EditPlan { pub media_origin_us: i64, pub trim_start_us: i64, pub trim_end_us: i64, pub kept_intervals: Vec<TimeIntervalUs> }`
  - `impl EditPlan { pub fn build(acq_origin_us: i64, req_start_us: i64, req_end_us: i64, speech_intervals: Option<&[TimeIntervalUs]>) -> AppResult<Self>; pub fn map_source_to_output_us(&self, source_us: i64) -> Option<i64>; pub fn total_output_us(&self) -> i64; }`

- [ ] **Step 1: Write failing tests** in `backend/src/tests.rs`:
  - Intersects `[req_start_us - media_origin_us, req_end_us - media_origin_us)` with speech intervals cleanly.
  - Rejects non-positive / out-of-bounds intervals and empty-after-silence results with explicit `DomainError::InvalidInput`.
  - Verifies exact `map_source_to_output_us` across 3 kept intervals.
- [ ] **Step 2: Run test to verify RED**
  Run: `cargo test edit_plan_ --release` -> Expected: FAIL.
- [ ] **Step 3: Implement `backend/src/domain/edit_plan.rs`** and update `auto_editor.rs` to return `Vec<TimeIntervalUs>`.
- [ ] **Step 4: Run test to verify GREEN**
  Run: `cargo test edit_plan_ --release` -> Expected: PASS.
- [ ] **Step 5: Commit** (`feat(domain): add microsecond EditPlan and source-to-output mapping`).

### Task B2: Independent Silence Policy (Works Without Template) & Real A/V Sync Fixture

**Files:**
- Modify: `backend/src/services/worker_pool.rs`
- Modify: `backend/src/adapters/ffmpeg_compositor.rs`
- Test: `backend/src/tests.rs`

- [ ] **Step 1: Write failing real-FFmpeg fixture tests** in `backend/src/tests.rs`:
  - Synthetic 10s video with audio tones + 2s silence, `template_id = None` + silence enabled -> verifies silence IS cut (not skipped!) and exact trim window `[1.5s, 8.5s)` removes leading/trailing spillover within 1 frame.
  - Missing audio stream fixture -> renders cleanly without error.
  - All-silent fixture -> returns explicit error (never produces 0-second file).
- [ ] **Step 2: Run test to verify RED**
  Run: `cargo test silence_without_template --release` -> Expected: FAIL.
- [ ] **Step 3: Update `worker_pool.rs` and `ffmpeg_compositor.rs`** so silence policy runs independently of visual template and `EditPlan` drives both exact boundary trim and silence cutting.
- [ ] **Step 4: Run full test suite + clippy**
  Run: `cargo test --release; cargo clippy --all-targets -- -D warnings` -> Expected: ALL PASS, 0 warnings.
- [ ] **Step 5: Commit** (`feat(pipeline): run silence policy independently and enforce exact trim boundaries`).

# ClipFlow v3.0 — Native Desktop Studio & Full Automation Design Spec

## 1. Intent & Why
ClipFlow v2.6 proved the core media engine (32-minute long-video sync within 28 ms, GPU QuickSync/NVENC/AMF, Ed25519 signed auto-updater, 111 passing Rust tests, 26 Playwright E2E tests), yet still **feels like a developer web tool** rather than a polished, bulletproof desktop studio:
1. It runs as a hidden background HTTP server that spawns an external Edge/Chrome `--app=` tab (orphan processes on close, browser dependency, slow PowerShell file pickers).
2. Fresh laptops still download 4 external media tools over the internet on first launch (causing 503/DNS/firewall failures across different laptops).
3. The UI is split across 3 tabs and repetitive per-clip settings, requiring users to re-configure channel, template, silence preset, hook style, and auto-publish rules over and over.

**Goal:** Turn ClipFlow into a **true, self-contained Windows Desktop Studio** that installs with every engine ready offline, simplifies daily clipping into a **2-workspace unified studio + Live Production Dock**, and introduces **user-customizable Automation Profiles** so any user can configure every detail once and produce/publish batches in one click.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- **True Native Windows Desktop App:** Single native window (`tao` + `wry` WebView2) with ClipFlow icon, clean lifecycle (exit when idle; minimize to `tray-icon` System Tray when jobs are actively running), instant native file/folder dialogs (`rfd`), and external OAuth/ChatGPT/Gemini links opening in the user's real default browser.
- **Zero-Friction Offline Installer (`ClipFlow-Setup-v3.0.0.exe`):** Bundles all 5 verified tools (`ffmpeg.exe`, `ffprobe.exe`, `yt-dlp.exe`, `auto-editor.exe`, `deno.exe`) in `{app}\tools\` plus conditional Microsoft WebView2 Evergreen Bootstrapper check (HKLM + HKCU). Works immediately on any Windows 10/11 laptop with zero first-run tool downloads.
- **Fast ~8 MB Signed Auto-Updates:** Keep `ClipFlow.exe` self-updating via our existing Ed25519 signed updater without re-downloading 120 MB of bundled media engines, plus a 1-click **"تحديث yt-dlp"** button inside Settings for future YouTube API changes.
- **Unified 2-Workspace Studio UX + Live Production Dock:** Consolidate 3 tabs into **«الاستوديو»** (Create + Inline Visual Template Editor Mode) and **«الإنتاج والنشر»** (Queue + Preview + Publish), connected by a slim always-visible bottom **Live Dock** when jobs are running or ready.
- **Customizable Automation Profiles (`AutomationProfile`):** First-class SQLite-backed user profiles bundling Channel + Template + Quality + Silence Policy + Hook Intro settings + Auto-Publish & Schedule defaults — 1-click apply per clip or as default, with full per-clip override.
- **Ponytail Ultra Discipline:** Reuse existing tested crates (`tao`, `wry`, `tray-icon`, `rfd`) and existing Rust backend/SQLite/render pipeline. Delete dead PowerShell dialog code and redundant tab plumbing; zero speculative abstractions.

### Non-Goals
- macOS or Linux installers (Windows x64 is the target platform; keep `#[cfg(windows)]` guards clean so existing non-Windows code stays compiling).
- Replacing the proven `Axum` + `SQLite` + `PipelineService` + `FFmpeg` core or rewriting the existing Template Canvas editor engine (`EditorCanvas`, `Inspector`, `LayerPanel`, `CaptionCueEditor`).
- Automatic speech-to-text transcription (ASR) or bundled paid LLM APIs (manual ChatGPT/Gemini prompt workflow + YouTube transcripts remain the model).
- Building custom WebView2 IPC protocols to replace REST/SSE (reusing our authenticated `127.0.0.1` Axum HTTP/SSE server keeps 100% of Playwright E2E, `security_tests.rs`, and browser fallback working with zero rewrite!).

### Anti-Goals (Failure even if technically working)
- Breaking headless test mode (`CLIPFLOW_NO_OPEN=1`), any of the 111 existing Rust tests, or the 26 Playwright E2E tests.
- Leaving orphan `ClipFlow.exe` processes running after the user closes the window with no active jobs.
- Opening ChatGPT/Gemini/Google OAuth inside the embedded WebView2 window (where the user isn't signed in).
- Requiring UAC admin elevation during install or breaking the Ed25519 auto-updater.

---

## 3. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| --- | --- | --- | --- |
| **1. Embedded `tao` + `wry` + `tray-icon` + `rfd` inside existing Rust binary + Bundled Inno Setup Installer** | Uses the exact official Tauri window/WebView2/tray crates directly inside `backend/Cargo.toml`, keeping `Axum` on `127.0.0.1`, Ed25519 ~8 MB updates, and bundling `{app}\tools\` in Inno Setup. | ~150 lines of native window/tray event-loop code in Rust; zero dual-project churn; preserves all 111 tests, Playwright E2E, and fast 8 MB auto-updates. | **Selected** |
| **2. Full Tauri v2 CLI wrapper (`src-tauri/`)** | Separate Tauri project wrapping backend & frontend with Tauri bundler/updater. | Same underlying WebView2 window as Approach 1, but breaks existing Ed25519 auto-updater for v2.5/v2.6 users, forces 120 MB full-bundle updates, and complicates Playwright/Rust test harness. | Rejected |
| **3. Electron shell + Rust sidecar** | Bundles Chromium + Node around Rust backend. | +120 MB installer (~240 MB total) and +250–400 MB RAM overhead on lower-end laptops during video rendering. | Rejected |

---

## 4. Architecture & Component Design

### 4.1 Native Desktop Shell (`backend/src/desktop.rs` — Windows)
- **Headless / Test Mode Preservation:** When `CLIPFLOW_NO_OPEN` is set (tests, Playwright E2E, CI), `main.rs` runs Tokio + `axum::serve` directly without creating any Win32 window or tray icon — 100% identical to v2.6.
- **Desktop Mode (default when `CLIPFLOW_NO_OPEN` is unset on Windows):**
  1. Start Tokio runtime on a dedicated background thread running `axum::serve(listener, app)` on `127.0.0.1:{port}` (binding and single-instance takeover happen before creating the window).
  2. Run `tao::event_loop::EventLoop` on the main OS thread (required by Win32/WebView2):
     - Window title: `"ClipFlow Studio"`, initial size `1360×880`, minimum size `1024×680`, centered, window icon decoded from `backend/assets/clipflow.ico`.
     - `wry::WebViewBuilder` pointing to `http://127.0.0.1:{port}/` with a persistent WebView2 user-data folder inside `%LOCALAPPDATA%\ClipFlow\webview2` (so localStorage drafts & UI state persist across updates!).
     - **External links handler (`with_new_window_req_handler` + `with_navigation_handler`):** Any navigation or `window.open` whose origin is NOT `127.0.0.1:{port}` or `localhost:{port}` (e.g., Google OAuth, ChatGPT, Gemini, GitHub Releases, YouTube) is intercepted and opened via `open::that(url)` in the user's default browser, returning `false` so WebView2 stays cleanly on ClipFlow.
     - **Embedded YouTube iframes (`www.youtube-nocookie.com` / `www.youtube.com/embed/`):** Allowed inside child iframes (only top-level navigations outside localhost are redirected to the system browser).
  3. **System Tray (`tray-icon`) & Smart Close Behavior:**
     - Tray icon using `clipflow.ico`, tooltip `"ClipFlow Studio"`, menu items: `فتح ClipFlow` (show/focus window) and `إغلاق نهائياً` (graceful shutdown + exit).
     - Clicking the window `X` button (`WindowEvent::CloseRequested`):
       - Query `PipelineService::has_active_work()` (queued/downloading/analyzing/rendering/uploading jobs).
       - If **idle** (`false`): cancel background server gracefully and exit the event loop cleanly (`ControlFlow::Exit`).
       - If **active jobs exist** (`true`): hide the window to System Tray (`window.set_visible(false)`) so active renders/uploads continue safely, and restore on tray click or second launch!
  4. **Second-Instance Window Restore:** If a user double-clicks the ClipFlow shortcut while the same version is already running (even minimized to System Tray), add `POST /api/app/focus` on localhost so the second launch signals the running instance to unhide & focus its native window instead of opening a browser tab!
  5. **WebView2 Missing Fallback:** If `WebViewBuilder::build` returns an error (e.g. stripped/broken WebView2), log the error and fall back to opening `http://127.0.0.1:{port}` in the system browser while keeping the server running.

### 4.2 Instant Native File & Folder Dialogs (`rfd`)
- Replace `open_native_folder_dialog()` and `open_native_video_dialog()` PowerShell scripts in `backend/src/api/system.rs` with `rfd::FileDialog::new()` (blocking inside `tokio::task::spawn_blocking`):
  - Folder picker: `rfd::FileDialog::new().set_title("اختر مجلد حفظ الفيديوهات").pick_folder()`.
  - Video picker: `rfd::FileDialog::new().set_title("اختر فيديو من جهازك").add_filter("Video Files", &["mp4", "mkv", "mov", "webm", "avi", "m4v", "ts"]).pick_file()`.
- Deletes ~75 lines of fragile PowerShell STA/WinForms code; opens instantaneously (<50 ms) with zero console flash and full Arabic path support.

### 4.3 All-In-One Offline Installer & Engine Maintenance
- **Bundled Tools in `installer/ClipFlow.iss`:**
  - Bundle `{#ToolsDir}\ffmpeg.exe`, `ffprobe.exe`, `yt-dlp.exe`, `auto-editor.exe`, `deno.exe` into `{app}\tools\`.
  - Bundle Microsoft's official `MicrosoftEdgeWebview2Setup.exe` (`~1.7 MB`) into `{tmp}` with `[Run]` guarded by `Check: IsWebView2RuntimeNeeded` (checking both `HKLM` WOW6432Node/native AND `HKCU` for `{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`).
  - Keep `PrivilegesRequired=lowest`, `DefaultDirName={localappdata}\Programs\ClipFlow`, `PrepareToInstall` graceful shutdown, and `[InstallDelete]`/`[UninstallDelete]` cleanup.
- **Tool Discovery & On-Demand `yt-dlp` Refresh:**
  - `tool_locator.rs` ALREADY prefers `{exe_dir}\tools\` over `%LOCALAPPDATA%\ClipFlow\tools\` and `PATH` — EXCEPT when the user updates `yt-dlp.exe` into `%LOCALAPPDATA%\ClipFlow\tools\yt-dlp.exe`!
  - **Refinement:** For `yt-dlp.exe` specifically, check `%LOCALAPPDATA%\ClipFlow\tools\yt-dlp.exe` **first** if it exists and is newer than `{exe_dir}\tools\yt-dlp.exe` (or compare mtime), so 1-click **"تحديث محرك يوتيوب (yt-dlp)"** (`POST /api/tools/update-ytdlp`) takes effect immediately even when bundled inside `{app}\tools\`!
- **Release Pipeline (`scripts/release.mjs`):**
  - Verifies all 5 tool binaries + `MicrosoftEdgeWebview2Setup.exe` exist in `staging/tools` before packaging `ClipFlow-Setup-v3.0.0.exe`.
  - Still publishes lightweight signed `ClipFlow.exe` (~8 MB) + `.sig` + `.sha256` for fast in-app auto-updates alongside `ClipFlow-Setup-v3.0.0.exe` + `.sha256`.

### 4.4 Automation Profiles (`AutomationProfile` — Backend + SQLite)
One cohesive domain model (`backend/src/domain/profile.rs`) + SQLite table `automation_profiles` + 3 REST endpoints (`/api/profiles` GET/POST, `/api/profiles/{id}` DELETE):
```ts
export interface AutomationProfile {
  id: string;
  name: string;
  isDefault: boolean;
  accountId: string | null;           // Target YouTube channel
  templateId: string | null;          // CompositionDocument templateId (null = neutral)
  quality: QualityPreset;             // e.g. "mp41080" (applies to studio batch bar)
  silencePreset: "auto" | "fast" | "off"; // applies to studio batch bar (Ponytail Ultra: no custom form churn)
  hookIntro: HookIntroConfig;         // enabled + badge + filter + transition + openingImpact + hook silence (moments always per-clip)
  autoPublish: {
    enabled: boolean;
    privacyStatus: "unlisted" | "private" | "public";
    scheduleMode: "now" | "dailySlot";
    dailyHour: string;                // e.g. "20:00" — computes next free per-channel daily slot
    defaultDescription: string;
    defaultTags: string[];
    deleteLocalAfterUpload: boolean;
  };
  updatedAt: string;
}
```
- **Smart Daily Auto-Scheduling:** When a profile has `autoPublish.enabled = true` and `scheduleMode = "dailySlot"` (e.g. `20:00`), applying the profile to rows (or adding new rows under that profile) computes concrete, visible, editable `datetime-local` timestamps staggered across consecutive days **per YouTube channel** (`clipflow_last_scheduled_ms_<accountId>`), advancing that channel's slot pointer on successful enqueue!
- **Per-Clip Override:** Applying a profile sets the bottom Action Bar's `quality` + `silencePreset` and populates each clip's channel, template, hook settings, and auto-publish settings, while keeping every control editable on each clip before clicking "ابدأ الإنتاج".

### 4.6 Resolved Architectural Decisions (Builder Check)
The following calls were settled explicitly to keep the architecture minimal, YAGNI-compliant, and conflict-free:
1. **Auto-Update Restart (`CLIPFLOW_NO_OPEN`):**
   - For **v3.0 → v3.x**, `build_update_watchdog_script` only passes `CLIPFLOW_NO_OPEN=1` when the parent process itself was launched headless (`CLIPFLOW_NO_OPEN` set — tests/CI). Normal desktop runs omit `CLIPFLOW_NO_OPEN=1` on watchdog relaunch so the updated native Desktop Window opens automatically after the old window closes.
   - For **v2.6 → v3.0** (triggered by the already-shipped v2.6 watchdog), v3.0 strictly honors `CLIPFLOW_NO_OPEN=1` so the user's open browser tab reloads cleanly onto v3.0 without popping up a duplicate window; subsequent shortcut launches open the native Desktop Window.
2. **Batch-Level Quality & Silence (Ponytail Ultra):** `quality` and `silencePreset` (`"auto" | "fast" | "off"`) stay batch-level in the bottom Action Bar (no `/api/jobs/bulk` schema break, no duplicate per-clip quality/custom-silence UI). Selecting a profile updates the bottom bar automatically.
3. **`AutomationProfile` vs. Legacy `ChannelBinding`:** Keep `/api/template-bindings` backend endpoints and SQLite table intact for backward compatibility and existing tests, but remove the redundant `"تثبيت القالب لهذه القناة"` button from the Studio card. When a profile specifies `templateId: null` (neutral), applying it sets `templateSource = "manual"` (`forceNeutral: true`) so legacy channel bindings never override an explicit neutral profile. Existing v2.6 upgrades start with an empty profile list and continue honoring saved `channel_bindings` until a profile is selected.
4. **Per-Channel `dailySlot` Allocation:** Track `lastScheduledMs` per YouTube channel (`clipflow_last_scheduled_ms_<accountId>`), compute concrete visible/editable timestamps when a profile is applied or a row is added, and advance the pointer on successful enqueue.
5. **Post-Enqueue Flow:** Clicking `"ابدأ الإنتاج"` stays in **`الاستوديو`** (resetting queued rows to a clean card) and immediately activates the bottom **Live Production Dock** with live progress and a 1-click **"فتح الإنتاج ←"** button.

### 4.5 Unified 2-Workspace Studio UX & Visual Elevation
- **Header (Single Clean Desktop Bar):**
  - Left/Start (RTL): ClipFlow Brand + `v3.0` badge.
  - Center: Clean 2-tab Studio Switcher:
    1. **`الاستوديو`** (Create, Trim, Profiles, & Inline Template Canvas)
    2. **`الإنتاج والنشر`** (Queue, Player, Publish — with live active count badge)
  - Right/End: **«بروفايلات الأوتوميشن»** quick button, Connected Channels pill, Update pill (only when update available or checking), Settings gear.
- **Workspace 1 — `الاستوديو`:**
  - **Studio Mode (Default):**
    - Top **Automation Profile Strip:** Horizontal pill chips for all saved profiles (e.g. `[مناظرات 16:9 ★] [شورتس 9:16] [+ بروفايل جديد]`). Picking a profile sets the active defaults for new clips and offers a 1-click "تطبيق على كل المقاطع".
    - **Drag-and-Drop Zone + Clip Cards:** Drag any local `.mp4`/`.mkv`/`.mov` directly onto the studio window OR paste a YouTube URL OR click "لصق ذكي" for multi-clip ChatGPT/Gemini lists.
    - Clean, decluttered Clip Card: Source + Range/Full + Timeline/Transcript toggle + concise single-line Summary Pills (`القالب` · `القناة` · `الهوك` · `النشر التلقائي`) that expand only when clicked (progressive disclosure — zero wall of inputs!).
    - Sticky bottom **Action Bar:** Quality + Silence Mode + primary gradient CTA **`ابدأ الإنتاج (N)`**.
  - **Inline Template Canvas Mode:**
    - Triggered from `"تعديل القالب"` on any clip card or `"تصميم القوالب"` in the Profile drawer.
    - Renders the full-height `TemplateStudioPage` canvas right inside the Studio with a top breadcrumb **`← رجوع للاستوديو`** (keeping all clip rows and drafts mounted/preserved).
- **Workspace 2 — `الإنتاج والنشر`:**
  - Same hardened `QueuePage` with elevated visual polish, live progress bars, in-app player, publish modal, and clean filter chips.
- **Always-Visible Bottom Live Production Dock:**
  - Appears automatically at the bottom of `الاستوديو` whenever 1+ jobs are actively running or newly ready, showing the active job title, stage, live progress bar (`overallPct%`), count of queued/ready jobs, and a 1-click **"فتح الإنتاج ←"** button.

---

## 5. What's Left to the Builder
- Exact crate patch versions (`tao`, `wry`, `tray-icon`, `rfd`) resolved via `cargo add` / `Cargo.lock` compatible with `rustc 1.100.1` on Windows x64.
- Exact CSS/Tailwind spacing, shadows, border tokens, and micro-transitions matching the Google Sans Arabic RTL aesthetic.
- Exact SQLite migration (`CREATE TABLE IF NOT EXISTS automation_profiles ...`) inside `SqliteStore::open`.
- Exact Inno Setup `[Code]` registry check & `staging/tools` fetch step for `deno.exe` and `MicrosoftEdgeWebview2Setup.exe`.

---

## 6. Verification Strategy
1. **Unit & Security Tests:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, all `111+` Rust tests (plus new tests for `AutomationProfile` CRUD, `yt-dlp` newer-override discovery, and `/api/app/focus`).
2. **Frontend & E2E:** `bun test`, `tsc --noEmit && vite build`, all `26+` Playwright mocked E2E tests (updated for the 2-workspace navigation + new Automation Profile & Live Dock tests), and `local-smoke` against the real release binary.
3. **Real Native Desktop QA:** Launch the compiled `ClipFlow.exe` desktop window (verify native WebView2 rendering, external links opening in default browser, `rfd` native dialogs, close-to-exit when idle vs minimize-to-tray when busy, second-instance window restore, and `ClipFlow-Setup-v3.0.0.exe` offline bundle install verification).

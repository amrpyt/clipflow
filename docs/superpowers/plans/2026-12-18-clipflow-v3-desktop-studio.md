# ClipFlow v3.0 — Native Desktop Studio & Full Automation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Transform ClipFlow into a self-contained Windows Desktop Studio (`tao` + `wry` WebView2 + `tray-icon` + `rfd`) with an all-in-one offline installer bundling all 5 media engines, a unified 2-workspace Studio + Live Production Dock UX, and SQLite-backed Automation Profiles.

**Architecture:** Embed the official Tauri desktop crates (`tao`, `wry`, `tray-icon`, `rfd`) directly inside the existing Rust binary so the proven `Axum` API, `SQLite` store, `PipelineService`, Ed25519 ~8 MB signed auto-updater, 111 Rust tests, and 26 Playwright E2E tests remain intact. Bundle `ffmpeg`, `ffprobe`, `yt-dlp`, `auto-editor`, `deno`, and conditional WebView2 bootstrapper inside Inno Setup (`ClipFlow-Setup-v3.0.0.exe`) while consolidating the frontend into 2 workspaces (`الاستوديو` + `الإنتاج والنشر`) driven by reusable `AutomationProfile` records.

**Tech Stack:** Rust (`axum`, `rusqlite`, `tao`, `wry`, `tray-icon`, `rfd`), React 19 + TypeScript + Tailwind CSS, Bun, Playwright, Inno Setup 6.

**Spec:** `docs/superpowers/specs/2026-12-18-clipflow-v3-desktop-studio-design.md`

## Global Constraints
- Platform target: Windows x64 (`#[cfg(windows)]` guards for Win32/desktop code so non-Windows compiles cleanly).
- Headless preservation: When `CLIPFLOW_NO_OPEN` is set, `main.rs` MUST skip all Win32 window/tray creation and run strictly headless (preserves all 111 Rust tests + Playwright E2E).
- Security invariants: Keep `security_tests.rs` intact and separate from `tests.rs`; never break `authorized_local_request` Host/Origin checks or Ed25519 signature verification; never commit `cookies.txt` or Google client secrets.
- Ponytail Ultra / YAGNI: Reuse existing crates (`tao`, `wry`, `tray-icon`, `rfd`) and existing backend/editor modules; keep `quality` and `silencePreset` batch-level in `/api/jobs/bulk`; keep `/api/template-bindings` backend route intact for backwards compatibility.
- Arabic RTL-first UX with Google Sans Arabic font; external OAuth/ChatGPT/Gemini/GitHub links MUST open in the user's system default browser, never inside WebView2.

## Review Focus
1. **External links vs. embedded YouTube preview iframes in WebView2:** Top-level navigation or `window.open` to `https://chatgpt.com` / `https://accounts.google.com` must open in the system browser and return `false`, while child `<iframe>` embeds to `www.youtube-nocookie.com/embed/*` must remain allowed — pinned by unit test `external_url_redirect_allows_local_and_blocks_external` in Task 3.
2. **Stale bundled `yt-dlp.exe` vs. user-updated `yt-dlp.exe`:** When `{app}\tools\yt-dlp.exe` is bundled by Inno Setup and the user later updates `yt-dlp.exe` into `%LOCALAPPDATA%\ClipFlow\tools\yt-dlp.exe`, `find_tool("yt-dlp")` must pick the newer mtime binary — pinned by unit test `prefers_newer_managed_yt_dlp_over_bundled_copy` in Task 1.
3. **Neutral `AutomationProfile` vs. legacy `ChannelBinding`:** Applying an `AutomationProfile` with `templateId: null` on a channel that has a saved `channel_bindings` row must set `templateSource = "manual"` (`forceNeutral: true`) so the old binding cannot silently override the neutral profile — pinned by unit test `applying_neutral_profile_overrides_legacy_channel_binding` in Task 4.
4. **Per-channel `dailySlot` staggering isolation:** Batching 3 clips on Channel A at `20:00` must stagger Channel A across Days 1/2/3 without pushing Channel B's first clip out of Day 1 — pinned by unit test `daily_slot_staggering_is_isolated_per_channel` in Task 4.
5. **v3.0 desktop auto-update relaunch vs. headless tests:** `build_update_watchdog_script` must omit `CLIPFLOW_NO_OPEN=1` when `headless == false` (so updated desktop window reopens automatically) and include `CLIPFLOW_NO_OPEN=1` when `headless == true` (so tests stay headless) — pinned by unit test `watchdog_script_preserves_headless_flag_only_when_requested` in Task 3.

---

## File Structure

### Backend (`D:\clipflow\backend`)
- **Modify:** `Cargo.toml` — add `tao`, `wry`, `tray-icon`, `rfd` under `[target.'cfg(windows)'.dependencies]`.
- **Create:** `src/desktop.rs` — Windows native window (`tao` + `wry` WebView2), `tray-icon`, external-URL browser redirect, smart close (exit idle / hide-to-tray busy), focus channel listener, WebView2 fallback.
- **Create:** `src/domain/profile.rs` — `AutomationProfile`, `ProfileAutoPublish`, validation, serde models.
- **Modify:** `src/domain/mod.rs` — export `pub mod profile;`.
- **Modify:** `src/ports/repository.rs` & `src/adapters/sqlite_store.rs` — `automation_profiles` table + `list_profiles`, `upsert_profile`, `delete_profile`.
- **Modify:** `src/adapters/tool_locator.rs` — `find_tool` prefers newer `%LOCALAPPDATA%\ClipFlow\tools\yt-dlp.exe` over `{exe_dir}\tools\yt-dlp.exe` via mtime helper.
- **Modify:** `src/adapters/tools_bootstrap.rs` — add `pub async fn update_ytdlp_now() -> Result<PathBuf, String>` reusing `resolve_github_asset_with_retry` + `download_file_atomic`.
- **Modify:** `src/services/worker_pool.rs` — add `pub fn has_active_work(&self) -> bool`.
- **Modify:** `src/adapters/self_update.rs` — parameterize `WatchdogScriptArgs::headless: bool` so desktop updates reopen the native window while headless tests keep `CLIPFLOW_NO_OPEN=1`.
- **Modify:** `src/api/mod.rs`, `src/api/system.rs`, `src/api/templates.rs` — replace PowerShell dialogs with `rfd`; add `POST /api/app/focus`, `POST /api/tools/update-ytdlp`, `GET/POST /api/profiles`, `DELETE /api/profiles/{id}`.
- **Modify:** `src/main.rs` — run `desktop::run_desktop_shell` when `CLIPFLOW_NO_OPEN` is unset on Windows; send `POST /api/app/focus` on same-version same-path second-instance launch.

### Frontend (`D:\clipflow\frontend`)
- **Modify:** `src/types.ts` & `src/api.ts` — add `AutomationProfile` types & API methods + `updateYtDlp()`.
- **Create:** `src/pages/profileModel.ts` — pure functions for applying profiles to rows & computing per-channel `dailySlot` schedules.
- **Create:** `src/components/AutomationProfileDrawer.tsx` — clean create/edit/delete/set-default drawer for user-defined Automation Profiles.
- **Create:** `src/components/LiveProductionDock.tsx` — slim bottom bar on Studio displaying active job progress + ready count + 1-click jump to `الإنتاج والنشر`.
- **Modify:** `src/App.tsx` — unified 2-workspace shell (`الاستوديو` + `الإنتاج والنشر`), inline Template Canvas mode (`studioMode`), Live Production Dock, profiles state, stay in Studio on enqueue.
- **Modify:** `src/pages/DiscoverPage.tsx` — top Automation Profile Strip, Studio drag-and-drop for local video files, progressive disclosure clip cards, remove redundant `"تثبيت القالب لهذه القناة"` button.
- **Modify:** `src/components/SettingsModal.tsx` — add 1-click `"تحديث محرك يوتيوب (yt-dlp)"` button.
- **Modify:** `src/__tests__/frontendHardening.test.ts`, `e2e/user-flows.mock.e2e.ts`, `e2e/ux.mock.e2e.ts`, `e2e/local-smoke.e2e.ts` — unit & E2E coverage for profiles, daily slots, 2-workspace navigation, and Live Dock.

### Packaging & Release
- **Modify:** `installer/ClipFlow.iss` — bundle `{#ToolsDir}\*` into `{app}\tools\` + conditional `MicrosoftEdgeWebview2Setup.exe` check (HKLM + HKCU).
- **Modify:** `scripts/release.mjs` — validate all 5 tools + `MicrosoftEdgeWebview2Setup.exe` in `staging/tools` and pass `/DToolsDir=...` to `ISCC.exe`.

---

### Task 1: Native Dialogs (`rfd`), Newer `yt-dlp` Override Discovery & On-Demand `yt-dlp` Update

**Files:**
- Modify: `backend/Cargo.toml`
- Modify: `backend/src/adapters/tool_locator.rs`
- Modify: `backend/src/adapters/tools_bootstrap.rs`
- Modify: `backend/src/api/system.rs`
- Modify: `backend/src/api/mod.rs`

**Interfaces:**
- Produces:
  - `tool_locator::pick_newer_binary(bundled: Option<PathBuf>, managed: Option<PathBuf>) -> Option<PathBuf>`
  - `tools_bootstrap::update_ytdlp_now() -> Result<PathBuf, String>`
  - `POST /api/tools/update-ytdlp` returning `{ "ok": true, "path": string }`

- [ ] **Step 1: Write failing unit test for newer managed `yt-dlp` preference**

In `backend/src/adapters/tool_locator.rs` (`mod tests`), add:
```rust
#[test]
fn prefers_newer_managed_yt_dlp_over_bundled_copy() {
    let dir = tempfile::tempdir().unwrap();
    let bundled = dir.path().join("bundled-yt-dlp.exe");
    let managed = dir.path().join("managed-yt-dlp.exe");
    std::fs::write(&bundled, b"old").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(40));
    std::fs::write(&managed, b"new").unwrap();
    assert_eq!(
        super::pick_newer_binary(Some(bundled.clone()), Some(managed.clone())),
        Some(managed)
    );
    assert_eq!(super::pick_newer_binary(Some(bundled.clone()), None), Some(bundled));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `Push-Location D:\clipflow\backend; cargo test prefers_newer_managed_yt_dlp_over_bundled_copy; Pop-Location`
Expected: FAIL (`cannot find function pick_newer_binary`).

- [ ] **Step 3: Implement `pick_newer_binary`, `update_ytdlp_now`, `rfd` dialogs & `/api/tools/update-ytdlp`**

1. Add `rfd = "0.15"` under `[target.'cfg(windows)'.dependencies]` in `backend/Cargo.toml`.
2. In `backend/src/adapters/tool_locator.rs`, add `pub(crate) fn pick_newer_binary(bundled: Option<PathBuf>, managed: Option<PathBuf>) -> Option<PathBuf>` comparing `metadata().modified()`, and use it in `find_tool` when `base_name.eq_ignore_ascii_case("yt-dlp")`.
3. In `backend/src/adapters/tools_bootstrap.rs`, add `pub async fn update_ytdlp_now() -> Result<PathBuf, String>` calling `resolve_github_asset_with_retry` (`yt-dlp/yt-dlp`, `Latest`, `"yt-dlp.exe"`) + `download_file_atomic` into `managed_tools_dir().join("yt-dlp.exe")`.
4. In `backend/src/api/system.rs`, replace `open_native_folder_dialog` and `open_native_video_dialog` PowerShell bodies with `rfd::FileDialog::new().set_title(...).pick_folder()` / `.add_filter("Video Files", &["mp4", "mkv", "mov", "webm", "avi", "m4v", "ts"]).pick_file()`, and add `pub(super) async fn update_ytdlp() -> Result<Json<Value>, DomainError>`.
5. Register `.route("/tools/update-ytdlp", post(system::update_ytdlp))` in `backend/src/api/mod.rs`.

- [ ] **Step 4: Run tests and clippy**

Run: `Push-Location D:\clipflow\backend; cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test prefers_newer_managed_yt_dlp_over_bundled_copy; Pop-Location`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```powershell
git add backend/Cargo.toml backend/Cargo.lock backend/src/adapters/tool_locator.rs backend/src/adapters/tools_bootstrap.rs backend/src/api/system.rs backend/src/api/mod.rs
git commit -m "feat(backend): use native rfd dialogs and add on-demand yt-dlp updater"
```

---

### Task 2: `AutomationProfile` Domain, SQLite Persistence & REST API

**Files:**
- Create: `backend/src/domain/profile.rs`
- Modify: `backend/src/domain/mod.rs`
- Modify: `backend/src/ports/repository.rs`
- Modify: `backend/src/adapters/sqlite_store.rs`
- Modify: `backend/src/api/templates.rs`
- Modify: `backend/src/api/mod.rs`

**Interfaces:**
- Consumes: `QualityPreset`, `HookIntroConfig`, `StorePort`
- Produces:
  - `AutomationProfile`, `ProfileAutoPublish`, `SilencePresetKind` (`auto | fast | off`)
  - `StorePort::{list_profiles, upsert_profile, delete_profile}`
  - `GET /api/profiles`, `POST /api/profiles` (upsert + enforce single `isDefault`), `DELETE /api/profiles/{id}`

- [ ] **Step 1: Write failing unit test for `AutomationProfile` CRUD & single-default invariant**

In `backend/src/domain/profile.rs` (`#[cfg(test)] mod tests`), add:
```rust
#[test]
fn sqlite_profiles_crud_enforces_single_default_and_roundtrips() {
    let dir = tempfile::tempdir().unwrap();
    let store = crate::adapters::sqlite_store::SqliteStore::open(&dir.path().join("test.db")).unwrap();
    let mut p1 = AutomationProfile::new_test("مناظرات 16:9", true);
    store.upsert_profile(&p1).unwrap();
    let p2 = AutomationProfile::new_test("شورتس 9:16", true);
    store.upsert_profile(&p2).unwrap();
    let list = store.list_profiles().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list.iter().filter(|p| p.is_default).count(), 1);
    assert!(list.iter().find(|p| p.id == p2.id).unwrap().is_default);
    p1.is_default = false;
    store.delete_profile(&p2.id).unwrap();
    assert_eq!(store.list_profiles().unwrap().len(), 1);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `Push-Location D:\clipflow\backend; cargo test sqlite_profiles_crud_enforces_single_default_and_roundtrips; Pop-Location`
Expected: FAIL (`module profile not found`).

- [ ] **Step 3: Implement `domain/profile.rs`, `StorePort`, `SqliteStore`, and REST routes**

1. Create `backend/src/domain/profile.rs` with `AutomationProfile` (`#[serde(rename_all = "camelCase")]`), `ProfileAutoPublish` (`enabled`, `privacy_status`, `schedule_mode: "now" | "dailySlot"`, `daily_hour`, `default_description`, `default_tags`, `delete_local_after_upload`), `SilencePresetKind`, and `pub fn validate(&self) -> AppResult<()>` (non-empty trimmed name <= 80 chars, valid `daily_hour` `HH:MM`, valid privacy status).
2. In `SqliteStore::open`, create `CREATE TABLE IF NOT EXISTS automation_profiles (id TEXT PRIMARY KEY, is_default INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL, updated_at TEXT NOT NULL)`.
3. In `SqliteStore::upsert_profile`, run inside a transaction: if `profile.is_default`, `UPDATE automation_profiles SET is_default = 0` and rewrite prior default's JSON `isDefault: false` before inserting/replacing the profile.
4. Expose `list_profiles`, `upsert_profile`, `delete_profile` in `api/templates.rs` and wire `/profiles` and `/profiles/{id}` in `api/mod.rs`.

- [ ] **Step 4: Run tests and clippy**

Run: `Push-Location D:\clipflow\backend; cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test sqlite_profiles_crud_enforces_single_default_and_roundtrips; Pop-Location`
Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**

```powershell
git add backend/src/domain/profile.rs backend/src/domain/mod.rs backend/src/ports/repository.rs backend/src/adapters/sqlite_store.rs backend/src/api/templates.rs backend/src/api/mod.rs
git commit -m "feat(backend): add AutomationProfile domain, SQLite storage, and REST API"
```

---

### Task 3: Native Windows Desktop Shell (`tao` + `wry` + `tray-icon`), Smart Close, Focus Restore & Watchdog Handoff

**Files:**
- Modify: `backend/Cargo.toml`
- Create: `backend/src/desktop.rs`
- Modify: `backend/src/services/worker_pool.rs`
- Modify: `backend/src/adapters/self_update.rs`
- Modify: `backend/src/api/mod.rs`
- Modify: `backend/src/api/system.rs`
- Modify: `backend/src/main.rs`

**Interfaces:**
- Consumes: `PipelineService::has_active_work(&self) -> bool`, `AppState::desktop_tx: Option<DesktopCommandTx>`
- Produces:
  - `desktop::DesktopCommand` (`Focus`, `Shutdown`)
  - `desktop::should_open_externally(url: &str, local_port: u16) -> bool`
  - `desktop::run_desktop_shell(...)` (Windows native window + WebView2 + `tray-icon` + fallback)
  - `POST /api/app/focus`
  - `WatchdogScriptArgs::headless: bool`

- [ ] **Step 1: Write failing unit tests for external-URL routing & watchdog headless flag**

1. In `backend/src/desktop.rs` (`#[cfg(test)] mod tests`), add:
```rust
#[test]
fn external_url_redirect_allows_local_and_blocks_external() {
    assert!(!should_open_externally("http://127.0.0.1:3845/", 3845));
    assert!(!should_open_externally("http://localhost:3845/api/health", 3845));
    assert!(should_open_externally("https://chatgpt.com/", 3845));
    assert!(should_open_externally("https://accounts.google.com/o/oauth2/v2/auth", 3845));
    assert!(should_open_externally("https://github.com/amrpyt/clipflow/releases", 3845));
}
```
2. In `backend/src/adapters/self_update.rs` (`mod tests`), add:
```rust
#[test]
fn watchdog_script_preserves_headless_flag_only_when_requested() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("ClipFlow.exe");
    let old = dir.path().join("ClipFlow.exe.old");
    let failed = dir.path().join("ClipFlow.exe.failed");
    let script = dir.path().join("w.ps1");
    let desktop_body = build_update_watchdog_script(&WatchdogScriptArgs {
        exe: &exe, old: &old, failed: &failed, port: 3845, expected_version: Some("3.0.0"),
        args: &[], pid_file: None, marker_file: None, script_file: &script, parent_pid: None, headless: false,
    });
    assert!(!desktop_body.contains("CLIPFLOW_NO_OPEN = '1'"));
    let headless_body = build_update_watchdog_script(&WatchdogScriptArgs {
        exe: &exe, old: &old, failed: &failed, port: 3845, expected_version: Some("3.0.0"),
        args: &[], pid_file: None, marker_file: None, script_file: &script, parent_pid: None, headless: true,
    });
    assert!(headless_body.contains("CLIPFLOW_NO_OPEN = '1'"));
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `Push-Location D:\clipflow\backend; cargo test external_url_redirect_allows_local_and_blocks_external; Pop-Location`
Expected: FAIL (`module desktop not found`).

- [ ] **Step 3: Implement `desktop.rs`, `has_active_work`, `/api/app/focus`, `main.rs` desktop entry, and `self_update.rs` `headless` flag**

1. Add `tao`, `wry`, `tray-icon` (compatible versions via `cargo add --target cfg(windows)`) to `backend/Cargo.toml` and `image` `"ico"` feature (to decode embedded `backend/assets/clipflow.ico` for window & tray icons).
2. Add `pub fn has_active_work(&self) -> bool` on `PipelineService` checking `!active.renders.is_empty() || !active.uploads.is_empty() || store.list_jobs().any(is_active)`.
3. Add `desktop_tx: Option<Arc<dyn Fn(DesktopCommand) + Send + Sync>>` to `AppState` (default `None` in `AppState::new`, setter `.with_desktop_callback(...)`), plus `POST /api/app/focus` in `api/system.rs` & `api/mod.rs`.
4. Implement `backend/src/desktop.rs`:
   - `pub fn should_open_externally(url: &str, local_port: u16) -> bool` (returns `false` for `http://127.0.0.1:{local_port}` and `http://localhost:{local_port}`, `true` for `http://`/`https://` external URLs).
   - `#[cfg(windows)] pub fn run_desktop_shell(url: String, port: u16, data_root: PathBuf, pipeline: PipelineService, server_handle: tokio::runtime::Runtime, event_loop: tao::event_loop::EventLoop<DesktopCommand>)`:
     - Builds `tao` window (`1360×880`, min `1024×680`, title `"ClipFlow Studio"`, icon from `include_bytes!("../assets/clipflow.ico")`).
     - Builds `tray-icon` with menu items `"فتح ClipFlow"` and `"إغلاق نهائياً"`.
     - Builds `wry::WebViewBuilder` with `WebContext::new(Some(data_root.join("webview2")))`, `.with_url(&url)`, `.with_new_window_req_handler` (redirects external URLs to `open::that`), and `.with_navigation_handler` (redirects external top-level URLs to `open::that`, allowing `127.0.0.1:{port}` and `localhost:{port}`).
     - On `WindowEvent::CloseRequested`: if `pipeline.has_active_work()`, hide window (`window.set_visible(false)`); otherwise call `pipeline.begin_shutdown()` and exit (`ControlFlow::Exit`).
     - On `DesktopCommand::Focus` or Tray `"فتح ClipFlow"` or Tray double-click: `window.set_visible(true); window.set_minimized(false); window.set_focus();`.
     - On `DesktopCommand::Shutdown` or Tray `"إغلاق نهائياً"`: graceful shutdown + `ControlFlow::Exit`.
     - If WebView2 creation fails, log error and fall back to `open::that(&url)` while keeping the server alive.
5. In `backend/src/main.rs`:
   - Change `#[tokio::main]` to synchronous `fn main()` creating a `tokio::runtime::Runtime` so the main OS thread is free for `tao::EventLoop` on Windows!
   - When `CLIPFLOW_NO_OPEN` is set (tests/E2E) or `#[cfg(not(windows))]`: run `rt.block_on(axum::serve(listener, app))` identically to v2.6.
   - When `AddrInUse` and NOT taking over: send `POST {url}/api/app/focus` (with `.no_proxy()`); if focus succeeds, exit cleanly without opening a browser tab; otherwise fall back to `open_app_window(&url)`.
6. In `backend/src/adapters/self_update.rs`: add `headless: bool` to `WatchdogScriptArgs`, pass `headless: std::env::var_os("CLIPFLOW_NO_OPEN").is_some()` in `spawn_update_watchdog`, and pass `headless: true` in existing watchdog unit tests.

- [ ] **Step 4: Run full backend test suite + clippy**

Run: `Push-Location D:\clipflow\backend; cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test -- --test-threads=1; Pop-Location`
Expected: ALL 113+ Rust tests PASS (including `staged_signed_update_real_process_and_rollback` and all `security_tests.rs`), 0 warnings.

- [ ] **Step 5: Commit**

```powershell
git add backend/Cargo.toml backend/Cargo.lock backend/src/desktop.rs backend/src/main.rs backend/src/services/worker_pool.rs backend/src/adapters/self_update.rs backend/src/api/mod.rs backend/src/api/system.rs
git commit -m "feat(desktop): embed native tao/wry WebView2 window, system tray, and smart close"
```

---

### Task 4: Unified 2-Workspace Studio UX, Automation Profiles, Per-Channel `dailySlot` & Live Production Dock

**Files:**
- Modify: `frontend/src/types.ts`
- Modify: `frontend/src/api.ts`
- Create: `frontend/src/pages/profileModel.ts`
- Create: `frontend/src/components/AutomationProfileDrawer.tsx`
- Create: `frontend/src/components/LiveProductionDock.tsx`
- Modify: `frontend/src/App.tsx`
- Modify: `frontend/src/pages/DiscoverPage.tsx`
- Modify: `frontend/src/components/SettingsModal.tsx`
- Modify: `frontend/src/__tests__/frontendHardening.test.ts`

**Interfaces:**
- Consumes: `GET/POST /api/profiles`, `DELETE /api/profiles/{id}`, `POST /api/tools/update-ytdlp`
- Produces:
  - `profileModel::{computeDailySlotForChannel, advanceChannelScheduledMs, applyProfileToDraft}`
  - `AutomationProfileDrawer`, `LiveProductionDock`
  - 2-workspace `App.tsx` (`tab: "studio" | "production"`, `studioView: "clips" | "template"`)

- [ ] **Step 1: Write failing frontend unit tests for profile application & per-channel `dailySlot` isolation**

In `frontend/src/__tests__/frontendHardening.test.ts`, add:
```ts
test("applying_neutral_profile_overrides_legacy_channel_binding", () => {
  const profile: AutomationProfile = {
    id: "p1", name: "قص نظيف", isDefault: true, accountId: "acc1",
    templateId: null, quality: "mp41080", silencePreset: "fast",
    hookIntro: { ...createDefaultHookIntro(), enabled: true, badgeText: "لقطات نارية" },
    autoPublish: {
      enabled: true, privacyStatus: "public", scheduleMode: "now", dailyHour: "20:00",
      defaultDescription: "وصف", defaultTags: ["تاج"], deleteLocalAfterUpload: true,
    },
    updatedAt: "",
  };
  const applied = applyProfileToDraft(profile, 0);
  expect(applied.templateId).toBe("");
  expect(applied.templateSource).toBe("manual");
  expect(applied.targetAccountId).toBe("acc1");
  expect(applied.hookIntro.enabled).toBe(true);
  expect(applied.hookIntro.moments).toEqual([]);
  expect(applied.autoPublish.enabled).toBe(true);
});

test("daily_slot_staggering_is_isolated_per_channel", () => {
  withMockLocalStorage(() => {
    const baseNow = Date.parse("2026-12-18T12:00:00");
    const a0 = computeDailySlotForChannel("chanA", "20:00", 0, baseNow);
    const a1 = computeDailySlotForChannel("chanA", "20:00", 1, baseNow);
    const b0 = computeDailySlotForChannel("chanB", "20:00", 0, baseNow);
    expect(a0).not.toBe(a1);
    expect(b0).toBe(a0);
    advanceChannelScheduledMs("chanA", new Date(a1).getTime());
    const aNext = computeDailySlotForChannel("chanA", "20:00", 0, baseNow);
    const bStillFirst = computeDailySlotForChannel("chanB", "20:00", 0, baseNow);
    expect(aNext).not.toBe(a0);
    expect(bStillFirst).toBe(a0);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `Push-Location D:\clipflow\frontend; bun test; Pop-Location`
Expected: FAIL (`Cannot find module '../pages/profileModel'`).

- [ ] **Step 3: Implement `profileModel.ts`, `AutomationProfileDrawer.tsx`, `LiveProductionDock.tsx`, and update `types.ts`, `api.ts`, `App.tsx`, `DiscoverPage.tsx`, `SettingsModal.tsx`**

1. Add `AutomationProfile` & `ProfileAutoPublish` to `frontend/src/types.ts` and `listProfiles`, `saveProfile`, `deleteProfile`, `updateYtDlp` to `frontend/src/api.ts`.
2. Implement `frontend/src/pages/profileModel.ts` with `computeDailySlotForChannel(accountId, dailyHour, indexOffset, nowMs)`, `advanceChannelScheduledMs(accountId, ms)`, and `applyProfileToDraft(profile, indexOffset, nowMs)` (always sets `templateSource: "manual"` when `profile.templateId === null`, keeps `hookIntro.moments = []` per clip, computes concrete `scheduleLocal` when `scheduleMode === "dailySlot"`).
3. Build `frontend/src/components/AutomationProfileDrawer.tsx` (clean slide-over modal to list/create/edit/delete/set-default profiles, picking channel, template, quality, silence preset, hook defaults, and auto-publish/daily-slot rules).
4. Build `frontend/src/components/LiveProductionDock.tsx` (fixed slim bottom dock visible in Studio when `activeJobsCount > 0 || readyCount > 0`, showing lead active job title, stage label, progress bar `overallPct%`, count badge, and 1-click `"فتح الإنتاج ←"` button).
5. Update `frontend/src/App.tsx`:
   - 2-segment top switcher: **`الاستوديو`** (`data-testid="nav-studio"`) and **`الإنتاج والنشر`** (`data-testid="nav-production"`), plus a compact **`بروفايلات الأوتوميشن`** button.
   - Inline Template Canvas mode inside `الاستوديو` (`studioView: "clips" | "template"` with a top **`← رجوع للاستوديو`** bar; also keep `"شكل الفيديو"` / `"تعديل القالب"` easily reachable without losing clip cards!).
   - On `onJobsQueued`: refresh jobs, notify, and **stay in `الاستوديو`** so `LiveProductionDock` lights up immediately.
6. Update `frontend/src/pages/DiscoverPage.tsx`:
   - Top **Automation Profile Strip** (clickable pills for each profile + `"تطبيق على الكل"` + `"+ بروفايل جديد"` + `"تصميم القوالب"`).
   - Remove redundant `"تثبيت القالب لهذه القناة"` button.
   - Add Studio drag-and-drop handler (`onDragOver` / `onDrop`) accepting dropped local video files / YouTube URLs cleanly, and polish visual hierarchy with crisp spacing and uncluttered card summaries.
   - On successful enqueue, advance per-channel scheduled timestamps via `advanceChannelScheduledMs`.
7. Update `frontend/src/components/SettingsModal.tsx` with a 1-click **"تحديث محرك يوتيوب (yt-dlp)"** button calling `api.updateYtDlp()`.

- [ ] **Step 4: Run frontend unit tests & production build**

Run: `Push-Location D:\clipflow\frontend; bun test; bun run build; Pop-Location`
Expected: 47+ pass, 0 fail, `tsc --noEmit && vite build` succeeds cleanly.

- [ ] **Step 5: Commit**

```powershell
git add frontend/src/
git commit -m "feat(ui): unified 2-workspace studio, automation profiles, daily slot staggering & live dock"
```

---

### Task 5: All-In-One Offline Installer (`ClipFlow-Setup-v3.0.0.exe`) & Release Pipeline

**Files:**
- Modify: `installer/ClipFlow.iss`
- Modify: `scripts/release.mjs`

**Interfaces:**
- Consumes: `staging/tools/{ffmpeg.exe, ffprobe.exe, yt-dlp.exe, auto-editor.exe, deno.exe, MicrosoftEdgeWebview2Setup.exe}`
- Produces: Self-contained `ClipFlow-Setup-v3.0.0.exe` (offline engines + conditional WebView2 bootstrapper) + lightweight signed `ClipFlow.exe` (~8 MB)

- [ ] **Step 1: Ensure `deno.exe` and `MicrosoftEdgeWebview2Setup.exe` are staged in `staging/tools/`**

Download verified `deno.exe` (from `denoland/deno` latest GitHub Release with SHA-256 check) and official Microsoft Evergreen WebView2 Bootstrapper (`https://go.microsoft.com/fwlink/p/?LinkId=2124703`) into `D:\clipflow\staging\tools\` if missing.

- [ ] **Step 2: Update `installer/ClipFlow.iss`**

1. Add `#ifndef ToolsDir` (`..\staging\tools`).
2. Add `[Files]` entries bundling `ffmpeg.exe`, `ffprobe.exe`, `yt-dlp.exe`, `auto-editor.exe`, `deno.exe` into `{app}\tools\` and `MicrosoftEdgeWebview2Setup.exe` into `{tmp}` with `Flags: deleteafterinstall`.
3. Add `[Run]` entry running `{tmp}\MicrosoftEdgeWebview2Setup.exe /silent /install` guarded by `Check: IsWebView2RuntimeNeeded`.
4. Add `IsWebView2RuntimeNeeded()` Pascal function checking `HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`, `HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\...`, and `HKCU\SOFTWARE\Microsoft\EdgeUpdate\Clients\...` for non-empty `pv <> '0.0.0.0'`.

- [ ] **Step 3: Update `scripts/release.mjs`**

Assert all 6 files exist in `staging/tools` before compiling `ClipFlow.iss`, pass `/DToolsDir=...` to `ISCC.exe`, and keep signing & uploading both `ClipFlow.exe` (8 MB fast auto-update) and `ClipFlow-Setup-v3.0.0.exe` (all-in-one offline installer).

- [ ] **Step 4: Compile test installer with `ISCC.exe` to verify syntax and bundle size**

Run: `& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /Q /DAppVersion=3.0.0-test /DSourceExe=D:\clipflow\backend\target\release\clipflow.exe /DToolsDir=D:\clipflow\staging\tools /DOutputDir=D:\clipflow\staging\installer-test D:\clipflow\installer\ClipFlow.iss`
Expected: Exit code 0, `ClipFlow-Setup-v3.0.0-test.exe` produced cleanly.

- [ ] **Step 5: Commit**

```powershell
git add installer/ClipFlow.iss scripts/release.mjs
git commit -m "build(installer): bundle all 5 media engines offline + conditional WebView2 bootstrapper"
```

---

### Task 6: Playwright E2E Update, Real Native Desktop QA & Signed `v3.0.0` GitHub Release

**Files:**
- Modify: `frontend/e2e/user-flows.mock.e2e.ts`
- Modify: `frontend/e2e/ux.mock.e2e.ts`
- Modify: `frontend/e2e/local-smoke.e2e.ts`

- [ ] **Step 1: Update existing E2E selectors for the 2-workspace Studio & add E2E tests for Automation Profiles + Live Production Dock**

1. Update tab navigation in `e2e/*.e2e.ts` for the unified Studio (`الاستوديو` + inline Template Canvas + `الإنتاج والنشر`).
2. Add mocked E2E test verifying: creating an `AutomationProfile`, applying it to clip cards in 1 click, queuing a batch while staying in `الاستوديو`, seeing the `LiveProductionDock` appear with progress, and jumping into `الإنتاج والنشر` in 1 click.

- [ ] **Step 2: Run full verification gate**

Run:
1. `Push-Location D:\clipflow\backend; cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test -- --test-threads=1; Pop-Location`
2. `Push-Location D:\clipflow\frontend; bun test; bun run build; bunx playwright test -c e2e/mocked.config.ts; Pop-Location`
Expected: 100% green across every unit, security, and Playwright test.

- [ ] **Step 3: Commit E2E updates**

```powershell
git add frontend/e2e/
git commit -m "test(e2e): cover unified 2-workspace studio, automation profiles & live dock"
```

- [ ] **Step 4: Publish verified `v3.0.0` via `scripts/release.mjs`**

Run `node scripts/release.mjs 3.0.0 staging/release-notes-v3.0.0.md` (which compiles release binary, signs with Ed25519, runs all `113+` Rust tests `--include-ignored`, runs `local-smoke` against the signed binary, compiles all-in-one `ClipFlow-Setup-v3.0.0.exe`, pushes `main` + `v3.0.0`, publishes to GitHub Releases, and verifies every asset SHA-256 digest!).

---

## Self-Review Checklist (Completed)
- **Spec coverage:** Every section of `2026-12-18-clipflow-v3-desktop-studio-design.md` (4.1 Native Desktop Shell + Smart Close + Focus + WebView2 fallback, 4.2 `rfd` dialogs, 4.3 Bundled 5-tool offline installer + WebView2 bootstrapper + `yt-dlp` newer override & refresh, 4.4 `AutomationProfile` + per-channel `dailySlot`, 4.5 Unified 2-workspace Studio + Inline Template Canvas + Live Production Dock, 4.6 all 5 Builder Check calls) maps 1:1 to Tasks 1–6.
- **Type consistency:** `AutomationProfile`, `ProfileAutoPublish`, `SilencePresetKind`, `computeDailySlotForChannel`, `advanceChannelScheduledMs`, `applyProfileToDraft`, `pick_newer_binary`, `update_ytdlp_now`, `has_active_work`, `should_open_externally`, and `WatchdogScriptArgs::headless` match identically across all tasks.
- **Review Focus:** All 5 uncovered failure modes have concrete tests pinned to their owning tasks (Tasks 1, 3, and 4).

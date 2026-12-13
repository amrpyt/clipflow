# ClipFlow UX
Goal — approved redesign for clips, templates and queue on codex/clipflow-ux.
Constraints — preserve portable installation, data and publishing safeguards. No live uploads.
Changed — approved spec and plan under docs/superpowers, backend/src/api/mod.rs and adapters/yt_dlp.rs, frontend/src App, api, types, index.css, three pages, editor toolbar/canvas and frontend/e2e harness, editor, local smoke and UX tests.
Verification — frontend build and 36 unit tests passed, 22 mocked browser tests passed, 99 Rust tests passed including ignored FFmpeg integration. RTL checked at 1366, 1024 and CSS zoom 125%. One 500-job baseline 1915 ms/28278 DOM nodes. Post-change runs 220–370 ms/1733–1734 nodes. Local synthetic data only. Full jobs list still fetched.
Review — fixed stale keyboard save, retained editor session, guarded new drafts, propagated cancellation to metadata and FFmpeg child processes.
Remaining — Windows release, isolated browser/render smoke and pixel checks. No live YouTube test.
Next command — Set-Location backend; cargo build --release

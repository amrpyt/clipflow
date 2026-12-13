# ClipFlow UX
Goal — approved direction 2, redesign clips, editor and queue with real preview.
Constraints — preserve data, portable build and existing workflows. No real publishing.
Changed — this tracker, approved design and docs/superpowers/plans/2026-12-14-clipflow-ux.md.
Builder review passed. Design approved. Branch codex/clipflow-ux. Native execution chosen. Changed backend/src/api/mod.rs, frontend/src App, api, types, index.css, editor toolbar/canvas, three pages, isolatedHarness and ux.mock.e2e. Rust 97 pass, 1 ignored. UI 36 unit tests passed. Baseline 500 jobs 1915 ms/28278 nodes. Remaining — verify SSE race fix, responsive screenshots, build and independent review.
Next command — Set-Location frontend; bun run test:e2e:ui

2026-12-14 — verified build, 20 mocked browser and 36 unit tests passed, Rust 98 passed / 1 ignored. yt_dlp preview now selects 720p over 144p. Queue 220–310ms and 1733–1734 nodes. Reviewed RTL and zoom. Next — independent review and cargo build --release.

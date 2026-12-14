# ClipFlow UX
Goal — approved redesign for clips, templates and queue merged into main.
Constraints — preserve portable installation, data and publishing safeguards. No live uploads.
Changed — approved spec and plan under docs/superpowers, backend/src/api/mod.rs and adapters/yt_dlp.rs, frontend/src App, api, types, index.css, three pages, editor toolbar/canvas and frontend/e2e harness, editor, local smoke and UX tests.
Verification — frontend build and 36 unit tests passed, 23 mocked browser tests passed, 99 Rust tests passed including ignored FFmpeg integration. RTL checked at 1366, 1024 and CSS zoom 125%. One 500-job baseline 1915 ms/28278 DOM nodes. Post-change runs 168–370 ms/1733–1734 nodes. Local synthetic data only. Full jobs list still fetched.
Review — fixed stale keyboard save, retained editor session, guarded new drafts, propagated cancellation to metadata and FFmpeg child processes.
Final review cleared all four findings. Draft decisions now precede editing.
Pre-release UX build verified. Isolated local smoke passed with caption white pixels 0/101/0. Synthetic metadata and real FFmpeg frame test passed for blue at 1.25s, red at 2.75s, final red and rejection at 5s. No live YouTube request or publish. Screenshots in staging/ClipFlow-UX-review.
Release v2.4.0 — backend/Cargo.toml, Cargo.lock and version-aware security test. Verified locked Windows build, 99 Rust tests (two threads), 36 unit tests, 23 mocked browser flows and isolated local render. Manual unsigned distribution with SHA-256. No publishing to YouTube.
Complete — v2.4.0 published as the latest public GitHub release from 7ccd72d. Both asset digests verified. The public Windows download matched the tested binary byte-for-byte by SHA-256. Merged branch deleted and temporary QA outputs removed. Prior untracked hardening materials preserved.
Remaining — none for this release. Future verification command — gh release view v2.4.0 -R amrpyt/clipflow

Signed updates — goal: one manual bootstrap release and one-command future publication. Keep private key outside Git, protected by the publisher Windows account. Preserve independent GitHub digest and signature verification, health check, rollback and portable data.
Changes — backend updater test. Remaining — pin public key, secure signing script, release build, validate signature and publish v2.4.1.
Next command — cargo test --locked published_binary_matches_pinned_key
Windows publisher key created under current-user DPAPI outside the repository. Public key pinned in backend/release-public-key.hex. Added scripts/release.mjs, README and version 2.4.1. Mocked Chrome suite 23 passed. Next command — node scripts/release.mjs 2.4.1 staging/v241-notes.md

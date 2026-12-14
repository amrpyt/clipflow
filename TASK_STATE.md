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

Signed updates complete — v2.4.1 published from main. The private key is protected outside Git by Windows DPAPI for the publisher account. Public key pinned in backend/release-public-key.hex. Release automation in scripts/release.mjs and README. Bootstrap by manually installing v2.4.1 once.
Verification — 100 Rust tests including real signature and changed digest, 36 unit tests, 23 mocked browser flows, isolated Windows smoke. All three public files downloaded and verified against local artifacts. Rust verifier also passed against public downloads. No upgrade on a live installation.
Remaining — none. Next check — gh release view v2.4.1 -R amrpyt/clipflow
Cloud publishing complete — private Windows build and separate signing job verified by dry run. Desktop launcher checked the signed artifact and skipped duplicate publication. Existing local DPAPI signing remains available. No public release during setup. Next check — gh release view -R amrpyt/clipflow

## Hook preview
Goal — preview edited moments, opening impact and smooth joins. Preserve portable data.
Files — hook domain/compiler, API, UI types, panel, preview URL and tests.
DiscoverPage passes local files to the hook panel. Verified frontend build, 37 UI tests, 99 backend tests and 5 focused FFmpeg/compiler tests. Local API smoke confirmed the impact and color return. Browser reference sampled through 40s. Remaining — visual review on real footage and live YouTube preview. Next command — cd backend; cargo test hook_compiler -- --include-ignored.
Glitch trial — hook domain/compiler, UI types and panel updated. New hooks default to monochrome, glitch and impact. 37 frontend and 5 hook tests passed. Isolated trial launched on 39847. Next check — Invoke-RestMethod http://127.0.0.1:39847/api/health

## Real YouTube timeline
Goal — replace guessed duration and transcript bars with real duration, synchronized playback, low bitrate audio peaks and bounded reuse. Preserve concurrent hook changes, user sessions and running installation.
Reproduction — archived live WWhZHBF8hJw returned missing duration from yt-dlp with and without configured session. YouTube embed reported 11759 seconds, playback error 150 (login required). Simplified global memory guidance.
Steps — failing metadata and browser checks, audio endpoint, player and cache, real and isolated QA.
Changed backend yt_dlp, clip, api and frontend Timeline, MediaTimeline, DiscoverPage, api, types, isolatedHarness, timeline mock. Metadata test and 25 browser checks passed. Final release candidate staging/ClipFlow-Timeline.exe. Three targeted UI checks passed after handle separation and local cut preservation. Controlled 6s audio gave 240 peaks with silent center. Actual archived live WWhZHBF8hJw in isolated Chrome: analysis 6s, 11759s total, cursor 5879.5s, audio denied and player login required. Evidence staging/timeline-result.png. Not published. Remaining — verify media with authorized access or matching local source. Next check — cd frontend; bun run test:e2e:ui timeline.mock
Full hook preview — updated hook panel, URL builder, tests, API and compiler. Trial on 39848 uses separate data. 38 UI tests passed. Live local test verified 3 moments, skipped gaps, one hit, 2s main and no queue changes. YouTube unverified. Next check — cargo test hook_compiler -- --include-ignored

## Release preference
For ClipFlow, publish completed, tested changes directly to main and signed GitHub Releases without asking again. Keep unrelated work separate.
2.4.2 — 1b1526c pushed, publisher 49307564961 started. Next — verify signed artifact and publish.
2.4.2 published as latest. Publisher 49307564961 passed, signature verified locally and all three public digests matched. No release steps pending.

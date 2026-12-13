# ClipFlow UX Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Preview the actual source while designing and keep batch work responsive.

**Architecture:** Keep source selection transient in React. Use the validated Rust preview endpoint for raw and composed frames. Keep queue history compatible and bound rendered rows.

**Tech Stack:** React, TypeScript, Rust, SQLite, Playwright.

**Spec:** docs/superpowers/specs/2026-12-14-clipflow-ux-design.md

## Global Constraints
Arabic RTL desktop, LTR time and URLs. Preserve templates, local files, publishing safeguards and drafts. No changes to dist-portable or real publishing.

## Review Focus
No fake success, duplicate overlays, stale images, lost edits or automatic uploads. Keep existing controls reachable.

### 1. Frames
- [x] Reproduce missing source and fallback in backend/src/api/mod.rs tests. Run cargo test preview from backend.
- [x] Extend EditorPreviewBody with optional raw mode. Validate timestamp and source, return extraction errors for explicit sources, preserve demo for absent sources. Verify PNG output.
### 2. Editor
- [x] Add failing frontend/e2e preview flow with stub PNG, cancellation and retry.
- [x] Connect src/api.ts, pages/TemplateStudioPage.tsx and editor/EditorCanvas.tsx. Separate base frame from final preview. Update toolbar and responsive panel layout.
- [x] Verify midpoint, bounds, stale results and edit invalidation via bun run test:e2e:ui.
### 3. Clips
- [x] Test tab roundtrip and selected template in frontend/e2e.
- [x] Connect App.tsx and DiscoverPage.tsx via transient source selection. Preserve row inputs, guard dirty template, simplify optional controls and expose batch summary.
- [x] Verify existing import, hook and duplicate-submit flows.
### 4. Queue
- [x] Measure 500 mocked jobs before changes. Add failed load, recovery and missed-event tests.
- [x] Update backend/src/api/mod.rs stream and frontend/src/api.ts, App.tsx, QueuePage.tsx. Coalesce reloads, retain latest progress, isolate timers, bound rows and clarify uncertain uploads.
- [x] Repeat measurement and check global counts and filter navigation.
### 5. Verification
- [x] Run cargo test, bunx tsc --noEmit, frontend unit and mocked browser suites. Inspect screenshots at 1366×768, 1024×768 and 125% zoom.
- [x] Review git diff --check and record results, timings and remaining risks in TASK_STATE.md.

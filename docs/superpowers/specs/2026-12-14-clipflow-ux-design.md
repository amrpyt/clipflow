# ClipFlow desktop UX redesign

## Intent and scope
An Arabic-speaking operator preparing multiple clips needs to see the actual crop and branding before spending time processing a batch. Keep the existing three tabs, React UI, Rust service, portable data and template formats. Preserve current features including local files, hooks, captions, scheduling, account selection and manual publishing. No new team management, calendar, analytics, full video playback or automatic publication. Never change dist-portable or use real publishing in QA.

## Approaches
1. Polish controls in place. Fastest, but leaves repeated input and a crowded clip form.
2. Redesign the existing workflow around an editable preview, focused clip cards and actionable queue. Selected by the owner for a professional experience without replacing the application. Costs additional state and integration tests.
3. Add a production management platform. Adds collaboration but expands scope before the core workflow is proven.

## Interaction design
Use the existing light theme, one primary action per task, readable Arabic labels, consistent spacing and visible keyboard focus. Keep timecodes, URLs and numbers LTR. Retain the current navigation and avoid resetting draft state during tab changes. Distinguish progress, failure and success with text and icons. Keep destructive actions separate.

### 1. Video appearance
Top bar shows template, save state, undo, redo, aspect ratio and save. Center the largest possible canvas between layers on the right and selected layer properties on the left. Collapse secondary panels into drawers on narrow widths. Keep the canvas unobstructed by notifications. Preserve drag, resize, crop, reorder, opacity, import and export.

Place a source selector, time field and “معاينة لقطة من الفيديو” directly above the canvas. Offer eligible clip titles with ranges and manual supported YouTube URL entry. Open from a clip with its source and resolved template selected. Protect unsaved edits before switching templates. Never silently replace a chosen source. With no source, label the demo clearly. Local clips retain editing and export with a clearly stated demo limitation in this phase.

Proposed defaults — use the midpoint of the selected range, or zero for a pasted URL. Accept fractional absolute source seconds within [start,end), reject invalid times before extraction. No network request until explicit preview. The selected frame stays in the base video layer during edits. Use the existing compositor for a separately labelled final still on demand. Never apply overlays twice. A still represents template layout, not time-dependent effects or the entire export.

Pass source and time in transient app state, never in saved templates. Reuse validated media extraction for a raw PNG and the existing composition preview for final verification. Explicit real requests must fail visibly on metadata, extraction or write failure. Preserve demo behavior only for absent sources. Use bounded requests, discard stale responses, revoke replaced URLs and clean temporary files. Invalidate the final still on edit, both stills on source/time change. Show loading, retry and actionable Arabic errors.

### 2. Clips
Show source, range, title, resolved template and destination first. Expose advanced options progressively with an active-settings summary. Keep bulk paste, duplicate and per-clip overrides. A direct editor shortcut preserves all rows on return. Saving a template must not silently rebind channels. Show count, quality and processing action together without covering the last row. Identify invalid rows inline before batch submission and preserve duplicate-submit protections.

### 3. Queue
Keep stage filters and total counts. Show title, destination, status, progress and next available action in compact rows. Expand for details and secondary controls. Separate uncertain uploads from ordinary failures with explicit reconciliation before retry. Preserve cancellation and publishing safeguards. Distinguish initial loading, failed load with retry, stale results, empty queue and empty filter.

Use bounded visible rows, isolate elapsed timers to active rows and coalesce refreshes. Preserve global counts even when rows are hidden. Keep the existing jobs API compatible. On missed events or reconnect resync from authoritative state without overwriting newer updates. Measure large-history behavior before deciding whether server pagination warrants a separate migration.

## Proof and discretion
Start with failing tests for real frame selection, invalid ranges, extraction failure and stale responses. Use deterministic media fixtures and mocked accounts. Compare an identifiable source frame and rendered crop/logo against expected pixels. Exercise tab return, unsaved edits, job failure/recovery and uncertain uploads. Run existing UI tests, typecheck and relevant Rust tests. Inspect RTL screenshots at 1366×768 and 1024×768, keyboard navigation and 125% zoom. Compare 500-job queue updates before and after with identical fixtures. Record timings and limitations. No live uploads.

Builder chooses component boundaries, exact spacing, breakpoints, request limits and test fixtures within existing conventions. Implement in the order above. Each stage must preserve existing workflows before moving on.

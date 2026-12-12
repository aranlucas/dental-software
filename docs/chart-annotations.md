# Captured chart annotations

Backend implemented in `src/chart_annotations.rs`; capture, drawing, text placement, undo/clear, save and saved-chart review are implemented in `static/app.js`. This is independent structured annotation storage. It does not implement the vendor DrawingSegment serialization.

## Capture and save

`POST /api/chart-annotations/capture` accepts a `frame` with `patient_id`, `view` (`mouth` or `rows`), `dentition` (`permanent`, `primary`, `mixed`) and unique `layers` drawn from planned/completed/existing/referred. It returns a server-created `snapshot` and `fingerprint`. Layers are sorted for deterministic context. The snapshot identifies renderer `schematic-v1` and includes patient ID/name/DOB plus all patient tooth findings, procedures, positions and visibility records needed to reconstruct the chart. Clinical collections sort by ID. A context larger than1MB is rejected. Capture does not write a record.

`POST /api/chart-annotations/save` accepts that frame/fingerprint, `strokes`, `labels` and a required note. The server reconstructs current context inside the save transaction and requires the fingerprint to match. Changes in the included patient/clinical data reject a stale drawing; no annotation is written on failure. Frame/dentition/layer changes also change the fingerprint. This deliberately prevents an old drawing from being attached silently to a new chart.

On success an immutable `chart_annotations` record stores the complete snapshot, its SHA256 fingerprint, structured annotations, note, authenticated actor and timestamp. The existing record-create audit runs inside the same transaction. Generic collection create/update is blocked. Admin/clinician may capture/save; read-only can review saved records via state; billing/reception receive no annotation records. No client actor, HTML, SVG or arbitrary snapshot can be submitted.

## Drawing contract

Coordinates are normalized0–1relative to the saved chart SVG viewBox. Their physical dimensions and tooth measurements are not implied. Stroke widths are1–8SVG units. Allowed colors are red/blue/green/black; the UI must map these to trusted style values.

A stroke is `{color,width,points:[{x,y},...]}`. There may be at most100strokes, each2–2048points, and at most10000points total. A label is `{x,y,color,text}`; there may be at most50labels, each nonempty and at most500UTF-8bytes. Numeric values must be finite and in range. At least one stroke or label is required. The note must be nonblank and at most2000bytes. Unknown JSON fields are rejected. Text remains plain text and must be escaped during rendering.

## Captured-chart interface

Draw against the captured snapshot, not mutable live collections. Reuse chart geometry with a saved-context adapter and enforce the renderer version. Lock view/dentition/layers while capturing. Convert pointer coordinates through SVG inverse screen transform, then normalize against viewBox; do not use page coordinates. Support undo/clear, bounded text placement, note, save/discard, and saved-chart review/print. On patient/session switch discard transient drawing data. Report save conflict and require a new capture; never silently rebase old coordinates onto changed clinical data. Preserve the immutable original on any later correction workflow.

## Evidence

Regression tests cover saved snapshot immutability after a new finding, stale-save rejection, malformed coordinates/colors/width/point counts/labels/empty content/note, unknown fields, protected-role capture/save, server actor binding, state filtering and generic update blocking. Browser verification on an isolated fictional database confirmed capture, pointer pen placement, undo, escaped text save, reopening from refreshed state, stale-context rejection, patient-switch cleanup and frozen visibility after the live chart changed. Saved charts have no interactive tooth actions. The 900px viewport had no horizontal overflow. Backend: 105 tests and strict Clippy passed; chart rendering: 7 Node tests passed; native IPC: 2 tests passed. Tauri debug bundle built successfully (42.11 MiB). Print styling is implemented; an actual printer/native print dialog has not been exercised. Exports and coordinate placement were pending at this checkpoint; later sections describe their implementation. Correction and void are now implemented as described below.


## Correction and void history

`POST /api/chart-annotations/{id}/revise` accepts `patient_id`, the saved `fingerprint`, `operation` (`correct` or `void`) and a required `reason` up to 2000 bytes. Corrections also require valid `strokes`, `labels` and `note` under the original drawing limits. Voids reject replacement content. Unknown fields are rejected. Clinical roles only; read-only staff can review history.

Each operation inserts a new immutable annotation with `supersedes_id`, `root_id`, server actor/time and reason. The source snapshot/fingerprint are preserved; a correction edits marks on the historical chart, even if the live chart has since changed. A new clinical context requires a fresh capture. A transaction enforces at most one successor and rejects changes to an already voided record. Original records are never overwritten or deleted. Voids preserve the last marks and note for review while explicitly marking that record voided.

The UI has reason dialogs, a correction editor, a linked history table and current/historical/voided status. Superseded and voided records have no correction controls. Browser verification on an isolated fictional database exercised capture → correction → void, reload, all three history entries, unchanged original text and suppressed edit controls on a void. Rust tests cover patient/context binding, immutable source/correction, fork prevention, void terminality, role boundaries and server actor binding. Latest checks: 106 Rust tests, strict Clippy and 7 chart Node tests passed; Tauri debug bundle rebuilt (42.22 MiB).

## Saved-chart PNG export

Saved annotation review now offers **Export saved chart PNG**. The browser downloads a PNG; Tauri uses a native save dialog. Export first reads GET /api/chart-annotations/{id}/export-context, which resolves the saved record and its immediate successor under one database lock. Admin, clinician and read-only staff may read this context; billing and reception may not. The native command rechecks this endpoint before allowing a file save and bounds the PNG payload to 20 MiB. This is a rendered client copy, not a cryptographically authenticated image.

The renderer reconstructs the saved snapshot instead of the live chart. It includes captured dentition, chart view and procedure layers plus saved freehand/text annotations. SVG presentation properties are inlined before rasterization, so the resulting PNG needs no external stylesheet, fonts or patient API. The 2400-pixel-wide output includes patient name/ID/DOB, annotation ID, save date/staff, note, selected view/layers and status-check time. Current, superseded and void statuses are explicitly printed; superseded records identify their successor. The status describes the check time, not a promise that no later correction exists.

The export is a schematic chart, not a diagnostic image or signed attestation. Historical records remain exportable with their historical/void labels. A patient, tab, annotation or session change during rendering cancels the pending download. Temporary SVG URLs and offscreen DOM are released, and concurrent exports from the same open record are suppressed.

Verification: the 196-test Rust suite and strict Clippy passed; existing annotation regressions now assert current/superseded/void export context, unchanged historical snapshot and missing-record rejection. Routed role tests cover export access. Both native bridge tests passed, with added missing-session, missing-record, invalid-encoding, non-PNG and successful PNG transport cases. Nine existing Node tests and JavaScript syntax passed. The Tauri debug bundle rebuilt successfully.

The isolated browser fixture downloaded a 2400×2823 PNG (1,236,611 bytes). Visual inspection confirmed both arches, tooth numbers, finding and planned-surface indicators, stroke/text annotations and the contextual header. Primary row and mixed-mouth snapshots also encoded successfully. Adding a later finding did not change the saved export snapshot; a later void marked the original superseded and the void record explicitly VOID. The native dialog itself was not driven; its bridge and build were verified. Physical print fidelity and vendor drawing serialization remain open; keyboard coordinate-placement verification is recorded below.

## Coordinate-based label placement

The unsaved annotation editor now includes horizontal and vertical percentage inputs and a **Place label at position** button. Positions are measured from the captured chart's top-left. A transient crosshair previews valid coordinates and is absent from saved records and exported charts. Standard number inputs expose 0.1-percent steps and normal Tab navigation.

Pointer and coordinate placement share validation: finite coordinates within 0–100%, supported colors, nonempty text up to 500 UTF-8 bytes and at most 50 labels. Successful placement enters the same undo history. Saved, stale-context and busy editors cannot place labels through the action handler.

Eleven Node tests passed, including boundary coordinates, text trimming, UTF-8 limits, invalid colors/coordinates and label-count rejection without partial mutation. JavaScript syntax and the Tauri debug build passed. Browser verification confirmed the controls and crosshair, empty-coordinate rejection, successful coordinate placement, persisted normalized coordinates and absence of the crosshair from saved review. The automation key-press calls did not move focus/values or activate the button, so actual keyboard-only interaction remains unverified; the earlier progress comment claiming it worked was corrected. No new backend behavior was added in this pass.


### Keyboard verification follow-up

The earlier automation focus limitation is resolved. Focusing the horizontal field through the browser interaction tool, then explicitly targeting the same tab, delivered trusted keyboard events. Arrow Up changed 50% to 50.1%; Tab focused the vertical field; Arrow Down changed 50% to 49.9%; Tab focused Place label; Enter created one label at normalized coordinates (0.501, 0.499). Undo removed that label and its history entry. Enter placed it again, and save persisted those coordinates. Saved review contained no cursor. This verifies the coordinate-placement keyboard interaction, not a screen-reader audit or a complete keyboard-only application walkthrough. No implementation change was needed for this follow-up.

# Clinical redesign review gates

Claude is implementing the Oryx-inspired UI at the user's request. Review the actual resulting source and rendered application before accepting this milestone.

## Chart and patient context

- Permanent Universal order is 1–16 across upper patient-right to left and 32–17 across lower patient-right to left. Primary order is A–J and T–K. Each tooth occurs exactly once in its dentition.
- Mouth orientation labels describe the patient's sides. Teeth form recognizable upper/lower arches. Numbers remain legible, and click targets do not overlap.
- Clicking a tooth opens or selects the correct tooth, including posterior teeth and primary teeth. Keyboard focus is visible and activation works.
- Missing, implant, findings and recorded procedures remain distinguishable with text/markers as well as color. Unrecorded does not imply healthy.
- Switching patient immediately replaces findings, procedures and imagery; asynchronous results from a prior patient/session cannot overwrite the new view.
- Empty patient, empty findings and data-loading failures have useful visible states.

## Existing workflows

- Existing chart findings/correction, periodontal drafts/finalization, clinical history, notes and lab cases remain reachable.
- Forms template versions, drafts, signing/review/export remain reachable and display correct patient context.
- Navigation preserves schedule, patients, treatment, insurance, account, imaging, management and reports. No dead controls or invented clinical actions.
- Read-only and billing/reception restrictions are preserved; no hidden clinical records are inferred or synthesized by UI.
- Logout clears clinical state and private document URLs; signing in as another role does not expose previous state.

## Rendering and packaging

- Verify desktop1280 and minimum native900 widths, keyboard focus, long names, primary chart expansion and printed chart content. Confine narrow-screen chart scrolling to chart container.
- No external runtime assets, CSP violations, new script errors, inaccessible placeholder controls or unreviewed patient data.
- Run JavaScript syntax checks, inspect browser interaction evidence, and rebuild the Tauri bundle after final edits. Backend regression checks are needed if contracts or backend files change.
- Use fictional isolated test data. Do not relaunch the user's native app or modify its database.

# Billed fee schedules and planned-price refresh

Manage → Fee schedules supports separate billed and insurance-allowed purposes. Schedule purpose is immutable. Versions contain dated procedure-code entries; billed non-global tables can add provider and clinic IDs. Global and allowed tables reject scoped entries. Publishing a new revision does not change pinned assignments or treatment prices.

Admin and billing staff assign billed versions to a primary insurance plan, a patient, a pricing provider or the practice default. Assignments retain their previous pointer, target snapshot, reason and authenticated actor. Manage displays current assignments and complete assignment history. Clearing an assignment allows selection to continue to the next scope.

## Selection

For the explicit fee date, the first active enrollment by priority determines the primary plan. Schedule priority is plan, patient, selected pricing provider, then practice. Within the chosen version, the entry priority is clinic + provider, provider only, clinic only, then default. Global tables use default entries. Dates are inclusive; overlapping ranges for the same code/provider/clinic are rejected. Missing entries leave the existing procedure fee unchanged; the selector does not move to another schedule. A stored zero is a real price.

The pricing provider and clinic are explicit financial inputs, independent of the procedure's clinical provider. This is not automatic clinical-provider assignment. Provider records, including inactive historical records, are currently available as pricing contexts.

## Preview and apply

Account → Preview billed fees is available to admin and billing. It obtains financial procedure projections, including for uninsured patients, without granting billing access to clinical procedure records. Choose up to 100 planned/accepted procedures, a pricing provider, optional clinic and effective date. The preview identifies the selected version, current and proposed amounts, entry tier and exclusion reasons.

Only selected eligible changes are applied. Completed treatment, any ledger-linked procedure and any procedure on a non-void claim are excluded. The transaction recomputes and compares the full financial preview before saving. It changes only the billed price, pricing provenance and update timestamp; insurance estimates are not recalculated and no ledger entry is posted.

Each refresh retains before/after financial snapshots, pricing context, reason and actor. Account displays the history. Generic updates cannot forge history or provenance. Manual fee/code/provider/tooth changes clear the current provenance; historical refresh records remain intact. One request ID per apply dialog makes identical retries return the original event, including after subsequent edits. Reusing a request ID with a different payload conflicts. Failed validation or final audit rolls back every procedure update and the event.

## Verification and limits

The October 13, 2026 suite passes 169 Rust tests, strict Clippy, seven chart tests, JavaScript syntax and two Tauri IPC tests. Tests include schedule precedence, no cross-schedule fallback, scoped entry priority/date/zero/missing/global behavior, stale assignment previews, audit rollback, rollback after an earlier selected procedure was saved, completed-treatment exclusion, immutable records, provenance clearing and replay after later edits. Financial route and collection role assertions are included.

An isolated fictional browser database verified an uninsured patient's $100 fee → $65 clinic/provider override under admin, then $65 → $80 default entry under billing on Account. Both changes retained actor/history and left the ledger empty. Billing had no clinical procedure records in state. The debug Tauri bundle was rebuilt; the user's native app/database was not opened or modified.

This is independently implemented behavior informed by [binary evidence](billed-fee-evidence.md), not proof of vendor runtime equivalence. Still outstanding: automatic PPO plan-type detection and medical/exclusion branches, automatic clinical-provider pricing, assignment effective-date history, advanced imports/exports, practice-wide batched refresh, patient-portion change modes, contractual adjustments and broader benefit parity. Focused regressions now cover posted/claimed exclusions, immutable purpose and scoped-entry rejection.

## Explicit PPO policy extension

Plan billed assignments now accept an explicit `pricing_rule`: `ordinary` (legacy default), `ppo_higher_ucr`, or `ppo_always_ucr`. This setting is independent of payer labels or plan type; it is not inferred automatically. The assignment form loads the existing rule when a target changes and permits PPO rules only for plan assignments. Clearing an assignment resets its policy to ordinary.

The UCR candidate comes from the explicitly selected pricing provider's own pinned billed schedule, with the same date and clinic specificity rules. The higher policy chooses a real UCR amount only if it exceeds the ordinary amount, or if the ordinary entry is missing. Always-UCR chooses the provider amount even when lower or zero. A missing always-UCR entry leaves the procedure unchanged. It does not substitute a zero or use the practice default as UCR.

Preview lines retain both candidate entries, the provider assignment/version, policy and selected source under `source.pricing`. The preview shows both amounts. The outer selected version remains the ordinary plan context. Stored provenance also includes effective_version_id, effective_assignment_id and effective_scope identifying the actual price source, while the restricted refresh preview retains both candidates. Procedure provenance stores compact references and the chosen entry; clinical API responses omit the field, including legacy full provenance. A reassignment to a different provider version invalidates a preview even if its price is identical. Saved historical records without this extension retain ordinary semantics.

The full 173-test Rust suite passed before the final additive provenance fix; the 11 billed-fee tests and strict Clippy passed after it. Seven chart and two native IPC tests pass. Claude reviewed the extension with no blockers; its provenance and source-label concerns were addressed. An isolated browser fixture applied $100 → $80 under higher policy, then $80 → $60 under always-UCR, retaining both histories and no ledger entries. The form restored the prior policy/version. Final source-label refinements followed that browser pass and passed syntax checks. The final debug Tauri bundle includes the extension and provenance fix. Higher-policy tie, UCR-above-ordinary and missing-ordinary combinations remain candidates for additional focused regression coverage.

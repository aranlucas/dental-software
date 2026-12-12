# Versioned allowed fee schedules

Manage → Fee schedules provides reusable, immutable fee tables for insurance planning. Admin and billing staff create revisions and assign versions to plans; read-only staff can inspect tables and history. This feature controls allowed-fee inputs in estimates, not the practice's billed procedure prices.

## Fee definitions and assignments

A version has a name, source/reason, authenticated actor, previous version ID and revision number. Each entry has a normalized procedure code, integer-cent fee, inclusive start date and optional inclusive end date. Zero is a real allowed fee. Up to 2,000 entries may appear in a revision; overlapping dates for the same code are rejected. Revisions replace the complete fee table and preserve prior versions.

The editor accepts one line per entry: `code, dollars, YYYY-MM-DD, optional end date`. This is a simple pasteable entry format, not a general quoted-CSV importer. Codes use ASCII letters/digits, dots and hyphens, up to 24 characters; all input codes normalize to uppercase.

Plan assignments pin an exact immutable version, including an older version if explicitly selected. A new schedule revision does not automatically change any assigned plan. Assigning or clearing a version requires the full current plan snapshot and a reason; before/after snapshots and the actor are retained. Clearing an assignment returns estimates to billed-fee inputs. Generic plan writes cannot alter the assignment pointer, and all three fee collections reject generic writes.

Because insurance verification captures full plan context, assigning a different version marks prior plan-benefit reviews and related enrollment-eligibility reviews as changed. This is intentional and disclosed in the assignment dialog. Publishing an unassigned revision has no such effect. A fee assignment is current configuration, not a service-date history of the plan's assignments.

## Estimate selection and provenance

Both single-plan and coordinated estimates select the pinned version's entry by procedure code and service date. The allowed basis is the lesser of scheduled and billed fee. Results retain schedule/version IDs, name, revision, exact dated entry, scheduled cents and whether the fee was capped. Missing codes or dates fall back to billed fees with an explicit `billed_fee_missing_schedule_entry` source. No assignment uses the `billed_fee` source. A coordinated estimate's explicit manual allowed fee overrides its schedule and is identified as `manual_allowed_fee`.

The allowed basis feeds deductible, coinsurance and coordination calculations. It never changes the billed procedure, posts a charge or infers a contractual write-off. The single-plan result's `patient_cents` remains billed fee minus insurance for API compatibility; the screen labels it **Remaining billed amount — before contractual adjustments**. For example, a $100 billed procedure with an $80 allowed fee and 80% coverage produces a $64 insurance estimate and $36 remaining billed amount before contractual adjustments. It does not automatically write off the $20 fee difference.

Estimate forms send the plan snapshot they displayed. Both APIs reject a changed snapshot; plans with assigned schedules require `expected_plan`. Coordinated requests carry it per coverage. Existing no-assignment API clients may omit it. Claims retain their billed-line snapshots and captured plan/version pointer; historical versions cannot be edited.

## APIs and guarantees

- `GET /api/insurance/fee-schedules`: schedules, all versions, assignment history and current plans.
- `POST /api/insurance/fee-schedules`: `schedule_id` (null for new), `expected_version_id` (null for new), `name`, `fees`, `reason`.
- `POST /api/insurance/fee-schedules/assign`: `plan_id`, full `expected` plan, `version_id` (null to clear), `reason`.

Dedicated transactions include the final audit event. Failed audit writes roll back root/version creation or assignment/event/plan updates. Stale revisions and assignments conflict; unchanged revisions/assignments are rejected. Revisions and assignment history currently load as a complete catalog without pagination.

## Verification and remaining work

Regression tests cover pinning versus publication, stale versions/plans, complete before/after assignment snapshots, immutable history, inclusive dates, explicit zero, missing-entry fallback, billed caps, single-plan estimates, coordinated/manual overrides, financial role access, generic-write denial and audit rollback. Browser validation created two versions and pinned revision 1: publishing revision 2 changed no estimate, and the displayed $80 allowed basis yielded $64 insurance at 80% for a $100 procedure, with an empty ledger.

Billed schedules, patient/provider/plan assignments, clinic/provider entries and selected planned-treatment preview/apply are now implemented separately; see [billed fees](billed-fees.md). Remaining fee work includes practice-wide batched refresh, richer import/export, assignment effective-date history, alternate benefits, contractual write-off policy and full vendor calculation parity. This independently implemented feature does not claim Open Dental runtime equivalence.

Final validation: 162 Rust tests, strict Clippy, 7 chart tests, 2 native IPC tests and JavaScript syntax passed. After the review-driven wording and assignment assertions, the focused fee tests and Clippy passed again and the final Tauri debug bundle rebuilt at 47.03 MiB. Browser assignment to revision 2 changed both estimate paths from $64 to $48, rejected the prior plan snapshot and retained two assignment events. The fixture was signed out and its isolated server stopped.

A subsequent binary pass separates billed schedule selection from allowed-fee planning and identifies provider/clinic precedence, date defaults, PPO/UCR behavior and refresh boundaries. See [billed-fee evidence](billed-fee-evidence.md) for the evidence behind billed-price refresh.

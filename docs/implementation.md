# Implementation and verification ledger

## Baseline

The seven public modules are the starting inventory, not proof of exhaustive product parity. Trial-only static evidence cannot establish behavior of external integrations or Windows device drivers. Each feature needs an explicit acceptance scenario before it is marked complete.

## Initial independent implementation

Patient create/edit and lookup; scheduling create/status/cancel and conflict detection; procedure charting and treatment priority; atomic completion and charge posting; append-only notes; ledger charges/payments/adjustments; files; tasks; recall due dates; audit events; consistent SQLite snapshot export.

## Next passes

1. Verify each initial workflow through API regressions and browser interaction; document constraints.
2. Expand family invariants, coverage estimates, payment allocations and statement semantics beyond the initial insurance enrollment and immutable treatment snapshots.
3. Add structured clinical findings, perio, prescriptions, lab cases, consent and imaging operations.
4. Expand the initial manual claims lifecycle with allocations, aging and reporting; external transmission remains a separate integration acceptance test.
5. Add staff permissions, operator audit, database migrations, multi-workstation concurrency and backup/restore verification.
6. Expand feature inventory against trial metadata and available public docs; prove coverage requirement by requirement.

## Deliberate implementation choices

Rust backend plus embedded browser UI provides a runnable Mac development surface without requiring the Windows trial runtime. SQLite supports a local development practice. No Open Dental source code, compiled business library, CDT descriptions or ADA claim artwork is embedded in the app. Demonstration procedure codes are explicitly named DEMO-*.

## Verified milestone — 2026-10-12

The shared Rust library passes 21 regression tests; strict Clippy passes. Two Tauri IPC tests pass, including patient creation and backup export with no HTTP listener. A macOS debug app bundle was built and launched; the native WKWebView visibly rendered the seeded schedule through IPC.

Browser interaction verified insurance enrollment, procedure completion, immutable saved treatment snapshots, manual claim progression and insurance receipts, and appointment-attached procedure completion without duplicate billing. A 390px viewport had no page-level horizontal overflow. Native file-save dialogs and native print output still require direct verification.

The desktop has its own app-data database and does not share the browser demonstration database by default. Raw binaries remain in `.research/`. Actual API reverse engineering is a separate workstream: initial metadata inspection is not proof of endpoint behavior or business-rule equivalence. The user's follow-up prompted deeper assembly-level API dispatch and method-body inspection.

Patient demographics now include separate name/address/contact/preference/status fields. Family head/dependent rules reject cycles, dependent guarantors, and implicit movement of a head with dependents. The family endpoint computes a signed balance from family ledger records. These are independent Enamel rules and do not yet reproduce all Open Dental family-transfer semantics.

Static API reconstruction now includes actual method bodies: see [API research](api-research.md) and [patient dispatch evidence](patient-api-evidence.md). Recovered request parsing and endpoint dispatch are not yet implemented as a drop-in compatibility interface.

## Scheduling and storage milestone — 2026-10-12

Shared backend now has provider/operatory catalogs, dated working windows and blockouts, and paginated `GET /api/scheduling/slots` searches (1–14 days, duration 5–480 minutes). New appointments validate active catalog names and matching configured windows; patient/provider/room conflicts are checked again at save. Suggestions do not reserve capacity. Schedule edits cannot remove coverage from existing covered future appointments or block a booked interval. Introducing shifts permits preexisting appointments outside those shifts to remain; future writes use the configured constraints.

Appointment confirmation is independent of visit status, with audit and server-owned transition timestamps. SQLite schema migrations record versions and atomically convert legacy `confirmed` appointments to `scheduled` plus `confirmation=confirmed`; repeated initialization preserves data, and future schema versions are rejected. The UI includes day/week views, filters, calendar setup, availability and slot booking.

29 backend regression tests pass, including migration idempotence, confirmation independence, API slot search and stale-slot rejection. Two desktop IPC tests and strict Clippy for both crates pass. These independent scheduling rules are not a claim of Open Dental API or algorithm compatibility.

## Allocation-aware billing milestone — 2026-10-12

Rust accounts module now provides explicit payment/credit-to-charge allocations and audited reversals. A transaction validates both ledger signs, patient ownership, available source credit, and unpaid target amount. The ledger remains unchanged by allocation and reversal; effective dates and reversal dates are server-controlled. Reversal history is retained and repeated reversal is rejected. The account endpoint supports service-date-based as-of reports, explicit outstanding charges and unallocated credits, gross aging (0–30, 31–60, 61–90, 91+ days), and net aging that offsets unallocated credits oldest-first without creating allocation records.

Ledger entries accept a service date up to today; older entries fall back to their recorded date. Historical reports reflect currently known ledger entries whose service dates fall within the requested cutoff, rather than reconstructing exactly what staff knew at that earlier instant. Allocation events are day-granular for as-of reporting. Saved statements preserve the recipient and complete account snapshot, so later patient or financial changes cannot rewrite them. Statements are local saved/printable records, not delivered communications.

35 backend tests pass, including concurrent credit consumption, reversal preserving net balance, caps and patient isolation, gross/net aging arithmetic, historical filtering, service-date validation, and statement immutability. Account UI adds as-of viewing, allocations/reversals, aging, current reports and saved statement views. Cross-patient family transfers, refunds, payment-plan schedules, external payment processing and insurance-specific remittance distribution remain separate requirements.

## Clinical charting milestone — 2026-10-12

The Rust clinical module adds append-only tooth findings (Universal permanent and primary numbering), surface validation, observation dates, and single-successor corrections that preserve earlier records. A correction must refer to the same patient and tooth and cannot have an earlier observation date than its predecessor.

Periodontal exams have dated provider-attributed drafts, up to 32 permanent teeth, six unique sites per present tooth, probing depth and gingival margin measurements, nullable mobility/furcation, and nullable bleeding/suppuration flags. Null means unmeasured or unobserved; it is not converted to zero or false. Missing teeth cannot carry site measurements. Server-controlled revisions reject stale changes. Finalization requires at least one measured probing depth and locks the saved exam. This is a data-completeness threshold, not a clinical adequacy assessment or authenticated digital signature. Measurement bounds are independent application validation rules, not diagnostic guidance.

A patient-isolated clinical timeline combines notes, procedures, findings, and exams, with text/date/kind filters and bounded pagination. The Chart interface includes primary/permanent tooth findings, a per-tooth exam editor, saved/final exam views, and history filters. Clinical recording creates no ledger entry. Full anatomical restorative rendering, tooth movement/freehand annotation, orthodontic records, derived clinical assessments, prescription workflows, and authenticated clinical signatures remain open.

39 backend regression tests pass, including patient-isolated timeline queries and clinical validation/immutability. Strict Clippy passes for the backend.

## Insurance coordination and estimates — 2026-10-12

Claims now preserve plan and enrollment snapshots, priority and a service date. Duplicate procedure checks apply to a patient's coverage identity (plan plus subscriber), allowing another plan or another subscriber under the same plan to receive its own claim. Voided claims release their procedures for a replacement claim. Enrollment dates must include the claim service date. Priorities are positive integers without the former maximum of nine. Overlapping enrollment periods cannot duplicate a priority or a plan/subscriber coverage.

The nonposting insurance estimate endpoint accepts explicit benefit usage and deductible-met amounts for the selected service year's calendar-year scenario. It applies remaining deductible, floors the plan percentage to cents, and caps the insurer amount by the remaining annual maximum in selected procedure order. Zero maximum explicitly means no benefit in this independent model. It reports per-line fees, deductible, insurer/patient shares, totals and remaining amounts. It neither infers verified utilization nor changes claims, ledger or audit records. Input dates must fall within the selected enrollment; future planning dates are supported.

The estimator does not yet implement renewal-month years, family/category deductibles, procedure-specific benefits, frequency limits, waiting periods, alternate benefits, network write-offs, or actual coordination-of-benefits calculations. A separate claim per coverage does not by itself compute correct secondary benefits. Claims currently use one supplied service date for their lines; multi-date line-level claim data and electronic transmission remain outstanding. See insurance-evidence.md for materially richer vendor rules and sentinel distinctions.

## Laboratory cases and recall scheduling — 2026-10-12

Laboratory catalogs and patient cases now support linked procedures, appointments and documents with same-patient validation. Cases preserve a laboratory snapshot and actor-attributed status history. Revision checks guard edits and transitions. Local stages are draft, sent, received, delivered and cancelled; closed records are immutable. Marking sent is a recorded staff action, not an electronic transmission. These stages are independent Enamel semantics, not inferred equivalence to the vendor's independent sent/received/checked timestamps.

Recall records now have due/scheduled/completed/disabled states, revisions, planned procedure attachments and optional whole-month repeat intervals. Scheduling atomically creates an appointment with the selected procedures and links the recall. Appointment conflicts leave the recall and appointment table unchanged. Cancelled/broken visits return the recall to its due queue; their old appointments cannot be reactivated to create competing recall links. Required recall procedures cannot be removed from a linked appointment. Completing a visit completes the recall and, for a configured interval, creates one new due record. Next dates use the local completion date plus calendar months, with the date library's end-of-month clamping.

The next recall deliberately has no procedures: new treatment must be planned and selected instead of rebilling previously completed care. This does not yet implement code-triggered automatic recall eligibility or generation of procedure templates, reminder delivery, mixed years/months/weeks/days intervals, or vendor scheduled-date synchronization rules.

54 backend tests pass, including linked-record isolation, lab lifecycle/history, recall booking rollback, cancellation/rescheduling, mandatory procedure attachment, next-recall creation and exactly-once completion billing. Reception staff can schedule recalls but cannot complete clinical treatment. Lab case editing is clinical; laboratory catalog maintenance is administrative.

## Payment refund recording — 2026-10-12

Refunds now record externally issued money against an original negative payment. A transaction checks the patient's payment and its remaining unallocated credit, posts a positive refund ledger entry, consumes that credit through a protected allocation, and saves a receipt with original payment/recipient snapshots and staff attribution. Request IDs make exact retries return the existing receipt; a changed payload using the same ID is rejected. Original ledger entries remain unchanged.

Refund allocations cannot be reversed through ordinary allocation endpoints, and another credit cannot fund a refund charge. Generic ledger/refund creation cannot bypass the dedicated handler. Administrators and billing staff can record refunds; read-only users can view receipts. Receipt printing is available in the interface, though printer/PDF output is not verified. This workflow records an already-issued refund; it does not transfer funds or confirm processor settlement. Correcting an erroneous refund record and processor integrations remain separate work.

59 backend tests pass, including concurrent refund limits, idempotency, invalid/cross-patient inputs, allocation bypass attempts, balance arithmetic and injected mid-transaction rollback. Browser testing verified a $100 payment/$40 refund with $60 remaining, exact retry without duplication, rejection of overage and reversal, immutable recipient receipt after rename, and receptionist denial.

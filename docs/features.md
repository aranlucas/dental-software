# Feature parity inventory

Research date: 2026-10-12. This is a requirements checklist, not a claim of implemented parity. Every unchecked item needs implementation and workflow verification. Coverage is the public [Quick Manual](https://opendental.com/site/quickmanual.html), its seven module summaries, and limited local static evidence. The manual is explicitly abridged; a full product inventory remains open. Detailed acceptance cases must be added as each workflow is investigated.

Checkpoint: 2026-10-13. Provider-specific timing is verified, and work stops here at the user's request. The [delivery roadmap](delivery-roadmap.md) organizes remaining work into complete workflows, with examination through accepted staged treatment recommended on resume. Open items are compound requirements; counts are not a completion percentage.

## Appointments

Source: [Appointments module](https://opendental.com/site/0_appointments.html).

- [ ] Create, edit and schedule appointments with full vendor lifecycle semantics.
- [x] Patient-specific retained appointment history with date/status/provider filters, paging and navigation to the visit date. Immutable scheduling before/after history is captured from schema 4 onward; earlier events remain unavailable. See [scope](appointment-history.md).
- [ ] Day/week navigation; configurable provider and operatory views.
- [ ] Pinboard and search for available appointments. Queue-aware search and session staging implemented; existing-visit move/copy, arbitrary calendar drops and native pointer verification remain open (docs/appointment-queues.md).
- [ ] Recall scheduling with due procedures automatically attached.
- [ ] Recall, confirmation, planned, unscheduled, ASAP, and insurance-verification queues. Planned/unscheduled visit queues and ASAP priority for queued/scheduled visits are implemented with atomic booking and lifecycle history; a filtered manual confirmation queue with revisioned contact history is also implemented; a manual insurance-verification queue now separates shared benefits and individual eligibility, with staff assignment and immutable history (see [insurance verification](insurance-verification.md)); electronic eligibility, advanced verification configuration, recall-ASAP and automated contact/delivery workflows remain open. See [appointment queues](appointment-queues.md).
- [ ] Break/cancel workflow with retain, unschedule, or delete choices.
- [x] Completing appointments completes attached procedures. Verified by API regressions and browser workflow; repeat completion does not duplicate charges.
- [ ] Confirmation state and waiting-room arrival/seating tracking. Explicit arrival, seating, dismissal, revisioned correction/history and date/provider/room-filtered waiting room are implemented and verified; configurable confirmation triggers, alerts and external check-in remain open. See [attendance workflow](attendance.md).
- [x] Secondary-provider assignments and appointment mirroring using default operatory assignments. One canonical visit drives counts, edits and completion; queue/recall round trips and pinboard assignment review retain the fields. The initial full-interval workflow was browser-verified; provider-time follow-up now supports segmented reservations and mirror display bounds. See [scope and evidence](secondary-provider-scheduling.md).
- [x] Explicit five-minute treating/visiting-provider patterns with legacy full-visit defaults, both-role conflict and availability checks, full patient/actual-room reservation, union working coverage, explicit resize/reset, history and queue/recall propagation. Automated Rust/frontend/bridge checks, the isolated browser create/edit/unschedule/pin/search/rebook workflow and final Tauri debug build passed. See [implemented contract and verification](provider-time-patterns.md).
- [x] Reviewed procedure-time preview with explicit draft application. Fixed five-minute catalog/procedure timing, immutable source snapshots, ordered combination, guarded manual treatment timing edits and transaction-time appointment/queue checks are implemented. Rust/frontend/bridge checks, isolated browser application, stale-preview rejection, treatment-edit preservation, queue re-preview/manual booking and final Tauri debug build passed. See [bounded contract and verification](procedure-time-preview.md).
- [x] Scoped automatic draft timing and persisted time locks. Clinical drafts recalculate on unlocking or changing selected procedures; manual duration/bar edits lock timing. Guarded saves require current source evidence when automatic timing changes, while unchanged visits and trusted queue transfers retain saved timing. Empty selections retain current timing; an originally-unlocked saved visit whose draft timing changed is locked when selection becomes empty. See [current contract and evidence boundaries](automatic-timing.md); final acceptance for this milestone is recorded separately from the earlier preview checks.
- [x] Scoped provider-specific procedure timing: immutable provider/code rule revisions, explicit unknown versus inheritance, saved hygiene classification, resolved source review, automatic draft provider changes, stale-rule save guards and safe queue transfers. Rust/frontend/bridge checks, an isolated browser workflow and the final Tauri debug build passed. See [contract and verification](provider-timing.md) and [static binary evidence](provider-timing-evidence.md).
- [ ] Full secondary-provider scheduling parity: the bounded provider/code timing workflow is implemented, but appointment-type timing, automatic assignment behavior, configured increments and appointment rules, automatic hygiene-procedure assignment, exact schedule/operatory/patient assignment precedence, vendor resize-permission and time-lock edge cases, provider colors/time bars, and complete appointment-view/hidden-room behavior remain. Windows, vendor API and Web Sched runtime comparisons remain open; Enamel's independent pattern engine, preview and bounded draft recalculation do not establish full parity.
- [ ] Lab-case status; estimated daily production and provider goals.
- [ ] Employee/provider schedules and user task reminders.
- [ ] Appointment and routing-slip printing.

## Family and patient administration

Source: [Family module](https://opendental.com/site/0_family.html).

- [ ] Patient demographics, contact details, configurable summary fields, and photos.
- [ ] Add/remove family members; assign guarantor; transfer between families.
- [ ] Clone records and group families for shared billing.
- [ ] Patient referrals and financing integration details.
- [ ] Recall due and scheduled dates.
- [ ] Attach insurance; family plan selection; coverage history. Dated enrollments now support audited corrections/end dates and immutable coverage history; family/subscriber selection remains open. See [coverage history](enrollment-history.md).
- [x] Multiple active insurance coverages with priority ordering; no fixed coverage-count cap. Dated overlap validation and atomic reordering with immutable history are verified; see [coverage history](enrollment-history.md). A nonposting multi-coverage planner now supports explicit Basic/Standard/Carve-out/Secondary Medicaid rules, per-procedure outcomes and provenance; full adjudication/benefit parity remains open. See [coordinated estimates](coordinated-estimates.md).
- [ ] Discount-plan enrollment and treatment discounts.

## Account and billing

Source: [Account module](https://opendental.com/site/0_account.html).

- [ ] Patient payments and signed adjustments, including procedure allocation.
- [ ] Dental claims for multiple plans, plus alternate claim types. Manually recorded receipts now support audited per-procedure payment/write-off/deductible breakdowns, zero-payment responses, corrections and validated reuse in coordinated planning; positive supplemental receipts have separate audited credits and idempotent retries. Explicit payer returns preserve gross receipts and reconcile net payments, with immutable carrier snapshots and replacement payments. Alternate claim types, cross-claim recoupments and electronic adjudication remain open. See [claim outcomes](claim-outcomes.md), [supplemental receipts](supplemental-receipts.md), and [payer returns](payer-returns.md).
- [ ] Patient/insurance payment agreements and recurring charges. Interest-free patient installment schedules over existing debt are implemented; interest, insurance agreements, signatures and recurring collection remain outstanding.
- [ ] Procedure entry from account screen.
- [ ] Patient/family statements; invoices and receipts.
- [ ] Family balance aging and amount-due breakdown.
- [ ] Date-grouped ledger linking procedures, claims, payments, and adjustments.
- [ ] Prepayment allocation; move allocated entries when procedures complete.
- [ ] Family communication log and forms.
- [ ] Account notes, family switching, service-date view, and ledger filters.
- [ ] Stored payment-method management through an appropriate payment provider.
- [ ] Configurable patient details and enabled integration shortcuts.

## Treatment planning

Source: [Treatment Plan module](https://opendental.com/site/0_treatmentplan.html).

- [ ] Multiple active, inactive, and saved plans.
- [ ] Procedure priorities, ordered estimates, and priority subtotals.
- [ ] Sort by tooth or entry order; configurable presentation.
- [ ] Patient-specific fee and insurance-estimate refresh. Versioned plan coinsurance rules and patient overrides now drive nonposting estimate lines with selection provenance; immutable allowed-fee schedules can now be pinned to plans and drive both estimate paths with dated selection and provenance. Billed schedules now support plan/patient/provider/practice assignments, clinic/provider entries and explicit Account preview/apply of selected planned fees. Practice-wide batches, automatic clinical-provider pricing and full benefit calculations remain open. See [billed fees](billed-fees.md). See [coinsurance rules](insurance-benefit-rules.md), [fee schedules](fee-schedules.md), and the [billed-fee binary evidence](billed-fee-evidence.md).
- [ ] Future-date estimates reflecting benefit years and waiting periods.
- [ ] Individual/family remaining benefits and discount-plan information.
- [ ] Preauthorization and procedure discounts.
- [ ] Lab cases and printable consent forms. Local lab tracking and printable finalized patient forms are implemented; treatment-plan attachment and complete vendor workflow remain open.
- [ ] Save, print, email, and electronically sign a plan.
- [ ] Generate planned appointments and support remote signature collection.
- [ ] Financing integration entry point.

## Clinical chart

Source: [Chart module](https://opendental.com/site/0_chart.html).

- [ ] Graphical tooth chart for existing and planned restorative care. Schematic upper/lower mouth arches now display tooth findings and procedure markers; surface overlays and procedure-status layers are implemented; code-specific crown/extraction geometry and full rendering parity remain open.
- [ ] Historical chart timeline and general chart notes.
- [ ] Procedure charting and progress notes with text/date filters.
- [ ] Missing teeth, primary/permanent dentition, and tooth movement. Basic findings, mixed dentition, hidden state, additional-tooth records and schematic movement are implemented; positioned supernumerary anatomy and physical 3D fidelity remain open. See [tooth contract evidence](tooth-contract-evidence.md).
- [ ] Freehand tooth-chart annotations. Captured-context drawing/text, immutable saves, correction/void history and review are implemented; saved-chart PNG export is also implemented; coordinate-based label placement is implemented and keyboard-verified, while full vendor equivalence remains open. See [chart annotations](chart-annotations.md).
- [ ] Periodontal chart and orthodontic visits/hardware.
- [ ] Planned appointments from clinical treatment. Chart queue creation with attached treatment, booking and linked appointment completion are implemented; independent procedure completion now reconciles linked plans; split visits, ordering and lab attachment remain open.
- [ ] Prescription authoring and electronic prescribing integration.
- [ ] Lab cases, consents, and examination forms. Local lab cases and versioned consent/intake/exam templates with typed or drawn attestations are implemented. Conditional fields, multiple signatures, correction/void workflow and external form delivery remain open.
- [ ] Continuity-of-care document export.
- [x] Patient-specific filtered clinical-history print review, including notes and procedure/finding/perio details. See [scope and validation](clinical-print.md).
- [x] Export saved captured tooth charts and annotations as standalone PNG, with historical/void status and patient context. See [chart annotations](chart-annotations.md).
- [x] Enlarged live-chart presentation with zoom, retained tooth selection and patient-context reset. See [enlarged chart](enlarged-chart.md).
- [ ] Verify native printing and full vendor print semantics.
- [ ] Configurable layouts, medical summaries, patient fields, and image-folder tabs.
- [ ] External program shortcuts.

## Imaging and documents

Source: [Imaging module](https://opendental.com/site/0_images.html).

- [ ] Categorized patient images, radiographs, forms, and correspondence.
- [ ] Import/export files and print items or folders.
- [ ] Single/multipage scanner capture with image-specific settings.
- [ ] Sensor acquisition for single images or mounts.
- [ ] Intraoral camera/webcam preview and capture.
- [ ] Clipboard import/export, optionally including annotations.
- [ ] Window/level, zoom, pan, rotation, flipping, and resizing.
- [x] Reversible crop retaining original data.
- [ ] Text, drawings, lines, and measurement annotations.
- [ ] Mount positioning, rearrangement, and unmounting.
- [x] Simultaneous image comparison (two original images).
- [ ] Selective portal visibility by category.
- [ ] Hardware compatibility validation with actual devices.

## Practice management

Source: [Manage module](https://opendental.com/site/0_manage.html).

- [ ] Batch claim sending/printing with history.
- [ ] Batch insurance payment posting and ERA processing.
- [ ] Batch statement printing/email and billing defaults.
- [ ] Deposit slips with bank details.
- [ ] Suppliers, inventory, purchase orders, and equipment.
- [ ] Collections integration.
- [ ] Tasks and reminders for internal coordination.
- [ ] Database backup workflow.
- [ ] Accounting ledger, chart of accounts, assets/liabilities/equity.
- [ ] Practice email account inbox and sending.
- [ ] Employee clock-in/out.
- [ ] Workstation text/light/sound messaging.

## Setup and configuration

Sources: [Setup](https://opendental.com/site/0_setup.html), [Appointment Types](https://opendental.com/site/0_appointmenttypes.html), [Fee Schedules](https://opendental.com/site/0_feeschedules.html), [Schedules](https://opendental.com/site/0_schedule.html), [Security](https://opendental.com/site/0_security.html).

- [x] Audited new-treatment pricing defaults and patient-primary/practice/first-provider fallback; see [scope](initial-fee-pricing.md).
- [ ] Remaining module defaults for appointment, insurance, claim, and account behavior.
- [ ] Feature visibility for medical insurance, capitation, Medicaid, and public-health workflows.
- [ ] Editable categories, payment types, colors, blockout definitions, and display fields.
- [ ] Appointment types with duration/pattern, color, automatic/required procedures, and eligible blockouts.
- [x] Distinct billed/allowed schedules, pinned plan/provider/patient/practice assignments and billed clinic/provider overrides; selected planned-fee preview/apply. See [scope and remaining parity work](billed-fees.md).
- [ ] Employee/provider working intervals; multi-day/week copying; holidays, closure notes, and graphical availability.
- [ ] Individual accounts, multiple permission groups, restricted security administration, and operator-attributed audit.
- [ ] Password policy, time-card editing permissions, date-based record locks, and badge login.

Source: [Program Links](https://opendental.com/site/programlinks.html).

- [ ] Enable/disable bridges and configure executable paths, machine overrides, arguments, properties, and custom output files.
- [ ] Configure toolbar destinations, labels/icons, and clinic-specific bridge visibility.
- [ ] Inventory and validate each required third-party bridge separately; a configurable launcher alone is not interoperability parity.

## Reporting

Source: [Reports](https://opendental.com/site/0_reports.html). The summary lists over 50 reports; this is a grouped inventory, not individually verified coverage. Enamel currently implements independent ledger production/collections, individual-patient aging, due recalls and active payment-plan reports with filters, pagination and CSV export. The compound requirements below remain broader than that coverage.

- [ ] Production/income by date/provider, goals, and provider payroll.
- [ ] Daily adjustments, incomplete notes, net production, unpaid patient portions, payments, procedures, routing slips, unfinished insurance payments, and write-offs.
- [ ] Receivables aging, custom aging, finance charges, and monthly receivable changes.
- [ ] Capitation use, unsent/outstanding claims, insurance aging/overpayments, and unbilled procedures.
- [ ] Payment agreements, overdue insurance installments, overcharged plans, and unallocated/prepaid funds.
- [ ] PPO write-offs, treatment presentation/conversion, and procedure overpayments.
- [ ] Patient demographics/status, appointments, birthdays, cancellations, discount/insurance enrollment, new patients, notes, prescriptions, and fee schedules.
- [ ] Referral sources, referral analysis, and referred-procedure tracking.
- [ ] Online booking, automated ERA history, and pending insurance supplementals.
- [ ] Public-health sealant measures, screening, and population extracts.
- [ ] Saved favorites, parameter filters, printing/export, trend charts, and controlled custom queries.

Source: [Treatment Finder](https://opendental.com/site/0_reporttreatfinder.html).

- [ ] Find active patients with unscheduled planned care, filter by remaining benefits/code range, produce contact letters/labels, and navigate to patient accounts.

## eServices and patient access

Source: [eServices](https://opendental.com/site/eservices.html).

- [ ] Automated booking acknowledgments, appointment confirmations/reminders, arrivals, and post-visit messages.
- [ ] Two-way texting and audience export for email campaigns.
- [ ] Mobile schedule editing, messaging, prescribing, notes, and treatment planning.
- [ ] Online scheduling for new/existing patients, recall, and ASAP openings.
- [ ] Secure patient/provider email and connector/service configuration.
- [ ] Validate each integration independently using authorized test environments; the vendor trial cannot establish service behavior.

Source: [eClipboard](https://opendental.com/site/eclipboard.html).

- [ ] Mobile/web intake, patient/card photos, forms, statements, and payments.
- [ ] In-office check-in and treatment/payment-plan/consent signatures.
- [ ] Conditional form fields, accessibility settings, and insurance-card OCR.
- [ ] Device enrollment and explicit capability/version compatibility.

Sources: [Patient Portal](https://opendental.com/site/patientportal.html), [Payment Portal](https://opendental.com/site/paymentportal.html), [Web Forms](https://opendental.com/site/webforms.html).

- [ ] Patient invitations/access control and enabled portal feature selection.
- [ ] Patient access to statements, appointments, treatment plans, images/PDFs, and secure messages.
- [ ] Balance display, processor-backed online payments, and message-to-pay links.
- [ ] Browser form links, mobile layouts, existing-patient matching/manual attachment, and reviewed demographic/medical-data import.

## Remaining discovery and acceptance gates

The follow-up pass reviewed 15 public pages including the Quick Manual and Family recheck, four category pages, and nine focused pages. Setup, reporting, bridges, and eServices are now inventoried above; detailed vendor-specific integrations and many report definitions remain open. No customer-only documentation was accessed.

- [ ] Expand individual report definitions, remaining lists/preferences, and required vendor integrations into acceptance cases.
- [ ] Trace each relevant managed subsystem and record evidence-backed state transitions.
- [ ] Observe workflows on Windows with the trial and fictional data.
- [ ] Establish acceptance scenarios, screenshots, and calculations for every parity claim.
- [ ] Verify data migration, permissions, auditability, concurrent edits, backup restoration, and upgrade compatibility as independent product requirements.
- [ ] Validate provider integrations using authorized sandboxes and supported protocols.
- [ ] Assess regional requirements and proprietary terminology/form licensing before real deployment.

The [trial page](https://opendental.com/site/trial.html) says API and eServices do not work in the trial, limits it to 30 patients, and substitutes temporary procedure codes. Trial behavior cannot establish completeness of these unavailable capabilities.

## Binary corroboration boundary

The extracted application's managed identity is version 25.3.48.0, with 4,081 type definitions and 32,127 method definitions. Distribution inventory includes API, email, eConnector, cloud, and replication assemblies; these are subsystem candidates, not proven workflows. Main/business member inspection hit REA's metadata representation limit, so no unchecked clinical or financial behavior above is marked implemented or verified from binaries. See [research evidence and limitations](research.md).

Implementation evidence is tracked separately in [acceptance.md](acceptance.md). An API subset does not complete a compound module requirement. Insurance-cap note: the current public Family page retrieved in this pass explicitly says up to ten plans; requirements intentionally avoid depending on that version-specific cap and do not claim unlimited vendor coverage.

## Additional gaps highlighted by Dentrix

The user supplied Dentrix as a second product reference. These remain independent requirements, with detailed package/source distinctions in [dentrix-comparison.md](dentrix-comparison.md); no item is marked complete from a local placeholder.

Source: [Insurance, billing and collections](https://www.dentrix.com/dental-solutions/dental-insurance-billing-and-collections/).

- [ ] Eligibility verification provenance, refresh dates, benefit discrepancies, and manual review.
- [ ] Claim validation, attachment linkage, submission acknowledgments, rejections, resubmission, and status history.
- [ ] ERA import/reconciliation and reviewed ledger allocation with duplicate-event protection.
- [ ] Processor-backed payment links, tokenized stored methods, settlement/refund reconciliation, and failure states.

Source: [Clinical technology](https://www.dentrix.com/dental-solutions/charting-imaging-and-clinical-ai/).

- [ ] Image provenance and patient/procedure/claim association; preserve originals and review history.
- [ ] Optional future transcription integration with clinician approval before notes enter the record.
- [ ] Evaluate clinical-AI integration requirements separately; no diagnostic engine or diagnostic efficacy claim is included in this implementation.

Source: [Patient experience](https://www.dentrix.com/dental-solutions/marketing-and-patient-experience/).

- [ ] Booking availability across locations and external booking-channel reconciliation.
- [ ] Communication consent/preferences, templates, delivery tracking, retries, and inbound routing.
- [ ] Reviewed intake writeback, duplicate matching, and identification/card capture workflows.
- [ ] Optional marketing/reputation service adapters, distinct from core clinical features.

Source: [Analytics](https://www.dentrix.com/dental-solutions/practice-data-and-analytics/).

- [ ] Defined production/collection/receivable KPIs with source-record reconciliation.
- [ ] Cancellation/no-show and treatment-conversion metrics with explicit denominators.
- [ ] Role/clinic-filtered dashboards, report schedules, exports, and integration access controls.

Managed IT, hardware subscriptions, consulting, and marketing agency work are service categories; they are not represented as completed local software features.

## Additional design and workflow reference: Oryx

The user added [Oryx](https://www.oryxdental.com/) and asked Claude to assist with an original redesign. [Reference notes](oryx-inspiration.md) distinguish public product descriptions from verified implementation.

- [ ] Cohesive chairside workspace connecting chart findings, imaging and treatment, with verified patient context and role controls.
- [ ] Guided examination sections with reviewable structured findings and explicit clinician approval of generated documentation.
- [ ] Phased treatment alternatives, readable status distinctions and patient presentation views.
- [ ] Image mounts and acquisition workflows with original-source provenance.
- [ ] Referral and lab communication workflows with explicit delivery status.

The current mouth-arch UI is an independent implementation of user feedback. Public Oryx demonstrations do not establish access to its backend, diagnostic rules or integrations.

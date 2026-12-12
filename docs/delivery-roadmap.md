# Delivery roadmap

Assessment date: 2026-10-13. This roadmap organizes the continuing full-feature goal into complete workflows. It does not reduce the [feature inventory](features.md), replace its acceptance requirements, or declare vendor parity. It is based on current source and recorded local verification; it adds no new runtime evidence.

At the assessment baseline, the inventory had 14 checked and 139 open items. The stopping checkpoint adds one verified provider-timing slice, giving 15 checked and 139 open items. Many open items combine several requirements and already contain implemented parts. Those counts are bookkeeping, not a completion percentage or a basis for a delivery date. The current inventory is also explicitly abridged: individual reports, integrations, preferences and regional requirements still need discovery. Historical test counts in [acceptance](acceptance.md) and [continuation](continuation.md) describe their respective checkpoints, rather than a current aggregate.

## Requested stopping point

The user asked to update the tasks and find a good stopping point. The provider-specific timing milestone is now verified and documented, its isolated verification session is closed, and the continuation/task records are updated. Pause the goal here without starting another feature. This roadmap is the continuation plan for a later resume.

| Checkpoint task | Status |
|---|---|
| Provider/code rule publication, resolver and hygiene classification | Complete for the documented scope |
| Frontend editing, resolved-source review and safe appointment/queue behavior | Complete for the documented scope |
| Backend/frontend/bridge tests, isolated browser checks and final native build | Passed; see [verification](provider-timing.md) |
| Static evidence, feature inventory, acceptance and continuation update | Complete |
| Verification sign-out, browser closure and owned runner shutdown | Complete |
| Next product milestone | Deferred until resume: examination through accepted staged care |
| Full identified feature set and production readiness | Open |

The recommended next larger milestone on resume is **examination → treatment alternatives → accepted staged care**, described below. The broad full-feature goal remains unfinished. Any earlier rough calendar estimate is not a delivery commitment: the remaining inventory is compound and incomplete, and integrations, hardware, runtime access, deployment decisions and practice review create dependencies that checklist counts cannot estimate.

## Current position

Enamel has a working Rust backend and Tauri desktop application with shared authorization and business rules. It is still a development application for fictional data. The strongest verified areas are local scheduling and treatment completion, manual financial recording, clinical record preservation, and several targeted UI workflows. The next progress measure should be whether staff can finish a complete practice task with reliable handoffs between modules.

| Workflow area | Implemented foundation | Boundary still open |
|---|---|---|
| Front desk | Demographics, direct-guarantor families, duplicate-candidate review, appointment lifecycle slices, calendars, queues, arrival/seating, manual confirmation and recall | Complete family transfer/merge policy, intake writeback, family/subscriber selection, communication delivery, full recall automation and vendor lifecycle semantics |
| Clinical care | Mouth-shaped chart, findings and corrections, mixed dentition, procedure layers, periodontal drafts/finalization, clinical timeline, saved annotations, forms and attestations, local lab tracking | Guided examination-to-treatment workspace, multiple treatment alternatives and presentation, treatment-specific consents/signatures, clinical note lifecycle, orthodontics, prescribing and continuity-of-care export |
| Treatment and money | Immutable treatment-plan snapshots, fee/benefit previews, completion with one charge, allocations/reversals, manual claims/outcomes/receipts/returns, interest-free installment schedules, saved statements and four report families | Complete plan lifecycle, family financial workflows, electronic claims/ERA, processor settlement, broader reports and accounting |
| Images and documents | Original-file preservation, metadata/edit versions, crop/rotation/flip/annotations, comparison, selected exports | Acquisition, mounts, calibrated measurements, device compatibility, selective patient access and full native export/print verification |
| Operations and deployment | Basic tasks, fixed staff roles, attributed audit, transactional migrations and SQLite backup export | Configurable permissions, operating recovery process, upgrade/restore drills, multi-workstation deployment, clinic/timezone policy, production support and release validation |

Evidence: [implementation ledger](implementation.md), [access control](access-control.md), [patient matching](patient-matching-evidence.md), [clinical/UI acceptance](acceptance.md), [imaging evidence](imaging-evidence.md), [reporting evidence](reporting-evidence.md), and the bounded contracts linked from [features](features.md). Source entry points include [patients](../src/patients.rs), [clinical](../src/clinical.rs), [forms](../src/forms.rs), [finance](../src/finance.rs), [accounts](../src/accounts.rs), [imaging](../src/imaging.rs), [reports](../src/reports.rs) and [storage](../src/storage.rs).

Provider-specific timing is the completed stopping milestone. Its versioned resolver, hygiene snapshots and frontend passed final automated checks, isolated browser verification and a native debug build, recorded in [provider timing](provider-timing.md). This does not close the broader secondary-provider, appointment-type or assignment-precedence requirements. The recommended next implementation priority on resume is the clinical journey below.

## Delivery milestones

Milestones describe outcomes and their exit evidence. A delivered slice may be recorded within a milestone while the compound inventory item remains open. Each milestone needs API/permission tests, an isolated browser workflow, failure recovery, and relevant Tauri checks. Hardware or external-service acceptance is required wherever the outcome depends on those systems.

### Clinical journey: examination to accepted staged treatment

**Outcome:** a clinician reviews one patient's medical context, images, tooth findings and periodontal exam, builds alternative treatment plans, presents the selected alternative, captures its decision/attestation, and stages its care into visits. Completion updates the correct clinical records and charges once, leaving the other alternatives and historical evidence intact.

The current chart, exams, forms, procedure records, immutable plan snapshots and chart-to-queue integration are useful building blocks. A saved plan snapshot alone does not implement active/inactive alternatives, plan-specific ordering, decision history, signatures or a coherent chairside workspace. [Clinical acceptance](acceptance.md), [forms evidence](forms-signature-evidence.md), [appointment queues](appointment-queues.md), [clinical print](clinical-print.md), [finance plan snapshots](../src/finance.rs).

Deliver in reviewable slices:

1. Define explicit plan/alternative ownership, versioning, status and procedure links, including whether shared clinical procedures may appear in multiple alternatives. Preserve the existing immutable snapshots.
2. Build an Oryx-inspired patient workspace that connects recorded findings, images and planned care with persistent patient context. Add plan-specific phases/priorities, ordered subtotals and a clear comparison/presentation view using existing estimate provenance.
3. Record a plan decision and bind any captured attestation to the exact presented snapshot. Material changes require a new review; prior content remains available. The existing generic form checksum does not establish plan-specific consent or signer identity.
4. Stage selected care into multiple visits, preserve ordering and lab/consent links, and reconcile independent procedure completion with all affected plans and queues.

**Exit scenario:** create two alternatives for a fictional patient; revise one without rewriting the other; accept a displayed revision; split it into two queued visits; book and complete one; verify exactly one charge per completed procedure, preserved plan/consent history, remaining visit contents, patient isolation, and correct clinician/reception/read-only boundaries. Repeat key readback after a process restart. Use clinician review for terminology, presentation and workflow adequacy; no automated diagnosis is implied.

### Front desk: patient and family lifecycle through checkout handoff

**Outcome:** staff can register an individual/family, review possible duplicates, maintain guarantor/subscriber relationships, review intake changes, schedule appropriate care, and transfer the right context to clinical and billing staff.

The direct-guarantor model already rejects cycles, dependent guarantors and implicit movement of a head with dependents. Duplicate matching suggests candidates without merging them. Expand those rules into explicit, audited move/transfer and duplicate-resolution workflows before introducing automatic writeback. [Patient model](../src/patients.rs), [matching contract](patient-matching-evidence.md), [coverage history](enrollment-history.md), [attendance](attendance.md), [confirmations](confirmations.md).

**Next outcomes:** patient photographs and referral details; reviewed intake import with conflict resolution; explicit family moves and subscriber selection; family context across scheduling, forms and accounts; complete cancel/break/retain/unschedule decisions; recall eligibility and due-procedure generation with no reuse of completed treatment. Finish the remaining appointment types, required procedures, eligible blockouts, assignment precedence, resource views, printing, working-schedule copying and holiday/closure configuration against explicit acceptance cases. These scheduling rules also constrain later online booking. External reminders are delivered in the patient-access milestone below.

**Exit scenario:** register a family with shared contact details, retain two distinct patients after duplicate review, transfer a dependent with a documented financial/coverage policy, review an intake change, book and check in the patient, and cancel/rebook a recall without duplicate active links. Confirm unchanged historical statements, attestations and coverage snapshots. Destructive patient merge requires a separately reviewed reference-migration and audit contract.

### Checkout and day close: reconcile clinical work to financial records

**Outcome:** staff can explain every charge, payment, adjustment, allocation, claim response and refund from its source record, issue a correct patient/family statement, and reconcile the day without hidden duplicates or unexplained balances.

Allocation-aware accounts, immutable statements, manual claim responses, supplemental receipts, payer returns and installment schedules already provide a substantial base. Financial depth should now be integrated into a complete checkout/day-close workflow before another isolated estimation rule. [Accounts](../src/accounts.rs), [statements](../src/statements.rs), [claim outcomes](claim-outcomes.md), [supplemental receipts](supplemental-receipts.md), [payer returns](payer-returns.md), [payment plans](payment-plan-evidence.md), [reporting](reporting-evidence.md).

**Next outcomes:** family balances/statements and explicit inter-patient allocation/transfer rules; prepayments through completion; procedure entry and service-date ledger navigation from Account; printed receipts/invoices; charge/write-off/adjustment reconciliation; batch statements and claim/payment work queues. Retain source snapshots, integer-cent arithmetic, transaction rollback and retry protection.

**Exit scenario:** run a fictional day with completed care, prepayment, partial insurance response, patient payment, adjustment and refund; produce statements and reconcile ledger, allocations and report totals to the same source records. Retry interrupted operations and correct a recorded error without erasing history. Local recorded money movement remains distinct from processor settlement until the adapter has passed external acceptance.

### Practice operations: manage work and reconcile management reports

**Outcome:** a practice manager can assign/follow up work, close operational tasks and understand actionable totals, rather than relying on disconnected record lists.

Basic tasks and four independently defined report families exist. Grouped reporting checkboxes cover far more reports than those implementations. [Reporting scope](reporting-evidence.md), [report implementation](../src/reports.rs), [feature inventory](features.md#practice-management).

**Next outcomes:** assigned tasks/reminders and internal coordination; lab/referral follow-up with delivery status; inventory, suppliers, purchase orders and equipment; employee time clock and approved corrections; deposit records and accounting export or explicitly defined accounting ledger. Expand report definitions for outstanding/unbilled claims, incomplete notes, unscheduled care, treatment conversion, cancellations, provider payroll/goals and required population extracts. Define each metric's dates, denominator, attribution, adjustments and source reconciliation before adding charts or scheduled delivery.

**Exit scenario:** a manager identifies uncompleted clinical/billing work, assigns it, observes its completion and verifies the report changes against the underlying records. An inventory order/receipt and corrected time entry retain their history. This milestone includes the remaining practice-management and report requirements; the first dashboard does not finish them.

### External revenue and clinical services: validated adapters

**Outcome:** each selected service completes a supported request/response lifecycle, including authorization, acknowledgment, rejection, retry, reconciliation and audit.

Start partner discovery and sandbox enrollment in parallel with local workflow implementation. The trial cannot prove services that it disables. There is no production electronic claim submission, ERA import, processor payment collection or eRx established by the local manual workflows. [API research](api-research.md), [Dentrix comparison](dentrix-comparison.md), [feature integration gates](features.md#remaining-discovery-and-acceptance-gates).

| Adapter family | Executable acceptance outcome | External dependency |
|---|---|---|
| Eligibility, claims and ERA | Send a validated claim with attachments, reconcile acknowledgment/rejection/resubmission, import a remittance into reviewed posting, and replay it without duplicate money | Authorized clearinghouse/payer sandbox, supported formats, test enrollment and attachment contracts |
| Payments | Use a tokenized method/payment link, reconcile asynchronous success/failure/settlement/refund and duplicate/out-of-order callbacks against the account | Processor sandbox, merchant configuration, supported tokenization and settlement contract |
| Prescribing and clinical exchange | Author/review a prescription or continuity-of-care export, validate identities/required fields and retain accepted/rejected/corrected history | Supported prescribing/exchange service, clinician enrollment where required, jurisdiction-specific acceptance |
| Program bridges and referrals | Launch/export to the named program or service with the correct patient and traceable result; verify machine/clinic settings and failures | Licensed test application or partner endpoint, supported interface and authorized test data |

A configurable launcher, mock transport or successful file export is an implementation step. Each actual integration remains open until its own supported environment and failure cases have been exercised.

### Patient access: intake, communication and online booking

**Outcome:** an invited patient can access only their permitted records, complete reviewed intake, choose valid availability, exchange messages and make a reconciled payment, with staff seeing delivery and exception states.

The app currently has local patient forms, contact preferences and manual confirmation history. Portal identity/access, external delivery, online booking reconciliation and remote writeback require new boundaries. [Forms evidence](forms-signature-evidence.md), [confirmation workflow](confirmations.md), [access control](access-control.md), [eServices requirements](features.md#eservices-and-patient-access).

**Next outcomes:** explicit consent/preferences and templates; delivery attempts, retries and inbound routing; invitations and patient/provider authorization; browser/mobile forms with matching and staff-reviewed changes; permitted statements/images/treatment/appointment views; online scheduling using the same transaction-time capacity checks; check-in and remote signatures; processor-backed payment links. Model device enrollment and version/capability compatibility for any kiosk/mobile client.

**Exit scenario:** invite a fictional patient, reject a different patient's record access, process an expired link and a duplicate delivery callback, review conflicting intake edits, book a slot that becomes unavailable during submission, and reconcile a payment after a delayed callback. Confirm message consent and restricted image visibility at the server. This depends on deployment identity/security and the respective messaging/payment adapters, not just responsive UI.

### Imaging and specialized clinical capability

**Outcome:** staff can acquire, organize, review and associate images with the correct patient/procedure/claim using the actual supported devices, and complete the remaining specialized clinical record workflows.

Image versions already preserve originals; chart and tooth geometry are schematic. Acquisition, mount layouts, calibrated measurements and diagnostic image-processing equivalence are distinct work. [Imaging evidence](imaging-evidence.md), [tooth evidence](tooth-contract-evidence.md), [chart annotations](chart-annotations.md), [clinical requirements](features.md#clinical-chart).

**Next outcomes:** mounts and reordering/unmounting; scanner/sensor/camera capture; image provenance and claim linkage; clipboard/export/printing; approved measurement/calibration behavior; code-specific restoration geometry, positioned extra teeth and remaining chart layouts; orthodontic visits/hardware and clinical note/signature requirements. Keep any clinical-AI adapter or transcription with clinician approval separately defined, as required by the inventory.

**Exit scenario:** acquire an image on each supported device/driver/OS combination, interrupt or cancel acquisition, confirm patient association and original bytes, organize a mount, save/reopen annotations and export/print with documented dimensions. For geometry/measurements and clinical workflows, obtain appropriate clinical review. A browser PNG fixture cannot verify sensor integration or diagnostic fidelity.

### Deployment, data migration and recovery

**Outcome:** a supported installation can be installed, operated, upgraded, backed up and recovered without losing records, files, balances or audit history.

The desktop currently uses a local SQLite database and shared IPC router; the browser server binds to loopback. Versioned migrations and a readable backup are implemented. Full restore, operating recovery, production network/multi-workstation behavior and vendor-data conversion are still open. [Architecture](../README.md#data-and-architecture), [storage migrations](../src/storage.rs), [access-control limitations](access-control.md#verification-and-limits), [restore acceptance](acceptance.md#required-manual-and-integration-scenarios).

**Next outcomes:** supported deployment topology and clinic/timezone/DST policy; configurable permission/date-lock requirements; network authentication/concurrency design where needed; encryption/key custody and recovery policy; monitored backup/restore workflow; representative import mapping with reconciliation; signed/reproducible distributable builds, supported Windows/macOS install/update paths, native print/save behavior and operational diagnostics. The local mutex and fixed role model should be assessed against the selected deployment rather than assumed to scale to multiple workstations.

**Exit scenario:** migrate representative fictional legacy data, reconcile counts/relationships/document hashes/balances, back up while writes occur, restore to an isolated clean installation, upgrade and restart, and compare the same invariants. Exercise damaged/future-version backups, failed migrations, disk/write failures, concurrent clinical/financial edits and session/role changes. Document a supported recovery procedure and demonstrate it. Security, privacy, licensing and regional deployment review remain explicit release gates; no certification is inferred from passing tests.

## Critical path and work sequencing

On resume, make the clinical journey the next product milestone. Begin with alternative-plan ownership and immutable presentation revisions; these determine consent linkage, staged visits and conversion reporting. Reuse the existing fee, scheduling and ledger components without treating their interfaces as a finished workflow.

Run recovery/upgrade and integration discovery alongside the product work. Recovery depends on real populated fixtures and migration policy; external services depend on credentials, supported contracts and available test environments. Waiting until local features are complete to obtain those dependencies would hide release blockers. Acquisition validation similarly requires actual devices and Windows/runtime access. Availability of those resources must be recorded before committing to delivery dates.

Then close front-desk/family and checkout/day-close workflows, followed by operational/reporting and patient-access milestones. Imaging and specialized clinical work can proceed in parallel where devices and reviewers are available. These are dependency-based priorities, not a commitment to finish every milestone serially or an authorization to drop lower-priority requirements.

Continue bounded reverse engineering at the start of each workflow where behavior is uncertain. Preserve the distinction between public documentation, static managed-code evidence, observed Windows behavior and verified Enamel behavior. The vendor API surface and unavailable trial eServices need their own authorized runtime validation; independent business rules do not imply drop-in compatibility.

## Completion evidence

For each milestone, maintain a short acceptance matrix linking every scoped requirement to its source, implementation and verification. Record partially delivered behaviors inside their open parent requirement; only check a requirement when its entire stated scope has evidence. Reconcile old acceptance statements with newer checkpoints rather than reusing historical test totals as current proof.

Each release candidate needs a complete fictional practice-day walkthrough across staff roles, durable restart/readback, negative and concurrent paths, recovery/upgrade evidence, relevant native OS/device checks, and reconciliation of financial and clinical records. Integration-backed outcomes require the actual authorized service environment. Clinician/practice review should establish that the connected workflows meet the intended practice needs.

The full-feature goal remains unfinished and is paused at the user's requested checkpoint. The remaining work includes every unclosed inventory item, detailed discovery beyond the abridged manual, required third-party validation, and deployment acceptance. No numerical completion percentage or calendar promise is justified by the checklist count alone.

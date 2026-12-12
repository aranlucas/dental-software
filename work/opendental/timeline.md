# Timeline (append-only)

## 2026-10-12T18:43:32-07:00 | lead | init
- action: case-init
- command_or_ref: skills/scripts/case-init.sh
- result_summary: case directory created; scope ready_for_act=true
- artifacts: [scope.md, workitems.md]
- evidence_ids: []
- decision_delta: [case_initialized]
- carry_forward_refs: [scope.md]
- next: open PRIMARY SKILL.md and ACT within scope

## 2026-10-12 — public discovery and acceptance follow-up

- Read-only bounded pass: 15 public pages (Quick Manual, Family, Setup, Program Links, Reports, eServices, Appointment Types, Fee Schedules, Schedule Setup, Security, Treatment Finder, eClipboard, Patient Portal, Web Forms, Payment Portal).
- Expanded docs/features.md; no customer-only content or target execution.
- Rechecked insurance cap: retrieved Family page says up to ten; independent requirement uses multiple ordered plans without imposing that cap or asserting unlimited vendor support.
- Authored docs/acceptance.md against README and existing API test definitions; distinguished tests present from executed acceptance and compound feature completion.

## 2026-10-12 — Dentrix product reference

- Reviewed user-supplied packages page and six linked solution summaries (seven public pages total).
- Recovered comparison payload from public HTML data-model: Essentials, Pro, Accelerate; preserved raw HTML/hash and parsed JSON under .research.
- Added docs/dentrix-comparison.md and incremental feature gaps; separated software, integrations, operational services, and future clinical-AI assessment.
- No Dentrix runtime analysis, external messages, diagnostic-AI implementation, or source copying.

## 2026-10-12 — actual packaged API instruction analysis

- Extracted ODApi.dll, OpenDentalAPIService.exe, and OpenDentBusiness.WebApis.dll from the same hashed trial CAB.
- REA identity succeeded; ODApi members hit its representation budget. Used dnfile/dncil fallback for selected actual method instructions.
- Reconstructed encoded callsite strings offline from SecurityPerm.b CIL, retaining raw UTF-16 evidence; no target method executed.
- Traced 40 appointment verb/action combinations using a bounded interpreter that stops at method calls. Mapped 13 valid dispatch combinations and invalid-method cases.
- Inspected request path/header parsing, permission-check machinery, confirmation validation/update/logging calls, response transformation, and service listener/output behavior.
- Saved docs/api-research.md and method/hash evidence; correlated public appointment API docs only after extracting binary evidence. No network probes, credential validation, or licensing bypass.

## 2026-10-12 — bounded scheduling instruction analysis

- Reused retained ODApi CIL; inspected Slots/Confirm and six query predicates, plus bounded business availability, duration, query and lambda methods.
- Recorded concrete five-minute duration/availability behavior, enum constants, confirmation definition preferences and timestamp side effects.
- Ran 16 offline interpreter fixtures with stubbed external lookups, stopping before target persistence; no target runtime or vendor request.
- Added docs/scheduling-evidence.md and scheduling method hashes. Kept blockout, operatory fallback, runtime and compatibility claims explicitly unresolved.

## 2026-10-12 — bounded accounting instruction analysis

- Inspected 20 selected payment/split/aging methods and lambdas from the retained OpenDentBusiness.dll; preserved token/RVA/CIL hashes.
- Documented unallocated versus unearned predicates, signed procedure totals, refund construction, cross-patient allocation queries, aging date buckets and credit application.
- Added docs/accounting-evidence.md with explicit unverified persistence, downstream transaction generation and runtime parity limits. No target execution or database/processor requests.

## 2026-10-12 — bounded periodontal instruction analysis

- Inspected 14 selected business/UI methods from retained hashed assemblies, plus periodontal/tooth metadata and enum constants.
- Recorded six sites, skip-record encoding, missing/hidden tooth filtering, GM representation and actual CAL null guards/arithmetic with caller evidence.
- Added docs/clinical-evidence.md and exact method hashes; no clinical recommendation, target execution or patient/vendor request.

## 2026-10-12 — bounded insurance instruction analysis

- Inspected 14 selected benefit, deductible, estimate override and claim coordination methods from retained OpenDentBusiness.dll.
- Recorded actual plan/subscription references, secondary-claim procedure linkage, missing-value sentinels, annual/general benefit predicates and renewal-period deductible filters.
- Added docs/insurance-evidence.md and exact CIL hashes. Full coordination/annual-max utilization remains unresolved; no target execution or payer request.

## 2026-10-12 — bounded recall and lab-case instruction analysis

- Inspected 16 selected business/UI methods, retained declaration/CIL evidence and exact hashes.
- Documented recall calendar intervals, past-due/defer predicates, scheduled-date rebuild and separate lab appointment links/timestamp editing.
- Added docs/lab-recall-evidence.md; explicit gaps for complete disabled behavior, synchronization atomicity, quality protocols and runtime equivalence. No external messages or target execution.

## 2026-10-12 — bounded image metadata/render analysis

- Inspected eight selected managed methods and document/mount/annotation declarations; retained exact CIL hashes.
- Documented new-bitmap transforms, windowing branch and annotation serialization/scale/translation without claiming calibration or full original preservation.
- Added docs/imaging-evidence.md. Read-only review reported client-controlled initial revision overflow; no target execution or patient image use.

## 2026-10-12 — bounded payment-plan analysis

- Inspected nine local managed methods, agreement/charge/link declarations and schedule enums; retained exact CIL hashes.
- Correlated official public payment-plan and payment-allocation pages; distinguished projections, due balances and posted production.
- Added docs/payment-plan-evidence.md with independent interest-free design guidance and explicit amortization/processor gaps. No target or payer execution.

- 2026-10-12: Bounded reporting CIL pass: six methods with exact byte hashes, query date/sign/provider clauses and official public manual comparison; docs/reporting-evidence.md. Local static analysis only; no runtime parity claim.

- 2026-10-12: Recurring schedule evidence: 12 bounded business/UI/predicate methods show dated repeat materialization, holiday skip, and strict overlap predicate. Public schedule manual compared; independent rule model explicitly separated in docs/recurring-schedule-evidence.md.

- 2026-10-12: Forms/signatures static evidence: ten bounded business/UI methods for template field snapshots, content-key construction, edit clearing and timestamp/user reset. Official manual corroboration; independent structured digest and signer/capturer separation documented in docs/forms-signature-evidence.md.


## 2026-10-13 — secondary-provider mirror evidence and implementation

- Retained OpenDental.exe and business DLL identities verified; bounded decoding of AddMirrorApptsIfNeeded and its two predicates checked 40 branch destinations. Default-operatory predicates and display-row identity documented in docs/secondary-provider-scheduling.md. No vendor runtime/database/API execution.
- Implemented independent Rust scheduling for both assigned providers and one canonical visit, with matching-room display mirrors and explicit full-interval policy. Preserved assignments through queues, recall, guarded edits and immutable history.
- Full 213 Rust tests, strict Clippy, 23 Node tests, two native bridge tests and final 49.51 MiB Tauri debug bundle passed. Isolated Chromium workflow confirmed one visit/two mirrors/one charge; later pinboard fix has a focused Node regression and rebuilt bundle. Fixture signed out and own browser/runner closed.
- Full parity remains open for provider-time patterns, assignment precedence, hidden-room behavior and Windows/runtime comparison. Feature inventory and continuation checkpoint updated.

## 2026-10-13 — explicit provider-time implementation and verification

- Implemented `pattern`/`pattern_secondary` as five-minute treating/visiting-role occupancy. Empty defaults retain legacy full visits; explicit all-`/` frees provider time while patient and actual room stay reserved. Both-role segment conflicts, union working coverage, blockouts, future-booking preservation and segmented availability are independent Enamel rules. The retained vendor analysis and intentional differences are documented in `docs/provider-time-pattern-evidence.md`; no Windows process or vendor API was executed.
- Added shared accessible block editing, explicit resize/reset, interval/seconds summaries, mirror bounds, and pattern propagation through queue/recall/search/booking/history/pin review. Start/end determine duration; invalid length, leftover seconds, characters and types reject. Review fixes covered partial-second durations, all-`/` calendar activation and bounded availability prefiltering.
- Full222Rust tests passed; final bounded-search-end follow-up passed12scheduling tests. StrictClippy, JavaScript syntax,35Node tests (12provider-time),2Tauri bridge tests and final49.70MiB native debug bundle passed. Logs: `/tmp/enamel-provider-time-full-tests.log`, `/tmp/enamel-provider-time-final-scheduling.log`, `/tmp/enamel-provider-time-build.log`.
- Playwright fixture `.research/provider-time-browser.sqlite3` verified complementary shared-provider visits25/26, required-segment409 rejection, mirror26 canonical editing and visiting10:00–10:30 display, explicit60→90-minute resize/history, UI unscheduling toqueue28, stale-pin timing review, availability and booking29 with retained90-minute patterns. Visit26 remainedcancelled, queue28scheduled, twoactivevisits, ledger0, pinremoved. Focus retained after block toggle;1280viewport/document; screenshot `/tmp/output/playwright/enamel-provider-time-editor.png` visually inspected. Only favicon404 and intentional409 probes appeared in the console.
- Cleanup confirmed: fixture signed out/globals cleared, `enamel-patterns` browser closed, ownedrunner57189 stoppedexit130; native user database untouched. No browser patterned-completion, physical pin-drag or native interactive claim. Full goal stays active; procedure-derived timing/time-lock evidence is the next investigation, with no implementation claim yet. Appointment-rule configuration, automatic hygiene-procedure assignment, precedence, color/time-bar/view details and vendor runtime parity remain open.

## 2026-10-13 — reviewed procedure-time preview implementation and verification

- Bounded retained-method/public-document analysis is recorded in `docs/procedure-time-pattern-evidence.md`; no vendor process or API executed. Implemented the independent explicit-preview scope in `docs/procedure-time-preview.md`: fixed five-minute catalog/procedure timing, immutable catalog snapshots, guarded manual treatment timing edits and ordered combination without silent 39-symbol truncation. Missing timing rejects; combined timing is limited to 24 hours. Preview tokens bind saved sources, are rechecked inside appointment/queue saves and are removed before persistence. Manual fallback remains available; no automatic recalculation or persisted time lock was added.
- Catalog/procedure editors and appointment/queue preview/apply/manual flows landed with clinical role checks, separate appointment/queue concurrency guards, draft/session invalidation, visiting-pattern resize and logout clearing. Independent backend review found no blockers. Full 229 Rust tests, strict Clippy, final 14 queue tests, expanded catalog snapshot-isolation regression, JavaScript syntax, 47 Node tests (12 procedure-timing), 2 Tauri bridge tests and final 50.00 MiB debug bundle passed. Evidence logs use `/tmp/enamel-procedure-time-{full-tests,clippy,catalog-isolation,bridge,build}.log` and `/tmp/enamel-queue-procedure-timing-tests.log`.
- Isolated `.research/procedure-time-browser.sqlite3` patient 14: UI catalog 16 created procedure 17 with snapshot timing, selected with fixture procedure 15 to preview 50 minutes. Save-before-apply blocked; after apply a fixture source change caused 409 with draft retained and 0 visits / 0 ledger entries. Fresh preview/apply created appointment 18, 09:00–09:55 with 55-minute primary/secondary patterns and no token. Treatment UI changed 17 with revision/history/prior catalog 16 while 18 remained unchanged. Final assets then UI-unscheduled 18 into queue 19, previewed/applied 55→75 minutes, saved revision 3, manually booked 20 at 09:00–10:15, left 18 cancelled / 19 scheduled and ledger 0; reschedule 20 preview also worked.
- Browser inspection caught Proposed-column clipping; final CSS wrapping/fixed-table-layout correction was reloaded and inspected. Viewport/document 1200 pixels and both review tables client/scroll 436 pixels. `/tmp/output/playwright/enamel-procedure-timing-preview.png` records the final reschedule review only. Console had favicon 404 and intentional stale 409. The final native debug bundle was rebuilt after the CSS fix.
- Cleanup confirmed: signedOut/reviewCleared/fixtureCleared true, `enamel-procedure-time` closed, runner 86522 stopped with exit 130; earlier runners 82666/64325 stopped and native user database untouched. No interactive-native, Windows/vendor API or automatic-time-lock parity claim. Scoped feature checked; broad goal active; local changes uncommitted and no PR requested.


## 2026-10-13 — automatic draft timing and time locks

- Implemented persisted `time_locked` and clinically authorized selection/unlock recalculation, with guarded saves, exact-duration comparison, safe legacy/manual defaults, secondary-bar preservation and asynchronous draft cancellation. No background retiming of saved visits. Queue/recall/pin/history propagation and trusted transfers included; manual Book/Search bar overrides lock. Empty-selection changed drafts retain manual timing with an explanation. See `docs/automatic-timing.md`.
- Independent review found and fixed malformed-body panic before object validation and empty-selection draft/server mismatch. Final237Rust/strictClippy/JSsyntax/59Node/2bridge/50.11MiB Tauri debug passed. Logs `/tmp/enamel-automatic-timing-{full-tests,clippy,node-tests,bridge,build}.log`.
- Browser isolated patient14/procedures15/16: automatic20→45, visiting edit locks/unlock recalcs, save17false; reopen unchanged; deselect→20→empty retained/manual. Stale source409 preserves draft/saved data; recalc50save; unschedulequeue18false50; queueedit25; pin/manualbook19false25 at newstart, queue18scheduled,17cancelled,pins0,ledger0. History flag transitions confirmed. A post-submit test read raced reload; explicit reload verified final state. Screenshot `/tmp/output/playwright/enamel-automatic-timing.png` inspected with no horizontal overflow.
- Cleanup signedOut/reviewCleared/initialCleared/fixtureCleared/pinsCleared true; browserclosed; ownrunners69684/50346stopped. Native DB untouched, local changes uncommitted. Full goal active; no Windows/vendor API or full feature-parity claim. Next bounded investigation: provider/code timing overrides and appointment assignment/type precedence.

## 2026-10-13 — provider-specific timing and stopping checkpoint

- Retained EXE/DLL analysis covered provider-note lookup/persistence/deletion, hygiene timing selection, provider-change handlers and appointment-type branches. Focused metadata/CIL extraction verified 39 methods and 219 direct branch destinations. REA artifact success/representation limits and independent fixed-five-minute/versioned-rule differences are recorded in `docs/provider-timing-evidence.md`. No Windows/vendor API execution.
- Implemented immutable provider/code timing versions, explicit empty versus inheritance, guarded hygiene snapshots/classification, resolved source/version review, automatic draft provider changes, transaction-time stale guards and queue transfer locking for changed providers. Indexed provider names/latest versions once per quote. Independent backend review found no remaining blocking selection or authorization defect.
- Final 244 Rust tests, strict Clippy, JS syntax, 65 Node tests, 2 bridge tests and 50.36 MiB Tauri debug bundle passed. Logs `/tmp/enamel-provider-timing-final-{tests,node,bridge,build}.log`. Browser `.research/provider-timing-browser.sqlite3` verified publication/classification, 50→60→65-minute provider timing with stale-save rejection, unknown override rejection, inheritance→45, then queue rebook with changed provider/manual timing and zero ledger entries. Browser checks preceded indexing refactor; final automated checks/build followed it. Screenshot `/tmp/output/playwright/enamel-provider-timing.png` inspected.
- Cleanup returned signedOut/reviewCleared/initialCleared/fixtureCleared/pinsCleared true; `enamel-provider` closed; owned runner45552 exit130, earlier37493 stopped; native DB untouched. No commit/PR created.
- User requested task updates and a good stopping point. Updated feature inventory, contracts, acceptance, continuation and `docs/delivery-roadmap.md`; current scoped milestone complete, full goal paused/unfinished. Next on resume: examination → treatment alternatives → accepted staged care, with recovery/upgrade and integration discovery in parallel. No next feature started.

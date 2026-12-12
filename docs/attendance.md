# Attendance and waiting room

Reference checked October12,2026: [Open Dental Waiting Room](https://www.opendental.com/manual/waitingroom.html) describes arrivals without seating as waiting, with configurable confirmation triggers. [Edit Appointment](https://www.opendental.com/manual/aptedit.html) documents arrival, seating and dismissal time edits. Earlier bounded binary evidence is in `scheduling-evidence.md`. Enamel's explicit attendance actions are an independent workflow; configurable vendor confirmation-trigger behavior is not yet implemented.

## Contract

POST `/api/appointments/{id}/attendance` accepts a nonnegative `revision`, `action` (`arrive`, `seat`, `dismiss`, `correct`), optional `reason` (up to2000bytes), and correction-only `times`. Unknown fields are rejected. Actions use server UTC time. Seating requires arrival and no prior seating/dismissal; dismissal requires arrival. Cancelled/broken appointments cannot receive ordinary actions. Completed appointments can receive dismissal or a reasoned attendance correction, but cannot arrive or seat anew.

Correction requires a nonblank reason and a `times` object containing `arrived_at`, `seated_at`, `dismissed_at` as RFC3339 strings with offsets or null. Null clears a time. Arrival must precede seating/dismissal, dismissal must follow seating when present, and no event can be in the future. Dismissal without seating is allowed for patients leaving before being seated. Correction does not complete or reopen treatment.

The transaction checks `attendance_revision`, inserts an immutable `attendance_events` row containing before/after values, action, reason, server actor and time, updates operational fields on the appointment and audits the update. Generic event creation/update is blocked; appointment POST/PUT cannot forge operational timestamps or revision. Existing appointments without a revision begin at0. Historical arrival/seating status updates continue through a helper that records the same event history; UI now uses the dedicated attendance actions. Old timestamps remain readable without fabricated retrospective audit events.

Attendance does not change confirmation, post charges or complete procedures. Completed appointment attendance corrections are a deliberate narrow exception to general completed-appointment immutability. Moving an appointment to a different calendar date is rejected while it retains arrival data; staff must correct/clear attendance first. Same-date scheduling edits remain permitted.

Admin, clinician and receptionist may record/correct attendance. Billing and read-only may review operational state/history but cannot write. Reasons should describe operational corrections; these records are visible to scheduling staff.

## Interface and verification

Schedule includes a waiting-room panel filtered by the selected date, provider and room, sorted by arrival. Waiting excludes seated, dismissed, completed, cancelled and broken visits. A separate visit-attendance table supports arrival/seating/dismissal and history. Wait-minute displays refresh every60seconds using the workstation clock. This is the selected schedule date (also in week mode), not an implicit all-days queue. Times display in the device timezone; correction inputs convert device-local date/time to timezone-bearing instants. Practice timezone/DST configuration and clock-skew reconciliation remain outstanding, as do automated check-in, confirmation triggers and configurable alerts.

Rust tests verify ordering/future rejection, stale revisions, preserved history, correction clearing, no ledger changes, role boundaries, server actor attribution, protected fields and reschedule blocking. Browser fixture `.research/attendance-smoke.sqlite3` verified arrival→waiting, seating→removed from waiting, dismissal without lifecycle/confirmation changes, correction clearing at revision4, new arrival, room filtering and no page overflow at900px. Latest checks:109 Rust tests,7 chart Node tests,2 native IPC tests, strict Clippy; Tauri debug bundle42.47MiB.

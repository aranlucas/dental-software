# Confirmation queue and contact history

The independent confirmation state was already modeled separately from appointment lifecycle and attendance. This adds a local staff-recorded contact workflow; it is not an email/SMS transport or a claim that a patient message was delivered. The vendor confirmation semantics observed statically are documented in `scheduling-evidence.md`.

## Backend

POST `/api/appointments/{id}/confirmation` accepts `revision`, `expected_start`, `confirmation` (unconfirmed/contacted/confirmed/declined), `channel` (phone/in_person/email/text/other/status_only), and a nonblank note up to2000bytes. Unknown fields are rejected. The appointment must remain active (not completed/cancelled/broken), its confirmation revision must match, and its start time must equal the reviewed start. Every accepted outcome increments confirmation_revision and writes an immutable confirmation_events record, even if the outcome remains the same, allowing repeated contact attempts.

Events retain patient/appointment IDs, appointment time as recorded, previous/new confirmation, channel, note, authenticated staff identity, server timestamp and delivery_status=not_sent_by_application. Appointment updated time and event timestamp agree. The event and appointment update/audit share a transaction. Generic collection create/update is blocked and appointment writes cannot forge revision/timestamp. Admin, clinician and receptionist may record outcomes; billing/read-only may review scheduling records/history only. Appointment status, attendance and billing remain unchanged. Declined does not automatically cancel the visit.

Generic appointment confirmation edits also write history as status_only. Moving the appointment start resets confirmation to unconfirmed and records that reset, including when a confirmation value is simultaneously submitted. The UI dropdown uses the revisioned endpoint so stale screen actions are rejected. Initial confirmation supplied during appointment creation remains part of the create record/audit, without fabricating a separate contact event. Older records lacking a confirmation revision start at0.

## Interface

Schedule exposes a Confirmation queue view. It filters active visits by an inclusive date range (up to90days), provider, room, and confirmation state; needs_contact excludes confirmed visits. Results are sorted by time and paginated25perpage. Patient phone/email display as reference details. Record outcome captures staff's chosen method and note, then refreshes the queue. History displays each outcome and the visit time it referred to. No controls send messages. The page distinguishes manually recorded contact from integrated delivery.

Automated reminders, patient replies, consent preferences, contact templates, delivery receipts/retries, bulk contact and externally verified identity remain open. The queue currently filters locally loaded practice state, not a server-paginated query for large deployments. Operational contact notes are visible to scheduling roles and should not contain clinical narratives.

## Verification

119 Rust tests and strict Clippy passed;7chart tests and2nativeIPC tests passed; Tauri debug bundle43.28MiB. Regressions cover same-status repeated attempts, stale revisions/time changes, closed visits, required note, preserved appointment/attendance/billing, automatic confirmation reset on reschedule, role boundaries, authenticated actor and protected event creation. Existing confirmation/timestamp tests remain green.

Browser fixture `.research/confirmation-smoke.sqlite3`:4needs-contact visits; phone confirmation ofvisit2 reduced queue to3 without changing scheduled status or arrival. Rescheduling moved confirmation back to unconfirmed atrevision2; submitting the old form returned the stale appointment error. Both original contact and reset appeared in history with distinct appointment dates and manual-delivery labeling.900px page had no horizontal overflow; wide history tables scroll within the panel.

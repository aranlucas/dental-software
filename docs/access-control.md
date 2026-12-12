# Local staff access control

## Current boundary

`open_app` wraps the shared application router in authentication and permission middleware. This is the entry point for both the browser server and Tauri. Static assets and three authentication endpoints (status, first administrator setup, login) are public. Every other API call requires an unexpired bearer session. The native API bridge, document export and backup export forward the token through the same middleware; there are no privileged desktop export exceptions.

Passwords use randomly salted Argon2id PHC hashes through RustCrypto's documented password API ([argon2 0.5.3](https://docs.rs/argon2/0.5.3/argon2/)). Sessions contain 32 bytes of OS-generated randomness, store only a SHA-256 token digest, and expire after eight hours. UI tokens live only in memory. Staff responses and audit entries exclude password hashes and tokens. All API responses, including failures and public authentication responses, use `Cache-Control: no-store`.

Five failed attempts lock a known username for five minutes; unknown usernames share a bounded persisted lockout key. Staff deactivation, password changes and other staff updates revoke that member's sessions. Administrative mutations protect the last active administrator. First-run bootstrap is atomic and available only while no staff record exists. No default credentials or external password-reset service is installed.

## Built-in role matrix

| Role | Records visible | Mutations |
|---|---|---|
| Administrator | All, including audit and backups | All implemented workflows and staff administration |
| Clinician | Shared patient/scheduling/task records and clinical records/documents | Patient, appointment, task/recall, document, procedure, note, finding, periodontal exam and treatment-plan workflows |
| Billing | Shared records and account/insurance records | Patient demographics, tasks, ledger, allocation, refund recording, claims, statements, plan/enrollment and estimate workflows |
| Receptionist | Shared patient/scheduling/task/recall/catalog records | Patient demographics, appointments, tasks and recalls; cannot complete appointments and thereby post clinical charges |
| Read-only | All practice record collections, except audit/staff and backup export | None; own session logout is allowed |

Only administrators manage provider/operatory catalogs, laboratory catalogs and schedules. Laboratory cases are clinical records; recall scheduling is available to clinical and reception staff. Financial account/family endpoints allow administrator, billing and read-only. Clinical history/document-file endpoints allow administrator, clinician and read-only. All staff can query appointment availability. Billing/reception patient responses omit medical alerts and patient notes; attempts to write those keys fail, including through patient creation. Family responses apply the same redaction. Appointment reasons remain visible to scheduling staff. This is a fixed initial policy, not configurable permission groups or clinic-specific access isolation.

State responses always include collection keys, with unauthorized collections empty. Nonadministrators receive no audit records. The browser applies role-aware controls for usability, but server checks are authoritative. Logout clears patient state and document blobs; session epochs prevent delayed old-session requests from restoring prior data after a role switch.

## Audit and migration

Schema version 3 creates staff/session/attempt tables and adds nullable actor ID/name to audit. New authorized business mutations use task-local actor attribution inside their database transaction. Successful bootstrap, login and logout are attributed to the corresponding staff member. Historical events and fictional seed data remain unattributed rather than being assigned an invented operator.

## Verification and limits

50 backend tests pass. Authentication tests exercise bootstrap exclusivity, protected access, role denials, hash/token secrecy, no-store responses, expiry, logout, staff revocation, last-administrator rules and lockout. An integrated protected-router regression tests patient/family field redaction, forbidden clinical field edits, receptionist indirect-completion denial, unchanged clinical/billing records after denial, and attributed audit. Separate native IPC tests now require setup/login before patient access and backup export, while proving the unauthenticated request is rejected.

The domain workflow tests use an unwrapped in-memory core router to isolate business rules; they are not evidence of auth enforcement. The dedicated authentication/integration tests and public `open_app` entry point provide that evidence.

This implementation does not provide MFA, unattended recovery, encryption at rest, TLS network hosting, session idle expiry, device trust or a regulatory certification. The browser server remains loopback-only. Argon2 verification currently runs while holding the local database mutex; parallel practice operations pause during verification. Broader network deployment requires a different concurrency and authentication operational design. Local file/database permissions and backup custody remain separate controls.

Payment-plan collections and detail routes are visible to admin, billing and read-only staff. Only admin/billing can create plans, apply existing payments or close schedules. Generic record creation/update is blocked for plans and their receipts. Authenticated route tests cover these permissions and collection filtering.

Reports: admin, billing and read-only staff can read financial reports and export their CSV results. Clinicians/receptionists can use the due-recall report only. Report rows explicitly select permitted fields, excluding patient clinical notes and medical alerts. JSON and CSV paths share report calculations and authorization; exports carry no-store responses.

Recurring schedules and expanded calendars are visible to all staff roles. Only administrators can create, edit, activate or retire recurrence rules. Dedicated endpoints enforce optimistic revisions; generic collection writes cannot bypass them. Calendar visibility does not confer appointment mutation permissions.

Forms: admin manages templates and immutable versions. Admin/clinician create, edit and finalize patient forms; read-only can view/export. Billing/reception cannot read these collections or export them. Finalization records authenticated staff separately from declared signer identity; client-supplied actor/time cannot override server values.

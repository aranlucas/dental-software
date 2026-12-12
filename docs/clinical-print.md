# Clinical history print review

Chart's **Review / print history** uses the current date, type and text inputs and opens every matching record in a patient-specific review. **Print reviewed history** calls the browser or Tauri webview print facility. Paper/PDF output depends on the host print dialog.

The review includes patient name, local ID, date of birth, generation timestamp, filters and record count. Records sort by descending clinical date then ID. Notes preserve line breaks; procedures include description, code, tooth, surfaces, provider and status; findings include correction references; periodontal exams include draft/final status, revision and stored tooth/site measurements. Null measurements say “Not recorded”; zero and false are preserved. No signature or attestation is invented.

GET /api/patients/{id}/clinical-history/print reads patient metadata and filtered events under one database lock. It shares timeline date/text/type selection but rejects pagination parameters. Above 10,000 matching records it requires narrower filters instead of truncating. A clinical projection excludes procedure fees, pricing provenance and unrelated patient fields. Admin, clinician and read-only roles may access it; billing and reception may not.

This is current data at generation time, not an immutable historical export. Superseded findings remain visible with correction references. Completed procedures use completion date; other procedures use creation date. Findings use observation date and perio uses exam date. Date filters are inclusive and use the stored date portions.

Patient/tab/session changes and logout discard the review. A generation guard rejects delayed responses after navigation. All record text is escaped before rendering. The print stylesheet hides surrounding navigation, preserves the patient/filter header and repeats table headings.

## Verification

All 196 Rust tests passed with strict Clippy. Regressions check complete output beyond the 25-row timeline page, patient isolation, clinical-only projection, search/date/type filters, invalid pagination and absent patients. The routed clinician test verifies pricing provenance stays hidden; policy assertions cover all five roles.

Nine Node tests passed (seven chart, two clinical-print), including markup escaping, multiline text, planned/draft status and periodontal zero/false/null values. Both Tauri bridge tests passed.

An isolated browser fixture reviewed 28 records, filtered to one note, displayed markup literally, omitted fees, invoked a mocked print function with the print class and removed the class afterward. A delayed response after navigation was discarded. Shared header negative margins were identified and overridden. Physical printer output and platform pagination have not been verified.

Remaining work includes chart-image export, signed progress-note amendments and fuller vendor semantics. This does not establish complete Chart parity.

The final stylesheet was served by the rebuilt isolated runner and verified at a 1280px viewport with no document overflow. The desktop debug bundle rebuilt successfully after that correction. The fixture session was logged out, its review cleared and its runner stopped. The user's native database was not accessed.

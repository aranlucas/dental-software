Enamel practice transfer v1
Fictional demonstration data only. This unencrypted file contains private records.
Keep it protected and inspect manifest.json before continuing.

The conversion folder contains UTF-8 CSV files. Use one source name in the receiving
workspace. Import the numbered parts in sequence. Confirm possible duplicates.
Keep the final literal marker column when importing. It preserves characters that
might otherwise be evaluated as spreadsheet formulas.

01  Patient roster. Family heads precede dependents. Consent is not carried over.
02  Unsettled charges and credits. Confirm each part's independent ledger total.
03  Planned or accepted care, recall due dates and future scheduled appointments.
    Check rooms, providers, schedules, links, confirmation and held options.
04  Procedures, visits and notes for historical review. These do not create charges
    or count as signed or independently verified records in the new workspace.

Open cases, holds, recare rules, drafts, signature verification and pending claims
require separate review. Inspect all exceptions. Structured files contain one JSON
object per line for each saved practice collection and appointment changes where
selected. They include internal history. They are not patient copies. File metadata
does not include binary originals. No staff credentials, sessions or database audit
table are exported. Use Backup & recovery to move a complete working database.

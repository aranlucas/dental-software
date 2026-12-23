# Enamel — Rust dental practice software

An independent implementation informed by the Open Dental evaluation package and public workflow documentation. The feature-parity goal is ongoing. This is a development application for fictional data, not a finished clinical system. The [Dentrix comparison](docs/dentrix-comparison.md) adds revenue-cycle, engagement and analytics requirements.

## Desktop (Tauri 2)

```sh
npm install
npm run desktop:demo
# Build a native app bundle:
npm run desktop:build
```

The desktop app embeds the interface and calls the same Rust application through IPC; it does not open an HTTP port. It stores data in the operating system's application-data directory (`~/Library/Application Support/com.enamel.desktop/enamel.sqlite3` on macOS). Native save dialogs export backups and documents. `--demo` opts into fictional seed data. The desktop and browser development databases are separate.

## Browser development

Requires Rust and Cargo. The backend and embedded frontend ship in one executable.

```sh
cargo run -- --demo
# Open http://127.0.0.1:3000
```

`--demo` seeds four fictional patients only when no patients exist. Without it, a new database starts empty. SQLite persists to `data/enamel.sqlite3`; set `ENAMEL_DB` to select another file. The server binds to loopback only. It listens on port 3000; set `ENAMEL_PORT` to use another port, or `0` for any free one. Browser writes are accepted only from the port in use.

Run the same checks as CI (see [AGENTS.md](AGENTS.md)):

```sh
npm ci
npx playwright install chromium  # once, for the browser test
npm run verify          # server, JavaScript and browser
npm run verify:desktop  # Tauri desktop app; CI runs this on macOS
```

## Current workflows

- Patient records, demographics, guarantor reference, medical alert and notes.
- Appointment scheduling with provider, room, and patient overlap detection; status updates.
- Recurring weekly working hours/blockouts, alternate-week patterns, excluded occurrences, dated exceptions and a day/week resource calendar. Calendar changes protect existing future bookings.
- Tooth/surface treatment records, priorities, fees, progress notes, and an interactive mouth chart with upper/lower arches, surface findings, keyboard navigation, and a tooth-detail panel. Supernumerary records are available separately without an assigned arch position.
- Versioned form templates, patient drafts, typed or drawn attestations, immutable finalized records, and verified JSON exports.
- Complete treatment and post its charge atomically; repeated completion does not duplicate charges.
- Append-only account ledger, payments, adjustments, and balances in integer cents.
- Interest-free installment plans over existing charges, with exact-cent schedules, allocation-aware balances, and closure snapshots. Plan payments allocate an existing receipt; they do not collect funds.
- PNG, JPEG and PDF import, categorized document metadata with revision history, original-file downloads, and versioned image transforms and annotations.
- Image comparison, crop/rotation/flips, brightness/contrast, zoom/pan and rendered PNG copies; saved edits retain original bytes.
- Tasks, recalls, audit history and downloadable SQLite backup.
- Practice reports for ledger production/collections, patient aging, due recalls and active installment plans, with filtered totals, patient drill-downs and CSV export.
- Insurance plan metadata and patient enrollment; manually tracked claims with controlled status transitions and one-time insurance receipt posting.
- Immutable saved treatment-plan snapshots and print views.
- Attached appointment procedures complete and charge atomically when a visit is completed.

The [feature inventory](docs/features.md) distinguishes target requirements from verified implementation. [Trial research](docs/research.md) records artifact identities, evidence and limitations. Current coverage does not include insurance adjudication, electronic claims transmission, eRx, sensor integrations, eServices, complete accounting, or production access control.

## Data and architecture

Axum serves the HTTP API and embedded HTML/CSS/JavaScript; Rust owns persistence and business rules. SQLite writes and their audit entries share a transaction. The current single-practice model stores validated JSON records with indexed collection names; this is an initial schema, not an Open Dental database import layer. New audit events capture the authenticated operator; legacy and seeded events retain an empty actor.

Money is integer cents. Appointment times represent practice-local wall-clock time. Completed treatments and ledger entries are immutable; corrections use an adjustment. Uploads are capped at 5 MiB and restricted to PNG/JPEG/PDF signatures. Local operation is the initial deployment scope; encryption/key management, recovery testing and clinical acceptance remain outstanding. Local staff authentication and built-in role permissions now protect HTTP and desktop API access.

## Reverse engineering tools

REA 6.4.0 is installed globally with `npm install --global rea-agents` and registered for Codex with `rea setup --client codex --yes`. Its CLI works in the current session; newly registered MCP tools require a client restart. Raw downloaded vendor artifacts and generated analysis are kept in ignored `.research/`, not redistributed with this application.


## Staff sign-in

On the first launch for a database, create its administrator through the setup screen. No default credentials are installed. Passwords must be 12–256 bytes. Sign in again after a page reload or desktop restart; bearer tokens are held only in UI memory and expire after eight hours. Administrators create staff accounts in Manage and assign admin, clinician, billing, receptionist, or read-only roles. Staff changes revoke that member's sessions. The last active administrator cannot be removed or demoted.

Database schema version 4 adds immutable appointment change snapshots; version 3 added staff/session storage and audit attribution. Both upgrade automatically. Backups include password hashes and require administrator access. This is local application authentication, not database-at-rest encryption, MFA, or a production compliance certification. See [access-control.md](docs/access-control.md) for current role boundaries and verification.

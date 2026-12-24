# Agent guide

Use fictional data only. Never open or copy a real practice database.

- Verify with `npm run verify` and, for the separate `src-tauri` Cargo workspace, `npm run verify:desktop`. Neither needs secrets. Install Chromium once with `npx playwright install chromium`. Not covered: other browsers, screens beyond sign-in and opening a demo chart, the packaged desktop app, its windows and native save dialogs.
- To run the app next to another instance, give it its own port and database: `ENAMEL_PORT=3100 ENAMEL_DB=/tmp/demo.sqlite3 cargo run -- --demo`.
- Money is integer cents. Appointment times are practice-local wall-clock time.
- Completed treatments and ledger entries are immutable; correct them with an adjustment. SQLite writes and their audit entries share a transaction.
- Keep raw vendor artifacts and generated analysis in ignored `.research/`; never redistribute them with the application.

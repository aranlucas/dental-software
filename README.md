# Enamel — Rust dental practice software

Explore scheduling, treatment records and billing in a fictional dental practice. Start with the [desktop demo](#desktop-tauri-2) for a local walkthrough.

An independent implementation informed by the Open Dental evaluation package and public workflow documentation. This is a development application for fictional data, not a finished clinical system.

It does not include insurance adjudication, electronic claims transmission, eRx, sensor integrations, eServices, complete accounting, or production access control. Authenticator-app sign-in is optional. The app has no database-at-rest encryption or compliance certification.

![A sunlit dental treatment room with a blue chair and curved reception desk.](docs/images/cover.jpg)

See the [workflow comparison](docs/workflows.md) for a walkthrough, product references and integration limits.

## Desktop (Tauri 2)

```sh
pnpm install
pnpm run desktop:demo
pnpm run desktop:build   # native app bundle
```

Data is stored in the operating system's application-data directory (`~/Library/Application Support/com.enamel.desktop/enamel.sqlite3` on macOS), separate from the browser database.

## First visit

Open **Manage → Setup guide** after creating the first administrator. A new practice can set up the office, rooms, providers, weekly hours and visit types together. The checklist also links to patient import, staff permissions, fee schedules, templates, recalls and backup checks. The demo’s existing visits can be kept. Use fictional information only.

## Browser development

Requires Rust and Cargo. The browser build groups adjacent stylesheets and ordinary scripts from `static/index.html`. Keep that file in load order. The desktop uses the same files individually, and a test checks that the browser receives identical content. Only public asset groups can be revalidated from the browser cache. API responses use `no-store`.

```sh
cargo run -- --demo
# Open http://127.0.0.1:3000
```

`--demo` seeds four fictional patients when no patients exist; without it, a new database starts empty. `ENAMEL_DB` selects the database file (default `data/enamel.sqlite3`). `ENAMEL_PORT` selects the port; `0` picks any free one.

On the first launch for a database, create its administrator through the setup screen. There are no default credentials. To require an authenticator app for your own account, select your name in the sidebar and choose **Set up authenticator**. Save your single-use recovery codes separately.

## Rehearse a recovery

As administrator, open **Manage → Backup & recovery** and choose **Protect a backup**. Save a separate passphrase of at least 16 characters. Enamel cannot recover it. The resulting `.sqlite3.age` file contains an encrypted snapshot. **Download practice copy** creates an unencrypted `.sqlite3` instead. Both include staff password hashes, sealed authenticator keys and recovery code hashes and omit active sessions. Keep files protected and use fictional data only. Compare the saved file with the download fingerprint and save the report separately.

For offline verification and a restore to an unused path, this build recognizes Enamel schema versions 4 through 12. Older copies are checked against their original schema. Opening a restored practice upgrades the copy and requires a fresh sign-in. The following example uses a POSIX shell.

```sh
cargo run --locked -- --verify-backup enamel-backup.sqlite3.age
ENAMEL_DB=rehearsal.sqlite3 cargo run --locked -- --restore-backup enamel-backup.sqlite3.age
ENAMEL_DB=rehearsal.sqlite3 ENAMEL_PORT=0 cargo run --locked
```

The first two commands prompt privately for the passphrase and exit without serving requests. To check a plain copy use its actual filename. The restored database is ordinary unencrypted SQLite. The third command starts only the new copy. Sign in again with the administrator credentials from the backup. After comparing a saved file, administrators can sign the check, record a completed rehearsal with the restore report and set [reminders in My work](docs/workflows.md#signed-checks-and-rehearsal-reminders). See [recovery checks and limitations](docs/workflows.md#backup-and-recovery).

## Checks

```sh
pnpm install --frozen-lockfile
pnpm exec playwright install chromium  # once, for the browser test
pnpm run verify          # server, JavaScript and browser
pnpm run verify:desktop  # Tauri desktop app; CI runs this on macOS
```

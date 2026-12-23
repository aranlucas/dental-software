# Agent guide

Enamel is a Rust server with SQLite (`src/`), a plain JavaScript interface (`static/`) and a Tauri desktop app (`src-tauri/`). Use fictional data only. Never open or copy a real practice database.

## Verify a change

```sh
npm ci
npx playwright install chromium  # once, for the browser test
npm run verify          # server, JavaScript and browser: about 40 seconds on a first build, 10 after
npm run verify:desktop  # desktop app: about 50 seconds on a first build
```

CI runs these same two commands, `verify` on Linux and `verify:desktop` on macOS. Neither needs secrets.

- `verify`: Tauri CLI check, Node tests, `cargo fmt`, `cargo clippy`, `cargo test`, and one Playwright test (`npm run test:e2e`) that signs in and opens a demo chart. Playwright starts the server on a free port with a temporary demo database and removes both afterwards.
- `verify:desktop`: `cargo fmt`, `cargo clippy` and `cargo test` for `src-tauri`, which is a separate Cargo workspace.

To run the app next to another instance, give it its own port and database: `ENAMEL_PORT=3100 ENAMEL_DB=/tmp/demo.sqlite3 cargo run -- --demo`.

Not covered: other browsers, interface screens beyond that one path, the packaged desktop app (`npm run desktop:build`), its windows and native save dialogs.

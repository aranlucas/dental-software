# Agent guide

Enamel is a Rust server with SQLite (`src/`), a plain JavaScript interface (`static/`) and a Tauri desktop app (`src-tauri/`). Use fictional data only. Never open or copy a real practice database.

## Verify a change

```sh
npm ci
npm run verify          # server and JavaScript: about 30 seconds after the first build
npm run verify:desktop  # desktop app: about 1 minute on a first build
```

CI runs these same two commands, `verify` on Linux and `verify:desktop` on macOS. Neither needs secrets.

- `verify`: Tauri CLI check, Node tests, `cargo fmt`, `cargo clippy` and `cargo test`.
- `verify:desktop`: `cargo fmt`, `cargo clippy` and `cargo test` for `src-tauri`, which is a separate Cargo workspace.

Not covered: the packaged desktop app (`npm run desktop:build`), its windows and native save dialogs.

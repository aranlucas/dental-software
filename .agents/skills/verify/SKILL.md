---
name: verify
description: Verify Enamel by running the Rust server on a fictional demo database and working a patient visit in a headless browser. Use before shipping a change to the API, access rules, money, scheduling or the interface; skip for docs-only or test-only changes.
---

# Verify Enamel

`pnpm run verify` and `pnpm run verify:desktop` cover the suites. This works a visit in the running app and checks the ledger behind it. Fictional data only: never point it at a real practice database.

Run every block from the repository root, in one bash or zsh shell. You need Rust, Node.js, jq, perl, lsof and Google Chrome.

## Launch

The run builds a copy of your working tree in a temporary folder, with a temporary home folder and an empty environment. `.env` files are left out. Your checkout, its `.git`, `target` and `data` stay as they are. The database is a new file in that folder. The system picks a free port, so several runs can share the machine. The build downloads the crates again and takes about a minute.

```sh
inside() { cd "${1:?run Launch first}" && shift && exec env -i PATH="$NODE_BIN:$RUST_BIN:$PATH" HOME="$RUN/home" TMPDIR="${TMPDIR:-/tmp}" LANG=en_US.UTF-8 CARGO_HOME="$RUN/home/.cargo" CARGO_TARGET_DIR="$COPY/target" ENAMEL_DB="$RUN/demo.sqlite3" ENAMEL_PORT=0 "$@"; }
in_run() { (inside "$@"); }
sources() { (cd "${ROOT:?}" && git --no-optional-locks -c core.quotePath=false -c core.fsmonitor=false ls-files -co --exclude-standard | while IFS= read -r f; do case ${f##*/} in .env.example | .env.schema) ;; .env | .env.* | .dev.vars*) continue ;; esac; [ -f "$f" ] && echo "$f"; done); }
owner() { [ -n "$2" ] && [ "$(lsof -nP -t -iTCP:"$1" -sTCP:LISTEN | sort -u)" = "$2" ]; }
kin() { local p; echo "$1"; for p in $(pgrep -P "$1"); do kin "$p"; done; }
born() { echo $(ps -o lstart= -p "$1"); }
track() { local p g; [ -n "$1" ] && for p in $(kin "$1"); do for g in $(ps -o pgid= -p "$p"); do [ "$g" = "$(echo $(ps -o pgid= -p $$))" ] || grep -q "^$g " "$RUN/groups" || echo "$g $(born "$g")" >> "$RUN/groups"; done; done; }
living() { local g at; while read -r g at; do [ -n "$(born "$g")" ] && [ "$(born "$g")" != "$at" ] || { pgrep -g "$g" > /dev/null && echo "$g"; }; done < "${RUN:?}/groups"; }
launch() {
  [ -z "${RUN:-}" ] || { echo "RUN is set: clean up the earlier run first"; return 1; }
  ROOT=$PWD LAUNCHED= CHECKED= APP= APP_PORT= NODE_BIN=$(dirname "$(node -p process.execPath)") RUST_BIN=$(rustc --print sysroot)/bin EVIDENCE=${VERIFY_EVIDENCE:-$(mktemp -d)}
  RUN=$(mktemp -d "$(cd "${TMPDIR:-/tmp}" && pwd)/verify-enamel.XXXXXX") && COPY=$RUN/app && : > "$RUN/groups" && mkdir -p "$COPY" "$RUN/home" "$EVIDENCE" || return 1
  sources > "$RUN/sources" && tar -cf "$RUN/copy.tar" -T "$RUN/sources" && tar -xf "$RUN/copy.tar" -C "$COPY" || return 1
  { in_run "$COPY" cargo --version && in_run "$COPY" cargo build --locked && in_run "$COPY" npm install --prefix "$RUN/cli" @playwright/cli@0.1.27; } > "$EVIDENCE/build.log" 2>&1 < /dev/null || { tail -20 "$EVIDENCE/build.log"; return 1; }
  serve && LAUNCHED=$RUN
}
serve() {
  local i; : > "$RUN/started"
  inside "$COPY" perl -e 'setpgrp; exec @ARGV' ./target/debug/enamel --demo > "$RUN/started" 2>&1 < /dev/null & APP=$!
  for i in $(seq 60); do
    sleep 0.5; track "$APP"; kill -0 "$APP" || break
    URL=$(sed -n 's/.*app: \(http:[^ ]*\).*/\1/p' "$RUN/started"); APP_PORT=${URL##*:}
    owner "$APP_PORT" "$APP" && curl -sf "$URL/api/auth/status" && cat "$RUN/started" >> "$EVIDENCE/server.log" && return
  done
  cat "$RUN/started" | tee -a "$EVIDENCE/server.log"; return 1
}
launch; echo " launch $?"; printf 'RUN=%q EVIDENCE=%q\n' "$RUN" "$EVIDENCE"
```

`{"bootstrap_required":true} launch 0` means the server answers and the database is empty: no login exists yet. Anything else: read `build.log` and `server.log` in `$EVIDENCE`, clean up and stop. Keep the `RUN=` line: Clean up needs it in a new shell.

## Doctor

```sh
doctor() {
  local bad=0; CHECKED=
  check() { if eval "$2" > /dev/null 2>&1; then echo "ok      $1"; else echo "FAILED  $1"; bad=1; fi; }
  same() { local f; sources | cmp - "$RUN/sources" && while IFS= read -r f; do cmp "$ROOT/$f" "$COPY/$f" || return 1; done < "$RUN/sources"; }
  loopback() { local g p; ! for g in $(living); do for p in $(pgrep -g "$g"); do lsof -nP -a -p "$p" -iTCP -sTCP:LISTEN -Fn; done; done | grep '^n' | grep -v '^n127\.0\.0\.1:\|^n\[::1\]:'; }
  check "Launch passed" '[ -n "${LAUNCHED:-}" ] && [ "$LAUNCHED" = "$RUN" ]'
  check "server is alive and runs this build" 'kill -0 "$APP" && lsof -a -p "$APP" -d txt -Fn | grep -q "$(basename "$RUN")/app/target/debug/enamel$"'
  check "port is ours" 'owner "$APP_PORT" "$APP"'
  check "server listens on loopback only" loopback
  check "copy matches this checkout" same
  check "build is newer than its sources" '[ -z "$(find "$COPY/src" "$COPY/static" "$COPY/Cargo.toml" "$COPY/Cargo.lock" -newer "$COPY/target/debug/enamel")" ]'
  check "database is the scratch file" 'lsof -a -p "$APP" -Fn | grep -q "$(basename "$RUN")/demo.sqlite3$" && ! lsof -a -p "$APP" -Fn | grep "sqlite3$" | grep -v "$(basename "$RUN")/"'
  check "page is this build" 'curl -sf "$URL/" | cmp - "$COPY/static/index.html"'
  [ $bad = 0 ] && CHECKED=$RUN
}
doctor; echo "doctor $?"
```

Go on only after `doctor 0`: the helpers refuse to run without it. After you change a file, clean up and launch again.

## Drive

First run the helpers block in [features/README.md](features/README.md), which also lists each feature. Then run the files your change touches, or all four for a change to storage, access rules or the shared interface. Then try to break what you changed.

## Evidence

Screenshots and logs go to `$EVIDENCE`, outside the repository. Open every screenshot. For money and access, the proof is the ledger and the status code from the server, not only the screen.

## Desktop app

`static/` and the API are shared, so these steps cover most desktop behaviour. Not verified: the Tauri window, its IPC bridge and save dialogs. `pnpm run desktop:demo` takes focus and writes to the real `com.enamel.desktop` data folder. Do not run it without the user's consent.

## Clean up

Run this after every Launch, also a failed one. It stops the process groups this run recorded, so it works when the server or the browser has already died. In a new shell, first paste the `RUN=` line that Launch printed.

```sh
kin() { local p; echo "$1"; for p in $(pgrep -P "$1"); do kin "$p"; done; }
born() { echo $(ps -o lstart= -p "$1"); }
track() { local p g; [ -n "$1" ] && for p in $(kin "$1"); do for g in $(ps -o pgid= -p "$p"); do [ "$g" = "$(echo $(ps -o pgid= -p $$))" ] || grep -q "^$g " "$RUN/groups" || echo "$g $(born "$g")" >> "$RUN/groups"; done; done; }
living() { local g at; while read -r g at; do [ -n "$(born "$g")" ] && [ "$(born "$g")" != "$at" ] || { pgrep -g "$g" > /dev/null && echo "$g"; }; done < "${RUN:?}/groups"; }
cleanup() {
  local g p s i; CHECKED=
  [ -n "${RUN:-}" ] && [ -f "$RUN/groups" ] || { echo "nothing was launched"; return 0; }
  [ -n "$(typeset -f cli)" ] && cli close
  for p in $(pgrep -f "$RUN/"); do track "$p"; done
  for s in TERM KILL; do
    for g in $(living); do kill -$s "-$g"; done
    for i in $(seq 20); do [ -z "$(living)" ] && break; sleep 0.5; done
  done
  [ -z "$(living)" ] || { echo "STILL RUNNING, process groups:" $(living); return 1; }
  [ -n "$APP_PORT" ] && lsof -nP -iTCP:"$APP_PORT" -sTCP:LISTEN && echo "that listener is not from this run: left alone"
  rm -rf "${RUN:?}"; unset RUN; ls "$EVIDENCE" && echo "no process left from this run, evidence: $EVIDENCE"
}
cleanup; echo "cleanup $?"; git --no-optional-locks status --short
```

The status must show only your own changes.

## Report

Give each step you ran, the output that proves it, and the evidence path. Say that the desktop window, other browsers and real practice data were not covered.

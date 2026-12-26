---
name: verify
description: Verify Enamel by running the Rust server on a fictional demo database and working a patient visit in a headless browser. Use before shipping a change to the API, access rules, money, scheduling or the interface; skip for docs-only or test-only changes.
---

# Verify Enamel

`npm run verify` and `npm run verify:desktop` cover the suites. This works a visit in the running app and checks the ledger behind it. Fictional data only: never point it at a real practice database.

Run every block from the repository root, in one bash or zsh shell. You need Rust, Node.js, jq, perl, lsof and Google Chrome.

## Launch

The run builds a copy of your working tree in a temporary folder, with a temporary home folder and an empty environment. `.env` files are left out. Your checkout, its `.git`, `target` and `data` stay as they are. The database is a new file in that folder. The system picks a free port, so several runs can share the machine. The build downloads the crates again and takes about a minute.

Define this check first. It checks the run and evidence directories, then matches each PID by start time, command and working directory. A temporary loopback listener checks that inspection works. Keep it defined for Clean up.

```sh
verify_run() {
  LC_ALL=C node - "${RUN:-}" "${EVIDENCE:-}" "$1" "${APP:-}" "${APP_PORT:-}" '' '' "${2:-}" <<'JS'
const fs = require('fs'), assert = require('assert'), exec = require('child_process').execFileSync
const [run, ev, mode, app, port, proxy, front, browser] = process.argv.slice(2)
const file = run+'/.verify-run', dir = run+'/app', name = require('path').basename(run)
const key = [run, ev].map(p => { assert(p && fs.realpathSync(p) === p && fs.statSync(p).isDirectory()); return [p, fs.statSync(p).ino] })
assert(/^verify-enamel\.[a-zA-Z0-9]{6}$/.test(name) && ev !== run && !ev.startsWith(run+'/'))
if (mode === 'init') { fs.writeFileSync(file, JSON.stringify({key, saved:{}, ports:[]}), {flag:'wx'}); process.exit() }
const read = path => { const s = fs.lstatSync(path); assert(s.isFile() && s.nlink === 1); return fs.readFileSync(path,'utf8').trim() }
const state = JSON.parse(read(file)), {saved, ports} = state
assert.deepStrictEqual(state.key, key)
const inspect = (cmd,...args) => exec(cmd,args,{encoding:'utf8',maxBuffer:16e6})
const probe = require('net').createServer().listen(0,'127.0.0.1', () => {
  const ps = new Map(), cwd = new Map(), live = new Set()
  for (const [,p,parent,id,cmd] of inspect('ps','-axww','-o','pid=,ppid=,lstart=,command=').matchAll(/^ *(\d+) +(\d+) +(.{24}) +(.+)$/gm)) ps.set(p,{parent,id,cmd})
  function files(...args) {
    let p,fd
    return inspect('lsof','-nP',...args,'-Fpn').split('\n').flatMap(line => {
      if (line.startsWith('p')) p = line.slice(1)
      if (line.startsWith('f')) fd = line.slice(1)
      return line.startsWith('n') ? [[p,line.slice(1),fd]] : []
    })
  }
  const opened = files('-a','-u',String(process.getuid()),'-d','cwd,1,2')
  for (const [p,path,fd] of opened) if (fd === 'cwd') cwd.set(p,path)
  const sockets = files('-iTCP','-sTCP:LISTEN')
  const owns = (pid,num) => sockets.some(([p,addr]) => p === pid && addr === '127.0.0.1:'+num)
  assert(owns(String(process.pid),probe.address().port))
  probe.close()
  for (const p of [process.pid,process.ppid].map(String)) assert(ps.has(p) && cwd.get(p) === process.cwd())
  // A missing row only means stopped if the kernel agrees.
  for (const [p,identity] of Object.entries(saved)) {
    assert(/^[1-9]\d*$/.test(p))
    if (!ps.has(p) || !cwd.has(p)) { try { process.kill(+p,0) } catch(e) { if (e.code === 'ESRCH') continue; throw e } throw Error('Incomplete inspection') }
    const {id,cmd} = ps.get(p)
    assert(cwd.get(p)?.startsWith(run+'/') || (p === state.browser && cwd.get(p) === ev))
    assert(identity === JSON.stringify([id,cmd,cwd.get(p)]),'Process changed')
    live.add(p)
  }
  // Recover an interrupted launch from its private PID files.
  for (const [p,{cmd,id}] of ps) {
    if (cwd.get(p) === dir && cmd === './target/debug/enamel --demo') { assert(read(run+'/started.pid') === p+' '+id); live.add(p); state.app = p }
    if (cwd.get(p) === ev && cmd.replace(/^node /,process.execPath+' ') === process.execPath+' '+run+'/cli/node_modules/playwright-core/lib/entry/cliDaemon.js '+name) { live.add(p); state.browser = p }
  }
  for (const p of live) for (const [child,row] of ps) if (row.parent === p && cwd.get(child)?.startsWith(run+'/')) live.add(child)
  for (const [p,path] of opened) if (path === run || path.startsWith(run+'/') || path === ev+'/app.log') assert(live.has(p),'Unknown process using run')
  const known = new Set(live)
  for (const p of known) for (const [child,row] of ps) if (row.parent === p) known.add(child)
  for (const [p,{cmd}] of ps) if (cmd.includes(run+'/')) assert(known.has(p),'Unknown process referencing run')
  if (app && state.app) assert(app === state.app)
  const requested = [port,front].filter(Boolean)
  if (mode === 'record') state.ports = requested
  else if (ports.length && requested.length) assert.deepStrictEqual(requested,ports)
  for (const [p,addr] of sockets) {
    if (live.has(p)) assert(/^(127\.0\.0\.1|\[::1\]):/.test(addr))
    if (state.ports.includes(addr.split(':').pop())) assert(live.has(p),'Port taken')
  }
  if (['record','doctor','restart','close','browser'].includes(mode)) {
    assert(app && app === state.app && live.has(app) && port && owns(app,port))
  }
  if (mode === 'browser') assert(browser && browser === state.browser && live.has(browser))
  if (mode === 'empty') { console.log(live.size); return }
  if (['record','browser','stop'].includes(mode)) {
    for (const p of live) saved[p] = JSON.stringify([ps.get(p).id,ps.get(p).cmd,cwd.get(p)])
    fs.writeFileSync(file,JSON.stringify(state))
  }
  if (mode === 'restart') process.kill(+app)
  if (mode === 'close' && live.has(state.browser)) console.log(state.browser)
  if (mode === 'stop') for (const p of live) if (!live.has(ps.get(p).parent)) process.kill(+p)
})
JS
}
```

```sh
inside() { cd "${1:?run Launch first}" && shift && exec env -i PATH="$NODE_BIN:$RUST_BIN:$PATH" HOME="$RUN/home" TMPDIR="${TMPDIR:-/tmp}" LANG=en_US.UTF-8 CARGO_HOME="$RUN/home/.cargo" CARGO_TARGET_DIR="$COPY/target" ENAMEL_DB="$RUN/demo.sqlite3" ENAMEL_PORT=0 "$@"; }
in_run() { (inside "$@"); }
sources() { (cd "${ROOT:?}" && git --no-optional-locks -c core.quotePath=false -c core.fsmonitor=false ls-files -co --exclude-standard | while IFS= read -r f; do case ${f##*/} in .env.example | .env.schema) ;; .env | .env.* | .dev.vars*) continue ;; esac; [ -f "$f" ] && echo "$f"; done); }
owner() { local p; [ -n "$1" ] && [ -n "$2" ] && p=$(lsof -nP -t -iTCP:"$1" -sTCP:LISTEN) && [ "$p" = "$2" ]; }
launch() {
  CHECKED= LAUNCHED=
  [ -z "${RUN:-}" ] || { echo "RUN is set: clean up the earlier run first"; return 1; }
  ROOT=$PWD APP= APP_PORT= NODE_BIN=$(dirname "$(node -p process.execPath)") RUST_BIN=$(rustc --print sysroot)/bin
  EVIDENCE=${VERIFY_EVIDENCE:-$(mktemp -d)} && [ -n "$EVIDENCE" ] && [ ! -L "$EVIDENCE" ] && mkdir -p "$EVIDENCE" && EVIDENCE=$(cd "$EVIDENCE" && pwd -P) || return 1
  local tmp; tmp=$(cd "${TMPDIR:-/tmp}" && pwd -P) && [ -n "$tmp" ] || return 1
  RUN=$(mktemp -d "$tmp/verify-enamel.XXXXXX") && verify_run init || return 1
  printf 'RUN=%q EVIDENCE=%q\n' "$RUN" "$EVIDENCE"
  COPY=$RUN/app; mkdir "$COPY" "$RUN/home" || return 1
  sources > "$RUN/sources" && tar -cf "$RUN/copy.tar" -T "$RUN/sources" && tar -xf "$RUN/copy.tar" -C "$COPY" || return 1
  { in_run "$COPY" cargo --version && in_run "$COPY" cargo build --locked && in_run "$COPY" npm install --prefix "$RUN/cli" @playwright/cli@0.1.27; } > "$EVIDENCE/build.log" 2>&1 < /dev/null || { tail -20 "$EVIDENCE/build.log"; return 1; }
  serve && LAUNCHED=$RUN
}
serve() {
  local i; APP_PORT=; : > "$RUN/started" || return 1
  inside "$COPY" perl -e 'setpgrp; $ENV{LC_ALL}="C"; open my $f, ">", shift or die; my $at=qx(ps -p $$ -o lstart=); die if $? or $at !~ /\S/; print $f "$$ $at"; close $f or die; exec @ARGV' "$RUN/started.pid" ./target/debug/enamel --demo > "$RUN/started" 2>&1 < /dev/null & APP=$!
  for i in $(seq 60); do
    sleep 0.5; kill -0 "$APP" || break
    URL=$(sed -n 's/.*app: \(http:[^ ]*\).*/\1/p' "$RUN/started"); APP_PORT=${URL##*:}
    owner "$APP_PORT" "$APP" && curl -m 10 -sf "$URL/api/auth/status" && cat "$RUN/started" >> "$EVIDENCE/server.log" && { verify_run record; return; }
  done
  cat "$RUN/started" | tee -a "$EVIDENCE/server.log"; return 1
}
launch && echo " launch 0" || { echo "launch failed"; false; }
```

`{"bootstrap_required":true} launch 0` means the server answers and the database is empty: no login exists yet. Anything else: read `build.log` and `server.log` in `$EVIDENCE`, clean up and stop. Keep the `RUN=` line: Clean up needs it in a new shell.

## Doctor

```sh
doctor() {
  local bad=0; CHECKED=
  check() { if eval "$2" > /dev/null 2>&1; then echo "ok      $1"; else echo "FAILED  $1"; bad=1; fi; }
  same() { local f; sources | cmp - "$RUN/sources" && while IFS= read -r f; do cmp "$ROOT/$f" "$COPY/$f" || return 1; done < "$RUN/sources"; }
  [ "$COPY" = "$RUN/app" ] && verify_run doctor || return 1
  check "Launch passed" '[ -n "${LAUNCHED:-}" ] && [ "$LAUNCHED" = "$RUN" ]'
  check "server is alive and runs this build" 'kill -0 "$APP" && lsof -a -p "$APP" -d txt -Fn | grep -q "$(basename "$RUN")/app/target/debug/enamel$"'
  check "port is ours" 'owner "$APP_PORT" "$APP"'
  check "copy matches this checkout" same
  check "build is newer than its sources" '[ -z "$(find "$COPY/src" "$COPY/static" "$COPY/Cargo.toml" "$COPY/Cargo.lock" -newer "$COPY/target/debug/enamel")" ]'
  check "database is the scratch file" 'lsof -a -p "$APP" -Fn | grep -q "$(basename "$RUN")/demo.sqlite3$" && ! lsof -a -p "$APP" -Fn | grep "sqlite3$" | grep -v "$(basename "$RUN")/"'
  check "page is this build" 'curl -m 10 -sf "$URL/" | cmp - "$COPY/static/index.html"'
  [ $bad = 0 ] && CHECKED=$RUN
}
doctor && echo "doctor 0" || { echo "doctor failed"; false; }
```

Go on only after `doctor 0`: the helpers refuse to run without it. After you change a file, clean up and launch again.

## Drive

First run the helpers block in [features/README.md](features/README.md), which also lists each feature. Then run the files your change touches, or all four for a change to storage, access rules or the shared interface. Then try to break what you changed.

## Evidence

Screenshots and logs go to `$EVIDENCE`, outside the repository. Open every screenshot. For money and access, the proof is the ledger and the status code from the server, not only the screen.

## Desktop app

`static/` and the API are shared, so these steps cover most desktop behaviour. Not verified: the Tauri window, its IPC bridge and save dialogs. `npm run desktop:demo` takes focus and writes to the real `com.enamel.desktop` data folder. Do not run it without the user's consent.

## Clean up

Run even after a failed Launch. In a new shell, paste the first function block and the printed `RUN=` line. If inspection fails or a port has changed hands, keep the run and retry after checking the failure.

```sh
cleanup() {
  local i count; CHECKED= LAUNCHED=
  verify_run stop || return 1
  for i in {1..20}; do
    sleep 0.25
    count=$(verify_run empty) || return 1
    if [ "$count" = 0 ]; then
      rm -rf "${RUN:?}" && [ -d "$EVIDENCE" ] || return 1
      unset RUN APP APP_PORT PROXY PROXY_PORT
      echo "evidence: $EVIDENCE"; return 0
    fi
  done
  return 1
}
cleanup && git --no-optional-locks status --short
```

The status must show only your own changes.

## Report

Give each step you ran, the output that proves it, and the evidence path. Say that the desktop window, other browsers and real practice data were not covered.

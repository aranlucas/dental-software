---
name: verify
description: Verify Enamel by running the Rust server on a fictional demo database and working a patient visit in a headless browser. Use before shipping a change to the API, access rules, money, scheduling or the interface; skip for docs-only or test-only changes.
---

# Verify Enamel

`npm run verify` and `npm run verify:desktop` cover the suites. This works a visit in the running app and checks the ledger behind it. Fictional data only. Run everything from the repository root in one shell.

## Launch

The scratch database keeps this apart from `data/enamel.sqlite3`. Two runs need different ports.

```sh
OUT=$(mktemp -d); URL=http://127.0.0.1:3177
npm ci --silent && cargo build --locked
serve() { ENAMEL_PORT=3177 ENAMEL_DB=$OUT/demo.sqlite3 ./target/debug/enamel --demo >> $OUT/server.log 2>&1 & SERVER=$!; }
serve
curl -s --retry 20 --retry-delay 1 --retry-connrefused $URL/api/auth/status; echo
pw() { (cd $OUT && npx -y @playwright/cli@latest -s=enamel "$@"); }
text() { pw --raw eval "() => document.querySelector('$1').innerText"; }
```

Ready when the status answers `{"bootstrap_required":true}`. An empty database starts at the setup screen; no login exists until you create one.

## Drive

1. Create the administrator, then open Jamie Chen's planned treatment.

   ```sh
   pw open $URL
   pw fill 'getByLabel("Username")' admin
   pw fill 'getByLabel("Display name")' 'Verify Admin'
   pw fill 'getByLabel("Password")' 'Fictional-only-passphrase!'
   pw click 'getByRole("button", { name: "Create administrator" })'
   pw select 'getByLabel("Current patient")' 'Jamie Chen'
   pw click 'getByRole("button", { name: "Treatment" })'
   ```

2. Complete the $85.00 examination and take the payment. The balance goes $85.00, then $0.00.

   ```sh
   pw click 'getByRole("button", { name: "Complete", exact: true })'
   pw click 'getByRole("button", { name: "Account" })'
   text '#content' | grep -o 'Net account balance[^.]*\.[0-9]*'
   pw click 'getByRole("button", { name: "+ Record payment" })'
   pw fill 'getByLabel("Amount ($)")' 85
   pw click 'getByRole("button", { name: "Save changes" })'
   text '#content' | grep -o 'Net account balance[^.]*\.[0-9]*'
   ```

3. Restart the server. The session must be gone, and the money must still be there: one charge of 8500 and one payment of -8500 for patient 4.

   ```sh
   kill $SERVER; wait $SERVER; serve
   curl -s -o /dev/null --retry 20 --retry-delay 1 --retry-connrefused $URL/api/auth/status
   curl -s -o /dev/null -w 'no token %{http_code}\n' $URL/api/state
   call() { curl -s -w ' %{http_code}\n' -H "origin: $URL" -H 'content-type: application/json' -H "authorization: Bearer $TOKEN" "$@"; }
   login() { curl -s -H "origin: $URL" -H 'content-type: application/json' -d "{\"username\":\"$1\",\"password\":\"Fictional-only-passphrase!\"}" $URL/api/auth/login | node -p 'JSON.parse(fs.readFileSync(0)).token'; }
   TOKEN=$(login admin)
   ledger() { curl -s -H "authorization: Bearer $TOKEN" $URL/api/state | node -p 'JSON.parse(fs.readFileSync(0)).ledger.filter(l => l.patient_id === 4).map(l => [l.kind, l.amount_cents].join(" ")).join(", ")'; }
   ledger
   ```

4. Try to charge twice and to overbook. Completing again must not add a ledger line. A second visit over the 9:00 one in Room 1 must be refused.

   ```sh
   call -X POST -d '{}' $URL/api/procedures/6/complete | tail -c 5; ledger
   DAY=$(sqlite3 $OUT/demo.sqlite3 "select date('now','localtime')")
   call -d "{\"patient_id\":7,\"start\":\"${DAY}T09:15\",\"end\":\"${DAY}T09:30\",\"provider\":\"Dr. Morgan\",\"operatory\":\"Room 1\",\"reason\":\"Overlap\"}" $URL/api/appointments
   ```

5. Check a weaker role. A receptionist must get 403 for the ledger and the backup.

   ```sh
   call -d '{"username":"front","display_name":"Front","password":"Fictional-only-passphrase!","role":"receptionist"}' $URL/api/staff
   TOKEN=$(login front)
   call -d '{"patient_id":4,"kind":"charge","amount_cents":100,"description":"x","service_date":"2026-01-01","provider":""}' $URL/api/ledger
   call $URL/api/backup | tail -c 60
   ```

6. Look at the screen, then read the browser console. A missing `favicon.ico` is the only expected error.

   ```sh
   pw reload
   pw fill 'getByLabel("Username")' admin
   pw fill 'getByLabel("Password")' 'Fictional-only-passphrase!'
   pw click 'getByRole("button", { name: "Sign in" })'
   pw select 'getByLabel("Current patient")' 'Jamie Chen'
   pw click 'getByRole("button", { name: "Chart" })'
   pw screenshot --filename=$OUT/chart.png
   pw console error
   ```

Then aim at your change: `<img src=x onerror=alert(1)>` as a patient name, a payment of `0`, `0.001` or `1e9`, a file that is not PNG, JPEG or PDF but is named like one, a double click on Save, the same patient open in two sessions, a 390 px wide window.

## Desktop app

`static/` and the API are shared, so the steps above cover most desktop behaviour. The Tauri window, its IPC bridge and save dialogs are not covered. `npm run desktop:demo` opens a window, takes focus and writes to the real `com.enamel.desktop` data folder: ask first, and set `HOME` to a scratch folder.

## Clean up

```sh
pw close; kill $SERVER
```

Screenshots and `server.log` stay in `$OUT`.

## Report

Give each command, its status code or text, and what the screenshot shows. If the build or server failed, quote the error from the build output or `$OUT/server.log`. Say whether the desktop window was opened.

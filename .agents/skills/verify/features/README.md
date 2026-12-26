# Enamel features

| Feature | File |
| --- | --- |
| First administrator, sign-in and staff roles | [sign-in-and-roles.md](sign-in-and-roles.md) |
| Complete treatment, take a payment, check the ledger | [visit-and-ledger.md](visit-and-ledger.md) |
| Patients and appointments | [patients-and-schedule.md](patients-and-schedule.md) |
| Patient documents and backup | [documents-and-backup.md](documents-and-backup.md) |

## Helpers

```sh
ready() { [ -n "${CHECKED:-}" ] && [ "$CHECKED" = "${RUN:-}" ] || { echo "REFUSED: Doctor has not passed"; return 1; }; }
cli() { in_run "$EVIDENCE" "$RUN/cli/node_modules/.bin/playwright-cli" --raw -s="$(basename "$RUN")" "$@" < /dev/null; }
js() { jq -n --arg text "$1" '$text'; }
act() { local out; ready || return 1; out=$(cli run-code "async page => { page.setDefaultTimeout(10000); $1 }" 2>&1) && echo "$out" || { echo "FAILED: $1"; echo "$out"; return 1; }; }
tap() { act "await page.getByRole('button', { name: $(js "$1") }).click(); return 'tapped'"; }
fill() { act "const f = page.getByLabel($(js "$1"), { exact: true }); await f.fill($(js "$2")); return await f.inputValue()"; }
pick() { act "const f = page.getByLabel($(js "$1"), { exact: true }); await f.selectOption($(js "$2")); return await f.locator('option:checked').innerText()"; }
page_text() { act "const c = page.locator($(js "${1:-#content}")); await c.waitFor(); return await c.innerText()"; }
shot() { act "await page.screenshot({ path: $(js "$EVIDENCE/$1.png") }); return 'saved'"; }
fresh() { local out daemon; ready || return 1; daemon=$(verify_run close) || return 1; if [ -n "$daemon" ]; then cli close > /dev/null || return 1; fi; out=$(in_run "$EVIDENCE" "$RUN/cli/node_modules/.bin/playwright-cli" -s="$(basename "$RUN")" open "$URL/" < /dev/null 2>&1); verify_run browser "$(echo "$out" | sed -n 's/.*opened with pid \([0-9]*\).*/\1/p')" || return 1; page_text '#auth-title' || echo "$out"; }
PASSWORD='Fictional-only-passphrase'
sign_in() { fill Username "$1" && fill Password "$PASSWORD" && tap 'Sign in' && page_text '#title'; }
api() { ready || return 1; curl -s -m 20 -w ' %{http_code}\n' -H "origin: $URL" -H 'content-type: application/json' -H "authorization: Bearer $TOKEN" "$URL/api/$1" "${@:2}"; }
token() { ready || return 1; TOKEN=$(curl -s -H "origin: $URL" -H 'content-type: application/json' -d "{\"username\":\"$1\",\"password\":\"$PASSWORD\"}" "$URL/api/auth/login" | jq -r .token); [ ${#TOKEN} -gt 20 ] && echo "signed in as $1"; }
state() { ready && curl -s -H "authorization: Bearer $TOKEN" "$URL/api/state" | jq -c "$1"; }
restart() { ready || return 1; CHECKED=; [ "$COPY" = "$RUN/app" ] && verify_run restart || return 1; while kill -0 "$APP" 2> /dev/null; do sleep 0.2; done; serve && echo && doctor; }
```

Every helper prints what the app shows. A `FAILED:` or `REFUSED:` line is a finding.

- `fresh` opens a new browser. `sign_in` signs in there; `token` signs in for `api` and `state`, which talk to the server directly.
- `api PATH [curl options]` prints the answer and its status. `state` filters `/api/state` with jq.
- `restart` starts the server again on the same database and runs Doctor. The port changes, so open the browser again. If it fails, all later steps refuse.

## Before each file

Doctor has passed and the helpers are defined. The demo data has Alex Rivera, Jamie Chen, Sam Taylor and Robin Patel, each with a visit today and a planned $85.00 examination. Each file starts with `enter` and uses its own patient, so the order does not matter. A file changes the database: launch again before you run the same file twice.

```sh
enter() {
  case $(fresh) in
    *'Set up'*) fill Username admin && fill 'Display name' 'Verify Admin' && fill Password "$PASSWORD" && tap 'Create administrator' && page_text '#title' ;;
    *'Sign in'*) sign_in admin ;;
    *) echo 'FAILED: no sign-in page'; return 1 ;;
  esac && token admin
}
patient() { state "[.patients[] | select(.name == \"$1\") | .id][0]"; }
ledger() { state "[.ledger[] | select(.patient_id == $1) | {kind, amount_cents, description}]"; }
```

`enter` creates the administrator on the first use and signs in after that. `patient NAME` prints an ID. `ledger ID` prints the money lines in cents.

## What counts as proof

- Money counts only when the ledger from the server agrees with the screen.
- A refusal needs its status code and an unchanged record.
- A page never shows a name or note as markup.

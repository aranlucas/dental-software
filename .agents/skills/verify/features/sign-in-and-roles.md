# Sign-in and staff roles

The first person to open a new database creates the administrator. Staff then sign in, and each role sees and changes only its part.

## Sub-features

- First administrator, once per database
- Sign-in, sign-out, and sessions that end
- Roles: admin, clinician, billing, receptionist, read only
- Requests from another web page are refused

## How to get to it (user POV)

Open the app. A new database shows **Set up your workspace**; later it shows **Sign in**.

## Driving it with playwright-cli and curl

Preconditions: `doctor 0`, and the shared steps from [README.md](README.md).

1. Create the administrator, then reload. Expect `Schedule`, then `Sign in`: a session lives in the page only.

   ```sh
   enter; act 'await page.reload(); return "reloaded"'; page_text '#auth-title'
   ```

2. Sign in with a wrong password, then the right one. Expect an error text, then `Schedule`.

   ```sh
   fill Username admin && fill Password 'wrong-passphrase-here' && tap 'Sign in'
   act 'const e = page.locator("#auth-error"); await e.filter({ hasText: /./ }).waitFor(); return await e.innerText()'
   sign_in admin
   ```

3. Try the administrator setup again, a request without a token, and one from another web page. Expect `409`, `401` and `403`, and no new task.

   ```sh
   api auth/bootstrap -d "{\"username\":\"second\",\"display_name\":\"Second\",\"password\":\"$PASSWORD\"}"
   ready && curl -s -w ' %{http_code}\n' "$URL/api/state"
   ready && curl -s -w ' %{http_code}\n' -H 'origin: https://example.com' -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -d '{"title":"From another site","due_date":"2026-01-01"}' "$URL/api/tasks"
   state '[.tasks[].title]'
   ```

4. Add a receptionist and act as one. Expect `201`, then `403` for a ledger entry and `403` for the backup.

   ```sh
   api staff -d '{"username":"front","display_name":"Front","password":"Fictional-only-passphrase","role":"receptionist"}'
   token front
   api ledger -d '{"patient_id":1,"kind":"charge","amount_cents":100,"description":"x","service_date":"2026-01-01","provider":""}'
   api backup
   token admin; ledger 1
   ```

5. Sign out. The token must stop working at once: `401`.

   ```sh
   api auth/logout -X POST -d '{}'; api state
   ```

## Gotchas

- Sessions are stored in the database with an end time. A token survives a server restart; only sign-out, a deactivated account or the end time stops it.
- The browser keeps its token in page memory, so a reload asks for the password again.
- Passwords need at least 12 characters. The one here is fictional.

# Documents and backup

Staff attach images and PDFs to a patient. The administrator downloads a backup of the whole database.

## Sub-features

- PNG, JPEG and PDF files, checked by content
- Downloads only for signed-in staff
- Backup as a SQLite file

## How to get to it (user POV)

Choose a patient and open **Imaging**. **Manage** has **Download backup**.

## Driving it with curl

Preconditions: `doctor 0`, and the shared steps from [README.md](README.md).

1. Upload a small PNG, then HTML that calls itself a PNG. Expect `201`, then `422`.

   ```sh
   enter; ID=$(patient 'Sam Taylor')
   upload() { api documents -d "{\"patient_id\":$ID,\"name\":\"$1\",\"media_type\":\"image/png\",\"content_base64\":\"$2\"}"; }
   upload tooth.png iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==
   upload fake.png PGgxPmhpPC9oMT4=
   state "[.documents[] | select(.patient_id == $ID) | .name]"
   ```

2. Open the patient's images. Expect `tooth.png` on the page. Fetch the file without a session. Expect `401`.

   ```sh
   act 'await page.reload(); return "reloaded"'; sign_in admin; pick 'Current patient' 'Sam Taylor'; tap 'Imaging'; page_text; shot imaging
   DOC=$(state '.documents[0].id'); ready && curl -s -w ' %{http_code}\n' "$URL/api/documents/$DOC/file"
   ```

3. Download the backup in the browser. Expect `SQLite format 3`.

   ```sh
   tap 'Manage'
   act "const d = page.waitForEvent('download'); await page.getByRole('link', { name: 'Download backup' }).click(); await (await d).saveAs($(js "$EVIDENCE/backup.sqlite3")); return (await d).suggestedFilename()"
   ready && head -c 15 "$EVIDENCE/backup.sqlite3"; echo
   ready && cli console error
   ```

## Gotchas

- A backup holds password hashes. This one is fictional, but a real one is a secret.

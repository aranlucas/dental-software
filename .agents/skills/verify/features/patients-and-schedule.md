# Patients and schedule

Staff add patients and book visits. A room or a provider cannot be booked twice at the same time.

## Sub-features

- New patient, search and medical alerts
- Appointments with a room and a provider
- Refusal of overlapping visits

## How to get to it (user POV)

**Patients** has **+ Add patient** and the search. **Schedule** shows the day.

## Driving it with playwright-cli and curl

Preconditions: `doctor 0`, and the shared steps from [README.md](README.md).

1. Add a patient whose name and alert are markup. Expect the tags as plain text, and `false`: nothing ran.

   ```sh
   enter; tap 'Patients'; tap '+ Add patient'
   fill 'Full name' 'Casey <img src=x onerror=window.hacked=1>'; fill 'Date of birth' 1990-01-02; fill 'Medical alerts' '<b>Demo latex</b>'
   act "await page.getByRole('button', { name: 'Save changes' }).click(); await page.locator('#dialog').waitFor({ state: 'hidden' }); return 'saved'"
   fill 'Search patients' Casey; screen
   act 'return await page.evaluate(() => "hacked" in window)'; shot patients
   ```

2. Book over Alex Rivera's 9:00 visit in Room 1. Expect `409`. The same provider in Room 2 at that time is also `409`. At 13:00 it fits: `201`. A visit that ends before it starts is `422`.

   ```sh
   DAY=$(state '.appointments[0].start[0:10]' | tr -d '"'); ID=$(patient 'Robin Patel')
   book() { api appointments -d "{\"patient_id\":$ID,\"start\":\"${DAY}T$1\",\"end\":\"${DAY}T$2\",\"provider\":\"Dr. Morgan\",\"operatory\":\"$3\",\"reason\":\"$4\"}"; }
   book 09:15 09:30 'Room 1' Overlap
   book 09:15 09:30 'Room 2' Double
   book 13:00 13:30 'Room 2' Fits
   book 14:30 14:00 'Room 2' Backwards
   ```

3. Look at the day. Expect the four demo visits and `Fits`, and none of the refused ones.

   ```sh
   act 'await page.reload(); return "reloaded"'; login admin
   act "return (await page.getByRole('row').filter({ hasText: 'Reschedule' }).locator('td:nth-child(2)').allInnerTexts()).join(' | ').replace(/\\s+/g, ' ')"
   shot schedule
   ```

## Gotchas

- Times are the practice's local wall-clock time. The demo visits are on today's date.

# Visit and ledger

The clinician completes planned treatment. That adds a charge. The front desk takes the payment, and the balance goes back to zero.

## Sub-features

- Completing a planned procedure, once
- Payments, charges and signed adjustments
- Money and records that survive a restart

## How to get to it (user POV)

Choose the patient at the top right. **Treatment** has the plan, **Account** has the money.

## Driving it with playwright-cli and curl

Preconditions: `doctor 0`, and the shared steps from [README.md](README.md).

1. Complete Jamie Chen's $85.00 examination. Expect a balance of `$85.00` and one charge of `8500`.

   ```sh
   balance() { act "const s = page.getByText('Net account balance').first(); await s.waitFor(); return await s.locator('..').innerText()"; }
   enter; ID=$(patient 'Jamie Chen'); pick 'Current patient' 'Jamie Chen'
   act "await page.getByRole('button', { name: 'Treatment', exact: true }).click(); await page.getByRole('button', { name: 'Complete', exact: true }).click(); await page.getByRole('button', { name: 'Complete', exact: true }).waitFor({ state: 'detached' }); return 'completed'"
   tap 'Account'; balance; ledger $ID
   ```

2. Take the payment with a double click on Save. Expect `$0.00`, and one payment of `-8500`, not two.

   ```sh
   tap '+ Record payment'; fill 'Amount ($)' 85
   act "await page.getByRole('button', { name: 'Save changes' }).dblclick(); await page.locator('#dialog').waitFor({ state: 'hidden' }); return 'saved'"
   balance; ledger $ID; shot account
   ```

3. Try amounts that must not pass: zero, a tenth of a cent, text, and a second completion. The ledger must stay the same.

   ```sh
   for V in 0 0.001; do tap '+ Record payment'; fill 'Amount ($)' $V; act "await page.getByRole('button', { name: 'Save changes' }).click(); return await page.getByLabel('Amount (\$)').evaluate(e => e.validationMessage)"; tap 'Cancel'; done
   for V in 0 1.5 '"85"' null; do api ledger -d "{\"patient_id\":$ID,\"kind\":\"payment\",\"amount_cents\":$V,\"description\":\"x\",\"service_date\":\"2026-01-01\",\"provider\":\"\"}"; done
   PROC=$(state "[.procedures[] | select(.patient_id == $ID) | .id][0]"); api "procedures/$PROC/complete" -d '{}' | tail -c 5
   ledger $ID
   ```

4. Restart the server. Doctor must pass again, and the ledger must show the same two lines.

   ```sh
   restart; token admin; ledger $ID
   ```

## Gotchas

- Completed treatment and ledger lines cannot be edited. A correction is a new adjustment.
- Completing again answers `200` and changes nothing.

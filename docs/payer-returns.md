# Recorded returns to insurance payers

In Account, open a claim's procedure breakdown/history and choose **Record return to payer**. This records funds already returned outside Enamel; it sends no money. The dialog loads a fresh claim and current account, shows the carrier captured on the claim, and offers only that claim's unapplied payment credits. Reverse relevant charge allocations explicitly before returning allocated funds. Refund allocations are locked and cannot be reversed through the ordinary allocation workflow.

Admin and billing staff use `POST /api/refunds/create` with `recipient_type: "payer"`, `patient_id`, `payment_id`, full `expected_claim`, positive `amount_cents`, `reason`, optional `reference`, and a unique `request_id`. The original payment must belong to the patient and claim, the claim must be received with a saved carrier, and the amount cannot exceed either its net receipts or the selected payment's unallocated credit. Posting uses today's local date. This is an issued return, not a future promise, bank settlement confirmation, withholding from a different claim, or imported ERA adjustment.

One transaction inserts a positive refund ledger entry, a system allocation consuming the original credit, an immutable receipt with saved carrier/payment/before-and-after claim snapshots, and the claim update with a final audit entry. An audit failure rolls everything back. Matching request retries return the same receipt before checking expected state, even after subsequent reconciliation or replacement payment. A reused request ID with different recipient, payment, amount, reason or reference conflicts. Distinct concurrent requests based on the same claim snapshot cannot both post.

## Claim and reporting totals

- `gross_paid_cents`: all original and supplemental receipt credits, preserved when funds are returned.
- `returned_cents`: explicitly recorded payer returns.
- `paid_cents`: net receipts, equal to gross minus returned. Procedure breakdowns must reconcile to this amount.

The ledger verifies these totals before another supplemental receipt or payer return. Each return clears the current breakdown pointer and requires a new revision before planning can reuse the amounts. Earlier revisions remain immutable. A full return leaves the original `payment_id` in place; it does not reopen the first-payment endpoint. A replacement payment uses the supplemental-receipt action. Its cap applies to net receipts, so gross receipts can exceed the billed amount across return/replacement cycles without net receipts exceeding it.

The production/collections report retains gross `insurance_payment_cents` and total `refund_cents`, adds `insurance_return_cents` and `net_insurance_collections_cents`, and subtracts each return only once from net collections. Day/provider totals and CSV use the same fields. No provider is inferred and no closed-period workflow exists yet.

## Existing data and patient refunds

Patient refunds now reject claim-linked payments, including legacy payments referenced by a claim's original payment ID but missing their ledger claim link. The patient refund picker excludes both cases. Payer receipt print views identify the saved carrier, plan and claim.

Older patient refunds of insurance payments are not silently reclassified as payer returns. A ledger refund tied to a claim's payment but lacking its matching claim/payer destination triggers a visible financial-history warning. It blocks new returns, supplemental receipts, breakdown revisions and reuse in coordinated planning. Missing original ledger claim links are similarly flagged. Historical entries and reports are retained as recorded. An audited import/history repair workflow and a recovery path for claims missing their carrier snapshot remain to be built; manual database mutation is not a supported repair UI.

## Verification and remaining scope

Automated tests cover partial and full returns, original recipient snapshots, replay after breakdown reconciliation, replacement after full return, stale snapshots, amount/recipient boundaries, audit rollback, real concurrent threads, legacy destination/link guards, financial role access, and report sign reconciliation. The isolated browser fixture verified $100 receipt → $100 return → zero breakdown → $100 replacement: $200 gross, $100 returned, $100 net, with two receipt ledger credits and one return. Replaying the return preserved the reconciled breakdown and did not post again.

Future work includes payer withholding across claims, batch recoupments, electronic remittance matching, return reversal/correction workflows, posted contractual write-offs and period close. These returns are explicit recorded transactions, not full payer adjudication parity.

Final checks: 158 Rust tests, strict Clippy and JavaScript syntax passed. The earlier complete chart suite (7) and native IPC suite (2) passed; the final Tauri debug bundle rebuilt at 46.59 MiB. Browser workflow was verified before the final legacy-history guards and receipt wording improvements; those final changes are covered by backend tests, syntax checks and the native build.

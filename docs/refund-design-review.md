# Local refund design review

Reviewed `src/refunds.rs`, the allocation validation/reversal paths in `src/accounts.rs`, generic record mutation gates in `src/lib.rs`, and refund role policy in `src/auth.rs`. This was a read-only implementation review; no payment processor or outside system was contacted.

The design records a refund already issued outside Enamel. It creates a positive refund ledger entry, an allocation consuming the original negative payment, and an immutable receipt snapshot in one SQLite transaction. It does not send money or verify settlement. The immutable receipt is evidence of the local record, not evidence of an external transfer.

## Binary comparison

The actual trial helper `Payments.MakeNegativePaymentsRefund`, MethodDef `0x0600331d` in the previously hashed OpenDentBusiness.dll, constructs a new payment with negated PayAmt (IL `0066`–`0067`), copies and negates splits (`00be`, `0104`–`0105`), then calls an Insert overload (`012c`). See [accounting evidence](accounting-evidence.md) for artifact identity, offsets and limitations. That inspection established signed reversal construction, not processor behavior, idempotency or transaction atomicity.

Our positive-ledger/refund-allocation representation is independently designed. It reduces the remaining original payment credit while leaving the original payment unchanged. It does not duplicate the vendor's payment/split schema or claim compatibility.

## Reviewed invariants

- A refund must reference the same patient's original negative ledger entry whose kind is payment. Positive charges and other patients' payments are rejected.
- Requested amount must be positive and within the original payment's unallocated credit. Active allocations, including earlier refunds, reduce this credit. The database mutex and transaction cover both the capacity check and all writes.
- The request identifier is globally checked against existing receipts. Repeating the same normalized patient/payment/amount/reason/reference returns the existing receipt without new writes. Reusing the identifier with a different payload returns a conflict.
- The refund ledger entry, system allocation, receipt and insertion audits share a transaction. An error before commit unwinds the transaction; the replay branch performs no writes.
- Public allocation creation reconstructs its fields and does not accept a client-supplied system marker. Refund-target allocation validation additionally checks that its source is the original refund payment.
- Allocation reversal rejects either a refund system marker or a refund target ledger kind. Thus a normal reversal cannot restore already-refunded source credit even if one marker is missing.
- Generic ledger creation rejects refund kind, including padded input, and refund payment linkage. Generic refund collection creation is also rejected. Updates to ledger/refund records are not on the generic update allowlist.
- Refund reads belong to the financial collection policy; mutations are allowed to billing and administrators. Clinicians, receptionists and read-only users do not gain refund mutation permission through the dedicated route.
- Recipient snapshots explicitly select demographic/contact fields and omit patient medical alerts and notes. The original payment snapshot contains the existing ledger record, which financial roles can already read.

No concrete source-credit resurrection, alternate-credit allocation, idempotency collision, or route authorization bypass was found in the inspected implementation.

## Verification and limits

Ran `cargo test refund --quiet`: **4 passed, 0 failed**, with 54 unrelated tests filtered out. The tests cover same-request replay, changed amount collision, original-payment capacity, competing refunds, invalid sources/patients/amounts, blocked system-allocation reversal, padded generic refund injection, forged system markers, and resulting account balances. The competing-refund test uses the shared database and async join; it is not a multi-process load test.

The targeted tests do not independently exercise authenticated refund role combinations or an injected database error after the first write. Authorization was reviewed through the shared middleware policy, and rollback was reviewed through transaction boundaries. External processor settlement, refund cancellation/correction workflows, reconciliation against bank records, and duplicate external-reference detection are not implemented by this local tracking feature. Different request identifiers intentionally represent separate refund attempts, subject to the remaining-credit cap.

## Subsequent verification

An injected SQLite trigger now fails receipt insertion after the attempted refund ledger and allocation writes. The regression confirms the transaction rolls back the ledger, allocation, refund record and all new audit rows. Protected-router tests reject receptionist/read-only refund attempts; the browser also verified receptionist denial. The browser verified receipt snapshot immutability after a patient rename, exact-request replay, overage rejection, and the protected allocation reversal rule. Full role combinations beyond those named remain a broader regression opportunity.

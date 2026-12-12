# Payment allocation and aging: bounded binary evidence

This report describes independently observed contracts in the actual downloaded trial's `OpenDentBusiness.dll`, SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. It is static analysis, not a runtime or accounting-equivalence test. No vendor executable, database query, payment processor, or API request was executed. See [artifact provenance](research.md) and [full domain declarations](domain-evidence.md).

Retained local evidence: `.research/evidence/accounting-method-index.json`, `OpenDentBusiness.dll-accounting-cil.json`, `OpenDentBusiness.dll-accounting-deps-cil.json`, `OpenDentBusiness.dll-accounting-aging-cil.json`, and `accounting-method-hashes.json`. The last manifest records exact tokens, RVAs, file offsets, method sizes, and CIL SHA-256 values for 20 bounded methods. Offsets below exclude CIL method headers. Scripts `.research/inspect-accounting-cil.py`, `inspect-accounting-deps.py`, and `inspect-accounting-aging.py` reproduce extraction using dnfile/dncil. Neither SQL nor target source is incorporated into the Rust application.

## Allocation fields versus behavior

`PaySplit` is TypeDef `0x020008d1`. Its actual declarations include:

| Field | Type | FieldDef |
|---|---|---|
| SplitNum | Int64 | `0x04003726` |
| SplitAmt | Double | `0x04003727` |
| PatNum | Int64 | `0x04003728` |
| PayNum | Int64 | `0x0400372a` |
| ProvNum | Int64 | `0x0400372d` |
| PayPlanNum | Int64 | `0x0400372e` |
| DatePay | DateTime | `0x0400372f` |
| ProcNum | Int64 | `0x04003730` |
| UnearnedType | Int64 | `0x04003732` |
| ClinicNum | Int64 | `0x04003733` |
| FSplitNum | Int64 | `0x04003736` |
| AdjNum | Int64 | `0x04003737` |
| PayPlanChargeNum | Int64 | `0x04003738` |
| PayPlanDebitType | PayPlanDebitTypes | `0x04003739` |

These declarations establish representation, not foreign-key enforcement or allocation invariants. In particular, `FSplitNum`'s behavior has not been traced. The independent application can use integer minor units instead of the vendor's observed Double representation.

Actual `PaySplit.get_IsUnallocated`, MethodDef `0x0600475c`, returns true only when **all five** of ProcNum, AdjNum, PayPlanNum, PayPlanChargeNum, and UnearnedType are zero. Loads/checks occur at IL `0002`, `000a`, `0012`, `001a`, and `0022`–`0029`. Therefore, the vendor's unearned category and its unallocated predicate are not interchangeable.

`PaymentEdit.CreatePaySplitHelper`, `0x06002122`, creates a split and distinguishes the source account-entry type. For an adjustment it copies AdjNum and clears ProcNum (`0031`, `0039`); for a procedure it clears AdjNum and copies ProcNum (`005e`, `006a`). A PayPlanDebitType value 2 branch clears both (`0073`–`008d`); that enum value's meaning remains unverified here. It copies clinic, patient, payment-plan identifiers and provider; explicitly assigns PayNum at `00f4`, SplitAmt at `0107`, and UnearnedType at `010f`. A FauxAccountEntry branch can replace PatNum with its guarantor (`013f`), gated by preference 740, PayPlansVersion. This helper alone does not prove that every payment must balance to its splits or that all allocation paths use identical rules.

`PaySplits.GetTotForProc`, `0x0600339e`, constructs a total of signed SplitAmt values filtered by ProcNum (`002a`–`003c`). Another overload, `0x060033a0`, fetches procedure splits and sums them; its selector `0x0600a972` returns SplitAmt at `0001`. Signed reversals therefore participate in the inspected procedure total; positive-only allocation is not the observed contract.

## Unearned funds and refund construction

`GetUnearnedForAccount`, `0x060033a9`, queries nonzero UnearnedType splits for the supplied patients, also including splits outside that patient list when the associated payment belongs to the supplied patients (`002d`, `0043`, `0059`, `006f`). Results are ordered by DatePay. This provides actual cross-patient payment/allocation evidence.

`GetUnearnedForPats`, `0x060033aa`, is narrower: it restricts PatNum, requires nonzero UnearnedType and ProcNum=0 (`0066`, `007c`), and optionally excludes hidden unearned definition IDs (`0042`). `GetHiddenUnearnedDefNums`, `0x060033ab`, calls `Defs.GetHiddenUnearnedDefs` at `0008`. Do not treat all these differently scoped queries as equivalent.

`GetTotalAmountOfUnearnedForPats`, `0x060033ac`, fetches the latter set (`0015`), optionally removes an excluded payment when its identifier is positive (`0023`, `0037`), sums signed SplitAmt (`005e`, selector `0x0600a974`), and converts to Decimal (`0063`). The exclusion predicate `0x0600a978` compares PayNum at `0001`–`000c`.

`Payments.MakeNegativePaymentsRefund`, `0x0600331d`, loads splits for the existing payment (`001f`) and constructs a new payment. It copies payment type, patient and clinic; uses today's date (`0050`, `00a0`); negates the original PayAmt (`0066`–`0067`); copies each split (`00be`), clears its SplitNum (`00c9`), changes its payment/date fields, and negates SplitAmt (`0104`–`0105`). Finally it calls the payment-and-splits Insert overload (`012c`). Its filtering lambda `0x0600a907` verifies the original PayNum. This is evidence of a signed reversal construction path, not proof of processor refunds, maximum refundable amount checks, idempotency, transaction atomicity, or a durable explicit refund-to-original identifier. The called Insert overload was not traced.

## Aging behavior

`Ledgers.GetAgingGuarTransQuery`, `0x060039d5`, derives cutoffs at as-of date minus 30, 60, and 90 days (`002e`–`006b`). An as-of year before 1880 is replaced with today (`0009`–`0021`). Its query fragments partition dated charges into the named current, 31–60, 61–90 and over-90 buckets (`0186`–`021f`). Current includes the as-of date; older partitions use exclusive newer bounds and inclusive older bounds. Future-dated transactions are excluded from the inspected dated balance expressions (`024f`–`025e`).

`Ledgers.GetAgingQueryString`, `0x060039d3`, has a query fragment at `0007` that applies total credits against the oldest bucket first, then the 61–90 bucket, then 31–60, then current, with nonnegative remaining bucket balances for ordinary nonnegative input charges/credits. It rounds output amounts to three decimal places. BalTotal is separately taken from the transaction aggregate; do not assume it equals the sum of the nonnegative aging buckets when the account has excess credit. Insurance payment and writeoff estimates can be combined into InsEst (`0014`) or returned separately (`0024`); PayPlanDue is also separate (`003c`).

The underlying aggregation distinguishes positive non-patient-payment charges, patient-payment credits, and special original-writeoff transaction types (`0x060039d5` at `0186`, `021f`, `022e`, and `0130`). It can group by guarantor (`02b0`) or patient (`02dd`). A preference/argument branch can normalize negative charge buckets into credits (`0101`–`010f`); the preference is AgingProcLifo=27, FieldDef `0x0400378f`. These conditional rules and the downstream `GetTransQueryStringAgeByProc` call (`028f`) mean a simple oldest-charge allocation description is not complete vendor aging parity. The downstream transaction-union builder remains uninspected.

`ComputeAging`, `0x060039cf`, calls the aging query and persists family balance, insurance-estimate and payment-plan-due fields. Its single-family update writes balances on the guarantor and zeroes these family aggregates on other family members (query fragments `006f`–`0124`). `ComputeAgingForPaysplits`, `0x060039d1`, extracts split PatNum values via `0x0600af2c`, obtains guarantors (`0050`), and recalculates using today's date (`010a`, `0147`). With multiple guarantors it consults an aging-in-progress gate (`0075`), sets preference AgingBeginDateTime=22, FieldDef `0x0400378a`, and clears it in a finally block (`0113`–`0132`). No concurrency behavior was runtime-tested.

## Independent design implications and gaps

Keep payment receipt, signed allocations, unearned classification, reversal, and aged account presentation distinct. Preserve procedure/adjustment/payment-plan links and the patient receiving an allocation separately from the payer. Define conservation, reversal linkage, refund limits, duplicate-request handling, precision and atomic transactions explicitly in our implementation; those guarantees are not established by this inspection.

Use explicit as-of dates and test exact 30/60/90-day boundaries, excess credits, negative adjustments, cross-family splits, insurance estimates, payment-plan balances, unearned inclusion and refunds. Our current aging or allocation algorithm must be labeled independently implemented until these policies are specified and tested. Full vendor allocation order, every preference mode, insurance transaction generation, hidden-unearned semantics, processor settlement, security hashes, editing/deletion audit behavior, and runtime parity remain open.

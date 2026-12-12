# Payment-plan contracts: bounded binary and public-documentation evidence

The actual retained `OpenDentBusiness.dll` has SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. Local metadata and CIL were inspected using dnfile/dncil. No vendor executable, database query, payment processor, or live API was invoked. Public documentation was read separately; it does not prove that this binary/version implements every documented rule. See [provenance](research.md).

Evidence files under `.research/evidence/`: `payment-plan-index.json`, `payment-plan-enums.json`, `OpenDentBusiness.dll-payment-plan-cil.json`, `OpenDentBusiness.dll-payment-plan-schedule-cil.json`, and `payment-plan-method-hashes.json`. Nine bounded methods have exact tokens, RVAs, file offsets, byte counts, and CIL hashes. Offsets below exclude CIL headers. Scripts `.research/inspect-payment-plan.py` and `inspect-payment-plan-schedule.py` reproduce extraction.

## Observed record separation

| Record | Fields and exact metadata |
|---|---|
| PayPlan, TypeDef `0x020008c9` | Patient/guarantor (`0x040036dd`, `36de`), APR (`36e0`), insurance PlanNum/InsSubNum (`36e2`, `36e4`), CompletedAmt (`36e3`), PaySchedule (`36e5`), NumberOfPayments (`36e6`), PayAmt (`36e7`), DownPayment (`36e8`), IsClosed (`36e9`), IsDynamic (`36ed`), ChargeFrequency (`36ee`), DatePayPlanStart (`36ef`), IsLocked (`36f0`), DateInterestStart (`36f1`) |
| PayPlanCharge, TypeDef `0x020008cf` | Plan/patient/guarantor (`0x04003711`–`3713`), ChargeDate (`3714`), Principal/Interest (`3715`, `3716`), provider/clinic (`3718`, `3719`), ChargeType (`371a`), ProcNum (`371b`), FKey/LinkType (`371f`, `3720`), IsOffset/IsDownPayment (`3721`, `3722`) |
| PayPlanLink, TypeDef `0x0200037f` | PayPlanNum (`0x04001442`), LinkType (`1443`), FKey (`1444`), AmountOverride (`1445`), entry timestamp (`1446`) |

Money fields are Double in these records; identifiers are Int64. Those are observations, not a recommendation to use binary floating point in our ledger. PayPlanLinkType constants are None=0, Adjustment=1, Procedure=2, OrthoCase=3. PayPlanChargeType is Debit=0, Credit=1. PaymentSchedule and PayPlanFrequency are distinct enums: their numeric codes are not interchangeable; exact values are retained in the enum evidence.

The separate agreement, linked production, dated principal/interest charges and payment splits explain why a payment plan is more than a recurring charge template. Declarations alone do not establish every foreign-key invariant or how production is transferred into a plan.

## Actual due and payment computations

`PayPlans.GetAccumDue`, MethodDef `0x0600336f`, considers only the requested plan (`001d`–`002d`), excludes ChargeDate after today (`0036`–`004a`), excludes non-Debit charge types (`0053`–`0062`), and sums Principal+Interest (`006c`–`007e`). This is accumulated dated liability, not necessarily all future installments.

`GetDueNow`, `0x06003370`, loads charges/splits if omitted (`001b`, `002d`–`0032`), filters the same plan/debit/date conditions (`0046`–`008f`), sums Principal+Interest (`0099`–`00ab`), and subtracts signed SplitAmt for matching PayPlanNum (`00d2`–`00ef`). It returns that result without a nonnegative clamp. Negative due-now is therefore possible from this arithmetic; the display/caller policy remains outside this bounded inspection. There is no payment-date filter in this local split loop, so supplied-list construction matters.

`GetAmtPaid`, `0x0600336e`, contains a patient-payment branch summing PaySplit.SplitAmt by PayPlanNum (query fragments `0039`, `0049`) and an insurance branch summing ClaimProc.InsPayAmt with status filtering (`0060`–`0093`). It is not a universal sum of all patient receipts. Detailed branch prerequisites and insurance-status semantics were not reconstructed here.

`GetBalance`, `GetPrincPaid`, `PlanIsPaidOff` and `GetDueForPayPlan` were retained for bounded follow-up, but their full branch semantics are not claimed from names alone. Automatic closure, interest allocation order and early-payment recalculation remain unresolved.

## Actual schedule-date calculation

`PayPlanEdit.CalcNextPeriodDate`, `0x06001804`, switches on frequency. Actual PayPlanFrequency enum values map to:

- Weekly=0: origin plus seven times the period index in days (`001f`–`0023`).
- EveryOtherWeek=1: origin plus fourteen times the index (`002d`–`0032`).
- OrdinalWeekday=2: repeatedly calls `CalcNextOrdinalWeekday` (`0043`); that callee was not traced.
- Monthly=3: origin.AddMonths(index) (`005f`–`0062`).
- Quarterly=4: origin.AddMonths(three times index) (`006a`–`006f`).

The monthly calculation is anchored to the supplied origin, rather than necessarily stepping from the previous clamped month. This distinction matters for January31→February-end→March31 schedules. `GetPayScheduleFromFrequency`, `0x0600183c`, explicitly maps these frequency values to the other schedule enum (`0006` switch). No claim is made about the full amortization-generation algorithm, compounding, rounding or payment amount formulas.

## Public documentation comparison

The official manual distinguishes posted charges from future projections, uses a daily service for posting, supports schedules driven by either a payment amount or a payment count, subtracts a down payment before amortization, and allows future schedule recalculation without changing charges already billed. This is broader than an independent fixed, interest-free installment schedule. [Open Dental Payment Plan manual](https://www.opendental.com/manual/paymentplandynamic.html)

The payment instructions describe allocations to payment-plan charges, splitting a receipt across multiple charges, and distinct handling for extra principal payments versus prepayments. These documented options imply separate policies and accounting consequences; they are not established by our simpler allocation workflow. [Payment to a Payment Plan](https://www.opendental.com/manual/paymentplanpayment.html)

## Independent contract guidance and gaps

An initial independent plan can reference existing patient charges and distribute their unpaid principal into dated installments without duplicating the underlying ledger debt. Keep original principal, scheduled due, amount allocated, and remaining balance distinct. Use integer cents; make remainder distribution deterministic; anchor calendar dates to the first-payment date; reject overlapping financing of the same outstanding charge. Record changes and payment allocation atomically, and recalculate status when allocations reverse.

This guidance is an independent design choice, not a claim that the vendor uses the same data model or invariant. APR/interest, down payments, family guarantors, procedure/adjustment links, treatment-planned production, dynamic insurance-estimate changes, automatic daily posting, payoff/closure, prepayments, legal agreement signatures, recurring collection and processor settlement remain separate work. No financing, credit, or legal-compliance recommendation is provided by these software observations.

## Independent implementation review

Read-only review of `src/payment_plans.rs` confirms that plans schedule existing ledger debt without posting principal again. Active plans reserve selected charges; allocations validate patient ownership and available credit inside the receipt transaction. Replay keys bind plan, original payment and amount. A reversal below the original allocation baseline is exposed as outside-plan debt and blocks plan payments until resolved with ordinary allocations. Closing records a settlement snapshot so later arrangements do not change the closed plan figures. Schedule arithmetic is bounded to 120 installments and uses checked, origin-anchored date addition.

The focused `cargo test payment_plan -- --nocapture` run passed five tests covering cent distribution/month-end dates, duplicate financing, reversal/replay/closure, baseline reversal, patient/interest rejection, and access controls. This run preceded additional closure/rollback tests being added concurrently; the final integration run should include those. No vendor-runtime equivalence or interest amortization is established by these checks.

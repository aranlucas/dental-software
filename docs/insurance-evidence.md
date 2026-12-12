# Insurance structure and estimate rules: bounded binary evidence

Observed statically in the retained trial `OpenDentBusiness.dll`, SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. No vendor code, database, API, payer request, or claim transmission was executed. This documents software contracts, not a coverage determination. Our flat-percentage estimator with user-supplied utilization is an independent implementation and does not reproduce the vendor's full benefit or coordination logic.

Evidence retained under `.research/evidence/`: `insurance-index.json`, `insurance-enums.json`, `OpenDentBusiness.dll-insurance-cil.json`, `OpenDentBusiness.dll-insurance-deps-cil.json`, and `insurance-method-hashes.json`. The hash manifest identifies 14 selected methods by token, RVA, file offset, size, and CIL SHA-256. IL offsets below exclude method headers. Extraction scripts are `.research/inspect-insurance-cil.py` and `inspect-insurance-deps.py`. See [provenance](research.md) and [full domain declarations](domain-evidence.md).

## Claim, plan, and subscription are separate records

| Record / field | Actual metadata |
|---|---|
| InsSub | TypeDef `0x0200079e` |
| InsSub.InsSubNum / PlanNum / Subscriber | Int64 fields `0x04002a94`, `2a95`, `2a96` |
| InsSub.SubscriberID | String field `0x04002a9b` |
| Claim | TypeDef `0x02000846` |
| Claim.ClaimType | String field `0x04002fbf` |
| Claim.PlanNum / PlanNum2 | Int64 fields `0x04002fb4`, `2fcc` |
| Claim.InsSubNum / InsSubNum2 | Int64 fields `0x04002fdf`, `2fe0` |
| ClaimProc | TypeDef `0x02000852` |
| ClaimProc.PlanNum / InsSubNum | Int64 fields `0x0400306f`, `3087` |
| Benefit | TypeDef `0x0200083d` |
| Benefit.PlanNum / PatPlanNum | Int64 fields `0x04002f57`, `2f58` |

These fields establish separate plan/subscriber/patient-plan references; they do not by themselves prove referential integrity or every primary/secondary assignment rule. ClaimProc also links a claim and procedure, as recorded in the full domain declarations.

Actual `Claims.GetSecondaryClaims`, MethodDef `0x06002f39`, first finds distinct nonzero procedure identifiers for the supplied claims (query fragments `002b`, `0088`), then finds other claims sharing those procedures (`00bb`, `0120`) with ClaimType `S` (`0126`). This is meaningful coordination linkage through procedures, not merely a secondary-plan label. `GetPrimaryOrSecondaryClaimsNotReceived`, `0x06002f3a`, uses ClaimType strings `P` and `S` (`00a1`, `00b4`), but its lambda predicates were not fully traced. Neither method establishes the full sequence for creating secondary claims, transmitting primary adjudication, or applying coordination-of-benefits formulas.

## Benefit kinds and missing-value sentinels

Actual InsBenefitType constants: ActiveCoverage=0, CoInsurance=1, Deductible=2, CoPayment=3, Exclusions=4, Limitations=5, WaitingPeriod=6. BenefitTimePeriod includes None=0, ServiceYear=1, CalendarYear=2, Lifetime=3, Years=4, NumberInLast12Months=5. BenefitCoverageLevel distinguishes None=0, Individual=1, Family=2. Tokens are preserved in `insurance-enums.json`.

`Benefit.Percent` is Int32 (`0x04002f5b`); MonetaryAmt is Double (`0x04002f5c`). Its constructor `0x06004630` explicitly initializes both to -1 (`0009`–`000a`, `0010`–`0019`). Thus absent percentage/amount cannot safely be represented as numeric zero when interpreting these records.

`Benefits.IsAnnualMax`, `0x06002e30`, requires limitation type5 (`001d`), no procedure or code-group specificity (`0008`–`0015`), the general coverage category or no category (`0021`–`0039`), no PatPlanNum, Quantity or QuantityQualifier (`003c`–`0051`), a service/calendar year period (`0054`–`0063`), and the requested coverage level (`0066`–`006c`). `IsGeneralDeductible`, `0x06002e31`, has the corresponding structure with deductible type2. These predicates distinguish an annual general benefit from lifetime, procedure-specific, frequency, and patient-specific benefits.

`GetAnnualMaxDisplay`, `0x06002e12`, filters supplied benefits by plan/patient-plan references and annual period. If there is no match, it returns -1 (`01ad`). Matching entries are ordered first by whether CovCatNum is nonzero, then MonetaryAmt (`01da`, `01fe`; selectors `0x0600a523`, `0x0600a524`), and the first amount is returned (`0203`–`0208`). `GetDeductGeneralDisplay`, `0x06002e13`, takes the maximum matching MonetaryAmt (`01be`, selector `0x0600a525`) or returns -1 with no match (`01c7`). These are display-selection helpers, not the entire remaining-benefit estimator. A missing annual maximum is not proven to mean zero coverage or unlimited coverage.

## Deductible history and explicit estimate overrides

`GetDeductibleRemainingHelper`, `0x06002e15`, returns zero if its selected benefit argument is null (`0001`–`0017`). Otherwise it calls `BenefitLogic.ComputeRenewDate` using the plan's MonthRenew (`001e`–`0023`) and computes an inclusive period end one year minus one day later (`002b`–`003e`). The renewal-date callee was not inspected.

The helper filters history to the same PlanNum (`006a`–`007e`), excludes history outside those dates (`008f`–`00b7`), and ignores Deduct values equal to -1 (`00c8`–`00df`). It accumulates general and category/code-group deductible history, including category-span comparisons (`0114`–`015d`) and a code-group membership call (`01b4`). It computes monetary amount minus used amount with a floor of zero (`0221`–`0231`, `0262`–`0272`), and uses the smaller remainder when both general and specific remainders are present (`02a6`). Other branches use a single remainder or zero (`02b1`–`02ee`). This is more conditional than a single supplied annual-utilization subtraction. Family-history construction, procedure-specific matching, special benefit periods and caller selection remain incomplete in this pass.

`ClaimProcs.GetInsEstTotal`, `0x06002f00`, returns InsEstTotalOverride (`0x04003081`) whenever it differs from -1 (`0008`–`0026`); otherwise it returns InsEstTotal (`0x04003080`, `002a`). An explicit zero override wins.

`ClaimProcs.GetDedEst`, `0x06002f01`, similarly prefers DedEstOverride (`0x0400307f`, `0008`–`0026`), then DedEst (`0x0400307e`, `002a`–`0048`), finally zero if both values equal -1 (`004b`). The ClaimProc constructor `0x06004655` does not explicitly assign those sentinels, so the correct creation paths must initialize them; do not infer the values from CLR numeric defaults.

## Independent implementation boundaries

Keep unknown benefits separate from explicit zero; separate raw estimates from overrides; preserve plan, subscription and patient-plan linkage. State which utilization period and family/individual level a manually supplied amount represents. Validate the independent estimator with no benefit, zero coverage, explicit zero overrides, exhausted deductible/maximum, rollover boundaries and multiple plan priorities.

Full annual maximum consumption, pending versus paid claim history, category/procedure overrides, service-year calculations, family accumulation, nonduplication/carve-out coordination, fee schedules, writeoffs, alternate benefits, frequencies, exclusions, predeterminations, EDI and adjudication remain outside this bounded reconstruction. The independently implemented estimator must remain labeled an estimate using its stated inputs, with no vendor-parity or payer-coverage guarantee.


Further static evidence: [benefit selection and coordination](insurance-coordination-evidence.md) reconstructs selected ComputeBaseEst coordination branches, earlier-insurer totals and percentage selection with new CIL hashes. Complete runtime/estimate parity remains unproven.

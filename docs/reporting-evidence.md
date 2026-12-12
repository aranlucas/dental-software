# Reporting: bounded binary evidence and independent contract

Static inspection only, 2026-10-12. Retained public trial OpenDentBusiness.dll 25.3.48.0, SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`, at `.research/extracted/assemblies/OpenDentBusiness.dll`. Existing authorized REA workflow; dnfile/dncil declaration/instruction decoding, no target execution or vendor API calls. No vendor source or SQL is copied into the application.

Evidence files: `.research/evidence/reporting-index.json`, `OpenDentBusiness.dll-reporting-cil.json` and `.txt`, `OpenDentBusiness.dll-reporting-query-cil.json` and `.txt`, and `reporting-method-hashes.json`. The latter also records RVA, file offset and method header size. Offsets below are relative to the start of CIL instructions; hashes cover the CIL bytes excluding headers. Six methods were decoded; this is not exhaustive reporting coverage.

| Method token | Method | CIL bytes | CIL SHA-256 |
|---|---|---:|---|
| `0x6003ed1` | GetProcAgingQuery | 98 | `8cb1636072203f6792ae031c3426a1b2a8e6ed823d5beae4bbce3c91b660c901` |
| `0x6003ed5` | GetPatPayAgingQuery | 234 | `787d32e2f2e14259154bc7b8ed95f510fbb8e37cf53cfe546bba595078365d10` |
| `0x6003ed6` | GetInsPayAgingQuery | 144 | `797eaa9ef78de81424f8b92363358317cb73a3ae06c1a4ac07c0c2ed878c958c` |
| `0x6003f34` | GetDailyData | 5608 | `98579ee4db4231de16147e34b9505c9e0d6e0a3a79a15a414d6d1d7f2b7a0fc6` |
| `0x6003f38` | GetHiddenUnearnedDefNums | 137 | `52b663a3531ab811f3e3e857be656c337c4852b762201081a00ead3af6da4412` |
| `0x6003f39` | GetDailyProdIncDataSet | 2525 | `f2a4061c6296b40847cfb02485dac1d3f62ce96d66211ab72fc837312f181db8` |

## Executable query construction evidence

`RpProdInc.GetDailyProdIncDataSet` (`0x06003f39`) builds SQL commands, stores them in the captured `command` field, and passes the command to `Db.GetTable` or the report-server delegate. For example, production concatenation/store is `019c`–`01a1`, direct execution is `01bc`; patient payment execution is `06eb`; insurance execution is `07ef`. The clauses below are therefore evidence of query construction and call flow, not merely unrelated binary strings. Database execution/results were not observed.

| Component | Observed date/sign/provider contract | CIL offsets |
|---|---|---|
| Production | Procedure status 2; procedure date is inclusively between supplied arguments 0 and 1. Amount is procedure fee × (unit quantity + base units), minus summed linked write-offs for claim-procedure status 7. Provider joins the procedure's provider. | `0158`–`0196`; argument serialization `0160`–`0174` |
| Adjustments | Signed adjustment amount; inclusive adjustment date range; adjustment's provider and clinic. | `0228`–`0266` |
| Patient income | Split amounts are summed separately for unearned type zero versus nonzero. Display/group date is split DatePay, but filtering uses the parent payment PayDate inclusively. Provider is the split's provider, with a missing provider display fallback. | `0650`–`066c`, grouping `06c6` |
| Insurance income | Sums claim-procedure insurance payment amounts; joins finalized payment record; statuses 1 or 4; check date inclusively between supplied range. Provider and clinic belong to claim procedure. | `078b`–`07c9` |
| Write-offs | Separate query branches use payment-processing date, procedure date, or claim snapshot entry date; write-off amounts are negated for production accounting. | `0342`–`03a5`, `03d4`–`044e`, `04d7`–`055f` |

Provider filters are constructed from provider IDs (`00f6`, `02d8`, `05d2`, `0730`), with corresponding clinic restrictions. This is not a patient-primary-provider report. Patient-income query conditionally excludes certain unearned definitions (`0684`–`06b5`). `GetHiddenUnearnedDefNums` (`0x06003f38`) selects definition data or runs a report-server function, but its predicate delegates were not decoded; their exact conditions are unresolved.

`GetDailyData` (`0x06003f34`) receives distinct production/adjustment/write-off/patient-income/insurance-income tables (`0052`–`00c0`) and populates separate report columns. Its full formatting and aggregation behavior was not reconstructed. There is no evidence here that all reports use a single ledger date, or that all payment receipts immediately count as earned provider income.

## Aging query evidence

Three small `RpCustomAging` methods were traced completely through command construction and return:

- `GetProcAgingQuery` (`0x06003ed1`) uses fee × (unit quantity + base units) (`0009`), procedure status 2 (`002f`), nonzero fee and procedure date at or before AgingOptions.DateAsOf (`003b`–`004a`).
- `GetPatPayAgingQuery` (`0x06003ed5`) emits the negative of the split amount with split payment date (`0009`), excluding zero amounts and dates after DateAsOf (`0027`–`0036`). Depending on AgingInc flags 4 and 8, it adds a no-payment-plan constraint (`004a`–`008e`). It may exclude a returned list of unearned definitions (`00b7`–`00e0`); the delegate's exact selection was not traced.
- `GetInsPayAgingQuery` (`0x06003ed6`) uses negative insurance paid amount and DateCP (`000a`), statuses 1/4/5/7 (`0030`, `0041`, `0052`, `0064`), nonzero payment, no payment plan, and DateCP at or before DateAsOf (`006e`–`007e`).

These establish sign/date rules for selected aging inputs. They do not prove complete aging bucket allocation, insurance estimates, family netting or preference behavior. Earlier [accounting evidence](accounting-evidence.md) covers the separately traced aging allocation logic.

## Official public definitions

The manual defines gross production from fees, net production after signed adjustments and insurance write-offs, and total income from patient plus insurance receipts. Adjustments affect production rather than income. Provider collection attribution depends on payment allocation and may occur after the service period. [Production and Income](https://www.opendental.com/manual/productionincome.html), [Track Income by Provider](https://www.opendental.com/manual/trackingincome.html)

A/R supports family or individual grouping, an as-of date, optional credits and insurance estimates. Historical transaction dates do not freeze estimated write-offs; those use current information. Provider filtering follows the guarantor or patient's primary provider depending on grouping. Negative balances appear in totals rather than positive aging buckets. Payment-plan preferences can change A/R inclusion. [Aging of Accounts Receivable](https://www.opendental.com/manual/reportaging.html)

## Independent reporting contract and parity gaps

Our planned ledger report uses inclusive service_date bounds uniformly, integer-cent charges, signed adjustments, patient versus insurance receipts distinguished by claim linkage, refunds, net collections, and account movement. Provider attribution comes from explicit immutable transaction snapshots; absent assignment remains Unassigned. These are deliberate independent rules, not a reconstruction of the vendor's separate procedure/split/claim-check dates. An adjustment must not increase collections. A refund reduces collections while increasing signed account movement. Allocations redistribute existing receipts and must not create additional income.

Aging should reuse the existing allocation-aware account calculation at the requested as-of date, including reversal timing. List original debt only once; scheduled installment principal is not additional ledger debt. Recall due contacts and active-plan installments are operational lists; neither constitutes earned production or cash receipt.

Unimplemented vendor parity includes write-off timing preferences, claim snapshots, earned/unearned transfers, finalized-check accounting, family/clinic and guarantor attribution, provider compensation, custom SQL reports, and full historical estimate reproduction. Do not label the independent charges-plus-adjustments figure as vendor-equivalent net production or payroll. No accounting, tax or compensation advice is inferred from the software observations.

## Independent implementation review

Read-only review of `src/reports.rs` found no blocking sign, allocation-double-counting, pagination-total or CSV-escaping defect. Report totals are computed over all filtered rows before page slicing; CSV exports all filtered rows subject to a 10,000-row limit. Aging calls the shared account summary for each patient rather than offsetting credits across unrelated patients. Operational recalls explicitly use current status rather than reconstructing past status, and payment-plan balances reject historical as-of dates. Provider catalog rename protection covers ledger and procedure references.

`cargo test reports -- --nocapture` passed five newly added tests: production sign/total/full-export reconciliation, CSV formula protection while retaining signed numbers, separate-patient aging, legacy date/provider filters, and invalid-filter/export bounds. This is focused verification, not a complete authorization or UI test run. The nonblocking review requested explicit ledger/no-write-off notes and removal of the unsupported next-contact column.

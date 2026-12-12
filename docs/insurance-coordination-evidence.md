# Benefit selection and coordination: trial assembly evidence

This pass examines the retained Open Dental trial business assembly, not a live payer service. `OpenDentBusiness.dll` is a managed PE32 assembly with SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. No vendor application, database, API request or insurance transaction was executed. C# decompilation was used to locate branches; the important coordination and selection branches were checked in CIL.

REA's Codex registration is healthy, but its MCP tools are absent from the current session. This is ordinary ILSpy/dnfile/dncil evidence, not REA-generated Evidence IDs. No engine installation or registration change was needed. The doctor result is retained in `.research/rea-insurance-doctor.json`.

## Reproducible artifacts

C# views are in `.research/decompiled/{InsPlan,EnumCobRule,Benefits,ClaimProcs}.cs`. These are research artifacts and have not been copied into the Rust application. `.research/inspect-insurance-coordination.py` extracts selected methods into `OpenDentBusiness.dll-insurance-coordination-cil.json` and `.txt` under `.research/evidence/`. The adjacent `insurance-coordination-manifest.json` records artifact hash, method token/RVA/file offset/header size/code size/CIL hash, enum constants and hashes of the four C# views.

| Method | MethodDef | CIL bytes | CIL SHA-256 |
|---|---|---:|---|
| Benefits.GetPercent | 0x06002e1a | 1784 | 9bf148af36cd9761dc4c28bfe36a1bd7ceeca697eb75629b35ef876e0afab4ca |
| ClaimProcs.ComputeBaseEst | 0x06002ef5 | 6297 | 962c8074c6d94f5f89be03a7e4c7f0ab7f8ecfd4acb6cfbeb5b9e2509bdfafd2 |
| ClaimProcs.GetPaidOtherInsTotal | 0x06002efd | 503 | 8a43f1cf2b7e413265997f6655ac4b783fb07065cb6a6f203427a9e6052a06b1 |
| ClaimProcs.GetPaidOtherInsBaseEst | 0x06002efe | 433 | 0f8206b7868f1a213d6210177a8827b74895e40adbf13f47de1be4f8b0878533 |
| ClaimProcs.GetWriteOffOtherIns | 0x06002eff | 525 | 9c5f1ac3e6cc6393d6a532f5c4e303343c1aaf0c9eca1172d5a85e400a783358 |

Offsets below refer to CIL instructions, excluding the method header. The extraction script uses the existing isolated `.research/venv` readers; decompilation uses `.research/tools/ilspycmd` with `.research/dotnet` and the extracted assembly directory as its reference path.

## Observed coordination contract

`InsPlan.CobRule` is field `0x040035a4`. `EnumCobRule` is TypeDef `0x020008ac`, with constants Basic=0, Standard=1, CarveOut=2 and SecondaryMedicaid=3 (fields `0x040035ba`–`0x040035bd`). These names identify software settings, not a statement that a payer uses a particular rule.

`ComputeBaseEst` accepts separate total and base amounts from earlier insurance, plus earlier write-offs, fee context, benefit/history collections, patient age, plan/subscription context and date-selection flags. A single coverage percentage cannot supply these inputs.

The observed coordination section reduces an already calculated estimate. Define A as the allowed-fee basis selected earlier in this method, F as total procedure fee, B as the current base estimate, E as the current total estimate, P as the earlier-insurance amount selected for this pass, and W as earlier write-offs. The CIL at `0x0ef1`–`0x0f9f` chooses a ceiling:

| Setting / position | Ceiling before flooring |
|---|---|
| Basic | A − P |
| Standard | smaller of B and F − P − W |
| SecondaryMedicaid at ordinal 2 | Basic branch |
| SecondaryMedicaid at ordinal greater than 2 | Standard branch |
| Remaining branch, including CarveOut | E − P |

The ceiling is floored at zero (`0x0fa2` onward), then the total estimate is reduced only if it exceeds that ceiling. A second parallel pass (`0x1044` onward) adjusts the base estimate using earlier base amounts; its remaining/CarveOut branch uses B − P. The method uses a supplied prior-insurance override when present; the `-1` sentinel means unset, so explicit zero remains meaningful. Primary coverage and records without a procedure clear the earlier-insurance amount in the decompiled control flow. Missing/invalid ordinal handling still depends on the unexamined `PatPlans.GetOrdinal` implementation.

These equations describe this bounded section only. They are not a complete estimate algorithm. Allowed-fee selection, copays, deductible, percentage and later maximum/exclusion/write-off handling alter the inputs or outputs.

## Calculation order and inputs

Observed call order in `ComputeBaseEst`:

1. The method selects an allowed-fee basis, including explicit override and fee-schedule/Blue Book paths. Quantity and procedure fee constrain this stage. Those callees are not fully reconstructed here.
2. It selects the service-date context and calls deductible and limitation helpers (`0x0b29`, `0x0b80`). The C# view shows deductible suppression for zero percentage or an age limitation, and deductible/override capping to the available estimate.
3. It applies percentage or an explicit percentage override. Fixed-benefit handling is a separate path. `Benefits.GetPercent` is called at several sites, including `0x0d2c`.
4. It applies the coordination ceilings above to total and base estimates separately.
5. It processes exclusions and calls the limitation helper again (`0x12e3`), with additional write-off behavior controlled by plan/settings. Canadian laboratory cases have separate calls.
6. It rounds base and total estimates to two decimal places (`Math.Round` calls at `0x17d5` and `0x17fc`); the C# view shows decimal conversion before the two-argument overload. The current Rust estimator floors integer percentage division, so rounding parity is not established.

An early return can preserve a received claim-procedure estimate when the relevant recalculation preference is disabled. Existing estimates, overrides, payments and write-offs therefore need distinct data fields and lifecycle rules.

## Earlier insurers are not one undifferentiated amount

The three earlier-insurance helpers query claim-procedure records for the same procedure and compare subscription ordinals. Primary/no-procedure returns are visible. The total helper queries at `0x0078`, with ordinal lookups at `0x0057` and `0x00cf`:

- Received and supplemental records contribute paid amounts.
- Estimate and not-received records contribute estimate amounts, respecting the total-estimate override when set.
- The base helper uses base estimates for pending records instead.
- The write-off helper uses actual write-offs for received/supplemental records, otherwise the estimate override, then a present estimated write-off.

The helpers have middle-tier dispatch branches. Static queries and branches do not prove the deployed server's behavior or which records a real caller supplies. Supplementals, missing subscriptions, negative adjustments, historical ordering and concurrent recalculation need further investigation.

## Percentage specificity and a suspicious indexing path

`Benefits.GetPercent` recognizes plan types `f` and `c` as an early100% path. Otherwise it filters coinsurance benefits with a non-unset percentage, separates plan and patient-plan candidates, and visits general, category span, code-group and specific-procedure candidates. Category and code-group ordering helpers affect selection. The terminal CIL (`0x06c6`–`0x06f7`) prefers a patient-plan candidate, then a plan candidate, then zero.

A specific-procedure branch reads `PatPlanNum` from the original input list (`ldarg.s 4`, `0x066d`–`0x0676`) while taking the selected benefit from the filtered list (`0x0686` onward). This is present in CIL, not merely a C# decompiler rendering. It is a candidate defect or caller-dependent assumption; no runtime reproduction was performed. The Rust implementation should not reproduce a possible indexing defect. It needs explicit, deterministic specificity/override rules and tests with unrelated filtered-out benefits.

## Implementation requirements and remaining unknowns

The next estimator design must represent benefit scope (shared plan versus patient coverage), benefit kind, procedure/category/group specificity, period and family/individual level, explicit unknown versus zero, and independently recorded overrides. Coordination must consume per-procedure amounts with paid/estimated provenance and use coverage order applicable to the calculation context. It must show assumptions in the output and remain nonposting until a separate billing action occurs.

Required test cases include: primary versus secondary versus tertiary; every coordination setting; zero and unset prior-insurance overrides; received versus pending prior claims; earlier write-offs; fully consumed benefit limits; negative residual floors; plan versus patient-plan percentage overrides; category/group/procedure specificity; unrelated input benefit rows; rounding boundaries; and received-record recalculation settings. Numeric examples inferred from the formulas are not vendor runtime fixtures.

Still unresolved: complete allowed-fee/substitution rules, annual/family/lifetime utilization, benefit-year renewal, all limitation/frequency/age/waiting-period interactions, write-off policy, caller-supplied history construction, Canadian/orthodontic special cases, status changes over time and actual payer responses. The existing Rust flat-percentage estimator remains intentionally labeled as using unverified supplied usage. This research does not make it a complete coordination-of-benefits implementation.

# Billed-fee selection and refresh: trial assembly evidence

This pass analyzed the retained trial's managed `OpenDentBusiness.dll`, SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. The source artifact was re-identified with `file` as a Mono/.NET PE32 DLL and its hash rechecked before analysis. Symbol names and the selected control flow are readable; no deobfuscation was necessary for these methods. No Windows application, database or live API was run, and no original binary was patched.

The .NET reverse-engineering workflow used ILSpy 11.1.0.9782 for navigation and dnfile/dncil for independent CIL bodies and token resolution. No REA/dnSpy MCP tools were exposed in this session; this is ordinary local static evidence, not REA-generated Evidence IDs.

## Reproduction and integrity

The independent extractor is `.research/inspect-billed-fees.py`. Run `python3 .research/verify-billed-fees.py` after extraction to recheck byte hashes and branch boundaries. Run it with `.research/venv/bin/python .research/inspect-billed-fees.py`. It reads the extracted assembly, resolves nested type/method/field names, and writes:

- `.research/evidence/OpenDentBusiness.dll-billed-fees-cil.json` and `.txt`: 51 method bodies, including the closure predicates that implement fee matching and selection.
- `.research/evidence/billed-fees-manifest.json`: assembly hash, MethodDef token, RVA, file offset, header size, code size and CIL SHA-256 per body, procedure-status enum constants and C# view hashes.
- `.research/evidence/billed-fees-verification.json`: separate integrity check result: 51 raw method hashes, 274 branch/switch targets on instruction boundaries, and 3 C# artifact hashes verified.

Navigation-only C# views are `.research/decompiled/Fees.cs`, `FeeScheds.cs` and `Procedures.cs`. Reproduce each with `DOTNET_ROOT="$PWD/.research/dotnet" .research/tools/ilspycmd -t OpenDentBusiness.TYPE -r .research/extracted/assemblies .research/extracted/assemblies/OpenDentBusiness.dll`, substituting the type name and redirecting to the corresponding research file. Decompiled vendor C# remains in the ignored research workspace; it has not been copied into application code.

| Method | MethodDef | CIL bytes | CIL SHA-256 |
|---|---|---:|---|
| Fees::GetFee | `0x06003198` | 76 | `4cbfec3f551836f7add5cabbe37f0a755cad7161440fb6b88cd39dbf39554946` |
| Fees::GetFeeFromDb | `0x06003199` | 670 | `6e0340c4b6fd1e21fde13452663c38105f8f71488dccb55b7e5b6b50073feb37` |
| Fees::GetFeeFromList | `0x0600319a` | 419 | `4955fe9cc79bd1e1b8e978ece6fe0eb9685213775bdfb24e19cc2157ef0bb570` |
| Fees::GetAmount | `0x060031a5` | 76 | `f945db5c9cf1a318508dffd817347828236e93558cefc142f889896ba06cd8b0` |
| Fees::GetAmount0 | `0x060031a6` | 56 | `4168b3bce6b5f0048b9fb37f8d482b98e5b4ac00eedd13f6099fceaddf01e0b4` |
| Fees::GetFeeUCR | `0x060031a7` | 180 | `5b01f0f06a5f93e2ef81db1ac8eb4d1fc746b02df60d836ec81a42e06cf37e5c` |
| FeeScheds::GetFeeSched | `0x060031d3` | 204 | `b3a01b952665b1eefa09b753be44a31773f3f9d998fc214949e18c117eafdd88` |
| FeeScheds::GetFeeSched | `0x060031d4` | 112 | `32ba6e6cf94463de0cb810f9d20feefc40912affb3b38b0ee2c1f74ff44c9600` |
| Procedures::GetProcFee | `0x060034a5` | 788 | `c2983ef2c56c759445ec76e6962022d263b135612cc52f9407fe8083195f7712` |
| Procedures::ShouldFeesChange | `0x060034fc` | 735 | `e9a606ca579f9a72f85b0099028b335e21b186d78454219b169dc7efd405fb31` |
| Procedures::GlobalUpdateFees | `0x060034fd` | 3859 | `0570ec71ee93829324693ba626cb04be062ae875a80115208284782b60663837` |
| Procedures::QueueDataBatches | `0x060034fe` | 766 | `7d85a41526dc7f32d0da8c58acb41efc3374f248a152fa03413b7702ada10e58` |

## 1. Schedule choice is separate from fee-entry choice

`FeeScheds.GetFeeSched(Patient, …)` locates ordinal-1 coverage, resolves its insurance plan, and accepts that plan's schedule only if it exists and is not hidden. The hidden check is visible at CIL `0x008a` in `0x060031d3`. It passes the plan schedule, patient schedule and procedure provider (or patient's primary provider if the former is zero) into `0x060031d4`.

The second overload obtains the provider's schedule, then creates an ordered three-element array at `0x0035`–`0x0046`: primary-plan schedule, patient schedule, provider schedule. It chooses the first positive ID; closure `0x0600a835` implements `> 0`. Thus the ordinary path is **primary plan → patient → provider**, not patient → primary plan. This is schedule selection, not yet a fee amount, and the subsequent PPO branch can replace its amount.

Do not infer an unlimited fallback chain here. This overload substitutes an empty provider object if the requested provider is absent, producing a zero provider schedule. The separate `Fees.GetFeeUCR` helper uses practice-default/first-provider fallback and quantity, but that helper is not a substitute for `GetProcFee`.

## 2. Entry specificity precedes effective-date recency

The non-exact in-memory `Fees.GetFeeFromList` path selects within these tiers, stopping at the first tier with a matching entry:

| Tier | Clinic | Provider | Evidence |
|---|---|---|---|
| 1 | Requested clinic | Requested provider | `0x0600319a`, predicate `0x0600a821`, max-date predicate `0x0600a822` |
| 2 | Zero/default | Requested provider | fallback at `0x00ee`, predicate `0x0600a823` |
| 3 | Requested clinic | Zero/default | fallback at `0x012e`, predicate `0x0600a825` |
| 4 | Zero/default | Zero/default | fallback at `0x016e`, predicate `0x0600a827` |

Each tier matches code and schedule, excludes entries effective after the requested date, and selects the maximum qualifying `DateEffective`. An older provider-specific entry therefore wins over a newer clinic-only/default entry. The sampled vendor model uses start-effective dates; an end date was not observed in this lookup. Same-date duplicates return a matching list item; a uniqueness guarantee is not established by this method.

For a global schedule, CIL `0x0032`–`0x005c` forces both clinic and provider to zero unless `exactMatchForApi` is true. Exact API lookup uses equality on date and all keys, and does not fall back. If an exact/global lookup finds nothing, the method returns null at `0x00e3`. The ordinary fallback path also returns null if no tier has an entry.

`GetFeeFromDb` builds corresponding date/key queries and fallback `UNION ALL` clauses. The decompiled query has no final ordering clause to independently guarantee fallback result order across database engines. Deterministic precedence is directly established for the list path; database runtime parity still needs a controlled fixture. This report does not turn query-construction order into a proven SQL result-order contract.

## 3. Missing, zero and date context

`GetAmount` returns `-1` for a hidden schedule or absent fee. `GetAmount0` calls it, compares to `-1.0` at CIL `0x0016`, and substitutes `0.0` at `0x0026`. An explicitly stored zero is a matching entry and stops fallback. The loss of missing-versus-zero occurs at this convenience wrapper, not in the underlying fee lookup.

`GetFee` changes an omitted/minimum effective date to `DateTime.Today`. The inspected ordinary/medical calls in `GetProcFee` pass the default date (for example `initobj DateTime` at `0x0156`, then `GetAmount0` at `0x015e`). They do not supply the procedure service date there. Enamel's current allowed-fee estimator explicitly uses its requested service date; that is an independent policy, not vendor date-selection parity.

## 4. Billed procedure fee is not simply the allowed fee

`Procedures.GetProcFee` returns the stored fee for completed status `C` with a valid completion year (>1880) and completion date before today (`0x0016`–`0x0057`). This is a bounded guard: it does not prove every same-day completed procedure is protected throughout the vendor application.

Otherwise it selects a dental fee or, when configured and a medical code exists, a medical fee. For plan type `p`, it also looks up the procedure provider's schedule fee. At `0x01be`–`0x01d8`, it replaces the selected amount if it is lower than the provider amount **or** `InsPpoAlwaysUseUcrFee` is enabled. With the setting enabled, the provider amount can replace even a higher previously selected amount. This distinction matters for PPO billed-fee selection; a payer's allowed fee should not silently overwrite the charge.

A further exclusion/zero-percentage branch can select the provider fee when the plan's exclusion-fee rule requests UCR handling (`0x0236`–`0x0305`). Benefits, medical selection and the exclusion rule are dependencies; this pass does not reconstruct their entire behavior.

## 5. Refresh is a separate workflow

`ShouldFeesChange` switches on `ProcFeeUpdatePrompt` at `0x0015`: 0 returns false, 1 returns true, 2 compares patient portions after recalculation, and 3 compares procedure fees. The patient-portion branch calls `GetProcFee`, `GetPatPortion`, `ComputeEstimates`, then `GetPatPortion` again (`0x0124`, `0x0133`, `0x0198`, `0x01a8`). Consequently, a refresh preview may need both billed-fee differences and insurance/patient differences. This helper's return value alone is not a complete UI authorization contract; its caller still matters.

`GlobalUpdateFees` has a separate clinic-scoped/batched path, provider defaults, medical/PPO/exclusion handling and floating-point comparison. `QueueDataBatches` builds a status filter containing 1 and 8 at CIL `0x0147`–`0x0168`; metadata identifies these as `TP` and `TPi`. Status 2 is `C`. The outer batching call initializes group bounds using `TP`; therefore the query's inclusion of `TPi` is established, but complete inactive-plan inclusion across all batch boundaries is not proven here. Canadian linked laboratory procedures have a separate skip branch in the C# view.

The generated bulk update changes `procedurelog.ProcFee` by selected procedure IDs in batches. This pass did not establish transactional atomicity, concurrent status rechecking, audit completeness, or live estimate refresh for that vendor bulk workflow. Those must not be assumed from the decompiled loop.

## Enamel implementation decisions and next requirements

These are independent design decisions informed by the evidence, not claims about vendor runtime behavior:

1. Keep **billed schedules** distinct from **allowed schedules**. Extend schedule purpose explicitly; never reinterpret an existing allowed-fee assignment as a charge-price assignment.
2. Implement schedule selection and entry selection as separate pure operations. Retain selected schedule/version, selection reason, clinic/provider tier, effective date and original entry in provenance.
3. Use stable provider/clinic IDs. A display-name-only provider field cannot reliably represent this precedence. Provider changes must not silently update fees.
4. Preserve missing versus explicit zero at the API boundary. A missing billed fee should be visible in preview and left unchanged unless staff explicitly choose a replacement; do not blindly zero charges because a convenience wrapper did so.
5. Make the fee-effective date explicit. Store it in preview/apply history instead of accidentally substituting procedure date or today's date.
6. Build a preview/apply workflow for planned treatment, showing old/new billed fees and the estimate implications that Enamel can actually calculate. Apply only the selected changes, verify every expected procedure/context snapshot again, and audit the entire transaction. Protect completed/posted procedures and existing claim snapshots. Treatment-plan snapshots remain historical documents.
7. Explicit higher/always PPO-UCR policy is now implemented; see [billed fees](billed-fees.md). Treat automatic plan-type detection, medical-code schedules, exclusions, provider defaults and inactive-plan selection as explicit remaining parity work. Do not collapse them into the ordinary selector or infer contractual write-offs.

The next implementation sequence is billed-schedule configuration, pure precedence selection with edge-case tests, then audited planned-procedure refresh. Additional runtime research remains necessary for database fallback ordering, duplicate effective dates, bulk inactive-plan boundaries, medical/exclusion paths and fee-rounding equivalence.

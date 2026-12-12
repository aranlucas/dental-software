# Medical and exclusion billed pricing: retained trial evidence

This is static analysis of the retained managed OpenDentBusiness.dll, SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. `file` again identified a Mono/.NET PE32 DLL. No Windows process, database or vendor API was executed. Readable symbols required no deobfuscation. Decompiled vendor code remains in ignored research files, separate from application code.

## Reproduction

`.research/inspect-medical-exclusion.py` reads the original assembly using dnfile/dncil and resolves method/field tokens, including nested predicates. Run it with `.research/venv/bin/python`; then run `python3 .research/verify-medical-exclusion.py`. The independent verifier checks original bytes against the manifest and validates branch boundaries. Final result: **9 method bodies, 89 branch targets, 4 decompiled artifact hashes**, assembly hash verified. An initial extractor enum-initialization error was corrected before the final successful run.

Artifacts: `.research/evidence/OpenDentBusiness.dll-medical-exclusion-cil.{json,txt}`, `medical-exclusion-manifest.json`, and `medical-exclusion-verification.json`. Navigation views are Benefits.cs, FeeScheds.cs, InsPlans.cs and Procedures.cs under `.research/decompiled`. InsPlans was freshly exported with the retained ILSpy CLI and local runtime. The prior billed-fee evidence was also reverified (51 bodies, 274 branch targets).

| Method | Token | CIL SHA-256 |
|---|---|---|
| Benefits.IsExcluded | 0x06002e1d | 7fd518777852ab31ba359de878440aaea5ed2b51eb5cfa848e426bc164120475 |
| FeeScheds.GetMedFeeSched | 0x060031d5 | 1e13f3119c56fb02adf95d1d3b5289c43e83cb3d2d06b5353125ff4187223037 |
| InsPlans.UsesUcrFeeForExclusions | 0x06003219 | 6090d421c3c9af2587014654e279824a060652cf14eb59f9642caf274286410e |
| Procedures.GetProcFee | 0x060034a5 | c2983ef2c56c759445ec76e6962022d263b135612cc52f9407fe8083195f7712 |

## Medical schedule and code

GetProcFee uses the medical path when MedicalFeeUsedForNewProcs is enabled and the procedure has a nonempty MedicalCode. It resolves that medical code through ProcedureCodes, then looks up the medical schedule fee with the procedure clinic/provider. Otherwise it uses the dental code and ordinary schedule. The same default fee-date behavior described in [billed-fee evidence](billed-fee-evidence.md) applies.

GetMedFeeSched first checks for ordinal-1 coverage (IL 0x0014–0x0021). With that gate satisfied, it initializes the candidate ordinal to 10 (0x0027), scans for a lower ordinal whose plan has IsMedical (0x0051–0x0067), and retains that ordinal. Thus “earliest medical coverage” is bounded here: ordinal 10 or higher is not selected. If none qualifies, it calls ordinary GetFeeSched (0x00ac–0x00b7). A found plan returns its FeeSched directly (0x00ee–0x00f7); this path does not show an additional hidden-schedule check.

Without the gate, or if the selected plan is null, fallback uses the patient schedule, then patient primary provider, with first-provider fallback if missing (0x00fa–0x0169). The explicit procedure provider is passed to ordinary fallback, but the final patient/provider fallback uses patient.PriProv. These paths are not interchangeable.

After initial medical/dental selection, GetProcFee still applies the primary dental plan's PPO branch using the **dental code** and procedure provider schedule. The subsequent exclusion branch also uses the dental code. Medical selection therefore does not guarantee that the final billed amount remains medical.

## Exclusion policy

Metadata values: ExclusionRule.PracticeDefault=0, DoNothing=1, UseUcrFee=2. UsesUcrFeeForExclusions returns true for value 2; value 0 consults InsPlanUseUcrFeeForExclusions; other values return false. CIL comparisons and branches at 0x0001–0x002f confirm this.

GetProcFee resolves primary ordinal-1 coverage again. If its exclusion policy uses UCR, it loads the plan/member benefits when absent, then replaces the amount with provider dental UCR when either IsExcluded returns true **or** GetPercent returns exactly zero. This replacement follows PPO selection and is not a higher-only comparison. Unknown percentage must not be treated as zero. The vendor convenience lookup can turn missing fees into zero; Enamel's explicit missing handling remains an intentional independent policy.

## Explicit exclusions are not coinsurance rules

IsExcluded filters benefit ownership and requires InsBenefitType.Exclusions (metadata value 4). For conventional records, a plan-owned benefit has no member ID and a member-owned benefit has no plan ID. The exact IL tests at 0x0024–0x008f only check the other identifier when one is zero; do not infer validation of malformed records with both identifiers nonzero from this reader.

Matcher precedence within each benefit is exact code (0x009e onward), else code group (0x0133 onward), else coverage-category spans (0x01c1 onward). Category boundaries use inclusive string comparisons. A nonempty ToothRange delegates to Procedures.IsSameProcedureArea with the procedure's tooth, tooth range and surfaces. The method immediately returns that result (for example call at 0x0113, branch to return at 0x011a), including false; it does not necessarily continue to later exclusions. Runtime benefit ordering and complete area matching are not established by this pass. They need investigation before claiming equivalent behavior.

## Implementation requirements and next sequence

1. Add a distinct, versioned exclusion model supporting plan/member ownership and independently auditable exact-code, group/category and tooth-area criteria. Do not reinterpret existing percent=0 rules as explicit exclusions. Zero-percent UCR remains a separate trigger.
2. Add medical identity to insurance plans and a medical-code mapping to procedures/catalog records, with corrections, role boundaries and saved snapshots. Define dated coverage selection and provider fallback explicitly. Preserve dental and medical candidates in preview provenance.
3. Extend billed pricing with an explicit exclusion-UCR setting, capturing the exact benefit selection and provider UCR context. Recheck benefits and clinical-area inputs atomically before apply without exposing clinical details to billing. Then connect medical candidate selection before PPO/exclusion replacement.
4. Verify code-group membership, treatment-area matching, benefit ordering, missing medical-code behavior and dated/runtime coverage handling against additional assembly methods or a controlled vendor runtime. Export resulting evidence before claiming parity.

The current Rust source has coinsurance matchers (all/codes/ranges), separate billed/allowed schedules and explicit PPO policies. It lacks this explicit exclusion model, medical plan classification and medical-code pricing flow. No application behavior changed in this research pass; the last application verification remains the PPO milestone.

Implementation follow-up (October 13, 2026): the separate exclusion rule model, provider-UCR override and explicit practice-default policy inheritance are now implemented; see [exclusion implementation](insurance-exclusions.md). Medical classification/code pricing and full treatment-area/group matching remain unfinished. The static evidence limitations above are unchanged.

Medical implementation follow-up: plan classification, procedure-level medical mapping and explicit medical fee preview/apply are now implemented with medical-before-PPO/exclusion precedence. See [medical pricing scope](medical-pricing.md) for the dated ordinal convention, verified boundaries and remaining automatic-pricing/catalog/runtime work.

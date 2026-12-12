# Provider/code timing and appointment-type precedence

Research date: 2026-10-13. This bounded pass inspected retained managed bytes, current official documentation and the existing timing evidence. No vendor process or API was executed, and no vendor implementation was copied into product code. This extends [procedure-time-pattern-evidence.md](procedure-time-pattern-evidence.md) and distinguishes observed behavior from proposed independent Enamel rules.

## Official documentation

Procedure-code settings support provider-specific notes and timing. The documented editor begins with a provider selection and lets staff adjust the time pattern; provider-specific notes can be deleted without changing existing patient chart notes. `Is Hygiene procedure` also controls automatic procedure-provider assignment, a separate behavior from choosing a timing template. [Procedure Code](https://www.opendental.com/manual/procedurecodeedit.html)

The appointment editor distinguishes dentist, hygienist, the appointment's hygiene flag and time lock. Manual time-bar edits and an assigned appointment-type pattern lock time. [Edit Appointment](https://www.opendental.com/manual/aptedit.html)

Appointment types can specify a custom time pattern or procedures. Their editor has a Clear action for the timing override. Documentation gives explicit type timing precedence over procedure timing and says changing a type definition does not update existing appointments automatically. Changing an appointment to a type without timing can preserve the current appointment pattern. [Appointment Types](https://www.opendental.com/manual/appointmenttypes.html)

## Tools, artifact identity and coverage

| Retained assembly | SHA-256 |
|---|---|
| `.research/extracted/assemblies/OpenDental.exe` | `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007` |
| `.research/extracted/assemblies/OpenDentBusiness.dll` | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |

The purpose-built REA tools were attempted first. `inspect_managed_artifact` admitted the EXE's metadata completely, identified .NET Framework CIL/x86, assembly version **25.3.48.0**, and MVID **442fe367-681a-4074-b646-ba7a888adc12**. Its evidence ID is `ev_992a1dfa50b8995000b80ce525021d357ce5d2ba85a017b2ee92ddd30da9fd9d`.

REA `inspect_managed_members` could not admit the EXE member representation: its **67,108,864-byte representation budget** was exceeded at offset **13,234,360**. Member coverage is explicitly unavailable, not a successful empty inventory; evidence ID `ev_e2d981e8230ce6b543a6ec66d6ad745715724983ac302baa07d3d9877a8aaaae`. These results are retained in `.research/evidence/provider-timing-rea-observations.json`. The root agent's parallel DLL artifact inspection likewise reported partial metadata at offset **6,783,686**, with the same representation budget, under evidence ID `ev_d435d7a31d74cf7fda0f22c3950e21a4d04967e14a4ae9225c866e85920ddbd6`.

The focused fallback uses `dnfile` for metadata and `dncil` for method bodies, without loading assemblies into a CLR. Reproduce it with:

```sh
.research/venv/bin/python .research/inspect-provider-timing-metadata.py
.research/venv/bin/python .research/inspect-provider-timing-cil.py OpenDental.exe
.research/venv/bin/python .research/inspect-provider-timing-cil.py OpenDentBusiness.dll
```

The resulting `provider-timing-metadata.json` and `{assembly}-provider-timing-cil.{json,txt}` record build-local tokens, field signatures, method parameters, RVAs, file offsets and hashes of the exact CIL bytes after the method header. The two `{assembly}-provider-timing-branches.json` files validate **219 direct branch destinations** across **39 focused methods**: 150 destinations in 24 EXE methods and 69 in 15 DLL methods, all at decoded instruction boundaries. This checks decoding consistency; it does not establish execution, exception behavior or complete product parity.

Selected method anchors are below; the focused JSON contains the full manifest and instruction offsets.

| Method | Token | RVA | CIL bytes | CIL SHA-256 |
|---|---|---:|---:|---|
| `FormProcCodeEdit.AddNote` | `0x0600109a` | 1878328 | 153 | `7ac46f1979361226f8c4cecd0919492aa2d4db82a3a446c94b3ff8f8d19a08dd` |
| `FormProcCodeNoteEdit.Load` | `0x060010c0` | 1893744 | 179 | `5e497b5e26e39a712f0fb45ec1b338bdda5a389af0a4174e10e05ca90be4eb21` |
| `FormProcCodeNoteEdit.butSave_Click` | `0x060010c7` | 1894896 | 220 | `26bc659957cd2527474f328bf5d6feaee9b24f4841c1c9a2a7d61623ce2eb559` |
| `FormProcCodeNoteEdit.butDelete_Click` | `0x060010c6` | 1894800 | 82 | `7406c95a79ce4ed8831ffdbabd8c5d62511d9e2c893160a9f58657fb964d2f0d` |
| `ProcCodeNotes.GetTimePattern` | `0x06003434` | 2748744 | 86 | `25cf5bc6fb084a832bc8f618e9d9a5bdb41724106201f24050a2d576c8053714` |
| Timing lookup predicate | `0x0600a9b0` | 6644272 | 32 | `06de65f82ec96f3144d2c60ed39ab1dfee529ca97ec345b89f27b2bfdb61f4fd` |
| `ProcCodeNoteCache.GetCacheFromDb` | `0x0600a9a9` | 6644144 | 18 | `5de914db92a709af4b80484541cdf2f16d93030eae003e812df9ce52b9c274c8` |
| Dentist / hygienist selection handlers | `0x06001a02` / `0x06001a01` | 2904817 | 9 each | `2c1f61920c9c3a65288e671bf5a0704d9f86f7ea37955d37088afc8469badfd2` |
| `FormApptEdit.AptTypeHelper` | `0x06001a25` | 2916092 | 1167 | `30856c7e8f893f56e4fcdc76c7b5ee1251afae0cf353ce1f5a550f613c88a147` |
| `AppointmentTypes.GetTimePatternForAppointmentType` | `0x060024b4` | 1722904 | 148 | `aa817e64e7be170b4b2a6f389f8ea906845078507dbc68efadcfe803fe824123` |
| `FormApptTypeEdit.butSave_Click` | `0x0600316d` | 5306952 | 532 | `9bc7b4228de3fc78025362ac5a4a28264041963874400f4348af79d92eee10b0` |

## Provider/code override creation, saving and removal

`ProcCodeNote` stores `CodeNum` (`0x04003251`), `ProvNum` (`0x04003252`), `Note` (`0x04003253`), string `ProcTime` (`0x04003254`) and `ProcStatus` (`0x04003255`). Timing and status-specific note text share a row; this is not a dedicated appointment or per-patient procedure override.

The Add Note path creates a new row for the edited code and copies the applicable note text. It seeds `ProcTime` from the procedure-code editor's **current** time string, including unsaved editor changes (`AddNote`, `0067`–`0078`). The provider-note load method initializes its time builder from that row's `ProcTime` (`000d`–`001e`). This is a copied starting value, not a dynamically inherited empty field.

Save first rejects an unselected provider (`butSave_Click`, `0001`–`0025`). It then stores the time builder's string directly (`002a`–`003b`), the chosen provider (`0040`–`0061`) and note text (`0066`–`0077`). It sets `ProcStatus` to TP/1 or completed/2 based on which note editor was opened (`007c`–`009e`), then calls Insert or Update (`00a4`–`00c5`). No pattern fallback, trim, uppercase normalization or provider/code duplicate check occurs in this inspected save body. The business wrappers delegate to CRUD; the inspected CRUD writes `ProcTime` and `ProcStatus` rather than interpreting an empty pattern as deletion (`0x06008777`, `00ca`–`00e6`; `0x0600877a`, `004f`–`006b`). Database uniqueness constraints were not established by this pass.

The slider refuses a proposed length below one (`0x060010c4`, `00a4`–`00ae`). Its length label multiplies pattern length by configured `AppointmentTimeIncrement` (`0x060010c1`, `010b`–`011c`). Thus a normal new override starts from the code pattern and the slider cannot shrink it to zero. An existing/imported empty string can still reach save unchanged: load/save do not supply a replacement. A truly null field's runtime behavior is outside the established normal UI contract.

Delete on a new unsaved row cancels the editor (`0x060010c6`, `0001`–`0014`). Delete on an existing row asks for confirmation, calls `ProcCodeNotes.Delete` with the row ID (`0031`–`003c`), and marks the dialog changed. The DLL Delete path deletes that record by `ProcCodeNoteNum` (`0x06003432`, `002a`–`0041`). Closing a changed editor invalidates procedure-code cache data (`0x060010c8`, `000b`–`0016`; metadata identifies invalidation enum value 4 as `ProcCodes`).

## Actual lookup and hygiene classification

`GetTimePattern` looks up the first cached note matching provider and code. Its predicate compares **only** `ProvNum` and `CodeNum` (`0x0600a9b0`, `0000`–`001a`). It does not compare `ProcStatus`. This differs from `GetNote`, which applies its status check unless explicitly told to ignore it (`0x06003433`, `0045`–`0061`).

If no note matches, timing falls back to `ProcedureCode.ProcTime` (`GetTimePattern`, `002e`–`0048`). If a note matches, its `ProcTime` is returned directly, including empty (`004b`–`0051`). The cache query has no `ORDER BY` (`0x0600a9a9`, `0001`). Therefore the observed code does not establish a reliable TP-before-completed, newest-first or oldest-first timing precedence when several note rows match. Deleting one row reveals another matching row if present; only absence of all matches reaches catalog fallback. Do not describe blank timing and removal as equivalent.

The calculation's source-selection rules are unchanged from the prior evidence:

1. The patient overload initializes both lookup providers from `Patients.GetProvNum`. A nonzero appointment dentist replaces both, then a nonzero hygienist replaces the hygiene lookup (`0x06003d7b`, `0016`–`0043`).
2. For each selected procedure code, the code's `IsHygiene` decides which lookup provider to use (`0x06003d7a`, `0027`–`0057`). The field is a boolean at `0x04003d2b`; the procedure-code editor saves its hygiene checkbox into it (`0x060010b0`, `01e8`–`01f9`).
3. The appointment's `IsHygiene` flag and the individual procedure's assigned provider are not the template selector in this path. The selected templates combine into one primary pattern; this does not produce a separate hygiene pattern.

Provider/code templates use the configured procedure time increment, followed by conversion to five-minute appointment cells. Enamel's existing fixed-five-minute `time_pattern` contract is deliberately different. Timing source selection must also remain distinct from actual procedure-provider reassignment, which is not implemented merely by choosing a hygiene timing template.

## Provider changes do not directly recalculate in the inspected editor

Both provider selection handlers consist of a call to `SetTimeSliderColors` at `IL_0002` and return at `IL_0008`. They contain no `CalculatePatternFromProcs` call, no time-lock modification and no pattern assignment. The appointment hygiene click handler has the same body/hash.

The existing calculation path reads the currently selected providers when another calculation trigger occurs. Therefore a later selection/unlock/type operation can use the new providers, but these handler bodies alone do not prove immediate timing recalculation when a provider changes. Automatically rederiving on every provider selection would be an independent Enamel interaction choice, not established parity. Other external call chains and actual Windows behavior remain unverified.

## Appointment-type precedence and units

Appointment-type `Pattern` (`0x040022e7`) is stored in **five-minute appointment units**, unlike provider/code `ProcTime`. The type editor loads through `ConvertPatternFrom5` (`0x0600315d`, `009d`–`00b3`); nonempty editor time is saved through `ConvertPatternTo5` (`0x0600316d`, `01ce`–`01e4`). Clear empties the editor builder (`0x06003169`, `0001`–`0007`), and saving that state writes `""` without converting it to a one-cell fallback (`01ec`–`01f8`).

For normal non-null type pattern strings, `FormApptEdit.AptTypeHelper` has the following timing behavior after handling the type's procedure selection:

| Type configuration | Editor result |
|---|---|
| Explicit nonempty pattern, with or without procedures | Assign it to the primary slider (`03c9`–`03d5`), copy it to the appointment and force the stored/checkbox time lock true (`0457`–`047b`). |
| Empty pattern with procedure codes | Call `CalculatePatternFromProcs(true)` (`041f`–`0421`), then copy the slider result to the appointment (`0427`–`0438`). This ignores the time lock for that calculation when allowed; it does **not** clear an existing lock. |
| Empty pattern and no procedure codes | Leave current timing and lock unchanged. |
| No selected type | Return before these operations (`0014`–`0024`). |

The helper also returns early for patient-note statuses 7 and 8 (`0029`–`0051`). Metadata resolves those values to `PtNote` and `PtNoteCompleted`. Selecting a type with procedure codes can first disassociate/reselect treatment, invoke the missing-procedure helper and rebuild the procedure grid (`0062`–`0394`). A configurable warning can cancel that operation; the selection handler restores the prior type if the helper returns false. Full treatment-creation/attachment effects are outside this timing-only pass.

The `true` calculation argument does not imply bypassing resize permission. The previously inspected `CalculatePatternFromProcs` forces the existing-appointment permission case back to locked/ignore-false when resize permission is missing (`0x06001a28`, `005f`–`0084`). Its result still follows the ordinary primary/secondary slider behavior described in the prior evidence.

The separate DLL utility `GetTimePatternForAppointmentType(type,dentist,hygienist)` uses `IsNullOrEmpty`: a nonempty type pattern is returned directly (`0x060024b4`, `0083`–`008a`); otherwise its comma-separated `CodeStr` is converted to code IDs and passed to `CalculatePattern` with five-minute conversion requested (`001d`–`007a`). With no codes, that utility can reach the existing no-procedure fallback. It must not be substituted for the editor's preserve-current empty-type behavior without choosing which entry-point semantics are desired.

The editor helper does not consistently treat null like empty in its final string comparisons. The ordinary type editor persists empty strings, so the table above describes that normal path. Malformed/imported null type patterns need separate validation or testing rather than an assumed precedence rule.

## Narrow independent Enamel requirements

The following are implementation recommendations, not claims about vendor schema or behavior:

- Store a unique, revisioned provider/code timing rule separately from provider note text. Make deletion/reset distinct from an empty rule; reject empty active timing if Enamel continues its explicit unknown-timing policy.
- Keep fixed five-minute units explicit. Do not reinterpret vendor `ProcTime` and appointment-type `Pattern` as having identical raw units during any future import.
- If hygiene-specific source selection is added, use an explicit procedure-code classification and the appointment dentist/hygienist context. Do not infer it from the appointment hygiene flag or change the procedure's clinical provider as a side effect.
- Preserve the current saved-treatment fallback unless the product deliberately introduces a reviewed timing refresh. Vendor calculation reads current code/provider templates, whereas Enamel currently promises immutable procedure timing snapshots. Manual procedure timing precedence over provider rules requires an explicit product decision.
- Include selected provider identities, code classification, chosen rule version/revision and fallback source in any derived preview token. Apply only in a guarded interactive save; editing a rule must not resize already booked appointments.
- Decide whether provider assignment changes immediately rederive, invalidate a prior quote, or wait for explicit recalculation. Any immediate recalculation should be documented as Enamel policy because the inspected provider-selection handlers only recolor bars.
- Implement appointment types as a separate reviewed operation: explicit type pattern wins and locks; a procedure-only type may calculate once; an empty type preserves current timing in the editor. Do not silently combine this with unimplemented treatment creation, required-procedure checks or blockout restrictions.

Remaining evidence gaps include live UI/API comparison, database uniqueness enforcement, all cache ordering behavior, template use outside the inspected appointment editor and helper, provider-assignment persistence across the full scheduling lifecycle, recall/type precedence across other entry points, and full resize-permission behavior. Useful next bounded passes are provider-rule preview integration, appointment-type attachment/required-code behavior, and a controlled Windows runtime comparison; this report and its focused evidence are the export for the current pass.

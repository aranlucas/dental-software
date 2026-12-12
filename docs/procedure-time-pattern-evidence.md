# Procedure-derived appointment timing and time locks

Research date: 2026-10-13. This bounded investigation used retained managed method bodies and current official documentation. It did not execute Open Dental, connect to a vendor API, or copy vendor implementation code into Enamel. It extends [provider-time-pattern-evidence.md](provider-time-pattern-evidence.md); the proposed Enamel preview workflow below is separate from automatic vendor timing and locks.

The subsequent Enamel draft recalculation and persisted-lock contract is described in [automatic-timing.md](automatic-timing.md). The bounded preview workflow below records the first implementation stage; its retained binary evidence also supports that follow-up work.

## Official product evidence

Procedure codes have a time pattern and may have provider-specific timing stored with their provider-specific notes. Procedure-code time symbols follow the configured appointment display increment, normally ten minutes. `X` represents provider time and `/` represents non-provider time. [Procedure Code](https://www.opendental.com/manual/procedurecodeedit.html), [API ProcedureCodes](https://www.opendental.com/site/apiprocedurecodes.html)

The manual describes combining procedure provider time and taking the maximum leading/trailing non-provider time instead of summing it. Manual appointment time-bar edits prevent later procedure additions from automatically changing appointment timing. The retained core algorithm below also preserves internal non-provider gaps, which the simplified manual description does not fully explain. [Time Bars](https://www.opendental.com/manual/timebars.html)

A time-locked appointment does not automatically change its pattern when procedures are added. A manually edited time bar or an explicit appointment-type pattern locks the time. [Edit Appointment](https://www.opendental.com/manual/aptedit.html)

The current appointment API documents procedure-derived patterns for planned creation using procedure IDs or an appointment type, with an explicitly supplied primary pattern taking precedence. Its public create/update parameter lists do not advertise a writable `TimeLocked` input, despite returning that field. This is a documentation observation; it does not prove unsupported inputs or all internal API routes. [API Appointments](https://www.opendental.com/site/apiappointments.html)

`ProcedureLog.ProcTime` and `ProcTimeEnd` are times of day, not provider-time strings. A per-patient procedure timing override should therefore be an explicitly independent Enamel field, not an asserted mapping to those names. [API ProcedureLogs](https://www.opendental.com/site/apiprocedurelogs.html)

## Retained artifacts and reproducibility

The previously identified PE32/.NET artifacts remain unchanged:

| Assembly | SHA-256 |
|---|---|
| `.research/extracted/assemblies/OpenDentBusiness.dll` | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |
| `.research/extracted/assemblies/OpenDental.exe` | `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007` |

Run `.research/venv/bin/python .research/inspect-procedure-patterns.py OpenDentBusiness.dll` and the same command with `OpenDental.exe` to regenerate `.research/evidence/{assembly}-procedure-patterns-cil.{json,txt}`. Run `.research/venv/bin/python .research/inspect-procedure-pattern-metadata.py` to regenerate metadata and UI caller evidence. These scripts decode retained bytes statically. The JSON records RVA, file offset, CIL length and SHA-256 over method-code bytes after the header. All **411 direct branch destinations** in the 14 selected bodies resolve to instruction starts: 351 in the five EXE methods and 60 in the nine DLL methods. Results are retained in `.research/evidence/procedure-pattern-branch-check.json`. This checks decoding consistency, not runtime behavior.

| DLL method | Method token | RVA | CIL bytes | CIL SHA-256 |
|---|---|---:|---:|---|
| `ProcCodeNotes.GetTimePattern` | `0x06003434` | 2748744 | 86 | `25cf5bc6fb084a832bc8f618e9d9a5bdb41724106201f24050a2d576c8053714` |
| `GetTimePattern` predicate | `0x0600a9b0` | 6644272 | 32 | `06de65f82ec96f3144d2c60ed39ab1dfee529ca97ec345b89f27b2bfdb61f4fd` |
| `Appointments.CalculatePattern(provNum,provHyg,codeNums,make5minute)` | `0x06003d7a` | 3351488 | 203 | `0ceeda475df46fce09c48c46de1e7f75743ca18750b0290d07f418efc8f9c283` |
| `Appointments.CalculatePattern(patient,provNumApt,provHygApt,listProcedures,isTimeLocked,ignoreTimeLocked)` | `0x06003d7b` | 3351720 | 160 | `dde075f0c07ca342501049b1d29ac3ebd33df333ab583d8967e249cb0f264497` |
| `Appointments.GetApptTimePatternFromProcPatterns` | `0x06003d93` | 3360712 | 352 | `92974762580bcad6b5f251ad9e2b0a065c43f90aa1b0cab03a2d864368974dfe` |
| `Appointments.GetApptTimePatternForNoProcs` | `0x06003d94` | 3361092 | 47 | `ab593723cebbee0c185f9342c5a181b16a0ac3c50c3c3b8a6e98b4ab7d2f0bc0` |

| EXE method | Method token | RVA | CIL bytes | CIL SHA-256 |
|---|---|---:|---:|---|
| `FormApptEdit.CalculatePatternFromProcs` | `0x06001a28` | 2917632 | 182 | `5676bd6323ab0fbc0ee1298beed55eea4846ec2e7411266cc908d3f62aac7bec` |
| `FormApptEdit.checkTimeLocked_Click` | `0x060019fd` | 2904892 | 10 | `d40a44c61de8c9459d69ddc4453c15a69729efc1b850022b28eb2fc9a868ff52` |
| `FormApptEdit.AptTypeHelper` | `0x06001a25` | 2916092 | 1167 | `30856c7e8f893f56e4fcdc76c7b5ee1251afae0cf353ce1f5a550f613c88a147` |

The larger load/save bodies and overlap-adjustment helpers are also retained in the focused JSON; only their relevant call sites are interpreted below.

## Source selection and units

The patient overload first returns null if `isTimeLocked` is true and `ignoreTimeLocked` is false (`0001`–`0011`). Otherwise it initializes both dentist and hygienist lookup IDs from `Patients.GetProvNum(patient)` (`0016`–`0023`). A nonzero appointment dentist overrides both; a nonzero appointment hygienist then overrides the hygiene lookup (`0024`–`0043`). It copies procedure code IDs in supplied procedure-list order and passes `make5minute = listProcedures.Count > 0` to the code overload (`0044`–`0094`). The inspected method does not inspect each procedure's assigned provider, quantity, base units or actual treatment-time fields.

The code overload reads `ProcedureCode.IsHygiene` to choose which of those two lookup provider IDs to pass to `ProcCodeNotes.GetTimePattern` (`0027`–`0057`). This selects a timing template; it does **not** split the appointment's output into dentist and hygienist patterns.

`GetTimePattern` searches the first provider/code note whose `ProvNum` and `CodeNum` match exactly. If a note exists it returns that note's `ProcTime`, including an empty value. Only absence of such a note falls back to `ProcedureCode.ProcTime` (`002e`–`0051`). There is no empty-override fallback in this body.

Metadata independently distinguishes:

| Field | Field token | Meaning in this evidence |
|---|---|---|
| `ProcedureCode.ProcTime` | `0x04003d25` | Procedure-code pattern string |
| `ProcCodeNote.ProcTime` | `0x04003254` | Provider/code override pattern string |
| `Procedure.ProcTime`, `ProcTimeEnd` | `0x04003cf1`, `0x04003cf2` | `TimeSpan` values; not pattern strings |
| `Recall.TimePatternOverride` | `0x04003e6b` | Recall-specific override; not a Procedure field |
| `PrefName.AppointmentTimeIncrement` | `0x040037a2`, constant 46 | Procedure-code pattern units |
| `PrefName.AppointmentWithoutProcsDefaultLength` | `0x040037a8`, constant 52 | No-procedure duration preference |

After combining, `CalculatePattern` optionally calls `ConvertPatternTo5` (`00b1`–`00bf`). The previously extracted converter (`0x06003d90`) duplicates each character twice for ten-minute increments and three times for fifteen-minute increments; other values take one character. If conversion would return an empty string, it instead returns one `/`. Do not interpret a vendor `/X/` procedure template as a fifteen-minute appointment without knowing the increment setting: at the normal ten-minute setting it becomes `//XX//`, thirty minutes.

## Exact core combination behavior

All offsets here refer to `GetApptTimePatternFromProcPatterns`, token `0x06003d93`.

1. A null or empty input list goes directly to the no-procedure fallback (`0007`–`0024`).
2. Individual null/empty strings are skipped; other strings are uppercased (`0053`–`006d`). This body itself does not validate an `X`/`/` alphabet.
3. Track the longest contiguous leading slash run from any input (`006f`–`00b1`). An all-slash string contributes its entire length here.
4. Append each input after trimming only its leading and trailing slashes to an ordered middle string (`00b2`–`00ca`). **Internal slashes remain**, and input order matters when those gaps exist.
5. For inputs containing `X`, track the longest trailing slash run (`00cb`–`0114`). All-slash inputs do not contribute trailing time.
6. Concatenate longest leading run, ordered middle and longest trailing run (`0134`–`013c`). Truncate this result to 39 characters (`013d`–`0156`), before any conversion to five-minute symbols.

Independent symbolic examples following those operations, before unit conversion:

| Input templates in order | Combined template | Property |
|---|---|---|
| `/XXX/`, `/X/`, `/XXXX////` | `/XXXXXXXX////` | Provider bodies concatenate; outer time uses maxima |
| `X/X`, `/XX/` | `/X/XXX/` | Internal non-provider gap survives |
| `////`, `/XX/` | `////XX/` | All-slash input contributes only leading time |
| `//`, `////` | `////` | Pure non-provider patterns use their maximum |
| empty string, `/X/` | `/X/` | Empty individual entry skipped |
| empty string only | empty before conversion | Nonempty list does not use no-procedure fallback |

The 39-character cap means 195, 390 or 585 minutes at configured five-, ten- or fifteen-minute increments, respectively, before further UI limits. It is not the same rule as the public appointment API's nine-hour maximum. Enamel can reject excessive derived durations rather than silently truncate them, but that is a deliberate independent rule.

The no-procedure helper returns `AppointmentWithoutProcsDefaultLength / 5` slashes when the preference is positive, otherwise six slashes (`0x06003d94`, `0007`–`002a`). The patient overload avoids converting that already-five-minute fallback by setting `make5minute=false` when no procedures exist.

## Primary/secondary output and time-lock entry points

`FormApptEdit.CalculatePatternFromProcs` collects the selected procedure rows, reads the lock checkbox, and passes the selected appointment dentist/hygienist plus the ignore-lock argument to the patient overload (`0001`–`00aa`). It assigns the single returned string to the primary slider (`00af`). There is no derived `PatternSecondary` result in this path.

When locked, the null return reaches a slider setter which ignores null, preserving existing timing. When a non-null primary changes, the previously inspected primary setter keeps existing secondary marks aligned at the start and truncates or pads the secondary with `/` to match the new duration. An empty secondary therefore becomes explicit non-provider time in that UI setter; it is not automatically computed from hygiene procedures.

Recorded UI call sites pass `ignoreTimeLocked=false` for quick-add, delete procedure, add procedure, attach all, procedure selection, and double-click procedure editing. The checkbox click itself passes false. Therefore unlocking immediately permits recalculation, while checking the lock leaves the existing pattern intact. These call sites and caller-body hashes are retained in `procedure-pattern-metadata.json`.

For existing appointments, `CalculatePatternFromProcs` also treats missing appointment-resize permission as locked and forces `ignoreTimeLocked=false` (`005f`–`0084`). This is separate from the persisted time-lock flag. Manual time-bar edits set that flag, as shown in the earlier provider-time evidence.

`AptTypeHelper` assigns an explicit appointment-type pattern and sets both the appointment `TimeLocked` field and checkbox true (`0440`–`047b`). A type with procedures but no explicit pattern can call calculation with `ignoreTimeLocked=true` (`03f5`–`0438`). Thus explicit user/type operations can differ from normal automatic recalculation.

On save, `UpdateListAndDB` copies both slider patterns (`0ba1`–`0bc8`) and the checkbox flag (`0d39`–`0d4a`) to the appointment. In a bounded chart/patient-appointment context it can call `TryAdjustAppointmentPattern` (`0c1d`–`0c78`), whose downstream helper removes primary trailing characters until an overlap clears or only one character remains. That automatic shortening path is distinct from derivation and was not established as a universal booking policy. Enamel's conflict rejection should not be described as that behavior.

## Bounded independent Enamel workflow

The requested next implementation can provide **procedure-time previews with explicit application**, leaving automatic timing and time locks for subsequent work:

- Store a clearly named `time_pattern` in fixed five-minute units on the procedure catalog and a procedure snapshot/manual override. This is an Enamel contract; it does not reinterpret vendor `Procedure.ProcTime` or provider/code notes.
- Resolve ordered attached procedures and combine their explicit patterns using the observed longest-leading, ordered-middle, longest-trailing behavior. Keep internal `/` gaps. Reject missing or empty timing and invalid symbols, instead of inheriting the vendor's fallback or uppercase normalization.
- Preview the derived primary pattern and duration without persisting changes, completing treatment, changing fees, or posting ledger entries. Show source inputs so staff can review the calculation.
- Preserve explicit secondary marks relative to visit start and resize their string from the right. Define and disclose what happens to Enamel's legacy empty secondary, whose current reservation semantics differ from the vendor slider's all-slash normalization.
- Apply only through the existing guarded appointment or queue workflow. The timing token compares the ordered source procedure IDs, patient, current source code/status/pattern, saved timing-source catalog version and monotonic timing-edit revision, along with the derived result. It is recomputed inside the save transaction; a manual timing change and reversal still invalidates the old token. It binds the stored procedure timing snapshot, not the latest catalog revision: publishing a new catalog template does not retime existing treatment or invalidate an otherwise unchanged procedure preview.
- Appointment edits independently require the current actor-visible `expected_appointment` snapshot; queue edits require the current queue revision. The timing token does not replace either guard. Revalidate provider segments, full patient/room reservations and calendars atomically at the appointment save boundary. Reject a newly conflicting result rather than silently shrinking it.
- Preserve the same canonical appointment identity, immutable history and audit guarantees already used by appointment edits.

This preview workflow does **not** implement automatic attachment-triggered recalculation, persisted time locks, provider/code timing overrides, configured procedure increments, recall overrides, appointment types, base-unit/quantity timing, or the vendor's context-dependent automatic shortening. No UI/API live comparison or Windows runtime behavior has been verified.

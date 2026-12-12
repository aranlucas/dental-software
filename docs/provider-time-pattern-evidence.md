# Provider-time patterns: observed behavior and implementation boundaries

Research date: 2026-10-13. This is bounded static analysis of retained Open Dental trial assemblies plus current official documentation. No vendor process or API was executed. The evidence describes several distinct paths; it does not establish one universal vendor scheduling policy or runtime parity. Product code must remain an independent implementation.

## Official contract

The appointment API accepts `Pattern` and `PatternSecondary` strings containing only `X` and `/`, with each character representing five minutes. Secondary length must equal primary length. Create defaults are `/XX/` for primary and an all-`/` secondary of equal length. The documented API truncates patterns beyond nine hours. Its ordinary Get Slots endpoint explicitly searches whole appointment intervals, rather than provider-time segments, across a provider's operatories. [API Appointments](https://www.opendental.com/site/apiappointments.html)

`X` marks provider time; `/` marks non-provider time. The time-bar UI can edit either role and resize the appointment. Editing its pattern locks appointment time against automatic recalculation when procedures are added. Procedure-driven time calculation is a separate feature. Secondary marks can remain after a hygienist is removed; the manual describes reassigning the hygienist temporarily to clear them. [Time Bars](https://www.opendental.com/manual/timebars.html)

The first time-bar column represents the primary treating provider: hygienist for hygiene visits, dentist otherwise. The second column represents the other provider. This distinction concerns treating roles, not which database assignment field holds a person. [Edit Appointment](https://www.opendental.com/manual/aptedit.html)

Vendor appointment rules restrict overlapping provider time for matching procedure rules. Non-provider portions can overlap; when blocking rules do not apply, provider bars can display conflicts without rejecting the booking. [Appointment Rules](https://www.opendental.com/manual/appointmentrules.html)

## Retained artifacts and reproducibility

`file` identifies both files as PE32 Intel 80386 Mono/.NET assemblies. The method bodies were decoded using the existing local dnfile/dncil environment; no deobfuscation or runtime execution was needed for these readable members.

| Assembly | SHA-256 |
|---|---|
| `.research/extracted/assemblies/OpenDental.exe` | `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007` |
| `.research/extracted/assemblies/OpenDentBusiness.dll` | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |

The focused extraction script is `.research/inspect-provider-patterns.py`. Its outputs are `.research/evidence/OpenDental.exe-provider-patterns-cil.{json,txt}` and `.research/evidence/OpenDentBusiness.dll-provider-patterns-cil.{json,txt}`. The JSON retains RVA, file offset, header size, CIL size, body hash and resolved instructions. CIL hashes cover exactly `code_size` bytes after the method header. All **240** direct branch destinations across the 18 extracted methods (169 EXE, 71 DLL) resolve to decoded instruction starts. This check establishes consistent decoding, not behavioral proof from execution.

Key method identities (all offsets below are IL offsets excluding headers):

| Assembly / method | Token | RVA | CIL bytes | CIL SHA-256 |
|---|---|---:|---:|---|
| EXE `FormApptEdit.checkIsHygiene_Click` | `0x060019fb` | 2904817 | 9 | `2c1f61920c9c3a65288e671bf5a0704d9f86f7ea37955d37088afc8469badfd2` |
| EXE `FormApptEdit.SetTimeSliderColors` | `0x06001a39` | 2928384 | 219 | `3461f7d263bb62da52b55947d287a191f69fc8f478520238b13b419db6ac1230` |
| EXE `ControlApptPanel.ProvBarShading` | `0x06004d2a` | 7373348 | 612 | `07c673a65e5c1f1b100eca6d644aecb19e18b5ca49304e5992323ace287bc1d1` |
| EXE `ControlApptProvSlider.set_Pattern` | `0x06004d6b` | 7378296 | 257 | `193f97fb0d4a914e12f84d0847b9d7990896fe1056ef3d6c8a1a7d236f46820e` |
| EXE `ControlApptProvSlider.set_PatternSecondary` | `0x06004d6d` | 7378592 | 283 | `c0fbd6f8a8c2edee334a6a8709e9d66d36b00913a12b34d59e3017950ce0ffb6` |
| EXE `ControlApptProvSlider.set_SelectedLength` | `0x06004d73` | 7379320 | 353 | `e16b0744aa90b5828af2ee5ff5d57f4b6aca0647986ce311e38e87ac5a44bfd4` |
| EXE `ControlAppt.AddMirrorApptsIfNeeded` | `0x06002019` | 3685216 | 944 | `16681c4d322e24028089d2d87c26ed464f2b2af4bb509db47241339c8862fe78` |
| EXE `ControlApptPanel.IsDoubleBooked` | `0x06004cfa` | 7331552 | 237 | `b99aaab242edce4f64dcbf11c22ac0ca3e33ea2c42b240d2f6bc0a5ac6d123a8` |
| DLL `Appointments.GetDoubleBookedCodes` | `0x06003d60` | 3340360 | 964 | `bda2bb389cf96d671e79f951500fbc02daf2c02e5f5a8a9ed1356e4f93d40021` |
| DLL `Appointments.ConvertPatternFrom5` | `0x06003d91` | 3360500 | 108 | `912cb5033b3b8f871d274bcf5c85e12471ac5816b061716de70d17cd0156d283` |

## Role mapping and hygiene changes

`ProvBarShading` reads primary and secondary patterns separately at `0022`–`004f`. Its `IsHygiene` branch at `0054`–`00ed` yields this exact mapping:

| `IsHygiene` | `Pattern` / first column | `PatternSecondary` / second column |
|---|---|---|
| false | `ProvNum` (dentist assignment) | `ProvHyg` (hygienist assignment) |
| true | `ProvHyg` (hygienist assignment) | `ProvNum` (dentist assignment) |

It increments the respective provider's bar only for `X`, at `017a`–`01b3` and `0204`–`023c`. It exits immediately for `isMirror` rows at `0001`–`001d`; mirrored display rows must not double-count provider occupancy.

The hygiene checkbox click handler calls only `SetTimeSliderColors` and returns. That color method uses the mapping above, with white for an unassigned provider, and does not mutate either pattern. Thus toggling hygiene changes role interpretation of existing strings, not their ordering. The inspected UI does not establish the current Enamel fallback that treats the dentist as primary when hygiene is selected without a hygienist; that fallback remains an independent Enamel choice.

## Duration edits and empty values

The retained `Appointment.get_EndTime` body (`0x06004612`, previously extracted in the scheduling-deps evidence) adds `Pattern.Length * 5` minutes to `AptDateTime`. Secondary length does not define appointment duration.

`set_SelectedLength` translates displayed 10/15-minute increments to two/three five-minute characters (`0008`–`0037`). It truncates primary from the right using `Substring(0,newLength)` (`0052`–`007b`), then secondary similarly (`007c`–`00a5`). It pads both strings on the right with `/` (`00b4`–`00dd`) when length increases. Existing positions and provider marks stay anchored at the appointment start. The drag handler also sets time locked (`OnMouseMove`, `006e`–`0089`).

When not dragging, assigning a new primary through `set_Pattern` also truncates or pads the secondary to primary length (`003a`–`00b1`). Assigning secondary through `set_PatternSecondary` does the same normalization (`0054`–`00cb`) unless primary is empty; it returns early in that case. Both setters ignore null values. These are UI setters, not proof of API validation behavior for an explicitly empty primary.

The explicit empty-primary API case was not established. Do not describe an empty primary as a vendor whole-interval reservation. For an independent Enamel migration, legacy missing/empty patterns can deliberately retain whole-interval provider occupancy until a user chooses explicit patterns, but this must be documented as compatibility policy. An explicit all-`/` pattern means no provider marks, and must remain distinguishable from that legacy policy.

## Mirror trimming: preserve the observed edge cases

The existing target-room predicates are documented in [secondary-provider-scheduling.md](secondary-provider-scheduling.md). This investigation re-extracted their containing method and confirmed its duration logic:

1. Read `PatternSecondary`. If empty, derive an equal-length string from primary by replacing every `X` with `/` (`01d7`–`0218`).
2. Find the first `X`. Only if its index is greater than zero, remove the prefix and move mirrored start forward by `index * 5` minutes (`021b`–`0277`).
3. Find the last `X` **in that already-shortened string**. Only if its index is greater than zero, remove everything after it (`0279`–`02a7`). The IL explicitly compares against zero with `cgt`; it does not compare against minus one.
4. Store the shortened string as secondary and an all-`/` version of it as primary (`02aa`–`02cb`). This controls the copied display row; it does not resize the canonical appointment.

For a canonical appointment starting 09:00 with a six-character primary:

| Secondary input | Mirror start | Mirror duration | Explanation |
|---|---|---|---|
| empty | 09:00 | 30 min | Derived all-`/`; no trim |
| `//////` | 09:00 | 30 min | No `X`; no trim |
| `X/////` | 09:00 | 30 min | Last `X` index is zero; trailing slashes retained |
| `//X///` | 09:10 | 20 min | Prefix removed, then last `X` index is zero; trailing slashes retained |
| `//XX//` | 09:10 | 10 min | Prefix and suffix removed |
| `/X/X//` | 09:05 | 15 min | Prefix and suffix removed; internal gap retained |

The single-`X` behavior is an observed edge case, not an assertion that it is the vendor's intended UX. A cleaner always-trim-to-first-and-last policy would be an intentional difference and must not be labeled exact parity.

## Provider conflicts, room occupancy and search

The extracted vendor UI conflict path is conditional. `IsDoubleBooked` returns false when no appointment rules exist (`0001`–`0014`), then calls `GetDoubleBookedCodes`, then `AppointmentRules.IsBlocked` (`0089`–`00c1`).

`GetDoubleBookedCodes` selects the candidate's **primary treating** provider using hygiene (`000d`–`002c`), extracts `X` positions from primary after `ConvertPatternFrom5` (`0066`–`00c3`), and filters existing rows by their primary treating provider (`0109`–`01c2`). It compares matching `X` positions (`0275`–`02f1`) and collects procedure codes when they overlap. This body does not read `PatternSecondary`. By contrast, the provider-bar renderer counts both patterns. Do not infer that both roles are universally blocked from the renderer alone.

`ConvertPatternFrom5` samples the first character of each current displayed increment; when configured increments are 10 or 15 minutes, it skips the following one or two five-minute characters. A precise five-minute interval engine is therefore not a byte-for-byte recreation of this older display-dependent check. The vendor's ordinary API slot search is a separate whole-interval path, documented in [scheduling-evidence.md](scheduling-evidence.md).

This bounded work did not prove a universal vendor prohibition on same-room or same-patient overlap. Enamel can continue reserving the actual room and patient for the whole canonical interval while comparing both assigned providers' `X` intervals across rooms and roles. That is a coherent independent scheduling policy. A mirror's target room must remain display-only; its row carries the canonical ID and does not create another reservation or charge.

## Independent implementation decisions to label explicitly

If adopted by Enamel, these are product decisions rather than claims of complete vendor parity:

- Whole-interval fallback for legacy missing/empty provider patterns, so upgrading does not silently free previously reserved time.
- Unconditional rejection of overlapping required provider segments across both assigned roles, without vendor procedure-code appointment-rule configuration.
- Exact five-minute occupancy checks regardless of display zoom or row grouping.
- Actual-room and patient reservation for the full appointment while provider presence can be segmented.
- Provider working-coverage and provider-blockout checks restricted to required segments; actual-room blockouts still cover the whole visit. The exact vendor schedule-coverage policy for this combination was not traced.
- A positive explicit duration and exact pattern length requirement instead of silently trimming overlong API patterns.
- The existing hygiene-without-hygienist fallback and any stricter rule rejecting unused secondary marks.

Remaining research/product scope includes procedure-derived patterns and time locks, appointment-rule configuration, schedule and blockout parity, interactive Windows comparison, and differences among API, desktop scheduling, and Web Sched paths. The evidence here should guide a specific implementation and its tests without closing those wider gaps.

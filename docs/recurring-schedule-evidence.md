# Recurring schedules: dated-copy evidence and independent recurrence rules

Static local inspection, 2026-10-12, using the retained authorized public trial. OpenDentBusiness.dll25.3.48.0 SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`; OpenDental.exe SHA-256 `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007`. Both are under `.research/extracted/assemblies/`. dnfile/dncil decoded bounded CIL; vendor code, UI and database were not executed. No remote APIs were contacted.

## Retained evidence

Indexes: `.research/evidence/recurring-schedule-index.json` and `recurring-schedule-ui-index.json`. Decoded instructions: `OpenDentBusiness.dll-recurring-schedule-cil.json`, `OpenDental.exe-recurring-schedule-cil.json`, `OpenDentBusiness.dll-recurring-overlap-cil.json`, and both artifacts' `recurring-predicate-cil.json`, with corresponding text files. `recurring-schedule-method-hashes.json` records each method's RVA, file offset, header size and CIL length. All offsets below exclude the method header. Hashes cover CIL bytes only.

| Artifact | Token | Method | CIL SHA-256 |
|---|---|---|---|
| Business | `0x60036f0` | CopyBlockouts | `f2d7ee71ec9d041f9c19b91f944a38714c192381d833c2cafb2278103b841d82` |
| Business | `0x6003704` | Validate | `4445f806c846702ff83aba583dd51712905be60bf2fa0108464ee3fabbf10fe9` |
| Business | `0x6003705` | Overlaps | `fe58f8250c46c20fe54545f199c38d5452f22c1ee581a0086818cb9209b5a868` |
| Business | `0x6003719` | DateIsHoliday | `23845a8f2750245a2e598de5f393f1a6b7655308dc6f645d0f2c4e4da61eb755` |
| Business | `0x6003723` | SetForDay | `87890cf036f022795a8b8928c79a3703e3adacb4239d6fa5c774088116c27762` |
| Business | `0x60047b4` | get_DateTimeStart | `a6194ee0bd9977316309b818199954f5236b028fd601876bf25957e804e67caf` |
| Business | `0x6003706` | Overlaps | `0fc2a989de078a5a8dee892c06fd6ddeef706d685a978c3b2ba8159268e59141` |
| Business | `0x600ace4` | <Overlaps>b__0 | `c86c9aa52fa87b86cff460c329b77e9c1f2e2e63e469742e84b915228f59b763` |
| UI | `0x6001284` | PasteSelected | `9cfe08e797f7205fb0c59afea83f40df5d8aa48d8ae5a072d429685971612e54` |
| UI | `0x6001285` | butRepeat_Click | `7ae8ed073092f8931e3b59a4f46f8be96daccb301979c973068dc486fd1c9875` |
| UI | `0x600128d` | GetHolidaySchedules | `ea03931fe16db5c26b7db0c1d5b21de639217c00a9ffa0753a845251ccf0276d` |
| UI | `0x6005e91` | <butRepeat_Click>b__6 | `52a76f26eecd5d928d41a207f3837fe69074e96550db6caa7b40b4a0ad73c298` |

## Dated rows and actual repeat behavior

`Schedule` TypeDef `0x02000913` declares an identifier, SchedDate (`0x04003f04`), StartTime/StopTime (`3f05`/`3f06`), SchedType, ProvNum, BlockoutType, Note, Status, EmployeeNum, timestamp, Ops and ClinicNum (`3f07`–`3f0f`). No recurrence rule is declared on this inspected type. This absence alone does not establish whole-product behavior. `get_DateTimeStart` (`0x060047b4`) actually adds its time span to the dated field (`000d`).

The UI's repeat implementation provides stronger evidence: `FormSchedule.butRepeat_Click`, `0x06001285`, iterates copied schedules, calls Schedule.Copy (`07cf`), derives a shifted SchedDate, and stores that date (`081a` or `0833`). The weekly branch multiplies the index-plus-offset by seven before AddDays (`07f2`–`07fa`); it then adds an hour and takes the Date (`0803`–`0815`). The daily branch shifts a selected base date (`0829`–`0833`). Accepted copies are appended to an output list (`0872`), and after iteration the method calls DeleteMany (`0909`) and Insert (`0913`). These instruction paths establish materialized dated copies for this workflow, rather than a persisted weekly rule later expanded by a scheduler.

`PasteSelected`, `0x06001284`, also writes shifted SchedDate values (`04ef`, `04ff`) and calls Insert (`059b`). `CopyBlockouts`, `0x060036f0`, copies an existing Schedule (`0117`), resets its identifier (`0122`), changes its date (`0144`/`0159`), checks overlap (`0166`) and inserts accepted rows (`0179`). Full copy-option branching, transaction boundaries and all employee/clinic filters were not reconstructed.

## Holidays and conflicts

Repeat retrieves holiday schedules (`064c`). For each proposed dated copy it calls a list Exists predicate (`085c`); true skips adding that copy (`0865`–`0868`). The predicate `0x06005e91` compares the holiday row's SchedDate with the proposed copy's SchedDate (`0000`–`0016`). This establishes a dated holiday exclusion, not merely the presence of a warning string.

`Schedules.DateIsHoliday`, `0x06003719`, constructs a count query limited to clinic zero or the selected clinic (`0032`–`0044`), status2 (`004f`), schedule type0 (`0060`) and the requested date (`0069`–`0073`), calls Db.GetCount (`0080`) and returns whether the result differs from zero (`0087`–`008c`). Exact holiday UI entry side effects were not traced.

Repeat separately calls provider overlap detection (`053e`) and displays a continue-anyway choice (`058e` onward). Therefore provider overlap in this UI is not demonstrated to be an unconditional rejection. Do not transfer that policy to the independent appointment safety rules.

`Schedules.Overlaps`, `0x06003706`, obtains the date's rows when no list was supplied (`0019`–`002d`), filters by schedule type/provider (`0030`–`0048`), evaluates a predicate and returns whether matches exist (`0059`–`0067`). Predicate `0x0600ace4` excludes the same ScheduleNum (`0013`–`0023`), requires equal dates (`005a`–`0079`) and strict overlap: proposed stop after other start, and proposed start before other stop (`007b`–`00ae`). Touching endpoints therefore do not overlap in this predicate. Schedule type2 additionally requires an Ops-list Any predicate (`002e`–`0052`); its nested operatory predicate was not traced, so its exact membership rule is unresolved.

## Official manual comparison

Schedule Setup copies selected provider/employee day or week schedules and pastes them for a specified number of days or weeks. Replace Existing controls replacement; provider overlap warnings are optional. Holiday dates are skipped by paste/repeat and require manual editing. [Schedule Setup](https://www.opendental.com/manual/schedule.html)

The manual's weekly example repeats a prepared week52 times; alternating weeks and occasional Fridays off are managed through copying/editing dated selections. A holiday is distinct from ordinary closure or vacation, affects lab due dates, and may be marked with appointment blockouts. [Schedule Edit](https://www.opendental.com/manual/scheduleeditdaywindow.html)

## Independent implementation contract

Weekly rules with explicit start/end dates, weekday selection, interval_weeks and excluded dates are an independent storage choice. A rule should generate the same concrete intervals for availability search and appointment validation. Define the interval anchor explicitly; Monday-based weeks or elapsed seven-day windows can differ for a rule beginning midweek. Document that choice and test it across year boundaries.

Dated block exceptions should take precedence over recurring working hours; removing one occurrence must not remove the rule. Enforce positive same-day time ranges and strict overlap semantics, allowing adjacent intervals. Changes must be checked against already booked appointments rather than silently stranding them outside working hours. Do not assume a rule deletion means clinic closure when the existing model treats absence of working rows as unrestricted availability.

Not established: complete vendor work-week/weekend selection, employee timecards, cross-clinic filtering, holiday effects on every scheduling subsystem, full provider overlap algorithm, or DST behavior in the Windows runtime. Our recurrence rules and exceptions are not vendor schema/API compatibility.

## Independent code review

The initial `cargo test recurring -- --nocapture` run passed six tests, including Monday-anchored alternate weeks, inclusive endpoints, leap/year boundaries, stale revisions, shared slot/booking rules, appointment preservation and role restrictions. Review nevertheless found an uncovered first-configuration transition: with no calendars, book a future Tuesday appointment, then add a Monday-only working rule for its provider/room. The original preservation check saw neither prior nor new working coverage and allowed the change, although normal booking validation now treated Tuesday as outside configured hours. The implementation now compares full prior/new availability while retaining the prior-working-coverage guard. A regression rejects both first dated and first recurring windows that would invalidate the booking. Parent-identified noncanonical exclusions now reject, and calendar filtering includes blocks affecting either selected resource while working windows require the selected pair. A subsequent `cargo test recurring -- --nocapture` run passed nine tests, including the new first-calendar and resource-wide-block regressions. No vendor-runtime equivalence is inferred.

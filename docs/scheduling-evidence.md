# Scheduling contracts observed in the trial binary

This is bounded static evidence for independent implementation, not a compatibility claim. The actual trial assemblies were parsed with dnfile/dncil; no target method, database, listener, or vendor service was executed. Methods and strings are described independently; target implementation source is not incorporated into the Rust application. See [API provenance](api-research.md) and [domain declarations](domain-evidence.md).

## Artifact and evidence identity

| Assembly | SHA-256 |
|---|---|
| ODApi.dll | `3462585a9666a83f46e567cbb61fe18261799bbdc20148eaa632be9df7b3f13e` |
| OpenDentBusiness.dll | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |

Local evidence is retained under ignored `.research/evidence/`: `ODApi.dll-cil.json`, `ODApi.dll-decoded.json`, `ODApi.dll-scheduling-cil.json`, `ODApi.dll-scheduling-decoded.json`, `OpenDentBusiness.dll-scheduling-cil.json`, `OpenDentBusiness.dll-scheduling-deps-cil.json`, `scheduling-enums.json`, and `scheduling-method-hashes.json`. The last file records exact method RVA, file offset, CIL byte count and SHA-256. All IL offsets below are relative to the method's instruction stream, excluding its header. Decoded strings derive from the previously documented offline string-decoding transform.

## Slot request and result

The appointment dispatcher routes GET action `Slots` to MethodDef `0x06000060` at IL `019f`. Its six query predicates, methods `0x06000080`–`0x06000085`, compare names `date`, `dateStart`, `dateEnd`, `ProvNum`, `lengthMinutes`, and `OpNum` respectively (decoded strings at IL `00aa`, `00a8`, `00a8`, `00a8`, `00a9`, `00aa`). These are distinct from the WebSched slot handler.

| Input / behavior | Instruction evidence in `0x06000060` |
|---|---|
| Initial search dates are today and today plus 14 days | `00ff`, `0105`, `0117` |
| Dates use a `yyyy-MM-dd` format check and date conversion | Format check at `031f`; date/start/end conversion at `03a3`, `04e0`, `060f` |
| Explicit dateEnd advances one day for internal upper bound | Constant `1.0` at `0618`, AddDays at `0621` |
| Provider defaults from PracticeDefaultProv, preference 785 | `06a2`–`06a7`; supplied provider lookup at `06f2` |
| Minimum length defaults to zero; supplied value parsed as integer | `0726`–`0728`, `0769` |
| Operatory defaults to zero; supplied operatory lookup | `078b`, `0823` |
| Business slot computation receives provider, date bounds, length, operatory | GetApiSlots call at `085f` |
| Returned objects include start, end, operatory, provider | Output field assignments at `08fd`, `091d`, `0932`, `0947`; handler also applies pagination |

The method contains comparisons with today at `03c7`, `051e`, and `0661`. The end-date comparison occurs after adding a day; do not simplify these into a claimed fully tested date-validation rule. Relative precedence when date and dateStart/dateEnd are combined, malformed numeric handling, and every error branch have not been exhaustively traced.

## Provider availability and duration

`OpenDentBusiness.ApptSearch.GetApiSlots`, MethodDef `0x06001779`, directly calls `Appointments.GetForProv` (`0x06003d53`) at IL `0024`, `Schedules.GetForProv` (`0x0600371d`) at `0033`, and `ScheduleOps.GetForSchedList` at `0044`.

The observed computation creates 288 boolean cells per day (`00f8`), representing five-minute intervals. It marks provider working-schedule intervals open using minute/5 indexes (`016a`–`0198`, write `01a7`), then closes complete appointment intervals using start and EndTime minute/5 indexes (`0222`–`0256`, write `0265`). Index loops use exclusive ends (`01b8`, `0276`). The day loop uses the difference between end and start dates and an exclusive upper bound (`00b9`–`00c2`, `0518`–`0521`). A contiguous free run's duration is `(last + 1 - first) * 5` (`02ed`–`02f5`), compared with the requested minimum (`02fb`–`0305`). Returned boundaries multiply indexes by five (`031d`, `0337`). This returns available ranges meeting the minimum; it does not establish that every possible booking start is individually enumerated.

`Appointment.get_EndTime`, MethodDef `0x06004612`, computes appointment start plus `Pattern.Length * 5` minutes: Pattern load `0008`, Length `000d`, constant five `0012`, multiply `0013`, AddMinutes `0015`. This is direct duration-encoding evidence, rather than an inference from the UI.

The appointment query includes the provider as either dentist or hygienist (query fragments in `0x06003d53` at `00a3`, `00b6`) and excludes status values 3 and 6 (`0083`, `0097`). Those values are `UnschedList` and `Planned`, per enum evidence below. There is no operatory predicate in this query, so a provider's other-operatory appointments participate in this bounded slot computation. This query alone does not establish every lifecycle rule elsewhere in the product.

A specified operatory filters schedule-operation relationships (lambdas `0x060095d3`, `0x060095d4`, `0x060095d9`); an empty matching set returns no slots (`009a`–`00b1`). Without an explicit operatory, assignment inspects dentist/hygienist matches (`0x060095d6`) and schedule relationships. All operatory fallback corner cases remain unresolved. The schedule query filters SchedType value 1; its enum name was not independently recovered in this pass.

There is no direct blockout retrieval in these inspected GetApiSlots callees. That is a bounded observation, not proof that all vendor scheduling paths ignore blockouts. A separate general helper, `FillProviderTimeHelper` (`0x06001775`), examines the `X` pattern character (Pattern/character/88 at `00b8`, `00bf`, `00c4`) in provider-availability checks. GetApiSlots does not call that helper in the inspected path. Its full-appointment interval blocking must not be conflated with that separate pattern-sensitive path.

## Lifecycle, confirmation, and timestamps

The actual `ApptStatus` enum, TypeDef `0x02000603`, contains None=0, Scheduled=1, Complete=2, UnschedList=3, ASAP=4, Broken=5, Planned=6, PtNote=7, and PtNoteCompleted=8 (FieldDefs `0x04001da4`–`0x04001dac`). `ApptPriority`, TypeDef `0x02000635`, separately contains Normal=0 and ASAP=1 (fields `0x04001f83`, `0x04001f84`). These are version-specific declarations, not requirements to duplicate legacy enum values.

PUT action `Confirm` dispatches to MethodDef `0x0600005d`. Its request model, TypeDef `0x02000139`, declares `confirmVal` as string (field `0x040002fa`) and `defNum` as Int64 (field `0x040002fb`). It changes the appointment's `Confirmed` definition identifier. The inspected method has no write to `AptStatus`.

| confirmVal | Observed definition assignment |
|---|---|
| None | First definition in category 2: GetFirstForCategory at `0a99`, assignment `0aa3` |
| Sent | Preference 74, assignment `0834` |
| Confirmed | Preference 75, assignment `02b9` |
| Not Accepted | Preference 76, assignment `01a0` |
| Failed | Preference 77, assignment `07eb` |

The corresponding actual PrefName declarations are ApptEConfirmStatusSent=74, Accepted=75, Declined=76, and SendFailed=77. Explicit `defNum` uses category-2 definition lookup (`0bbd`) and assigns the ID (`0175`). A bounded offline interpreter, `.research/trace-confirm.py`, records 16 cases in `confirmation-static-traces.json`: recognized strings reach their corresponding assignments; Arrived, Seated, and Dismissed as strings take invalid-confirmVal paths; missing both fields or providing both takes validation-error paths. External preference/definition lookups were stubbed with stated synthetic values, and interpretation stops at the update call. These are static control-flow experiments, not runtime endpoint tests.

Arrival, seating, and dismissal are configurable side effects of a matching confirmation definition, not those three string values:

| Event | Actual PrefName constant / FieldDef | Comparison / enabled gate | Timestamp write |
|---|---|---|---|
| Arrival | AppointmentTimeArrivedTrigger=44 / `0x040037a0` | `0ae8` / `0b8e` | `090c` |
| Seated | AppointmentTimeSeatedTrigger=49 / `0x040037a5` | `0204` / `0710` | `0347` |
| Dismissed | AppointmentTimeDismissedTrigger=45 / `0x040037a1` | `028a` / `0512` | `0a1f` |

The guards compare the existing timestamp's time-of-day with zero hours (arrival `0557`–`056a`, seated `0c21`–`0c34`, dismissal `096a`–`097d`). Thus the sentinel is a zero time-of-day, not necessarily DateTime.MinValue. When triggered, construction combines the appointment's calendar date with the current time-of-day. A static fixture with appointment 2026-10-15 09:00 and clock 2026-10-12 11:22:33 therefore produces 2026-10-15 11:22:33. Existing nonzero timestamp times were preserved in the traces; disabling a trigger preference prevented its timestamp update. The method calls Appointments.Update at `036d` and security logging at `03bd`; persistence, permissions, transactions and log contents were not executed or fully verified.

## Independent implementation implications and remaining work

Keep appointment lifecycle, confirmation definition, priority, and operational timestamps as distinct concepts. Model provider shifts and operatory assignment explicitly; evaluate dentist and hygienist conflicts across rooms. Define and test interval boundaries and duration units. Treat confirmation-trigger preferences as configuration, and decide deliberately whether the independent product should use actual event time or reproduce the observed appointment-date convention.

Hard blockouts, concurrent booking protection, time zones/DST, midnight-spanning visits, unusual pattern characters, hidden/disabled providers, schedule exceptions, exact operatory fallback rules, WebSched rules, and UI behavior require additional design or evidence. Implementing blockouts in our product is an independent requirement; this report does not attribute our algorithm to the vendor or establish scheduling parity.

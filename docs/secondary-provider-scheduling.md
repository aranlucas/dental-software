# Secondary providers and mirrored appointment display

Research and verification date: 2026-10-13. This document separates observed Open Dental behavior from the implemented and verified Enamel contract below. The retained trial assemblies were inspected statically with dnfile/dncil. No Windows process, vendor database, listener or API was run, and no vendor implementation source was incorporated into the application. The verification section records Enamel results; it does not establish vendor runtime parity.

## Official product evidence

The official API describes `IsMirrored` as a flag that displays the appointment on the secondary provider's operatory. The field was added to the appointment API in 25.4.28; its create documentation also names `ShowMirroredAppts`. `PatternSecondary` contains five-minute provider-time symbols and must have the same length as `Pattern`. [API Appointments](https://www.opendental.com/site/apiappointments.html)

The manual distinguishes the appointment's dentist and optional hygienist. When `Is Hygiene` is enabled, the hygienist is the primary treating provider and the dentist is the secondary treating provider; otherwise those treating roles reverse. The two time-bar columns follow those roles. Hygiene procedures can receive the hygienist as their procedure provider. [Edit Appointment](https://www.opendental.com/manual/aptedit.html)

One appointment can represent a patient seeing both providers. Mirroring is listed as an Appointments Module addition in version 25.3; that product version and the later API field version are different milestones. [Appointments Module](https://www.opendental.com/manual/appointments.html), [Version 25.3](https://www.opendental.com/site/version25_3.html)

The vendor's general appointment rules can restrict overlaps in provider time while allowing non-provider portions to overlap. Enamel now checks explicit required segments for both providers unconditionally, while keeping full-interval patient and actual-room reservations; it does not reproduce the vendor's configurable procedure-rule behavior. [Appointment Rules](https://www.opendental.com/manual/appointmentrules.html)

## Retained artifact identity

| Retained assembly | SHA-256 verified during this investigation |
|---|---|
| `.research/extracted/assemblies/OpenDental.exe` | `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007` |
| `.research/extracted/assemblies/OpenDentBusiness.dll` | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |

The EXE methods below were decoded directly from their retained method bodies. IL offsets exclude the method header. CIL hashes cover exactly `code_size` bytes beginning at `RVA + header_size`. All 40 direct branch destinations in these three methods resolved to decoded instruction starts. This validates instruction boundaries, not runtime behavior. The method dump was inspected in tool output; no new dump file is claimed.

| EXE method | Token | RVA / file offset | Header / CIL bytes | CIL SHA-256 |
|---|---|---|---|---|
| `OpenDental.ControlAppt.AddMirrorApptsIfNeeded` | `0x06002019` | `3685216` / `3677536` | `12` / `944` | `16681c4d322e24028089d2d87c26ed464f2b2af4bb509db47241339c8862fe78` |
| `<>c__DisplayClass171_0.<AddMirrorApptsIfNeeded>b__0` | `0x060067c1` | `8005569` / `7997889` | `1` / `27` | `bce0357bd70d325f13776c3e27d143461101fb67a0abb74ebad5b134766b65a3` |
| `<>c__DisplayClass171_0.<AddMirrorApptsIfNeeded>b__1` | `0x060067c2` | `8005597` / `7997917` | `1` / `52` | `4cea2b769df840b7048b2ccac962f44616450de6bc52543800e30a58625fc2a9` |

The business metadata independently declares `Appointment.IsMirrored` as a Boolean, FieldDef `0x04002ee5`; see retained `.research/evidence/domain-declarations.json`. `ApptView.ShowMirroredAppts` is FieldDef `0x04002efb`. Relevant operatory fields are `IsHidden` (`0x04003610`), `ProvDentist` (`0x04003611`), `ProvHygienist` (`0x04003612`) and `IsHygiene` (`0x04003613`).

## Mirror conditions observed in IL

`AddMirrorApptsIfNeeded` returns without creating display rows unless the current appointment view has `ShowMirroredAppts` enabled (`0004`–`0016`). Each source row must also have `IsMirrored` enabled (`003b`–`0059`), and its source operatory must resolve (`007f`–`00a9`). It reads the appointment's `ProvNum`, `ProvHyg` and `IsHygiene` at `00ae`–`00fe`.

| Appointment branch | Required source-operatory agreement | Candidate mirror operatories |
|---|---|---|
| `IsHygiene=true` | Appointment `ProvNum` is nonzero; source `ProvHygienist` equals appointment `ProvHyg`; source `IsHygiene=true` | Every operatory with `ProvDentist` equal to appointment `ProvNum` and `IsHygiene=false` |
| `IsHygiene=false` | Appointment `ProvHyg` is nonzero; source `ProvDentist` equals appointment `ProvNum`; source `IsHygiene=false` | Every operatory satisfying either `(IsHygiene=true and ProvHygienist=appointment.ProvHyg)` or `(IsHygiene=false and ProvDentist=appointment.ProvHyg)` |

The hygiene source checks appear at `0105`–`013e`, followed by lambda `0x060067c1` at `0143`–`0150`. The non-hygiene checks appear at `015b`–`0191`, followed by lambda `0x060067c2` at `0196`–`01a3`. These predicates inspect **default operatory assignments**, not scheduled provider assignments. There is no schedule, date or time-of-day lookup in these target-selection branches.

The helper calls `Operatories.GetWhere(predicate, false)`. Its second parameter is named `isShort`, not an active-status or date filter. The small business wrapper is MethodDef `0x060038cb`, RVA `3001360`, file offset `2993680`, 12-byte header, 18 CIL bytes; CIL SHA-256 `2b87be0b01915420d1c1742254942cd0f3aacdcb98cdb1f4d32c18393da1ea02`. The target lambdas themselves contain no `IsHidden` check. How subsequent appointment-view filtering affects hidden rooms was not traced.

The method iterates **all** candidate rooms (`02d1`–`035d`), skips the source room (`02ee`–`031c`), changes only the cloned display row's `Op`, and appends it to an in-memory list. The clones are then appended to the supplied `DataTable` at `0383`–`0397`. The row starts as a copy of `ItemArray`; the appointment ID is retained. The inspected method contains no appointment insert or database write. These observations establish display-row duplication in this path, not a second clinical visit or room reservation.

## Secondary display duration

At `01c4`–`01d1`, the copied row receives `isMirror=1`. The method reads `PatternSecondary`; if empty, it derives a same-length string from `Pattern` by replacing `X` with `/` (`01d7`–`0218`). When the first `X` occurs after index zero, it removes the leading characters and advances the mirrored start by five minutes per removed character (`021b`–`0277`). It then removes trailing characters only when the last `X` index is greater than zero (`0279`–`02a7`). That strict comparison is recorded as observed, without normalizing away its single-leading-`X` edge case.

The resulting secondary pattern is assigned to the clone; its primary pattern uses the same duration with every `X` replaced by `/` (`02aa`–`02cb`). An empty or all-`/` secondary pattern therefore keeps the full appointment duration. Enamel's later [provider-time implementation](provider-time-patterns.md) uses first-to-last required-segment bounds, including a five-minute bound for a single `X`; it does not reproduce the observed single-`X` trailing-length edge case. [Further pattern analysis](provider-time-pattern-evidence.md) separates these display rules from vendor conflict and API-search behavior.

## Implemented Enamel contract

| Enamel field | Meaning |
|---|---|
| Appointment `provider` | Dentist assignment; corresponds to the `ProvNum` role |
| Appointment `secondary_provider` | Optional hygienist assignment; corresponds to the `ProvHyg` role |
| Appointment `is_hygiene` | Selects which assigned provider is the primary treating provider for actual-room working coverage and mirror selection |
| Appointment `is_mirrored` | Allows the same appointment to appear in matching secondary-provider rooms |
| Appointment `pattern`, `pattern_secondary` | Five-minute required-time strings for the treating and visiting roles respectively; empty defaults preserve full-visit reservations |
| Operatory `provider`, `secondary_provider`, `is_hygiene` | Default dentist/hygienist assignments and room role used by mirror predicates |

The terms dentist and hygienist above describe the assignment slots. `secondary_provider` remains the hygienist slot even when `is_hygiene` makes the dentist the secondary *treating* provider.

The implementation contract is:

- Persist one canonical appointment. Mirrored rows retain its ID and route actions to that record. Counts, attendance, confirmations, queues, history and procedure completion operate on unique canonical appointments.
- Derive targets from the observed default-operatory predicates above. Do not substitute dated or recurring working schedules as mirror target sources. Require an active Enamel source room and exclude inactive targets as explicit independent product rules; vendor hidden-room parity is not established.
- Keep the full canonical visit and show the visiting provider's display bounds and required intervals. Explicit `pattern_secondary` marks bound the mirror from its first to last required segment; empty/all-`/` patterns retain full display bounds, with all-`/` labeled as no provider time. Mirroring neither creates a second appointment nor reserves the target room. Hiding mirrors changes presentation only.
- Check both assigned providers' required-time segments across both assignment slots on other visits. Empty patterns retain full-interval provider occupancy. Patient and actual-room conflicts still cover the full visit, and the display-only room never enters reservation checks.
- Use the hygienist as the treating provider for a hygiene visit when one is assigned, otherwise the dentist. Required treating-provider segments need working coverage in the actual room; visiting-provider segments can use working coverage in another room. Matching windows can combine to provide coverage, while the actual room requires full-visit coverage when calendar rules apply. Provider blockouts apply to required segments; actual-room blockouts apply to the full visit. Dated and recurring calendar edits cannot invalidate retained future bookings.
- Preserve explicit procedure providers on completion. Secondary-provider assignment or mirroring alone must not redirect a procedure charge or complete treatment twice.
- Treat field edits as appointment edits subject to the existing snapshot precondition, validation and history transaction. The secondary provider must be a text value and the flags must be booleans; a nonempty second assignment must differ from the dentist and satisfy catalog validation. Mirroring requires a second provider. Old records receive the optional defaults `secondary_provider=""`, `is_hygiene=false`, `is_mirrored=false`, `pattern=""` and `pattern_secondary=""` in appointment edit snapshots and action responses without manufacturing an appointment-history change.

The initial implementation reserved both providers for full intervals; empty patterns retain that compatibility behavior. Enamel now searches using explicit required segments for both providers. The retained `ApptSearch.GetApiSlots` path closes whole appointment intervals and queries providers in either dentist or hygienist roles across rooms; see [scheduling-evidence.md](scheduling-evidence.md). Enamel's segmented search is an intentional independent policy and does not establish vendor API or desktop scheduling parity.

## Integrated workflows and explicit gaps

Provider conflict checks include primary-to-primary, primary-to-secondary, secondary-to-primary and secondary-to-secondary collisions. Availability searches use both providers and the same hygiene-role working coverage; saving rechecks the appointment's current resource availability. Actual provider/room working coverage and blockouts remain separate from mirror target selection.

Referenced provider names cannot be renamed while used in either appointment assignment, queue preferences or default operatory assignments. Patient visit history and immutable appointment-change projections include both assignments, flags and provider-time patterns. Provider filters in day/week schedules, the waiting room, scheduled ASAP visits, confirmation lists and patient visit history match either assigned provider. Mirror rows separately match their represented provider and target room. They are derived for display without entering global `state.appointments`, and their edit action opens the canonical visit.

Queue creation, editing, unscheduling, rebooking and recall booking carry the second assignment, both flags and both patterns. Queue availability results return the effective assignments and patterns used in the search, and booking submits them. Standalone availability carries its chosen mirror flag and returned patterns into the appointment form. The explicit **Use room assignments** action fills the dentist, hygienist and hygiene role from the selected room; it does not silently change existing appointments when a room is edited or swap the stored role patterns.

Session pinboard snapshots retain both providers, both flags and both patterns. Cards and stale-pin review show the pinned and latest values, including disabled flags and pattern interval summaries, before staff accepts a newer queue revision. Accepting that review updates session staging only; it does not book or edit an appointment.

Still outside this contract: procedure-derived patterns and time locks, configurable vendor appointment rules, automatic hygiene-procedure assignment, the vendor's exact schedule-versus-operatory-versus-patient assignment precedence, full provider color/time-bar parity, and untraced appointment-view/hidden-room behavior. The existing completed-visit rules remain Enamel's rules; the source product has additional same-day movement behavior that is not established as implemented here. No Windows, vendor API or Web Sched runtime comparison has been performed. See [provider-time scope](provider-time-patterns.md) for the implemented pattern rules and deliberate differences.

## Initial secondary-provider verification

The investigation verified retained assembly identity, decoded the three mirror-selection bodies and checked their branch destinations. The following checks verify the independent Enamel implementation:

| Check | Result and scope |
|---|---|
| Rust tests | **213 passed.** Includes conflicts across assignment slots, display-room nonreservation, hygiene working coverage and calendar protection, validation, queue/recall assignment round trips, legacy defaults, history and canonical completion. |
| Static checks | Strict Clippy passed; `node --check static/app.js` passed. |
| Frontend tests | **23 passed**, including **11 secondary-scheduling tests**. Covers mirror predicates, filters, canonical counts/actions, escaped display, role controls, creation/edit/search payloads and stale-pin assignment review. |
| Tauri bridge tests | **2 passed.** These verify the existing embedded request bridge, not a native interactive mirroring workflow. |
| Final desktop build | Debug build succeeded after the pinboard correction. `/tmp/enamel-secondary-desktop-build.log` records the generated `src-tauri/target/debug/bundle/macos/Enamel.app` at **49.51 MiB**. |

Chromium workflow verification used the isolated `.research/secondary-provider-browser.sqlite3` fixture:

- Room defaults populated the dentist/hygienist assignments and hygiene role. Creating one hygiene visit in **Hygiene One** with mirroring enabled produced one canonical appointment and two display rows in **Dental One** and **Dental Two**. The unfiltered appointment count remained one.
- Editing from a mirror changed canonical appointment **#27**. Filtering by the second provider retained the original visit; filtering by the dentist and **Dental Two** showed its mirror only. Hiding and showing mirrors left appointment data unchanged.
- An overlapping appointment for **Dr Other / Hyg Mirror / Overflow** was rejected with **409**, exercising second-provider occupancy in a different actual room. UI availability omitted the occupied **09:00–10:00** interval; selecting a slot retained both providers and both flags in the booking form.
- Completing the original visit posted exactly one **12,500-cent** charge to the attached procedure's explicit **Hyg Mirror** provider. Repeat completion returned **409**. Patient history filtered by **Hyg Mirror** returned one visit.
- At a **1280-pixel** viewport, document width was **1280 pixels**, with no horizontal overflow.

These browser checks ran before the final pinboard display correction. That correction was verified by the focused Node regression and included in the final desktop rebuild; browser verification of the corrected pinboard is not claimed. No native interactive workflow, Windows trial process, vendor API behavior or unimplemented time-pattern parity is established by these results.

## Provider-time follow-up

The subsequent pattern milestone passed 222 Rust tests, strict Clippy, JavaScript syntax, 35 Node tests (12 provider-time tests) and 2 Tauri bridge tests; all 12 scheduling tests passed again after the final bounded-search-end adjustment. These checks extend the original full-interval implementation with explicit segmented conflict/search/working coverage, duration validation and resize/reset, pattern propagation/history, seconds-aware summaries and mirror display bounds. An isolated Playwright browser workflow verified complementary provider segments, conflict rejection, canonical mirror editing, explicit resize and history, unscheduling, changed-pattern pin review, availability and rebooking without charges. The final Tauri debug bundle is **49.70 MiB**. Detailed evidence and unverified native/Windows behavior are recorded in [provider-time verification](provider-time-patterns.md#verification-and-remaining-scope). The earlier browser results and 49.51 MiB bundle above remain historical evidence for the initial assignment/mirroring milestone.

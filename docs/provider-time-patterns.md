# Provider-time patterns

Implementation date: 2026-10-13. Enamel now supports explicit five-minute provider-time patterns in appointments, queued visits, availability searches and recall booking. This is an independent scheduling policy. [Retained trial analysis](provider-time-pattern-evidence.md) documents the vendor paths and their differences; no Windows process or vendor API was executed to establish runtime parity.

The later [automatic draft timing and persisted-lock contract](automatic-timing.md) builds on these patterns. Verification recorded below belongs to the original explicit-pattern milestone; final acceptance of the later timing-mode changes is recorded separately.

## Stored contract and role mapping

| Field | Enamel meaning |
|---|---|
| `pattern` | Required time for the current treating provider: the assigned hygienist when `is_hygiene=true` and `secondary_provider` is nonempty, otherwise the dentist in `provider`. |
| `pattern_secondary` | Required time for the other, visiting provider. On a hygiene visit this is the dentist; otherwise it is the hygienist in `secondary_provider`. |
| `time_locked` | Boolean draft recalculation mode. Missing fields default to true; false enables the guarded procedure-timing workflow. It does not prevent authorized manual editing. |
| Missing field or `""` | Preserve the full-visit reservation for that assigned provider. This is an Enamel compatibility default, not a claim about vendor empty-pattern behavior. |
| `X` | The named provider is needed for this five-minute block. |
| `/` | That provider is not needed for this block. An explicit all-`/` string reserves no time for that provider. |

The strings follow treating roles, not fixed provider IDs or assignment slots. Changing the hygiene flag changes the interpretation of existing strings without swapping them. Removing a visiting provider requires clearing any nonempty `pattern_secondary`, including an all-`/` string.

Appointment `start` and `end` remain authoritative for duration. A nonempty pattern must contain exactly one ASCII `X` or `/` per five minutes of the visit. Duration must then be an exact positive multiple of five minutes, at most 24 hours, with no leftover seconds. Invalid types, whitespace, other characters and wrong lengths reject; the API neither trims patterns nor silently changes appointment duration. Both patterns can remain empty for older visits whose durations are not multiples of five minutes.

The appointment start need not fall on a five-minute boundary. For example, 09:00:30–09:10:30 accepts a two-character pattern, while 09:00–09:10:30 does not. Blocks are measured from the recorded start, using the appointment's wall-clock timestamps. The frontend displays nonzero seconds in block/range labels and avoids applying browser daylight-saving shifts to those calculations. Undated queue patterns use stored `duration_minutes`; once booked, appointment start/end control validation.

For a 09:00–09:30 non-hygiene visit, `pattern="XXX///"` and `pattern_secondary="///XXX"` require the dentist from 09:00–09:15 and the hygienist from 09:15–09:30. The patient and actual room remain reserved for all 30 minutes.

## Conflicts, working coverage and blockouts

The backend compares required segments for every shared provider across both appointment assignment slots. Any overlapping required segments reject, regardless of whether that provider is treating or visiting in the other appointment. Adjacent boundaries are allowed. Empty patterns keep full-interval occupancy; all-`/` patterns have no required provider segments. There is no configurable procedure-code rule that permits a required-time overlap.

Patient and actual-room conflicts still cover the entire canonical visit, even when neither provider is needed during part of it. A mirror target room is display-only and never becomes a second reservation. Creating additional display rows therefore cannot add provider occupancy or clinical charges.

Working coverage uses the union of matching active dated and recurring windows, including adjacent windows:

- Required treating-provider segments need working coverage for that provider in the actual appointment room.
- Required visiting-provider segments need that provider's working coverage; their working window can name another room.
- Whenever actual-room working coverage is required, it must cover the entire appointment. Working windows assigned to any provider in that room can supply room coverage, including time when the treating provider is not needed.
- Provider blockouts reject only when they overlap that provider's required segments. Actual-room blockouts reject overlap anywhere in the full visit.

Manual appointment creation retains the existing configured-calendar policy: active relevant calendars activate coverage requirements, while an unconfigured manual schedule remains possible. A treating provider with an explicit all-`/` pattern does not activate those requirements solely through that provider's calendar in another room. An active calendar for the actual room still does. Availability searches always require room working coverage. Calendar changes recheck retained future bookings and reject changes that remove required coverage or add a conflicting blockout.

Enamel availability uses both roles' pattern segments for the candidate and existing visits. This intentionally differs from the vendor's documented ordinary API slot search, which uses whole appointment intervals. It also differs from the retained vendor desktop conflict path's configurable appointment rules and display-dependent checks. See [pattern evidence](provider-time-pattern-evidence.md) and [slot-search evidence](scheduling-evidence.md).

## API and workflow propagation

| Operation | Pattern behavior |
|---|---|
| `POST /api/appointments` | Optional string fields default to empty; validation applies before reserving the visit. |
| `POST /api/appointments/{id}/edit` or `PUT /api/appointments/{id}` | Included fields replace the corresponding pattern; omitted fields retain it. The mandatory `expected_appointment` snapshot covers pattern changes. |
| `POST /api/appointment-queue` and `PUT /api/appointment-queue/{id}` | Both fields are part of queue details and history snapshots. Details are a complete submitted intent; omitted pattern fields default to empty. Duration/pattern mismatch rejects. |
| `GET /api/appointment-queue/{id}/slots` and `POST /api/appointment-queue/{id}/book` | Optional pattern overrides preserve queued values when absent; explicit `""` clears them. Search returns the effective patterns without changing stored intent. Booking checks the captured queue revision and current resource availability. |
| `GET /api/scheduling/slots` | Accepts both optional pattern strings with duration and assignments. Absent values mean full-visit occupancy. Each returned slot includes the effective patterns for booking. |
| `POST /api/recalls/{id}/schedule` | Accepts both pattern strings for the newly booked appointment; absent fields default to empty. |

Queue cancellation, unscheduling and rebooking retain the appointment's current patterns. A queue revision changes when its patterns are edited, invalidating older search/booking requests. Strict queue deserialization rejects explicit null/nonstring pattern overrides; appointment and recall validation also reject nonstring values. Search and booking use the same backend conflict engine, so an opening is not a reservation and must still be valid when saved.

The timing-mode extension carries `time_locked` through these transfers and history. Manual pattern overrides during queue search/booking lock the effective timing; explicitly keeping altered patterns unlocked rejects and requires the queue editor. Automatic appointment/queue edits use separate source-token guards, while unchanged saved timing and trusted queue transfers do not rederive procedures. See [automatic timing save and transfer rules](automatic-timing.md).

Appointment history exposes both fields and records changes in its immutable scheduling projection. Applying empty defaults to an older record does not manufacture a change event. State and action snapshots use those same defaults so they remain usable as edit preconditions. Existing role authorization, stale-write rejection, completed-appointment restrictions and transaction boundaries continue to apply. Pattern changes do not reassign procedure providers, complete treatment or post charges.

## Editor and display

The shared provider-time editor appears in appointment creation/rescheduling, queue creation/edit/manual booking/search, standalone availability and recall scheduling. It opens with existing values intact. **Customize five-minute blocks** explicitly starts from all-needed cells; each accessible button toggles needed/not-needed and exposes its time range and pressed state. Labels show the provider currently assigned to each treating role.

Manually changing duration does not silently rewrite a pattern and locks draft timing. A mismatch prevents submission until staff reviews it and either selects **Resize to visit length** or **Reset to full visit**. Manual bar edits also lock timing. Resize trims blocks from the right when shortening and appends not-needed `/` blocks when lengthening. Reset stores the empty compatibility value. Switching provider assignments or the hygiene flag refreshes the role labels without swapping the strings.

The [reviewed procedure timing](procedure-time-preview.md) extension adds an explicit preview/apply path for appointment and queue drafts. It combines saved procedure timing into the treating pattern and duration, rechecks a comparison token within the save transaction, and keeps the existing patient/room/provider rules. That initial extension passed the historical checks recorded in its own document. The subsequent [automatic timing mode](automatic-timing.md) calculates and applies to the open draft when staff unlock timing or change its selected procedures; it preserves secondary marks from the current draft while resizing from the right. Saved appointments are not resized when treatment or catalog timing changes elsewhere. Empty selections preserve timing, with a locked fallback when an originally-unlocked saved visit's draft timing has changed and can no longer be derived.

Schedule, queue, pinboard and appointment-history displays use interval summaries when a pattern is explicit. Undated plans show offsets in minutes. The summary identifies intervals where neither assigned provider is needed as **Assistant-only**; it does not assign or reserve an assistant. Pin snapshots and stale-pin review retain both patterns, and accepting a new pin revision changes session staging only. Availability results carry the effective strings into the selected-slot booking action or form.

Mirrored visits use `pattern_secondary` for the represented visiting provider. With required segments, the display bound runs from the first `X` to the end of the last `X`; the separate interval label retains internal gaps. A single `X` therefore produces a five-minute bound, including when it is the first cell. Empty or all-`/` patterns retain the full canonical display bound, with all-`/` explicitly labeled **No provider time**. The original full visit remains visible in the mirror row. This always-trim single-`X` behavior intentionally differs from the retained vendor method's strict `lastIndex > 0` edge case. It changes display only.

## Verification and remaining scope

The automated milestone passed **222 Rust tests** (`/tmp/enamel-provider-time-full-tests.log`), strict Clippy, JavaScript syntax checking, **35 Node tests** including **12 provider-time tests**, and **2 Tauri bridge tests**. Regressions cover cross-role segmented conflicts; patient/room exclusivity; legacy and all-`/` behavior; union working coverage and blockouts; calendar preservation; search/booking agreement; malformed duration, seconds, length, symbols and types; queue/recall round trips; stale pattern edits; immutable history/default handling; editor resize/reset; wall-clock and seconds labels; and canonical mirror display. Review fixes addressed partial-second duration validation, an all-`/` provider activating unrelated calendar constraints, and availability-search filtering. After the final bounded-search-end adjustment, all **12 scheduling tests** passed again (`/tmp/enamel-provider-time-final-scheduling.log`), followed by final strict Clippy.

Playwright browser verification used the isolated `.research/provider-time-browser.sqlite3` database:

- Baseline appointment **25** for patient **22** occupied 10:00–11:00 with **Dr Pattern / Hyg Pattern**, `pattern="XXXXXX//////"` and `pattern_secondary="//////XXXXXX"`. The UI created appointment **26** for patient **23** in another room at the same times with complementary `pattern="//////XXXXXX"` and `pattern_secondary="XXXXXX//////"`. It succeeded; an overlapping required-provider booking returned **409** after working calendars were aligned to isolate the provider conflict.
- The mirror retained canonical ID **26** and full-visit context while showing visiting-provider time **10:00–10:30**. Editing through that mirror to end at 11:30 was blocked until both patterns were explicitly resized. The saved 90-minute visit contained `pattern="//////XXXXXX//////"` and `pattern_secondary="XXXXXX////////////"`; history recorded the 12-to-18-symbol change.
- UI unscheduling cancelled **26** and created queue entry **28**, preserving the 90-minute duration and both patterns. After pinning it, a fixture edit changed the primary pattern to `///////XXXXX//////`. Stale-pin review showed the old **30–60-minute** interval and latest **35–60-minute** interval; accepting the revision updated the staged context.
- **Find times** retained both patterns and the 90-minute duration. **Book this time** created appointment **29** at 10:00–11:30, left **26** cancelled, marked queue **28** scheduled and removed the pin. The fixture had two active visits and **zero ledger entries**.
- Keyboard focus remained on the toggled block. At a **1280-pixel** viewport the document was **1280 pixels** wide, with no horizontal overflow. The editor screenshot at `/tmp/output/playwright/enamel-provider-time-editor.png` was visually inspected. Console output contained only the favicon 404 and intentional 409 probes.

The final Tauri debug build succeeded at `src-tauri/target/debug/bundle/macos/Enamel.app`, **49.70 MiB**, recorded in `/tmp/enamel-provider-time-build.log`. This verifies packaging of the final implementation. Native interactive workflow, physical pin dragging, and browser completion of a patterned appointment were not exercised in this milestone. The user's native database was untouched. Fixture cleanup was confirmed: sign-out returned true, fixture globals were cleared, the `enamel-patterns` browser closed successfully, and the owned runner session 57189 stopped with exit 130.

Remaining scope includes provider/code-specific timing, appointment/recall template precedence, vendor resize-permission and time-lock edge cases, automatic hygiene-procedure provider assignment, appointment-rule configuration, full vendor color/time-bar/view parity, exact scheduling-assignment precedence, and untraced calendar/blockout behavior. Explicit preview and scoped automatic draft recalculation have separate contracts and acceptance evidence. Interactive Windows, vendor API and Web Sched comparisons remain open. The independent contract above does not establish full vendor scheduling parity.

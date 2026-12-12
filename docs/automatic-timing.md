# Automatic draft timing and persisted time locks

Contract date: 2026-10-13. This milestone extends the explicit procedure timing preview with automatic recalculation inside an appointment or queued-visit draft. The subsequent [provider-specific timing contract](provider-timing.md) extends source selection and provider-change handling described here. Neither workflow runs a background scheduler or resizes saved visits when catalog, treatment or provider timing rules change.

## Evidence and independent boundaries

The retained Open Dental UI calls procedure-pattern calculation when the time lock is clicked and when selected procedures change. The calculation returns no replacement pattern while locked, so unlocking permits recalculation while locking preserves the current bars. Manual time-bar edits lock the time. The primary-pattern setter preserves secondary marks relative to the start, cropping or padding from the right. These observations are supported by method tokens, body hashes and branch offsets in [procedure-time-pattern-evidence.md](procedure-time-pattern-evidence.md) and [provider-time-pattern-evidence.md](provider-time-pattern-evidence.md).

The new Enamel mode follows those interaction principles. Its five-minute procedure templates, treatment-level timing snapshots, guarded saves, legacy empty-pattern reservations and missing-timing errors remain independent choices. Retained vendor code was inspected statically; no Windows UI or vendor API runtime comparison has been performed.

## Meaning of the mode

`time_locked` is a boolean recalculation mode, not an edit-permission lock or a promise that every saved mark was produced by a procedure template.

| State or action | Timing behavior |
|---|---|
| Missing field on existing records or API creation | Defaults to `true`, preserving saved/manual timing |
| New clinical appointment or queue draft | May explicitly start with `false` |
| Unlock with selected procedures | Calculate and apply their ordered timing to the open draft |
| Change ordered procedure selection while unlocked | Calculate and apply the new selection to the draft |
| Lock the draft | Keep current timing and stop automatic draft recalculation |
| Manually edit duration or primary/secondary bars | Lock the draft and discard its pending timing token |
| No procedures selected | Keep current valid draft timing; there is no guessed timing formula |
| Treatment timing or catalog changes outside the editor | Do not change saved appointments or queued visits |
| Change either assigned provider while unlocked in a clinical editor | Recalculate and apply timing using the selected procedures’ classifications and resolved provider rules |
| Change providers while locked, in a transfer, or as nonclinical scheduling staff | Keep current timing; transfer and nonclinical provider changes lock the retained timing |
| Change the appointment hygiene flag | Reinterpret existing treating/visiting role bars without selecting another procedure timing source |

Provider/code timing overrides are now implemented as append-only practice-owned rules. Each procedure’s saved `is_hygiene` classification selects the dentist or hygiene-provider lookup; the appointment hygiene flag does not choose templates or reassign the clinical procedure provider. Provider overrides take precedence over the saved procedure base timing, including manually edited base timing. See [source selection and versioning](provider-timing.md). In the retained vendor evidence, both the hygiene checkbox and provider-selection handlers recolor bars without directly recalculating them. Enamel’s automatic recalculation on provider changes is an explicit independent policy.

An unlocked draft with no selection is waiting for procedure timing. A new draft, or an explicit transition from locked to unlocked, may retain its valid starter/manual timing. An already-unlocked saved visit with no selected procedures must be locked before a save changes its duration or bars. Removing every selected procedure may retain the current timing without a calculation. This keeps empty selection distinct from selected procedures whose timing is missing: the latter must fail calculation instead of silently preserving an apparently calculated result.

If an editor for an already-unlocked saved visit reaches an empty selection after its draft timing changed, the UI retains that timing and locks it with an explanation. For example, deselecting one procedure may shorten the draft; subsequently deselecting the last procedure must not leave an unresolved automatic save. The same rule covers manually resizing an originally-unlocked empty visit and then trying to unlock it again before saving.

## Draft calculation and secondary bars

Calculation first resolves the effective timing for each selected procedure from its provider/code override or saved base timing, then uses the ordered preview combination: the longest leading slash run, concatenated bodies with outer slashes removed, and the longest trailing slash run from patterns containing provider marks. Internal gaps remain. Each character is five minutes. Invalid, missing or empty effective patterns fail; an explicitly empty provider override does not fall back to base timing. Results over 24 hours fail rather than truncate.

Application changes the draft primary pattern and duration. An appointment's end follows its start plus the derived duration. Explicit secondary marks stay anchored to the start, are cropped at the new end, or gain `/` cells on extension. A legacy empty secondary stays empty and retains Enamel's full-visit reservation meaning. There is no generated secondary procedure pattern.

The secondary baseline is the current draft, which can include a manual edit followed by explicit unlocking. The server validates supplied secondary bars and scheduling conflicts; it does not require them to be the resized version of the previously persisted bars. A valid source quote may accompany an explicitly supplied valid secondary pattern. This allows editing secondary time, then choosing automatic primary timing in the same form.

Requests completing after the selection, patient, assigned providers, timing draft, session or editor has changed must not apply to the replacement draft. While calculation is pending or has failed, the editor cannot save an unresolved automatic derivation. Locking to retain manual timing is an explicit alternative. No draft calculation reserves a slot or writes a record.

## Transactional save rules

Appointment creation/edit and queue creation/edit call the timing save guard inside their existing transaction. For an unlocked visit with selected procedures, a current source token is required when:

1. The visit is new or is changing from locked to unlocked.
2. Its primary pattern, secondary pattern or exact duration changes.
3. Its ordered selected procedure IDs change.
4. Either assigned provider changes.

Recall booking also validates a requested automatic appointment and otherwise defaults to locked timing. This uses attached procedure snapshots; it does not implement a recall-specific timing override.

An unchanged saved timing shape can be retained without a new quote. A move that shifts start and end equally therefore does not retime the visit, including when underlying treatment timing has subsequently changed. Duration comparison uses the exact time difference, including seconds, rather than a truncated minute count.

Every supplied token is checked, including one-off calculation applied while the visit remains locked. Its ordered procedure sources and derived primary pattern/duration are recomputed in the save transaction. Token comparison includes the saved base timing/catalog source, timing-edit revision and procedure hygiene classification, resolved provider identity, effective timing, and selected provider override version/revision. An inheritance/removal version participates even when its effective timing matches the saved base. Treatment timing or provider rules changed and later restored still invalidate the prior token. Publishing another catalog version does not change an existing treatment snapshot or classification; the calculation does not substitute the latest catalog template.

The token does not replace the current actor-visible appointment snapshot or queue revision guard. Ordinary patient, provider-segment, full-room, full-patient and schedule-conflict validation still runs before commit. Failure leaves timing, history and audit records unchanged. Timing does not complete treatment, alter fees or post ledger entries.

Only administrators and clinicians can enter automatic mode or submit a procedure timing token. Other scheduling staff can preserve an already-unlocked visit while changing scheduling details that do not require derivation, or choose locked manual timing. This is separate from the appointment's existing clinical and completion permissions.

## Queue transfers

Booking and unscheduling transfer saved scheduling intent. They preserve timing without requoting procedures and retain its lock state when provider assignments and bars remain unchanged. Queue booking can omit completed procedures from the new appointment while retaining the stored duration and patterns; completion is not an instruction to shorten a visit.

Slot search and booking may change provider assignments without changing timing. Changing either provider, or manually overriding primary or secondary bars, locks the effective transferred timing. A request explicitly retaining `time_locked=false` while changing that context is rejected; unlocking belongs in the queue editor, where calculation is available. Search returns the effective lock state for each actual result slot, including provider choices found by wildcard search. Display, booking and pin workflows use that per-slot state in preference to the shared queue assignment, and booking checks the same rules. Transfers and queue history carry the boolean alongside both patterns.

## Remaining parity gaps

Provider/code timing overrides are implemented in the separate versioned model documented in [provider timing](provider-timing.md); this is not the vendor’s general procedure-note model. Remaining work includes configured procedure increments, recall timing overrides, appointment-type timing, base-unit/quantity duration rules, permission-specific vendor resize behavior, and vendor overlap-driven automatic shortening. Enamel deliberately preserves current timing when no procedures are selected instead of applying the vendor's no-procedure default helper. Browser tests and independent API tests can verify the Enamel contract; they do not establish runtime parity with Open Dental.

## Historical verification — automatic timing milestone, October 13, 2026

These results describe the automatic-timing checkpoint before provider-specific overrides. They do not verify the later provider-change/source-selection behavior; its combined acceptance is recorded in [provider timing](provider-timing.md).

The full **237 Rust tests**, strict Clippy, JavaScript syntax, **59 Node tests** (24 procedure-timing), **2 Tauri bridge tests** and a **50.11 MiB Tauri debug bundle** passed. Logs are `/tmp/enamel-automatic-timing-{full-tests,clippy,node-tests,bridge,build}.log`. Meaningful regressions include stale source/revision rejection, exact-duration comparison, unchanged moves after source edits, clinical permission even for empty selections, locked/manual fallback, strict boolean types, queue/recall transfers, history defaults and asynchronous editor races. Independent review caught a malformed-body panic before object validation; it was fixed and routed tests now confirm all malformed shapes reject without poisoning the database mutex.

Playwright used only `.research/automatic-timing-browser.sqlite3`. New clinical appointment selection changed 20→45 minutes automatically; customizing visiting time locked it and unlocking applied timing again. Metadata edits retained the token. Saving created visit 17 with `time_locked=false`, both patterns and no token. Reopening performed no calculation. Removing one procedure reduced the draft to 20 minutes; removing the last kept that duration, switched to manual, displayed the explanation and saved. Locked selection changes retained the duration until explicit unlocking.

A fixture source edit caused a 409 on save, retained the 45-minute draft and left the saved visit and ledger unchanged. Recalculation produced 50 minutes, preserving the visiting provider's first 20 minutes and padding the rest with `/`; save succeeded. Unscheduling carried false/50 minutes into queue 18. Editing that queue did not recalculate on open; deselecting one procedure applied 25 minutes and saved revision 3. Pinning and manual booking at a changed start created visit 19 at 10:00–10:25 with false and both patterns preserved, queue 18 scheduled, original 17 cancelled, pin removed and ledger count zero. History returned both false→true and true→false changes. One test-script read occurred before the UI reload finished; an explicit completed reload confirmed the booking state above.

The visually inspected screenshot is `/tmp/output/playwright/enamel-automatic-timing.png`. At a 1280-pixel viewport the document was 1280 pixels wide; both timing review tables had equal client/scroll widths of 436 pixels. Console errors were only favicon 404 and the intentional stale-save 409. Physical pin dragging, interactive native use and Windows/vendor API comparisons were not performed.

Cleanup confirmed signed out, cleared timing state/fixture globals/pins, closed `enamel-automatic`, and stopped owned runner 69684 (earlier 50346 also stopped). The native user database was untouched. At this checkpoint, the full feature-set goal remained active.

# Provider-specific procedure timing

Implementation date: 2026-10-13. Enamel resolves provider/code timing during an appointment or queue draft calculation. Saved appointments and queued visits keep their timing until an authorized edit changes it. The static source-selection and appointment-type evidence is recorded in [provider-timing-evidence.md](provider-timing-evidence.md); this implementation is not a vendor API compatibility layer.

## Versioned rules

`provider_timing_versions` is an append-only sequence for each stable provider ID and canonical practice-owned procedure code. An administrator publishes through `POST /api/provider-timing`, supplying `provider_id`, `code`, `expected_version_id`, `time_pattern`, and a reason. The expected version guards concurrent edits; publication, attribution and audit commit together. Generic creation or editing of version records is blocked. Clinicians, billing staff and read-only staff can inspect the rules; reception cannot.

| Pattern value | Meaning |
|---|---|
| Nonempty `X`/`/` string | Use this provider's pattern for the code |
| Empty string | Explicitly unknown timing; calculation fails until reviewed or manual timing is chosen |
| `null` | Remove the override and inherit each selected procedure's saved base timing |
| Omitted field | Invalid publication request |

Patterns use fixed five-minute symbols, with the same 288-symbol maximum as procedure timing. No licensed code descriptions are supplied. New overrides require an active provider. Removing an existing override can clean up an inactive provider. No-op publication and an initial removal without an existing rule are rejected. Removal is a versioned tombstone; it does not erase history.

Unlike the vendor's first matching provider/code note, Enamel has one current timing rule per provider/code, separate from clinical notes. This removes ambiguous ordering between multiple note rows. The vendor's raw procedure-code and provider-note time units depend on configured increments; Enamel's five-minute units are an explicit independent contract.

## Source selection

`POST /api/procedures/time-preview` accepts `patient_id`, ordered `procedure_ids`, and optional `provider` / `secondary_provider` labels. The appointment's primary provider is used when supplied; otherwise the patient's primary-provider label supplies the timing lookup. The secondary provider supplies the hygiene lookup when present; otherwise the primary lookup is used for both.

Each selected procedure's boolean `is_hygiene` chooses the lookup: false selects the primary provider, true selects the hygiene provider. The appointment's own hygiene flag only changes treating/visiting reservation roles. The procedure's clinical provider is not a timing-lookup input and is never changed by this workflow. Provider labels resolve exactly after trimming to stable configured provider IDs. Unconfigured/freeform names have no override; no arbitrary provider is chosen.

An existing provider/code override wins over the procedure's saved base `time_pattern`, including a base manually edited for that patient. Without an override, or after removal, the saved base supplies timing. The Treatment editor labels this precedence. An explicitly empty override does not fall back silently. Staff can choose locked/manual appointment timing when they deliberately need a different visit shape.

Catalog versions now include `is_hygiene` and copy it into newly selected procedures and their catalog snapshot. Revising a catalog code does not reclassify existing treatment. A guarded planned/accepted procedure timing edit can change its base timing and hygiene classification together, recording both old/new classifications in timing history. Omission preserves classification; null and non-booleans reject. Generic classification edits are blocked. Changing a procedure's code detaches old timing/catalog provenance and resets classification to false; the guarded editor can classify the new code deliberately. Completed treatment remains immutable.

## Calculation and save guards

Each quote source records effective and base patterns, procedure ID/code/status, saved timing revision/catalog source, hygiene classification, resolved provider ID/name, and selected override version/revision. The combined primary pattern uses the established ordered combination algorithm. Secondary marks retain the existing start-anchored resize behavior; no second procedure-derived pattern is generated.

The token is recomputed inside the save transaction. A change to a resolved provider/source, rule edit, empty override, removal or edit-and-restore invalidates an earlier source token. A tombstone's version participates even when the effective pattern equals the saved base. The token binds resolved per-procedure sources, not raw assignment labels: changing an unused secondary provider or two unconfigured names may leave it equal. The frontend requotes either provider edit, and the server still requires current quote evidence when providers change in automatic mode. Independent appointment snapshots and queue revisions still apply.

In an unlocked clinical editor, changing either assigned provider recalculates the draft just as changing procedure selection does. A locked editor retains timing. This automatic response to provider edits is an intentional Enamel policy: the inspected vendor provider-selection handlers recolor the bars and do not directly call recalculation. Source changes outside an open editor never retime saved records in the background.

For unlocked visits with selected procedures, changing providers requires a fresh quote at save. Unchanged metadata and same-duration moves may retain saved timing even after rule revisions. Clinical permission remains necessary for calculation or entering automatic mode; other scheduling staff may retain unchanged intent or choose manual timing.

## Queue transfers

Search and booking transfer stored timing rather than calculate it. Changing a primary or secondary provider during a transfer therefore locks the effective timing, just like a manual bar change. Explicitly requesting automatic mode while changing that context rejects; the queue editor provides the recalculation path. Search returns an effective lock state for each actual slot, including provider choices discovered by a wildcard search. Booking and pin workflows must use that per-slot state. Ordinary provider, patient, room and working-hours checks still run.

## Remaining work

Appointment-type timing, automatic/required procedures, type-color behavior, configured time increments, recall timing overrides, automatic clinical provider reassignment and full assignment precedence remain separate requirements. Existing procedure classification uses its saved catalog snapshot rather than the vendor's live code configuration. An explicit bulk refresh workflow is not implemented. Windows UI and vendor API runtime comparisons remain open.

## Verification and stopping checkpoint — October 13, 2026

Final verification passed **244 Rust tests**, JavaScript syntax, **65 Node tests**, and **2 Tauri bridge tests**. Strict Clippy with warnings denied passed after the resolver refactor. The final Tauri debug app built successfully at `src-tauri/target/debug/bundle/macos/Enamel.app`, **50.36 MiB**. Final logs are `/tmp/enamel-provider-timing-final-{tests,node,bridge,build}.log`. Independent backend review found no blocking source-selection or authorization defects. Provider names and latest provider/code versions are indexed once per quote, avoiding repeated full-history scans for each selected procedure.

Coverage includes publication revision conflicts, strict nullable input, explicit unknown versus inheritance, inactive-provider cleanup, no-op rejection, audit rollback, role visibility and write restrictions, catalog classification snapshots, guarded classification edits, patient-provider fallback, dentist/hygienist selection, stale source tokens, edit-and-restore invalidation, unchanged saved timing and queue transfer locking. The final full suite and native build include the indexing refactor. Optional future regression cases are a provider rule supplying absent base timing and hygiene fallback with no secondary provider; these were not added as new work at the stopping checkpoint.

The isolated browser used `.research/provider-timing-browser.sqlite3` and fictional patient **17**:

- Manage published Dentist A / `DENFIX` rule **20**, Dentist B / `DENFIX` rule **21**, and Hygienist H / `HYGFIX` rule **22**. Catalog revision **18** supplied the read-only hygiene classification and saved timing snapshot when the Treatment UI created procedure **23**.
- Selecting dental procedure **19** and hygiene procedure **23** calculated **50 minutes** with Dentist A and Hygienist H. Switching the primary dentist to B recalculated **60 minutes** and displayed the changed resolved source. Toggling the appointment's hygiene role retained that duration and automatic mode.
- A fixture API edit published Dentist B revision **24** while the draft was open. Saving rejected with **409**, retained the draft, and left zero saved fixture appointments. Recalculation produced **65 minutes**; UI save created appointment **25** at **2030-02-25, 09:00–10:05**, with no persisted token and no ledger entries.
- The Manage UI published an explicitly empty hygiene override **26**. Opening the saved appointment preserved its 10:05 end; recalculation rejected with **422** and an explicit unknown-provider-timing message, preserving the draft. Publishing inheritance revision **27** restored the saved procedure base. The preview retained the removal version as provenance and calculated **45 minutes** only after explicit recalculation.
- UI save and unschedule created queue **28**. Booking with primary provider changed from B to A switched the transfer to locked/manual timing and retained **45 minutes**. It created appointment **29** at **2030-02-26, 10:00–10:45**, with both procedures retained, queue scheduled, the original visit cancelled and ledger count **zero**.

`/tmp/output/playwright/enamel-provider-timing.png` was visually inspected: it shows the 60-minute provider-source comparison, including base/effective patterns and rule versions. Both review tables had matching 436-pixel client and scroll widths. Console output contained only a favicon 404 and the intentional stale-save 409 and unknown-timing 422. Browser verification preceded the internal indexing refactor; unchanged behavior was covered by the final automated checks afterward. Packaging and bridge tests do not establish an interactive native workflow.

Cleanup confirmed signed-out state, cleared timing review/initial state, removed fixture globals and an empty pinboard. Browser `enamel-provider` was closed, owned runner **45552** stopped with exit **130**, and the earlier runner **37493** had already stopped. The native user database was untouched. Static evidence remains distinct from live Windows or vendor API comparison, which is still unverified.

The user requested a good stopping point. This bounded milestone is complete and documented; no next feature was started. Resume from the workflow priorities in [delivery-roadmap.md](delivery-roadmap.md), with the full product goal still unfinished.

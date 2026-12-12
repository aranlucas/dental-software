# Independent tooth positioning

Backend implementation in `src/tooth_positions.rs`. Chart controls, history and independent orthographic projection are implemented. This is schematic positioning, not physical measurement, orthodontic prediction, or a vendor-compatible API. Related vendor evidence: [tooth-movement-evidence.md](tooth-movement-evidence.md).

## Write contract

`POST /api/tooth-positions/change` accepts authenticated admin/clinician requests:

```json
{
  "patient_id": 1,
  "operation": "adjust",
  "teeth": [{"tooth": "4", "revision": 0}],
  "values": {"rotate": 20, "shift_m": 2},
  "reason": "Schematic position correction"
}
```

`operation` is `set`, `adjust`, or `reset`. A selection contains1–104unique canonical Universal identifiers, including primary and supernumerary IDs. Each revision must match that patient's latest stored revision for the tooth; use0 when no position has been stored. Unknown request/selection fields are rejected. A trimmed nonempty reason is required, maximum2000UTF-8bytes.

The six components are `shift_m`, `shift_o`, `shift_b`, `rotate`, `tip_m`, `tip_b`. Shift values are independent schematic model units, not calibrated millimetres. Angles are degrees. Shift bounds are±100; angle bounds±180. These are Enamel input limits, not vendor limits. Only finite values are accepted. Non-reset requests must supply at least one recognized component; unspecified components retain their previous value. `set` assigns supplied components; `adjust` adds them and checks the result. `reset` requires empty/omitted values and zeros all six components.

## History and integrity

The response contains an `items` array of appended `tooth_positions` records. Each has patient/tooth identity, incremented revision, prior `supersedes_id`, complete position, `coordinate_system: schematic-v1`, operation, reason, timestamp and authenticated actor. Client-supplied actor/provenance fields are not accepted. Each record's creation is audited by existing storage machinery. Even a reset or zero adjustment creates a revision; historical values are retained.

The batch is one database transaction. Any stale tooth, invalid input, out-of-range result or persistence failure rolls back all position records and audit entries from that operation. Generic collection creation/update cannot mutate these records. Position writes touch neither tooth findings nor procedures. State responses include full positioning history for admin/clinician/read-only; billing/reception receive an empty positioning collection. Read-only cannot invoke the mutation endpoint.

## Verification and remaining work

Regression tests cover atomic rollback including audit entries, stale selections, accumulated deltas, reset preserving a missing-tooth finding, retained history, canonical identifiers, duplicate/empty selections, bounds, unknown components, nonfinite values, authentication, role-specific reads/writes, authenticated actor capture and generic mutation blocking.

Browser verification covers batch set, relative tipping, stale-edit rejection, history, and selected reset preserving the other tooth. Remaining work includes full print review and clinical validation of the schematic projection. Supernumerary positioning must not imply a known baseline arch location. Hidden versus missing and freehand annotation remain separate unimplemented capabilities. Full goal remains active.


## Chart integration

The inspector exposes current values/revision and complete per-tooth position history. Clinical users can select any canonical tooth IDs in a batch dialog, set supplied values, adjust relative values, or reset. Empty components preserve existing values. A conflict leaves the editor intact; “Discard editor and reload positions” refreshes current state before reopening. Patient/session checks prevent applying a dialog to another context.

The independent local basis is mesial M, occlusal O, buccal B. The model applies R_y(rotation) × R_x(buccal tipping) × R_z(mesial tipping), then projects M/B for occlusal crowns and M/O for facial silhouettes. Translation uses2SVG units per schematic unit on occlusal drawings; facial local units use0.25before view scale. These are rendering conventions, not physical calibration or a claim of matching vendor geometry. Depth shifts are retained in history and shown numerically even when invisible in one projection. Teeth may flatten at edge-on angles or move beyond the fixed viewport at extreme values. Numbers and hit targets remain at baseline positions so keyboard selection remains stable; moved anatomy does not capture pointer events. Supernumerary pose records can be edited, but there is still no baseline arch position to render them.

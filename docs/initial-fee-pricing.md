# Reviewed fee selection when creating treatment

Add planned procedure offers manual entry or calculation from assigned billed schedules. Schedule mode asks for the pricing provider, clinic, fee date and optional medical mapping. It previews the price before creating any record. The review shows the patient, procedure, selected price and pricing context; saving creates planned treatment at that price. Discarding the draft creates nothing. The clinical provider remains independent of the pricing provider.

`POST /api/procedures/price-preview` accepts a procedure draft and pricing context. The server normalizes and validates the draft, resolves an optional current/active catalog version and runs the existing billed selector against an in-memory draft. Dental, medical, PPO and exclusion rules use the same selection code as fee refresh. The clinical response contains only the selected fee, missing flag, context and a SHA-256 review token; it does not disclose fee schedules, benefit rules or financial assignment history. The token binds the normalized draft and entire calculation, including catalog snapshot and financial context.

`POST /api/procedures` can include `pricing: {context, expected_token, request_id}`. The creation transaction recomputes the quote, compares the review token, rejects missing fees and writes the procedure, compact pricing source and restricted `initial_fee_prices` event. Explicit zero is valid. The event and its final audit share the transaction; an audit failure removes the procedure and pricing event. No ledger charge is posted. Manual creation remains available without a pricing block.

The client retains one request ID through retries. An identical request returns the already-created procedure without recalculating or overwriting later edits. Reusing that ID with different request content conflicts. The transaction serializes concurrent creation and replay checks. Generic updates cannot inject initial pricing or catalog provenance, and generic APIs cannot create/edit initial pricing events.

Admin/clinician can preview and create treatment. Pricing context exposes clinic names/IDs and resolved form defaults to clinicians, who already read the provider catalog. Preference history, reasons and actors remain restricted. Billing, reception and read-only roles cannot use the clinical creation endpoint. Admin/billing/read-only can read initial pricing evidence in Account; clinicians receive the resulting procedure fee but no embedded financial pricing provenance.

This is reviewed schedule-based creation with configurable form defaults described below. It does not claim vendor runtime equivalence.

## Verification

The full 192-test Rust suite passed, including no-write preview, changed draft/context rejection, explicit zero, missing fee, audit rollback, idempotent retry and routed clinician response projection. Strict Clippy, seven chart tests, JavaScript syntax and two native IPC tests passed. The debug desktop bundle was rebuilt.

An isolated admin browser fixture selected a catalog entry and schedule-based pricing, reviewed $75 with no procedure yet created, and saved one procedure with the expected catalog and effective fee version. An identical retry retained one procedure and one initial-pricing event. Account displayed the initial pricing history; the ledger stayed empty. The fixture session was logged out and its server stopped. Claude completed its read-only review with no blocking backend findings. Medical-before-dental-UCR replacement is intentional and corroborated by the retained DLL evidence. Its stale-review usability finding led to the quote-refresh action below.

## Refreshing a reviewed fee

Refresh quote keeps the entered procedure, catalog selection and pricing context, requests a new calculation and shows any amount change before another Save action. The original request ID is retained, so refreshing after an uncertain save cannot silently create a duplicate. Saving and refreshing are mutually disabled while either request is in flight. If the new quote has no matching fee, Save is hidden and the draft stays available for a later refresh. A changed/inactive catalog selection still requires explicitly selecting a valid version; refreshing never silently substitutes a different catalog mapping.

Quote-refresh browser verification: an attempted save after an assignment changed from $75 to $90 created nothing. Refresh displayed $90 and the explicit price-change notice while retaining the description, tooth and original request ID. Clearing the assignment produced a missing-fee state with Save absent and the draft intact. Restoring the assignment and refreshing allowed one $90 procedure to be saved with zero ledger entries. JavaScript syntax passed and the Tauri bundle was rebuilt. The isolated fixture session was logged out and its server stopped.


## Practice defaults and provider fallback

Manage lets administrators publish new-treatment defaults for manual/schedule pricing, medical mapping, provider selection, a practice fallback provider and clinic. Each change requires a reason and the expected current version; revisions are immutable, audited and committed atomically. Stale writes and identical revisions reject. Generic APIs cannot create or edit preference history. Admin, billing and read-only staff can read the history; clinicians receive only the six-field resolved context.

The optional patient-primary selection matches the patient's existing free-text primary-provider name against exactly one provider catalog name, after trimming. Unknown or duplicate names fall back to the configured practice provider, then the first catalog provider. Practice-default selection uses the same final fallback. The initial unconfigured behavior remains manual pricing and the first provider. This is name matching, not a migrated patient/provider foreign key.

Opening a new-treatment form resolves these defaults for the selected patient. Staff may override them before review. Publishing preferences does not change existing procedures, open quotes or ledger records. The clinical provider and fee-selection provider remain separate.

Verification: all 194 Rust tests passed, strict Clippy and JavaScript syntax passed, seven chart tests and both Tauri bridge tests passed, and the debug desktop bundle rebuilt. The expanded routed clinical regression also passed after adding assertions that clinicians cannot publish defaults or read private preference reasons/history through state or context.

An isolated browser fixture saved preferences through Manage, opened treatment with schedule mode, medical mapping, the patient-primary provider and configured clinic already selected, and verified manual fee entry was disabled. Selecting the catalog mapping produced a $50 review with no procedure created; saving produced one $50 planned procedure, one initial-pricing event and no ledger entry. Changing the patient primary name to an unknown value selected the configured fallback provider on the next form. The fixture used a separate database; the user's native database was untouched.

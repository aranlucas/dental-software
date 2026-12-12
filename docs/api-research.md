# Actual packaged API: static reconstruction

This pass analyzed **method instructions in the downloaded trial's API binaries**, beyond assembly names and field metadata. It recovered request parsing, authorization-header construction, dispatch branches, appointment endpoints, response conversion, and the Windows service HTTP adapter. It did **not** run Open Dental, send API requests to a vendor or practice, validate credentials, or bypass trial restrictions. This is static reverse engineering, not a tested compatible API.

## Exact artifacts and tools

Source chain: `TrialDownload-25-3-48.exe` → nested MSI → primary CAB, as documented in [research.md](research.md). Selected members were extracted with `cabextract`.

- `ODApi.dll`, 1,558,528 bytes, SHA-256 `3462585a9666a83f46e567cbb61fe18261799bbdc20148eaa632be9df7b3f13e`; assembly identity version `22.1.0.0`. Do not confuse this assembly version with the enclosing trial's version.
- `OpenDentalAPIService.exe`, 16,384 bytes, SHA-256 `16b9636fc09ee494bd5098274456c186d376e506201f5ccefb079f654240374a`; assembly version `25.3.48.0`.
- `OpenDentBusiness.WebApis.dll` was also extracted and inventoried, but its cloud/payment models are not used as evidence for the local API routes below.

REA 6.4.0 identity evidence: ODApi `ev_10be70dddc976c6fd8decca9e5136e4e5caf2d4ca36e66cdb26a3618ff7874d1`; service `ev_b94b0d76bfdaca72690c028deac00902250175988d5dd7fe71a7037fc5549d03`. ODApi member inspection hit the 64 MiB representation limit (`ev_1a515ed672111769b8facf856af61790431949ddb962dde52a8982bf2bd66f67`); service member inspection produced partial evidence (`ev_9a1c0dc816b06269d20e95d693571ac9362d4dd300aa5d1de9c421663ef09ef5`).

The bounded fallback uses `dnfile` metadata and `dncil` instruction decoding. Selected methods contain flattened switch control flow, renamed private methods, and encoded strings. The static string helper `ODApi.SecurityPerm.b`, token `0x06000699`, performs a per-byte XOR with an incrementing seed followed by byte swapping. Its instructions at IL0007–002a establish seed arithmetic; IL0036–0060 establish the character transformation. `.research/decode-api-strings.py` reimplements that small transformation on artifact bytes without loading target code. It decoded 1,352 selected callsite strings, retaining original UTF-16 bytes and decoder arguments.

All offsets below are **IL offsets measured after the method header**, scoped by the exact artifact hash and MethodDef token. `.research/evidence/api-method-hashes.json` records method RVAs, file offsets, CIL lengths, and SHA-256 values.

## Request and authorization contract

`ODApi.ApiMain.ConvertHttpListenerRequest`, token `0x06000025`, establishes these operations:

- IL00b7–00c1 reads the HTTP method, uppercases it, and stores `ApiRequest.HttpMethod`.
- IL00e0–011f reads the raw URL, removes `/OpenDentalFHIR`, discards the query suffix, and checks `/api/v1/` with a string-comparison argument. Later checks compare the first path segments to `api` and `v1`.
- IL0181–0185 stores the resource segment. IL065f–0684 distinguishes an ASCII-digit fourth segment as an ID; otherwise it is a non-CRUD method. IL078a–078d reads a fifth segment as the non-CRUD method. Length/error branches permit one to three segments after the version prefix.
- IL0608–0621 reads the `Authorization` header. A missing value reaches a `FormatException`; the string is trimmed, checked for the `ODFHIR ` prefix, and split after that prefix on `/`. IL047a–0489 stores the first component as `DeveloperKey` and the second as `CustomerKey`. Thus the observed nominal form is `Authorization: ODFHIR <developer-key>/<customer-key>`.
- IL048e–0499 opens a reader over the body; IL028e–0296 stores the entire text as `RequestPayload`. IL029b–02f7 copies query keys/values into `ListQueryParams`.
- IL035b–0361 initializes `Limit` to 1000 before a separate parameter-normalization helper. This is an internal default at this stage, not a claim that every endpoint returns 1000 items.

The parsed request is a transport model, not authentication by itself. `PassRequestToODApi` (`0x06000022`) calls the security helper (`0x06000020`) at IL38be; a false result reaches an Unauthorized result at IL0976–0994. The helper contains actual `WebRequest.Create` and `GetResponse` calls, a production security-permissions URL, and a debug localhost alternative. It sets GET and constructs the same authorization scheme (IL0137–0196), deserializes the response, and stores permission/customer/registration/timestamp cache fields. These prove remote permission-check code and cached authorization machinery exist; no request was sent and the full permission matrix, cache validity behavior, or server-side contract has not been verified.

`GetPermissionToCheck` (`0x06000023`) is present and used by that helper. Its complete per-resource authorization mapping remains a follow-up rather than an inferred permission policy for Enamel.

## Dispatcher and actual appointment endpoints

`PassRequestToODApi` includes a resource comparison for `appointments` at IL2f8e–2f9c and a call to `ODApi.Appointments.Process` at IL1310. It similarly compares `patients` at IL28f3–2906 and branches directly to the patient handler at IL387e. It has resource checks and handler calls for claims, claim procedures, payments, insurance, recalls, treatment plans, documents, and many other domains. Presence does not establish every verb or usable trial access.

The appointment handler (`0x06000054`) was reconstructed with a bounded interpreter for its extracted branch, constant, local, and string-comparison instructions. The interpreter stops at endpoint calls; it never invokes methods, accesses a database, or executes the assembly. Forty synthetic verb/action combinations were traced, with complete IL paths retained in `.research/evidence/appointment-dispatch-traces.json`.

Observed accepted dispatch combinations, all under `/api/v1/appointments`:

- GET with no action → `GetOneOrMany`, token `0x06000055`, call IL0568.
- GET `/SlotsWebSched` → token `0x0600005f`, call IL0683.
- GET `/Slots` → token `0x06000060`, call IL019f.
- GET `/ASAP` → token `0x06000061`, call IL0191.
- GET `/WebSched` → token `0x06000062`, call IL035f.
- POST with no action → token `0x0600005c`, call IL0260.
- POST `/WebSched` → token `0x06000067`, call IL0691.
- POST `/SchedulePlanned` → token `0x06000065`, call IL0198.
- POST `/Planned` → token `0x06000066`, call IL01ad.
- PUT with no action → token `0x0600005b`, call IL01a6.
- PUT `/{id}/Confirm` → token `0x0600005d`, call IL04ce.
- PUT `/{id}/Note` → token `0x0600005e`, call IL01b4.
- PUT `/{id}/Break` → token `0x06000063`, call IL068a.

The parsed ID/action are separate handler inputs; the dispatcher alone does not enforce ID presence. Every DELETE case in this bounded matrix and invalid verb/action pair reached invalid-method result construction at IL0697 onward. This says nothing about a different future build.

The [official appointment API page](https://opendental.com/site/apiappointments.html), consulted **after** binary extraction, corroborates those endpoint groupings and the ID-bearing update URLs. It also demonstrates string-valued booleans and formatted datetime fields. Documentation is corroboration, not the basis for the call-target reconstruction.

Patient routes and response conversion are investigated separately in [patient-api-evidence.md](patient-api-evidence.md).

## A concrete write endpoint: appointment confirmation

The actual PUT Confirm target, `ODApi.Appointments.y` (`0x0600005d`), contains more than a route name:

- Its request model `ODApi.AppointmentConfirm` (`0x02000139`) declares `confirmVal` as string (`0x040002fa`, signature `060e`) and `defNum` as int64 (`0x040002fb`, `060a`). IL09c9–09d4 passes the payload to JSON deserialization and stores the result; the exception path constructs an invalid-JSON result.
- IL0b28–0b2d reads/checks ID; an empty-ID error is present. IL048d–0499 converts the ID and calls `OpenDentBusiness.Appointments.GetOneApt`; the missing-record branch constructs NotFound at IL07c4.
- It reads both request fields and includes exclusive-input validation paths: one must be supplied, both cannot be supplied. Explicit definition lookup uses `Defs.GetDef` (IL0bbd); the invalid-definition result specifies the confirmation definition category.
- IL036d calls `OpenDentBusiness.Appointments.Update`; IL03bd calls `SecurityLogs.MakeLogEntry`. The audit text includes `ApiRequest.DeveloperName` and appointment identifiers. Other branches modify arrival, seating, and dismissal timestamps.

These instruction-backed validations and side-effect calls were inspected statically. The complete mapping of every confirmation choice to preferences/timestamps, persistence transaction guarantees, and successful write behavior were not executed and are not claimed complete.

## Response shape and HTTP adapter

`ConvertToAppointment` (`0x06000056`) assigns concrete output fields, rather than exposing the database row unchanged. At IL013f/014b it writes appointment/patient IDs; IL0162 writes status text; IL0188–018d resolves confirmation display text; IL0199–019e converts a boolean to a string; IL01cf–01d4 resolves provider abbreviation; IL01ed–01f2 formats appointment time. IL02de–033f composes RGB text for `colorOverride`. It also emits clinic, insurance-plan IDs, arrival/seating/dismissal strings, priority, and planned order. `ConvertToAppointmentWithServerDT` (`0x06000058`) adds `serverDateTime` at IL00b6. Raw declaration details are in `.research/evidence/api-contract-declarations.json`.

`ApiReturnResult.GetHttpStatusCode` (`0x06000041`) maps its seven internal enum values to 400, 201, 404, 501, 200, 401, and 410, respectively. This is observed switch behavior, not an assumption based on enum names.

In **OpenDentalAPIService.exe**, `ApiManagerThread.BeginListenerApiThread` (`0x0600000a`) creates `HttpListener`, adds `http://*:30223/` (IL006a–006f), and starts it. This is a binding instruction, not evidence that a port was opened in this investigation. `HttpListenerApiCallback` (`0x06000006`) calls request conversion (IL007d), dispatch (IL00f4), and response status mapping (IL0152). IL015e–019b encodes `ResourceSerialized` as UTF-8, sets length and `application/json`, writes bytes, and closes the stream. This adapter does not establish a deployed TLS configuration. The [official API modes page](https://opendental.com/site/apilocal.html) provides separate operational context; no host was probed.

## Reproduction and limits

Analysis scripts: `.research/inspect-api-cil.py`, `.research/decode-api-strings.py`, `.research/trace-api-dispatch.py`. Raw/decoded selected CIL and traces are retained under `.research/evidence/`. Surrogate-containing encoded strings initially generated decoder warnings; original UTF-16 bytes were retained and transformed directly, avoiding lossy string decoding. These fallback outputs are explicitly separate from REA Evidence records.

The Enamel API remains independently designed; these discoveries do not make it Open Dental compatible. Next work is per-endpoint validation/state-transition tracing, complete permission and pagination behavior, and authorized Windows runtime comparisons using fictional data. The public trial's stated API restriction remains in force; this work has not changed or bypassed it.

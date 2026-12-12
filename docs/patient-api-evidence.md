# Patient API: binary-derived dispatch and response mapping

Inspected the actual `ODApi.dll` extracted from the Open Dental 25.3.48.0 trial package. The exact artifact hash is in `.research/evidence/ODApi.dll-cil.json` and [API research](api-research.md). This is static analysis of method bodies, not source-repository inspection and not a live API conformance test.

## Patient dispatch

`ODApi.Patients.Process`, MethodDef `0x06000427`, RVA `0x000bb940`, compares `ApiRequest.HttpMethod` and `ApiRequest.NonCrudMethod`. String operands were recovered by reproducing the assembly's string transform, without loading or executing the assembly. A bounded interpreter followed only this method's extracted CIL, including its integer-based control-flow dispatch, for twelve synthetic verb/suffix combinations.

| Verb | NonCrudMethod | Selected handler | Call location |
|---|---|---|---|
| GET | empty | `ODApi.Patients.o`, `0x0600042a` | `IL_0255` |
| GET | Simple | `ODApi.Patients.n`, `0x0600042d` | `IL_01ad` |
| POST | empty | `ODApi.Patients.e`, `0x0600042e` | `IL_0247` |
| PUT | empty | `ODApi.Patients.v`, `0x0600042f` | `IL_024e` |
| DELETE | empty, Simple, Unknown | invalid-method result | `IL_0316` path |
| GET | Unknown | invalid-method result | `IL_0316` path |
| POST / PUT | Simple or Unknown | invalid-method result | `IL_0316` path |

The resource path and authentication are handled upstream, not by this method. The private method names are obfuscated; tokens and call offsets distinguish the overloads. The GET handler calls `Patients.f` (`0x0600042b`) and `Patients.w` (`0x0600042c`); their selection predicate is not yet reconstructed here.

Reproduction: `.research/venv/bin/python .research/trace-patient-dispatch.py`. Full input identity and instruction-visit traces: `.research/evidence/patient-dispatch-traces.json`. The interpreter is intentionally limited to this method's observed opcode subset and fails on an unsupported instruction or step limit. It is an independent static model, not a .NET runtime.

## Patient response conversion

`ODApi.Patients.ConvertToPatient`, MethodDef `0x06000428`, RVA `0x000bbccc`, contains directly traceable load/store pairs from the business object to API response fields. Examples:

- `PatNum`: source load at `IL_0129`, response store at `IL_012e`.
- `LName` and `FName`: stores at `IL_013a` and `IL_0146`.
- `Birthdate`: calls `DateTime.ToString` with format argument 3 at `IL_01b0`, stores at `IL_01b5`.
- `Guarantor`: source load at `IL_0228`, store at `IL_022d`.
- `Email` and `EstBalance`: stores at `IL_0239` and `IL_0245`.
- `PatStatus`, `Gender`, `Position`, and contact-method enums call `ToString` before response assignment.
- Provider abbreviations are resolved with `OpenDentBusiness.Providers.GetAbbr`; billing label is resolved with `Defs.GetName`, category constant 4.
- `Premed` calls `ODApi.ApiInOut.BoolToString` at `IL_0312` before assignment.
- `DateTStamp` formatting comes from argument 2, distinct from the date-only format argument.

The method constructs either an API Patient or PatientWithServerDT object according to a nullable argument. These instructions establish conversion behavior; actual JSON wire serialization, null handling, formatting arguments supplied by callers, and server-date population require separate tracing.

## Create-handler call evidence

The POST handler `0x0600042e` calls `OpenDentBusiness.Patients.GetHasDuplicateForNameBirthdayEmailAndPhone` at `IL_1cdd`, `Patients.Insert` at `IL_2216`, and `Patients.Update` at `IL_278b`. This is evidence that the handler references duplicate detection and persistence, not proof of the complete predicates, transaction boundaries or error semantics. Those callee rules remain unresolved.

## Implications for the Rust backend

The implemented Rust backend currently exposes its own validated API. It is not a drop-in Open Dental API clone: the initial patient model uses a display name and does not yet reproduce the full patient DTO, search behavior, duplicate matching or all family rules. The evidence above identifies concrete expansion requirements and a version-pinned comparison target. Current public API documentation contains features added after trial version 25.3.48.0, so public examples alone cannot establish this binary's contract.

## Later business-helper resolution

The duplicate-detection callee has now been recovered as C# and cross-checked with eight bounded IL methods, including family expansion and phone predicates. See [patient-matching-evidence.md](patient-matching-evidence.md). This resolves that helper's static behavior; complete POST error/override semantics and live API behavior remain unverified.

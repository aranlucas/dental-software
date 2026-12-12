# Patient duplicate matching evidence

Analyzed actual trial OpenDentBusiness.dll, SHA256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. ILSpy11.1.0.9782 recovered the complete Patients class (5,334 lines) under ignored `.research/decompiled/Patients.cs`; its output hash is in the existing ILSpy manifest. No Windows/vendor execution was performed.

Reproduce bounded IL: `.research/venv/bin/python .research/inspect-patient-matching.py OpenDentBusiness.dll`. Eight methods including four generated predicates are retained in `.research/evidence/OpenDentBusiness.dll-patient-matching-cil.json` and `.txt`. Tokens below belong only to this assembly.

## Static rules

- `GetHasDuplicateForNameBirthdayEmailAndPhone`, single-phone overload0x06003a84, wraps the phone in a list and delegates atIL0015 to list overload0x06003a85.
- The list overload calls name/birthday matching0x06003a81 atIL0054 with exact-name mode, then returns false if there are no candidates. It expands candidate families via0x06003a44 at0079.
- `GetListPatNumsByNameAndBirthday` normalizes curly apostrophes to plain apostrophes and constructs exact last-name/first-name conditions; an optional mode permits preferred name. Birthdate filtering is enabled by default; status values3/4 are excluded, and clinic filtering is conditional on a nonnegative clinic number. Database collation still controls case/accent comparison, so these are not portable string equality semantics.
- `GetAllFamilyPatNums` joins through the candidate patients' guarantor identifiers and excludes status4. It is family expansion, not evidence of identity equality between all returned patients.
- A nonempty email is checked against any expanded-family patient's email. The count call atIL00cb precedes the successful return.
- Otherwise phones are gathered from home/work/wireless columns plus additional phonenumber rows. Stored nonempty strings are retained by predicate0x060af9d; input phones are filtered only for non-null by0x060af9e and passed to StripNonDigits by0x060af9f.
- Predicate0x060afd3 checks whether either digit string contains the other: Contains calls atIL0007/0015. Main overload calls Any at0211 and returns true on a match. The StripNonDigits implementation and actual database/input edge cases were not executed. In particular, this pass does not establish strict full-phone equality or minimum-length guarantees.

The ODApi patient-create handler's earlier IL trace calls this business helper, but the entire API error/override path remains untraced. This is therefore business-helper evidence, not a complete API contract.

## Independent implementation requirements

Use a candidate-review workflow, preserving original records and showing why each candidate was suggested. Names, dates, email and phone contribute evidence; shared family contacts alone must not establish identity. Do not silently merge or suppress a patient record.

For the independent endpoint/UI, define normalization explicitly and reject empty/short phone comparison keys. Separate direct matches from family-contact evidence; return only role-authorized demographic fields. Include self-exclusion during edits, stable pagination, archived/inactive policy and no mutation during search. Keep manual duplicate override separate from an audited merge workflow.

Acceptance must include siblings with shared contacts, twins with equal birthdates, blank phones and punctuation-only phones, country prefixes/extensions, preferred names, apostrophes, Unicode names, old contacts, conflicting birthdates, and independent people with the same name. Automatic destructive merge is not implemented or authorized by this evidence. The independent candidate-review endpoint and UI are now implemented; this is not a vendor compatibility claim.


## Implemented Enamel review rules

`POST /api/patients/matches` accepts bounded named demographic fields, optional positive `exclude_id`, and an offset. It returns 20 candidates per page, total and next offset. Request bodies keep demographics out of URLs. Existing authenticated patient-write roles can search; read-only users cannot invoke this POST. Search does not change records or audit history. Responses whitelist ID, name, DOB, status, reasons and contact-only classification; no clinical notes or alerts are returned.

Name keys collapse whitespace, lowercase Unicode and normalize curly apostrophes, without removing accents or interpreting name order. Full names and first/preferred-name plus surname are compared exactly. DOB alone never produces candidates. Matching email or full phone may produce a contact-only candidate; family records are not expanded or assumed identical. All patient statuses remain eligible and visible. Exact name plus DOB sorts first, other names second, contacts third, then numeric ID; pagination is deterministic for unchanged records.

Phones compare 10–15 ASCII digits after removing common presentation punctuation, with an 11-digit leading North American 1 normalized. Extensions, letters, short/local numbers and arbitrary suffix matching are deliberately unsupported. This can miss legitimate duplicate candidates; it cannot certify uniqueness. Conflicting nonempty DOB is an explicit reason, not a silent exclusion. Shared DOB does not turn a contact-only suggestion into a name match.

Create/edit dialogs run debounced searches and discard responses for older input or closed/replaced dialogs. Pagination is available; edits exclude their current record. Staff can save a separate patient without merging or suppressing candidates. An audited merge workflow is still outstanding.

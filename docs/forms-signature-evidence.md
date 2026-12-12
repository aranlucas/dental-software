# Forms and signatures: bounded binary evidence

Static local inspection, 2026-10-12, of the retained public trial under the existing REA scope. OpenDentBusiness.dll25.3.48.0 SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`; OpenDental.exe SHA-256 `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007`. Paths are `.research/extracted/assemblies/`. dnfile/dncil decoded local instructions; no target execution, signature forgery, vendor API request or external message occurred.

## Evidence map

`.research/evidence/forms-index.json`, `forms-ui-index.json`, `forms-field-enum.json` and `forms-clear-callers.json` retain declarations and targeted call sites. Actual CIL is in `OpenDentBusiness.dll-forms-cil.json`, `OpenDentBusiness.dll-forms-binding-cil.json`, `OpenDental.exe-forms-ui-cil.json`, `OpenDental.exe-forms-edit-cil.json`, plus text counterparts. `forms-method-hashes.json` records RVA/file offsets/header and code lengths. Offsets below exclude headers; hashes cover CIL bytes only. Ten bounded methods were decoded, with a targeted call-site scan limited to FormSheetFillEdit.

| Artifact | Token | Method | CIL SHA-256 |
|---|---|---|---|
| Business | `0x6001d59` | CreateSheet | `c05ff65d0816c1e21c1ee15c2e41b52a121985ce65d83bcfe213a203180526b1` |
| Business | `0x6003803` | CreateSheetFromSheetDef | `2f46ae6f31e055672289358b853eb0fc88082745dd22e57e91014205c7234449` |
| Business | `0x6003808` | GetSignatureKey | `1144852e807883f2f2d6d61f7094af9e1bee220fdadf3bc824cf8ba1eb9735e2` |
| Business | `0x600381b` | <CreateSheetFromSheetDef>g__CreateFieldList|25_1 | `fc158bb3c8712787fadfd3dbd7a50db98eff4062208c148492b5cf7017605e3a` |
| Business | `0x6006d80` | GetSignatureKeySheets | `7c7492cea709958c3946ea39ebc41355558264df19a01f710307f3eef351832c` |
| Business | `0x600ad9a` | <GetSignatureKey>b__30_0 | `acf5b2606aef2b53c0af07f0e2ca793ec673832c269c3509185e3c657c26029d` |
| UI | `0x6003c33` | ClearSigs | `e1f02cf483536c755ff4d7455d1246da979ebf9c7737dcbab90c43884bb9c5d6` |
| UI | `0x6003c44` | TryToSaveData | `4b598bc9937f530347c716928e444500e95f1f8338f9e55993f780532024d2f5` |
| UI | `0x6003c50` | signatureBoxWrapper_ClearDateAndUserSigned | `4ea31defadfee78c8ffd2ca1b55ad5ffeccc4f60edbf068bdfe9cb96bc28365c` |
| UI | `0x6003c29` | TextBox_PreviewKeyDown | `3a94a2217d4fe5ff52e7d652f9347cf11cc99f18874136143c4b8c249d8535f5` |

## Templates and generated instances

Declarations distinguish SheetDef (`0x02000828`) and SheetFieldDef (`0x02000829`) from Sheet (`0x02000868`) and SheetField (`0x02000865`). SheetDef has RevID (`0x04002e82`), while Sheet separately has RevID (`0x040031b0`), SheetDefNum (`31ab`), patient ID (`319e`) and SheetFields (`31b3`). SheetField stores FieldValue (`3175`), SigKey (`3186`), DateTimeSig (`3187`), template-field reference (`318b`), signature options (`318c`/`318d`) and UserSigned (`318e`). Declaration names alone do not establish how all these fields are used.

Actual construction in `Sheets.CreateSheetFromSheetDef` (`0x06003803`) creates a Sheet, assigns its own timestamp/patient, copies presentation properties and description, calls a field-construction helper (`00b1`), then copies definition ID (`00ce`), mobile-layout flag (`00da`) and revision (`00e6`). The helper `0x0600381b` creates separate SheetField objects, copying field name/type/value (`00be`–`00e4`), positions/dimensions, required state (`01b5`), original field-definition ID (`01ee`) and signature permissions (`0273`, `0286`).

This proves generated form instances receive field/property snapshots and a revision value. It does not prove that vendor templates are immutable versions, or that every later operation preserves the initial snapshot. `SheetUtil.CreateSheet` (`0x06001d59`) is a wrapper around this creation routine (`0004`).

## Signature content binding

`Sheets.GetSignatureKey` (`0x06003808`) makes a separate list of the form's fields. It checks all field IDs using predicate `0x0600ad9a`, which returns SheetFieldNum>0 (`0001`–`0008`). Only when all IDs are positive does it sort with SheetFields.SortPrimaryKey (`0067`–`0073`); it then calls `UI.SigBox.GetSignatureKeySheets` (`007b`). The comparer itself was not decoded.

`GetSignatureKeySheets` (`0x06006d80`) loops over the provided fields, skips empty values (`0013`–`0027`), excludes types9 and16 (`0030`–`004f`), and appends remaining FieldValue strings to a StringBuilder (`0051`–`005e`). Metadata constants identify9 as SigBox and16 as SigBoxPractice. It returns the concatenated string (`0078`–`0084`). This helper does not itself serialize field identifiers, labels, positions, patient identity or delimiters, and does not itself hash the resulting text. The cryptographic/control implementation called later was not decoded; no security conclusion about the complete mechanism follows from this helper alone.

Consequently our independent content digest should use structured, deterministic serialization rather than reproduce this helper. Its documented coverage must specify the template snapshot, answers, form/patient identifiers and signer/capture metadata that it actually binds. A digest by itself proves neither who drew a mark nor resistance to a database administrator rewriting both data and digest.

## Observed edit invalidation and save behavior

`FormSheetFillEdit.TextBox_PreviewKeyDown` (`0x06003c29`) checks the tagged SheetField.IsLocked (`0014`–`001f`) and calls ClearSigs when unlocked (`0023`), before later key-specific navigation branches. This is a concrete input-event invalidation path, not a claim that only changes producing different text invalidate signatures.

`ClearSigs` (`0x06003c33`) iterates signature controls, calls ClearSignature(false) (`0012`–`0013`), disposes signature text displays (`0041`) and clears their list (`0064`). Targeted caller inventory also found calls from add-field and drawing/mouse handlers; their entire conditions were not reconstructed.

The clear callback `signatureBoxWrapper_ClearDateAndUserSigned` (`0x06003c50`) sets signature FieldValue to empty (`005b`–`0060`), DateTimeSig to DateTime.MinValue (`006b`–`0070`) and UserSigned to zero (`007b`–`007d`). Thus clearing removes associated signature timestamp and user metadata, rather than just erasing visible strokes.

`TryToSaveData` (`0x06003c44`) fills fields from controls (`0104`), synchronizes fields (`01fd`), detects changed signature controls (`02a8`), recomputes the sheet signature key (`02f5`) and passes it to GetSignature (`0300`). It first resets signature time (`0308`–`030d`), encodes a signature payload into FieldValue (`0329`–`035b`), checks control validity (`0362`) and sets a current timestamp on the valid branch (`036f`–`0374`). It obtains signing-user information (`037b`) and later persists fields through Sync (`0516`/`0561`). Exact pad payload format, cryptography, typed-signature identity, and every user-selection branch remain untraced.

## Official public manual comparison

The signature-box manual says signatures are associated with generated form data, excluding image contents; changes invalidate or clear them and remove timestamps. It supports multiple boxes and configurable required/provider-restricted behavior. [Sheet Signature Box](https://www.opendental.com/manual/sheetssignature.html)

The Fill Sheet manual describes permission-controlled unlocking followed by signature clearing on edits, re-signing, freehand drawing and soft-deleted sheets retained for audit viewing. [Fill Sheet](https://www.opendental.com/manual/sheetsfillout.html)

Patient Forms describes pre-filling a new dated, unsigned copy rather than overwriting the original. Prefill depends on template/version and field categories; database values and prior miscellaneous answers have different rules. [Patient Forms](https://www.opendental.com/manual/patientform.html)

## Independent implementation and gaps

Our intended contract uses immutable template versions, draft patient forms and immutable finalized attestations. Pen strokes represent a captured mark. The authenticated staff account records who captured the form, while the declared patient/guardian signer is separate data. A SHA-256 content digest detects a mismatch against the recorded content according to its exact documented coverage; it is not verified signer identity, a certificate signature, trusted timestamp, or an external witness.

Changing a finalized form should produce a new version or separately recorded correction rather than silently preserving a signature over altered answers. Template edits must not rewrite existing patient-form content. Enforce revision checks, required responses, bounded stroke coordinates/size and read permissions at the backend. No legal validity, consent sufficiency, identity verification, regulatory compliance or clinical interpretation is established here.

Not implemented or proven equivalent: vendor graphical sheet designer, arbitrary coordinates/layout printing, field-grid integrations, provider signature stamps, multiple signature boxes, Topaz pads, kiosk/eClipboard/Web Forms transport, database import/prefill, mobile language variants, or the full signature control's cryptography.

## Independent implementation review

Read-only review of `src/forms.rs` found no blocking defect in template-version selection, snapshot preservation, finalized immutability or checksum coverage. The canonical payload binds form/patient/template IDs, patient and template snapshots, answers, the captured signature object, server timestamp and authenticated capture actor. Finalization constructs actor/time on the server and ignores client attempts to replace them. Export recomputes the checksum and rejects mismatch. The stored record is finalized only after required-answer and signature validation in the transaction.

Required checkbox fields mean affirmative acknowledgements; they do not model a required yes/no medical answer. Use a select field for that distinction. Drawn marks require bounded finite normalized points and some movement; typed attestations are separately identified and must contain no strokes. Neither proves declared signer identity.

`cargo test forms -- --nocapture` passed five tests covering version snapshot isolation, typed/guardian/drawn input validation, required answers, stale revisions/final immutability, checksum tampering, protected collections, clinical permissions and server-controlled staff capture. Native export/UI behavior remains the parent integration test scope.

# Periodontal data and computation: bounded binary evidence

This report records software behavior observed statically in the downloaded trial. It provides no diagnosis, clinical threshold, or treatment recommendation. The target was not executed; no patient data or vendor services were accessed. Behavior is independently described for our implementation, without copying target implementation source. See [provenance](research.md).

| Artifact | SHA-256 |
|---|---|
| OpenDentBusiness.dll | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |
| OpenDental.exe | `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007` |

Local evidence under `.research/evidence/`: `clinical-declarations.json`, `clinical-enums.json`, `clinical-method-index.json`, `OpenDentBusiness.dll-clinical-cil.json`, `OpenDentBusiness.dll-clinical-deps-cil.json`, `OpenDental.exe-clinical-ui-cil.json`, and `clinical-method-hashes.json`. The manifest records exact tokens, RVAs, file offsets, sizes, and CIL SHA-256 for 14 selected methods. Instruction offsets below exclude method headers. Extraction used the retained dnfile/dncil tools; these are observations of instructions, not runtime UI tests.

## Exam, measurement, and six sites

`PerioExam`, TypeDef `0x020008d4`, declares Int64 PerioExamNum/PatNum/ProvNum (FieldDefs `0x04003744`, `3745`, `3747`), DateTime ExamDate/DateTMeasureEdit (`3746`, `3748`), and string Note (`3749`). `CreateNewExam`, MethodDef `0x060033c5`, assigns the patient (`0031`), today (`003c`), the patient's primary provider (`0048`), and a current timestamp (`0053`), inserts the exam (`005a`), then computes and stores skipped teeth (`0068`–`006d`).

`PerioMeasure`, TypeDef `0x020008d5`, declares Int64 measurement and exam identifiers (`0x0400374a`, `374b`), SequenceType (`374c`), Int32 IntTooth and ToothValue (`374d`, `374e`), and six **non-nullable Int32** fields:

| Site name | FieldDef | PerioSurf enum value |
|---|---|---|
| MBvalue | `0x0400374f` | MB=1 |
| Bvalue | `0x04003750` | B=2 |
| DBvalue | `0x04003751` | DB=3 |
| MLvalue | `0x04003752` | ML=4 |
| Lvalue | `0x04003753` | L=5 |
| DLvalue | `0x04003754` | DL=6 |

PerioSurf also has None=0. Exact enum fields are retained in `clinical-enums.json`. These declarations establish six named sites, not the full visual traversal order or every tooth-number convention.

`PerioSequenceType`, TypeDef `0x020008d6`, declares Mobility=0, Furcation=1, GingMargin=2, MGJ=3, Probing=4, SkipTooth=5, BleedSupPlaqCalc=6, CAL=7, and AttGing=8 (FieldDefs `0x04003758`–`3760`). The combined bleeding/suppuration/plaque/calculus sequence is declared; individual flag encoding was not traced.

## Skipped teeth are exam data, distinct from missing teeth

`SetSkipped`, `0x060033d2`, deletes existing sequence-5 records for the selected exam (`0039`–`006f`), deduplicates the requested teeth (`0076`), and creates records with SequenceType=5 (`0096`), the tooth (`00a4`), ToothValue=1 (`00ab`), and all six site values **-1** (`00b2`–`00d5`). `GetSkipped`, `0x060033d3`, queries that exam's sequence-5 records with ToothValue=1 (`0036`–`0059`). This proves a particular sentinel use; it does not establish that -1 has identical meaning in every measurement sequence.

`ToothInitial`, TypeDef `0x0200092a`, separately holds patient, string ToothNum (`0x04003fe2`), and InitialType (`3fe3`) with movement/drawing fields. ToothInitialType declares Missing=0, Hidden=1, Primary=2. `GetMissingOrHiddenTeeth`, `0x06003c00`, selects types 0/1 (`0019`–`002d`), requires `Tooth.IsValidDB` (`003b`), rejects `Tooth.IsSuperNum` (`004e`), and removes duplicates (`0062`–`0068`). Those two tooth-validation callees were not inspected.

`GetSkippedTeethForExam`, `0x060033c6`, excludes the current exam by identifier (lambda `0x0600a981`), orders the remaining exams by ExamDate (`0x0600a97e`), and uses the last exam's skip list (`0069`–`0073`) when available. It does not filter dates to earlier than the current exam in this bounded method. Without another exam, preference PerioSkipMissingTeeth=767 (`0x04003a73`, consulted at `007f`–`0084`) enables missing/hidden-to-skip initialization. Letter tooth values A–Z are skipped by this conversion (`00c6`–`00ef`). PerioTreatImplantsAsNotMissing=768 (`0x04003a74`, checked `0100`–`0105`) enables an implant exception via `IsToothImplant` (`0134`); the implant-detection algorithm remains unverified.

## GM encoding, CAL, and missing input

`PerioMeasures.AdjustGMVal`, `0x060033d7`, directly implements these representation conversions: input -1 produces 0 (`0007`–`0012`); input greater than 100 produces `100 - input` (`0014`–`0022`); other integers are unchanged (`0025`). For example, encoded 103 corresponds to -3 under this helper. This is evidence of software encoding, not a statement about clinical interpretation or acceptable input ranges.

The UI supplies stronger evidence about missing inputs than the non-nullable storage fields. In `OpenDental.ContrPerio.CalculateCAL`, MethodDef `0x060043ff`, the output row is sequence7 (`001a`), and the corresponding GM row is sequence2 (`003f`). It checks both input cell texts for null or empty (`0062`–`00d5`); if either is missing, it clears CAL text (`00fb`). Otherwise it parses both integers (`0149`, `016c`), decodes GM above100 using `100 - value` (`0173`–`0182`), then adds the two values and writes CAL text (`019b`–`01a7`). No clamp is present in that arithmetic segment.

Caller evidence: `EnterValueNumber`, `0x06004404`, invokes CalculateCAL for sequence4, Probing (`0162`–`017a`), and after GM changes locates the corresponding probing row (`01f5`–`01f6`) before calling it (`021f`). Thus the observed UI calculation is probing plus decoded GM. This documents the existing product's computation; it is not an independent medical validation. Do not replace blank GM with zero merely because the separate business conversion helper maps its -1 sentinel to zero: this UI path explicitly requires both input texts.

The measurement constructor `0x06004761` only calls its base constructor. It does not initialize the six integers to -1. UI empty strings, stored zeroes, and sentinel -1 therefore require explicit conversion policy; declaration types alone cannot resolve missingness.

## Independent implementation and open questions

Represent missing measurements separately from numeric zero, preserve signed GM with a clearly documented convention, retain all six sites, and keep per-exam skipped status separate from persistent missing/hidden tooth state. Compute derived values only when the required observations are present, with the formula and input convention visible to the clinician. These are implementation requirements informed by the observed contracts, not proof of clinical correctness or product parity.

Still unresolved: every database/UI sentinel conversion, numeric entry limits, sign-entry/display transformations, tooth numbering/primary/supernumerary coverage, flag bit encoding, implant detection, complete attached-gingiva behavior, longitudinal rendering, acquisition-device interfaces, audit rules and runtime persistence. No disease staging, diagnostic scoring, normal ranges, or treatment logic was derived from these methods.

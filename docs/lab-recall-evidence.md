# Lab cases and recall: bounded trial-binary evidence

This describes observed software behavior, not clinical scheduling guidance, lab quality certification, or runtime compatibility. Retained local assemblies were parsed with dnfile/dncil; no target execution, patient data, vendor requests, or messages were involved. See [provenance](research.md).

| Artifact | SHA-256 |
|---|---|
| OpenDentBusiness.dll | `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea` |
| OpenDental.exe | `8e78c110e28c3052e0e83c07bf129449c2c6803a246c06aca8c75c907fe71007` |

Evidence under `.research/evidence/`: `lab-recall-index.json`, `OpenDentBusiness.dll-lab-recall-cil.json`, `OpenDentBusiness.dll-lab-recall-deps-cil.json`, `OpenDentBusiness.dll-lab-recall-list-cil.json`, `OpenDental.exe-lab-recall-ui-cil.json`, and `lab-recall-method-hashes.json`. The manifest identifies 16 selected methods with exact token, RVA, file offset, byte count, and CIL SHA-256. Offsets below are instruction-stream offsets excluding method headers.

## Recall dates and interval

Recall TypeDef `0x02000905` declares DateDueCalc, DateDue, DatePrevious (`0x04003e5e`–`3e60`), structured RecallInterval (`3e61`), RecallStatus (`3e62`), IsDisabled (`3e64`), RecallTypeNum (`3e66`), DisableUntilBalance (`3e67`), DisableUntilDate (`3e68`), and DateScheduled (`3e69`). Dates are non-nullable DateTime values; IsDisabled is Boolean; RecallStatus is Int64. These distinct fields establish representation, not the full due-date override precedence or a completed/scheduled state enum.

RecallType TypeDef `0x02000826` separately declares DefaultInterval (`0x04002e6d`), TimePattern (`2e6e`), and Procedures (`2e6f`). `RecallTypes.GetInterval`, MethodDef `0x0600362d`, returns a matched type's default (`002b`), otherwise a zero-component Interval (`0032`–`0036`). Actual Interval addition, `0x06004717`, applies Years via AddYears (`0004`–`0009`), Months via AddMonths (`0012`–`0017`), Weeks as seven-day multiples (`0020`–`0028`), and Days (`0031`–`0037`). This supports calendar intervals rather than assuming every month has thirty days. The due-date synchronization caller is not fully reconstructed.

`Recalls.IsPatientPastDue`, `0x06003607`, returns false for a null supplied recall list (`0007`–`0012`), matches the requested patient (`0026`–`0036`), and excludes DateDue on/after today or with year below1880 (`0042`–`0083`). It excludes a record with DateScheduled year greater than1880 when that scheduled calendar date is at or before the supplied appointment date (`008f`–`00c7`). It also applies a prophy/perio-type selection using preferences 893 and892 (`00c9`–`0107`). This method does not itself inspect IsDisabled; its supplied list may already have been filtered. Do not generalize this local predicate into all recall-list behavior.

`SynchScheduledApptFull`, `0x06003608`, clears the patient's DateScheduled values to DateTime.MinValue (`0049`–`0054`) before rebuilding them. It joins procedure codes to recall triggers and appointment records, groups by recall type, and uses the earliest appointment date (query fragments `007f`–`0094`, `00ec`). The query requires appointment status1 (`00b6`–`00bf`, Scheduled per prior enum evidence) and an appointment timestamp greater than the database's current date (`00c7`–`00d0`). It then updates DateScheduled per patient/recall type (`0142`–`01a6`). The method's multiple database statements were not executed; atomicity, all invocation points after cancellations/completions, and concurrent changes remain unverified.

`DoIncludeRecall`, `0x060035fd`, has parameter metadata identifying disableUntilBalance, dateDisableUntil, and familyBalance. It excludes a recall when the disable-until date is later than today (`0007`–`001a`), or when a positive balance threshold is exceeded by family balance (`001f`–`003a`). It also checks reminder-related arguments. This is actual defer/filter behavior, separate from the declared IsDisabled flag. Full IsDisabled semantics and interaction with all query builders remain unresolved.

## Lab appointment links and timestamp behavior

LabCase TypeDef `0x0200087e` declares patient and laboratory identifiers (`0x0400326b`, `326c`), AptNum and PlannedAptNum (`326d`, `326e`), DateTimeDue/Created/Sent/Recd/Checked (`326f`–`3273`), ProvNum (`3274`), Instructions (`3275`), LabFee (`3276`), DateTStamp (`3277`), and InvoiceNum (`3278`). The two appointment links are distinct Int64 fields; the five lifecycle dates are DateTime values. No quality result or pass/fail enum appears in this inspected record declaration.

`LabCases.AttachToAppt`, `0x06003236`, returns for an empty case list (`0001`–`000c`) and otherwise updates AptNum for specified LabCaseNum values (`0046`–`0057`, database call `00a8`). `AttachToPlannedAppt`, `0x06003237`, similarly updates PlannedAptNum (`0046`). Neither inspected method automatically clears the other appointment field. Patient-match validation or appointment-cancellation side effects may occur elsewhere; they are not established here.

The actual desktop form has independent Now actions for sent, received and checked: MethodDefs `0x06000de0`, `0x06000de1`, `0x06000de2`. Each loads the respective date textbox (`0002`), obtains the current time (`0007`), and formats it (`000f`).

`FormLabCaseEdit.SaveToDb`, `0x06000de5`, requires laboratory and provider selections (`0015`, `0040`), validates parseability of nonblank dates (sent `00cb`, received `0117`, checked `0163`, due `01af`) and the fee. Blank dates are written as DateTime.MinValue: sent `02ba`–`02bf`, received `0306`–`030b`, checked `0352`–`0357`, due `039e`–`03a3`. Nonblank dates are parsed and stored at `02de`, `032a`, `0376`, and `03c2`. Created date follows the same pattern. These are independent editable timestamps; this method does not establish a required sent→received→checked ordering or a clinical quality-approval protocol.

## Independent requirements and limits

Keep manually selected due dates, calculated due dates, previous completion, and scheduled dates distinct where needed. Make calendar interval semantics explicit. Link recalls and lab cases to appointments with patient consistency checks; cancel/reschedule/complete their relationships atomically in our implementation, with tests that reject partial updates. Our workflow need not reproduce a vendor date sentinel: optional dates are clearer when absence is meaningful.

Treat lab received and checked as separate operational events. Any quality outcome, mandatory ordering or alert policy in our product is independently specified, not established by the presence of DateTimeChecked. Outstanding vendor details include recall trigger execution, due overrides, full disabled-state filtering, appointment mutation callbacks, lab relationship validation, historical audits and runtime behavior. No outreach or lab order was sent.

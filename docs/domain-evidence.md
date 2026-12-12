# Domain declaration evidence

This bounded pass inspected **20 OpenDentBusiness types and 664 field declarations** from the public trial. All requested type names were found in the exact `OpenDentBusiness` namespace. It used `dnfile 0.18.0` with lazy metadata loading after REA's whole-metadata representation limit. No method bodies were read, decompiled, copied, or executed.

Artifact: `.research/extracted/assemblies/OpenDentBusiness.dll`.
SHA-256: `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`.

The reproducible extraction script is `.research/extract-domain-metadata.py`; complete machine-readable declarations are `.research/evidence/domain-declarations.json`. Each record includes a TypeDef/Field token, physical metadata row offset, exact signature bytes, and decoded field type. Tokens identify rows only within this exact binary. This alternative-reader output is not a REA Evidence record and has no REA Evidence ID.

## Evidence limits

These are .NET field declarations, **not a verified relational schema**. Similar names imply candidate links but do not establish foreign-key constraints, nullability, persisted columns, indexing, data validation, or calculation semantics. Some fields are private caches or in-memory collections. Signature decoding is a small local parser for the encountered ECMA-335 element forms; every raw signature is retained for independent checking. Enum type names are resolved, but enum members and allowed state transitions were not extracted. Datetime timezone and sentinel conventions remain unknown.

## Implications for independent Rust modeling

The following are design inferences, not recovered behavior:

- Separate insurance carrier, shared plan, subscriber, patient enrollment, and benefits. Candidate chain: `PatPlan.InsSubNum` → `InsSub.PlanNum` → `InsPlan.CarrierNum`.
- Separate claim header, claim procedure allocation, and insurance payment. Candidate links exist through `ClaimProc.ClaimNum`, `ProcNum`, and `ClaimPaymentNum`.
- Separate payment receipt from allocations: `PaySplit` declares payment, procedure, patient, adjustment, and payment-plan references.
- Model appointment arrival, seating, dismissal, provider, hygienist, operatory, and clinic independently. Duration encoded in `Pattern` cannot be interpreted from the declaration alone.
- Preserve procedure lifecycle, tooth/surface location, scheduled versus planned appointments, completion dates, and signatures as distinct concerns.
- Keep saved treatment-plan line items distinct from live procedures: `ProcTP` declares original-procedure reference plus its own amounts and display fields.
- Separate calculated recall due date, override/current due date, scheduled date, interval/type, and disabling conditions.
- Although the observed binary uses `f64` for many amounts, an independent Rust implementation should define explicit minor-unit or decimal money arithmetic and rounding rules rather than inherit floating-point behavior.

## Declaration index

Each field entry below gives `name: decoded type`, followed by its exact Field token and raw signature. Full physical offsets are in the JSON evidence.

### OpenDentBusiness.InsSub

TypeDef `0x0200079e`, row file offset `6803378`, 14 fields.
- `InsSubNum: i64` — token `0x04002a94`, signature `060a`.
- `PlanNum: i64` — token `0x04002a95`, signature `060a`.
- `Subscriber: i64` — token `0x04002a96`, signature `060a`.
- `DateEffective: System.DateTime` — token `0x04002a97`, signature `061180a1`.
- `DateTerm: System.DateTime` — token `0x04002a98`, signature `061180a1`.
- `ReleaseInfo: bool` — token `0x04002a99`, signature `0602`.
- `AssignBen: bool` — token `0x04002a9a`, signature `0602`.
- `SubscriberID: string` — token `0x04002a9b`, signature `060e`.
- `BenefitNotes: string` — token `0x04002a9c`, signature `060e`.
- `SubscNote: string` — token `0x04002a9d`, signature `060e`.
- `SecUserNumEntry: i64` — token `0x04002a9e`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x04002a9f`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x04002aa0`, signature `061180a1`.
- `SecurityHash: string` — token `0x04002aa1`, signature `060e`.

### OpenDentBusiness.RecallType

TypeDef `0x02000826`, row file offset `6805826`, 6 fields.
- `RecallTypeNum: i64` — token `0x04002e6b`, signature `060a`.
- `Description: string` — token `0x04002e6c`, signature `060e`.
- `DefaultInterval: OpenDentBusiness.Interval` — token `0x04002e6d`, signature `0611a2c0`.
- `TimePattern: string` — token `0x04002e6e`, signature `060e`.
- `Procedures: string` — token `0x04002e6f`, signature `060e`.
- `AppendToSpecial: bool` — token `0x04002e70`, signature `0602`.

### OpenDentBusiness.Appointment

TypeDef `0x02000830`, row file offset `6806006`, 36 fields.
- `AptNum: i64` — token `0x04002ec2`, signature `060a`.
- `PatNum: i64` — token `0x04002ec3`, signature `060a`.
- `AptStatus: OpenDentBusiness.ApptStatus` — token `0x04002ec4`, signature `0611980c`.
- `Pattern: string` — token `0x04002ec5`, signature `060e`.
- `Confirmed: i64` — token `0x04002ec6`, signature `060a`.
- `TimeLocked: bool` — token `0x04002ec7`, signature `0602`.
- `Op: i64` — token `0x04002ec8`, signature `060a`.
- `Note: string` — token `0x04002ec9`, signature `060e`.
- `ProvNum: i64` — token `0x04002eca`, signature `060a`.
- `ProvHyg: i64` — token `0x04002ecb`, signature `060a`.
- `AptDateTime: System.DateTime` — token `0x04002ecc`, signature `061180a1`.
- `NextAptNum: i64` — token `0x04002ecd`, signature `060a`.
- `UnschedStatus: i64` — token `0x04002ece`, signature `060a`.
- `IsNewPatient: bool` — token `0x04002ecf`, signature `0602`.
- `ProcDescript: string` — token `0x04002ed0`, signature `060e`.
- `Assistant: i64` — token `0x04002ed1`, signature `060a`.
- `ClinicNum: i64` — token `0x04002ed2`, signature `060a`.
- `IsHygiene: bool` — token `0x04002ed3`, signature `0602`.
- `DateTStamp: System.DateTime` — token `0x04002ed4`, signature `061180a1`.
- `DateTimeArrived: System.DateTime` — token `0x04002ed5`, signature `061180a1`.
- `DateTimeSeated: System.DateTime` — token `0x04002ed6`, signature `061180a1`.
- `DateTimeDismissed: System.DateTime` — token `0x04002ed7`, signature `061180a1`.
- `InsPlan1: i64` — token `0x04002ed8`, signature `060a`.
- `InsPlan2: i64` — token `0x04002ed9`, signature `060a`.
- `DateTimeAskedToArrive: System.DateTime` — token `0x04002eda`, signature `061180a1`.
- `ProcsColored: string` — token `0x04002edb`, signature `060e`.
- `ColorOverride: System.Drawing.Color` — token `0x04002edc`, signature `06118165`.
- `AppointmentTypeNum: i64` — token `0x04002edd`, signature `060a`.
- `SecUserNumEntry: i64` — token `0x04002ede`, signature `060a`.
- `SecDateTEntry: System.DateTime` — token `0x04002edf`, signature `061180a1`.
- `Priority: OpenDentBusiness.ApptPriority` — token `0x04002ee0`, signature `061198d4`.
- `ProvBarText: string` — token `0x04002ee1`, signature `060e`.
- `PatternSecondary: string` — token `0x04002ee2`, signature `060e`.
- `SecurityHash: string` — token `0x04002ee3`, signature `060e`.
- `ItemOrderPlanned: i32` — token `0x04002ee4`, signature `0608`.
- `IsMirrored: bool` — token `0x04002ee5`, signature `0602`.

### OpenDentBusiness.Benefit

TypeDef `0x0200083d`, row file offset `6806240`, 19 fields.
- `BenefitNum: i64` — token `0x04002f56`, signature `060a`.
- `PlanNum: i64` — token `0x04002f57`, signature `060a`.
- `PatPlanNum: i64` — token `0x04002f58`, signature `060a`.
- `CovCatNum: i64` — token `0x04002f59`, signature `060a`.
- `BenefitType: OpenDentBusiness.InsBenefitType` — token `0x04002f5a`, signature `06119864`.
- `Percent: i32` — token `0x04002f5b`, signature `0608`.
- `MonetaryAmt: f64` — token `0x04002f5c`, signature `060d`.
- `TimePeriod: OpenDentBusiness.BenefitTimePeriod` — token `0x04002f5d`, signature `06119868`.
- `QuantityQualifier: OpenDentBusiness.BenefitQuantity` — token `0x04002f5e`, signature `0611986c`.
- `Quantity: u8` — token `0x04002f5f`, signature `0605`.
- `CodeNum: i64` — token `0x04002f60`, signature `060a`.
- `CoverageLevel: OpenDentBusiness.BenefitCoverageLevel` — token `0x04002f61`, signature `06119870`.
- `SecDateTEntry: System.DateTime` — token `0x04002f62`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x04002f63`, signature `061180a1`.
- `CodeGroupNum: i64` — token `0x04002f64`, signature `060a`.
- `TreatArea: OpenDentBusiness.TreatmentArea` — token `0x04002f65`, signature `06119804`.
- `ToothRange: string` — token `0x04002f66`, signature `060e`.
- `IsChanged: bool` — token `0x04002f67`, signature `0602`.
- `IsShowInOther: bool` — token `0x04002f68`, signature `0602`.

### OpenDentBusiness.Carrier

TypeDef `0x02000840`, row file offset `6806294`, 27 fields.
- `CarrierNum: i64` — token `0x04002f6e`, signature `060a`.
- `CarrierName: string` — token `0x04002f6f`, signature `060e`.
- `Address: string` — token `0x04002f70`, signature `060e`.
- `Address2: string` — token `0x04002f71`, signature `060e`.
- `City: string` — token `0x04002f72`, signature `060e`.
- `State: string` — token `0x04002f73`, signature `060e`.
- `Zip: string` — token `0x04002f74`, signature `060e`.
- `Phone: string` — token `0x04002f75`, signature `060e`.
- `ElectID: string` — token `0x04002f76`, signature `060e`.
- `NoSendElect: OpenDentBusiness.NoSendElectType` — token `0x04002f77`, signature `0611a108`.
- `IsCDA: bool` — token `0x04002f78`, signature `0602`.
- `CDAnetVersion: string` — token `0x04002f79`, signature `060e`.
- `CanadianNetworkNum: i64` — token `0x04002f7a`, signature `060a`.
- `IsHidden: bool` — token `0x04002f7b`, signature `0602`.
- `CanadianEncryptionMethod: u8` — token `0x04002f7c`, signature `0605`.
- `CanadianSupportedTypes: OpenDentBusiness.CanSupTransTypes` — token `0x04002f7d`, signature `0611a104`.
- `SecUserNumEntry: i64` — token `0x04002f7e`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x04002f7f`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x04002f80`, signature `061180a1`.
- `TIN: string` — token `0x04002f81`, signature `060e`.
- `CarrierGroupName: i64` — token `0x04002f82`, signature `060a`.
- `ApptTextBackColor: System.Drawing.Color` — token `0x04002f83`, signature `06118165`.
- `IsCoinsuranceInverted: bool` — token `0x04002f84`, signature `0602`.
- `TrustedEtransFlags: OpenDentBusiness.TrustedEtransTypes` — token `0x04002f85`, signature `0611a10c`.
- `CobInsPaidBehaviorOverride: OpenDentBusiness.EclaimCobInsPaidBehavior` — token `0x04002f86`, signature `0611a110`.
- `EraAutomationOverride: OpenDentBusiness.EraAutomationMode` — token `0x04002f87`, signature `0611a3a4`.
- `OrthoInsPayConsolidate: OpenDentBusiness.EnumOrthoInsPayConsolidate` — token `0x04002f88`, signature `0611a114`.

### OpenDentBusiness.Claim

TypeDef `0x02000846`, row file offset `6806402`, 86 fields.
- `ClaimNum: i64` — token `0x04002fae`, signature `060a`.
- `PatNum: i64` — token `0x04002faf`, signature `060a`.
- `DateService: System.DateTime` — token `0x04002fb0`, signature `061180a1`.
- `DateSent: System.DateTime` — token `0x04002fb1`, signature `061180a1`.
- `ClaimStatus: string` — token `0x04002fb2`, signature `060e`.
- `DateReceived: System.DateTime` — token `0x04002fb3`, signature `061180a1`.
- `PlanNum: i64` — token `0x04002fb4`, signature `060a`.
- `ProvTreat: i64` — token `0x04002fb5`, signature `060a`.
- `ClaimFee: f64` — token `0x04002fb6`, signature `060d`.
- `InsPayEst: f64` — token `0x04002fb7`, signature `060d`.
- `InsPayAmt: f64` — token `0x04002fb8`, signature `060d`.
- `DedApplied: f64` — token `0x04002fb9`, signature `060d`.
- `PreAuthString: string` — token `0x04002fba`, signature `060e`.
- `IsProsthesis: string` — token `0x04002fbb`, signature `060e`.
- `PriorDate: System.DateTime` — token `0x04002fbc`, signature `061180a1`.
- `ReasonUnderPaid: string` — token `0x04002fbd`, signature `060e`.
- `ClaimNote: string` — token `0x04002fbe`, signature `060e`.
- `ClaimType: string` — token `0x04002fbf`, signature `060e`.
- `ProvBill: i64` — token `0x04002fc0`, signature `060a`.
- `ReferringProv: i64` — token `0x04002fc1`, signature `060a`.
- `RefNumString: string` — token `0x04002fc2`, signature `060e`.
- `PlaceService: OpenDentBusiness.PlaceOfService` — token `0x04002fc3`, signature `0611a550`.
- `AccidentRelated: string` — token `0x04002fc4`, signature `060e`.
- `AccidentDate: System.DateTime` — token `0x04002fc5`, signature `061180a1`.
- `AccidentST: string` — token `0x04002fc6`, signature `060e`.
- `EmployRelated: OpenDentBusiness.YN` — token `0x04002fc7`, signature `061197e8`.
- `IsOrtho: bool` — token `0x04002fc8`, signature `0602`.
- `OrthoRemainM: u8` — token `0x04002fc9`, signature `0605`.
- `OrthoDate: System.DateTime` — token `0x04002fca`, signature `061180a1`.
- `PatRelat: OpenDentBusiness.Relat` — token `0x04002fcb`, signature `061197ec`.
- `PlanNum2: i64` — token `0x04002fcc`, signature `060a`.
- `PatRelat2: OpenDentBusiness.Relat` — token `0x04002fcd`, signature `061197ec`.
- `WriteOff: f64` — token `0x04002fce`, signature `060d`.
- `Radiographs: u8` — token `0x04002fcf`, signature `0605`.
- `ClinicNum: i64` — token `0x04002fd0`, signature `060a`.
- `ClaimForm: i64` — token `0x04002fd1`, signature `060a`.
- `AttachedImages: i32` — token `0x04002fd2`, signature `0608`.
- `AttachedModels: i32` — token `0x04002fd3`, signature `0608`.
- `AttachedFlags: string` — token `0x04002fd4`, signature `060e`.
- `AttachmentID: string` — token `0x04002fd5`, signature `060e`.
- `CanadianMaterialsForwarded: string` — token `0x04002fd6`, signature `060e`.
- `CanadianReferralProviderNum: string` — token `0x04002fd7`, signature `060e`.
- `CanadianReferralReason: u8` — token `0x04002fd8`, signature `0605`.
- `CanadianIsInitialLower: string` — token `0x04002fd9`, signature `060e`.
- `CanadianDateInitialLower: System.DateTime` — token `0x04002fda`, signature `061180a1`.
- `CanadianMandProsthMaterial: u8` — token `0x04002fdb`, signature `0605`.
- `CanadianIsInitialUpper: string` — token `0x04002fdc`, signature `060e`.
- `CanadianDateInitialUpper: System.DateTime` — token `0x04002fdd`, signature `061180a1`.
- `CanadianMaxProsthMaterial: u8` — token `0x04002fde`, signature `0605`.
- `InsSubNum: i64` — token `0x04002fdf`, signature `060a`.
- `InsSubNum2: i64` — token `0x04002fe0`, signature `060a`.
- `CanadaTransRefNum: string` — token `0x04002fe1`, signature `060e`.
- `CanadaEstTreatStartDate: System.DateTime` — token `0x04002fe2`, signature `061180a1`.
- `CanadaInitialPayment: f64` — token `0x04002fe3`, signature `060d`.
- `CanadaPaymentMode: u8` — token `0x04002fe4`, signature `0605`.
- `CanadaTreatDuration: u8` — token `0x04002fe5`, signature `0605`.
- `CanadaNumAnticipatedPayments: u8` — token `0x04002fe6`, signature `0605`.
- `CanadaAnticipatedPayAmount: f64` — token `0x04002fe7`, signature `060d`.
- `PriorAuthorizationNumber: string` — token `0x04002fe8`, signature `060e`.
- `SpecialProgramCode: OpenDentBusiness.EnumClaimSpecialProgram` — token `0x04002fe9`, signature `0611a120`.
- `UniformBillType: string` — token `0x04002fea`, signature `060e`.
- `MedType: OpenDentBusiness.EnumClaimMedType` — token `0x04002feb`, signature `0611a11c`.
- `AdmissionTypeCode: string` — token `0x04002fec`, signature `060e`.
- `AdmissionSourceCode: string` — token `0x04002fed`, signature `060e`.
- `PatientStatusCode: string` — token `0x04002fee`, signature `060e`.
- `CustomTracking: i64` — token `0x04002fef`, signature `060a`.
- `DateResent: System.DateTime` — token `0x04002ff0`, signature `061180a1`.
- `CorrectionType: OpenDentBusiness.ClaimCorrectionType` — token `0x04002ff1`, signature `0611a124`.
- `ClaimIdentifier: string` — token `0x04002ff2`, signature `060e`.
- `OrigRefNum: string` — token `0x04002ff3`, signature `060e`.
- `ProvOrderOverride: i64` — token `0x04002ff4`, signature `060a`.
- `OrthoTotalM: u8` — token `0x04002ff5`, signature `0605`.
- `ShareOfCost: f64` — token `0x04002ff6`, signature `060d`.
- `SecUserNumEntry: i64` — token `0x04002ff7`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x04002ff8`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x04002ff9`, signature `061180a1`.
- `OrderingReferralNum: i64` — token `0x04002ffa`, signature `060a`.
- `DateSentOrig: System.DateTime` — token `0x04002ffb`, signature `061180a1`.
- `DateIllnessInjuryPreg: System.DateTime` — token `0x04002ffc`, signature `061180a1`.
- `DateIllnessInjuryPregQualifier: OpenDentBusiness.DateIllnessInjuryPregQualifier` — token `0x04002ffd`, signature `0611a12c`.
- `DateOther: System.DateTime` — token `0x04002ffe`, signature `061180a1`.
- `DateOtherQualifier: OpenDentBusiness.DateOtherQualifier` — token `0x04002fff`, signature `0611a128`.
- `IsOutsideLab: bool` — token `0x04003000`, signature `0602`.
- `SecurityHash: string` — token `0x04003001`, signature `060e`.
- `Narrative: string` — token `0x04003002`, signature `060e`.
- `Attachments: System.Collections.Generic.List`1<OpenDentBusiness.ClaimAttach>` — token `0x04003003`, signature `06151280b90112a190`.

### OpenDentBusiness.ClaimPayment

TypeDef `0x02000851`, row file offset `6806600`, 16 fields.
- `ClaimPaymentNum: i64` — token `0x04003053`, signature `060a`.
- `CheckDate: System.DateTime` — token `0x04003054`, signature `061180a1`.
- `CheckAmt: f64` — token `0x04003055`, signature `060d`.
- `CheckNum: string` — token `0x04003056`, signature `060e`.
- `BankBranch: string` — token `0x04003057`, signature `060e`.
- `Note: string` — token `0x04003058`, signature `060e`.
- `ClinicNum: i64` — token `0x04003059`, signature `060a`.
- `DepositNum: i64` — token `0x0400305a`, signature `060a`.
- `CarrierName: string` — token `0x0400305b`, signature `060e`.
- `DateIssued: System.DateTime` — token `0x0400305c`, signature `061180a1`.
- `IsPartial: bool` — token `0x0400305d`, signature `0602`.
- `PayType: i64` — token `0x0400305e`, signature `060a`.
- `SecUserNumEntry: i64` — token `0x0400305f`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x04003060`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x04003061`, signature `061180a1`.
- `PayGroup: i64` — token `0x04003062`, signature `060a`.

### OpenDentBusiness.ClaimProc

TypeDef `0x02000852`, row file offset `6806618`, 50 fields.
- `ClaimProcNum: i64` — token `0x04003063`, signature `060a`.
- `ProcNum: i64` — token `0x04003064`, signature `060a`.
- `ClaimNum: i64` — token `0x04003065`, signature `060a`.
- `PatNum: i64` — token `0x04003066`, signature `060a`.
- `ProvNum: i64` — token `0x04003067`, signature `060a`.
- `FeeBilled: f64` — token `0x04003068`, signature `060d`.
- `InsPayEst: f64` — token `0x04003069`, signature `060d`.
- `DedApplied: f64` — token `0x0400306a`, signature `060d`.
- `Status: OpenDentBusiness.ClaimProcStatus` — token `0x0400306b`, signature `06119838`.
- `InsPayAmt: f64` — token `0x0400306c`, signature `060d`.
- `Remarks: string` — token `0x0400306d`, signature `060e`.
- `ClaimPaymentNum: i64` — token `0x0400306e`, signature `060a`.
- `PlanNum: i64` — token `0x0400306f`, signature `060a`.
- `DateCP: System.DateTime` — token `0x04003070`, signature `061180a1`.
- `WriteOff: f64` — token `0x04003071`, signature `060d`.
- `CodeSent: string` — token `0x04003072`, signature `060e`.
- `AllowedOverride: f64` — token `0x04003073`, signature `060d`.
- `Percentage: i32` — token `0x04003074`, signature `0608`.
- `PercentOverride: i32` — token `0x04003075`, signature `0608`.
- `CopayAmt: f64` — token `0x04003076`, signature `060d`.
- `NoBillIns: bool` — token `0x04003077`, signature `0602`.
- `PaidOtherIns: f64` — token `0x04003078`, signature `060d`.
- `BaseEst: f64` — token `0x04003079`, signature `060d`.
- `CopayOverride: f64` — token `0x0400307a`, signature `060d`.
- `ProcDate: System.DateTime` — token `0x0400307b`, signature `061180a1`.
- `DateEntry: System.DateTime` — token `0x0400307c`, signature `061180a1`.
- `LineNumber: u8` — token `0x0400307d`, signature `0605`.
- `DedEst: f64` — token `0x0400307e`, signature `060d`.
- `DedEstOverride: f64` — token `0x0400307f`, signature `060d`.
- `InsEstTotal: f64` — token `0x04003080`, signature `060d`.
- `InsEstTotalOverride: f64` — token `0x04003081`, signature `060d`.
- `PaidOtherInsOverride: f64` — token `0x04003082`, signature `060d`.
- `EstimateNote: string` — token `0x04003083`, signature `060e`.
- `WriteOffEst: f64` — token `0x04003084`, signature `060d`.
- `WriteOffEstOverride: f64` — token `0x04003085`, signature `060d`.
- `ClinicNum: i64` — token `0x04003086`, signature `060a`.
- `InsSubNum: i64` — token `0x04003087`, signature `060a`.
- `PaymentRow: i32` — token `0x04003088`, signature `0608`.
- `DoDelete: bool` — token `0x04003089`, signature `0602`.
- `PayPlanNum: i64` — token `0x0400308a`, signature `060a`.
- `ClaimPaymentTracking: i64` — token `0x0400308b`, signature `060a`.
- `SecUserNumEntry: i64` — token `0x0400308c`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x0400308d`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x0400308e`, signature `061180a1`.
- `DateSuppReceived: System.DateTime` — token `0x0400308f`, signature `061180a1`.
- `DateInsFinalized: System.DateTime` — token `0x04003090`, signature `061180a1`.
- `IsTransfer: bool` — token `0x04003091`, signature `0602`.
- `ClaimAdjReasonCodes: string` — token `0x04003092`, signature `060e`.
- `IsOverpay: bool` — token `0x04003093`, signature `0602`.
- `SecurityHash: string` — token `0x04003094`, signature `060e`.

### OpenDentBusiness.InsPlan

TypeDef `0x020008ab`, row file offset `6808220`, 48 fields.
- `PlanNum: i64` — token `0x04003589`, signature `060a`.
- `GroupName: string` — token `0x0400358a`, signature `060e`.
- `GroupNum: string` — token `0x0400358b`, signature `060e`.
- `PlanNote: string` — token `0x0400358c`, signature `060e`.
- `FeeSched: i64` — token `0x0400358d`, signature `060a`.
- `PlanType: string` — token `0x0400358e`, signature `060e`.
- `ClaimFormNum: i64` — token `0x0400358f`, signature `060a`.
- `UseAltCode: bool` — token `0x04003590`, signature `0602`.
- `ClaimsUseUCR: bool` — token `0x04003591`, signature `0602`.
- `CopayFeeSched: i64` — token `0x04003592`, signature `060a`.
- `EmployerNum: i64` — token `0x04003593`, signature `060a`.
- `CarrierNum: i64` — token `0x04003594`, signature `060a`.
- `AllowedFeeSched: i64` — token `0x04003595`, signature `060a`.
- `TrojanID: string` — token `0x04003596`, signature `060e`.
- `DivisionNo: string` — token `0x04003597`, signature `060e`.
- `IsMedical: bool` — token `0x04003598`, signature `0602`.
- `FilingCode: i64` — token `0x04003599`, signature `060a`.
- `DentaideCardSequence: u8` — token `0x0400359a`, signature `0605`.
- `ShowBaseUnits: bool` — token `0x0400359b`, signature `0602`.
- `CodeSubstNone: bool` — token `0x0400359c`, signature `0602`.
- `IsHidden: bool` — token `0x0400359d`, signature `0602`.
- `MonthRenew: u8` — token `0x0400359e`, signature `0605`.
- `FilingCodeSubtype: i64` — token `0x0400359f`, signature `060a`.
- `CanadianPlanFlag: string` — token `0x040035a0`, signature `060e`.
- `CanadianDiagnosticCode: string` — token `0x040035a1`, signature `060e`.
- `CanadianInstitutionCode: string` — token `0x040035a2`, signature `060e`.
- `RxBIN: string` — token `0x040035a3`, signature `060e`.
- `CobRule: OpenDentBusiness.EnumCobRule` — token `0x040035a4`, signature `0611a2b0`.
- `SopCode: string` — token `0x040035a5`, signature `060e`.
- `SecUserNumEntry: i64` — token `0x040035a6`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x040035a7`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x040035a8`, signature `061180a1`.
- `HideFromVerifyList: bool` — token `0x040035a9`, signature `0602`.
- `OrthoType: OpenDentBusiness.OrthoClaimType` — token `0x040035aa`, signature `0611a2b8`.
- `OrthoAutoProcFreq: OpenDentBusiness.OrthoAutoProcFrequency` — token `0x040035ab`, signature `0611a2bc`.
- `OrthoAutoProcCodeNumOverride: i64` — token `0x040035ac`, signature `060a`.
- `OrthoAutoFeeBilled: f64` — token `0x040035ad`, signature `060d`.
- `OrthoAutoClaimDaysWait: i32` — token `0x040035ae`, signature `0608`.
- `BillingType: i64` — token `0x040035af`, signature `060a`.
- `HasPpoSubstWriteoffs: bool` — token `0x040035b0`, signature `0602`.
- `ExclusionFeeRule: OpenDentBusiness.ExclusionRule` — token `0x040035b1`, signature `0611a2b4`.
- `ManualFeeSchedNum: i64` — token `0x040035b2`, signature `060a`.
- `IsBlueBookEnabled: bool` — token `0x040035b3`, signature `0602`.
- `InsPlansZeroWriteOffsOnAnnualMaxOverride: OpenDentBusiness.YN` — token `0x040035b4`, signature `061197e8`.
- `InsPlansZeroWriteOffsOnFreqOrAgingOverride: OpenDentBusiness.YN` — token `0x040035b5`, signature `061197e8`.
- `PerVisitPatAmount: f64` — token `0x040035b6`, signature `060d`.
- `PerVisitInsAmount: f64` — token `0x040035b7`, signature `060d`.
- `NumberSubscribers: i32` — token `0x040035b8`, signature `0608`.

### OpenDentBusiness.Patient

TypeDef `0x020008bd`, row file offset `6808544`, 86 fields.
- `PatNum: i64` — token `0x04003634`, signature `060a`.
- `LName: string` — token `0x04003635`, signature `060e`.
- `FName: string` — token `0x04003636`, signature `060e`.
- `MiddleI: string` — token `0x04003637`, signature `060e`.
- `Preferred: string` — token `0x04003638`, signature `060e`.
- `PatStatus: OpenDentBusiness.PatientStatus` — token `0x04003639`, signature `06119810`.
- `Gender: OpenDentBusiness.PatientGender` — token `0x0400363a`, signature `06119814`.
- `Position: OpenDentBusiness.PatientPosition` — token `0x0400363b`, signature `06119818`.
- `Birthdate: System.DateTime` — token `0x0400363c`, signature `061180a1`.
- `SSN: string` — token `0x0400363d`, signature `060e`.
- `Address: string` — token `0x0400363e`, signature `060e`.
- `Address2: string` — token `0x0400363f`, signature `060e`.
- `City: string` — token `0x04003640`, signature `060e`.
- `State: string` — token `0x04003641`, signature `060e`.
- `Zip: string` — token `0x04003642`, signature `060e`.
- `HmPhone: string` — token `0x04003643`, signature `060e`.
- `WkPhone: string` — token `0x04003644`, signature `060e`.
- `WirelessPhone: string` — token `0x04003645`, signature `060e`.
- `Guarantor: i64` — token `0x04003646`, signature `060a`.
- `_age: i32` — token `0x04003647`, signature `0608`.
- `CreditType: string` — token `0x04003648`, signature `060e`.
- `Email: string` — token `0x04003649`, signature `060e`.
- `Salutation: string` — token `0x0400364a`, signature `060e`.
- `EstBalance: f64` — token `0x0400364b`, signature `060d`.
- `PriProv: i64` — token `0x0400364c`, signature `060a`.
- `SecProv: i64` — token `0x0400364d`, signature `060a`.
- `FeeSched: i64` — token `0x0400364e`, signature `060a`.
- `BillingType: i64` — token `0x0400364f`, signature `060a`.
- `ImageFolder: string` — token `0x04003650`, signature `060e`.
- `AddrNote: string` — token `0x04003651`, signature `060e`.
- `FamFinUrgNote: string` — token `0x04003652`, signature `060e`.
- `MedUrgNote: string` — token `0x04003653`, signature `060e`.
- `ApptModNote: string` — token `0x04003654`, signature `060e`.
- `StudentStatus: string` — token `0x04003655`, signature `060e`.
- `SchoolName: string` — token `0x04003656`, signature `060e`.
- `ChartNumber: string` — token `0x04003657`, signature `060e`.
- `MedicaidID: string` — token `0x04003658`, signature `060e`.
- `Bal_0_30: f64` — token `0x04003659`, signature `060d`.
- `Bal_31_60: f64` — token `0x0400365a`, signature `060d`.
- `Bal_61_90: f64` — token `0x0400365b`, signature `060d`.
- `BalOver90: f64` — token `0x0400365c`, signature `060d`.
- `InsEst: f64` — token `0x0400365d`, signature `060d`.
- `BalTotal: f64` — token `0x0400365e`, signature `060d`.
- `EmployerNum: i64` — token `0x0400365f`, signature `060a`.
- `EmploymentNote: string` — token `0x04003660`, signature `060e`.
- `County: string` — token `0x04003661`, signature `060e`.
- `GradeLevel: OpenDentBusiness.PatientGrade` — token `0x04003662`, signature `06119844`.
- `Urgency: OpenDentBusiness.TreatmentUrgency` — token `0x04003663`, signature `06119848`.
- `DateFirstVisit: System.DateTime` — token `0x04003664`, signature `061180a1`.
- `ClinicNum: i64` — token `0x04003665`, signature `060a`.
- `HasIns: string` — token `0x04003666`, signature `060e`.
- `TrophyFolder: string` — token `0x04003667`, signature `060e`.
- `PlannedIsDone: bool` — token `0x04003668`, signature `0602`.
- `Premed: bool` — token `0x04003669`, signature `0602`.
- `Ward: string` — token `0x0400366a`, signature `060e`.
- `PreferConfirmMethod: OpenDentBusiness.ContactMethod` — token `0x0400366b`, signature `06119890`.
- `PreferContactMethod: OpenDentBusiness.ContactMethod` — token `0x0400366c`, signature `06119890`.
- `PreferRecallMethod: OpenDentBusiness.ContactMethod` — token `0x0400366d`, signature `06119890`.
- `SchedBeforeTime: System.TimeSpan` — token `0x0400366e`, signature `061180e9`.
- `SchedAfterTime: System.TimeSpan` — token `0x0400366f`, signature `061180e9`.
- `SchedDayOfWeek: u8` — token `0x04003670`, signature `0605`.
- `Language: string` — token `0x04003671`, signature `060e`.
- `AdmitDate: System.DateTime` — token `0x04003672`, signature `061180a1`.
- `Title: string` — token `0x04003673`, signature `060e`.
- `PayPlanDue: f64` — token `0x04003674`, signature `060d`.
- `SiteNum: i64` — token `0x04003675`, signature `060a`.
- `DateTStamp: System.DateTime` — token `0x04003676`, signature `061180a1`.
- `ResponsParty: i64` — token `0x04003677`, signature `060a`.
- `CanadianEligibilityCode: u8` — token `0x04003678`, signature `0605`.
- `AskToArriveEarly: i32` — token `0x04003679`, signature `0608`.
- `PreferContactConfidential: OpenDentBusiness.ContactMethod` — token `0x0400367a`, signature `06119890`.
- `SuperFamily: i64` — token `0x0400367b`, signature `060a`.
- `TxtMsgOk: OpenDentBusiness.YN` — token `0x0400367c`, signature `061197e8`.
- `SmokingSnoMed: string` — token `0x0400367d`, signature `060e`.
- `Country: string` — token `0x0400367e`, signature `060e`.
- `DateTimeDeceased: System.DateTime` — token `0x0400367f`, signature `061180a1`.
- `BillingCycleDay: i32` — token `0x04003680`, signature `0608`.
- `SecUserNumEntry: i64` — token `0x04003681`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x04003682`, signature `061180a1`.
- `HasSuperBilling: bool` — token `0x04003683`, signature `0602`.
- `PatNumCloneFrom: i64` — token `0x04003684`, signature `060a`.
- `DiscountPlanNum: i64` — token `0x04003685`, signature `060a`.
- `HasSignedTil: bool` — token `0x04003686`, signature `0602`.
- `ShortCodeOptIn: OpenDentBusiness.YN` — token `0x04003687`, signature `061197e8`.
- `_specialty: string` — token `0x04003688`, signature `060e`.
- `SecurityHash: string` — token `0x04003689`, signature `060e`.

### OpenDentBusiness.PatPlan

TypeDef `0x020008c1`, row file offset `6808616`, 11 fields.
- `PatPlanNum: i64` — token `0x040036a2`, signature `060a`.
- `PatNum: i64` — token `0x040036a3`, signature `060a`.
- `Ordinal: u8` — token `0x040036a4`, signature `0605`.
- `IsPending: bool` — token `0x040036a5`, signature `0602`.
- `Relationship: OpenDentBusiness.Relat` — token `0x040036a6`, signature `061197ec`.
- `PatID: string` — token `0x040036a7`, signature `060e`.
- `InsSubNum: i64` — token `0x040036a8`, signature `060a`.
- `OrthoAutoFeeBilledOverride: f64` — token `0x040036a9`, signature `060d`.
- `OrthoAutoNextClaimDate: System.DateTime` — token `0x040036aa`, signature `061180a1`.
- `SecDateTEntry: System.DateTime` — token `0x040036ab`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x040036ac`, signature `061180a1`.

### OpenDentBusiness.Payment

TypeDef `0x020008c2`, row file offset `6808634`, 23 fields.
- `PayNum: i64` — token `0x040036ad`, signature `060a`.
- `PayType: i64` — token `0x040036ae`, signature `060a`.
- `PayDate: System.DateTime` — token `0x040036af`, signature `061180a1`.
- `PayAmt: f64` — token `0x040036b0`, signature `060d`.
- `CheckNum: string` — token `0x040036b1`, signature `060e`.
- `BankBranch: string` — token `0x040036b2`, signature `060e`.
- `PayNote: string` — token `0x040036b3`, signature `060e`.
- `IsSplit: bool` — token `0x040036b4`, signature `0602`.
- `PatNum: i64` — token `0x040036b5`, signature `060a`.
- `ClinicNum: i64` — token `0x040036b6`, signature `060a`.
- `DateEntry: System.DateTime` — token `0x040036b7`, signature `061180a1`.
- `DepositNum: i64` — token `0x040036b8`, signature `060a`.
- `Receipt: string` — token `0x040036b9`, signature `060e`.
- `IsRecurringCC: bool` — token `0x040036ba`, signature `0602`.
- `SecUserNumEntry: i64` — token `0x040036bb`, signature `060a`.
- `SecDateTEdit: System.DateTime` — token `0x040036bc`, signature `061180a1`.
- `PaymentSource: OpenDentBusiness.CreditCardSource` — token `0x040036bd`, signature `06119e68`.
- `ProcessStatus: OpenDentBusiness.ProcessStat` — token `0x040036be`, signature `0611a30c`.
- `RecurringChargeDate: System.DateTime` — token `0x040036bf`, signature `061180a1`.
- `ExternalId: string` — token `0x040036c0`, signature `060e`.
- `PaymentStatus: OpenDentBusiness.PaymentStatus` — token `0x040036c1`, signature `0611a314`.
- `IsCcCompleted: bool` — token `0x040036c2`, signature `0602`.
- `MerchantFee: f64` — token `0x040036c3`, signature `060d`.

### OpenDentBusiness.PayPlan

TypeDef `0x020008c9`, row file offset `6808760`, 26 fields.
- `PayPlanNum: i64` — token `0x040036dc`, signature `060a`.
- `PatNum: i64` — token `0x040036dd`, signature `060a`.
- `Guarantor: i64` — token `0x040036de`, signature `060a`.
- `PayPlanDate: System.DateTime` — token `0x040036df`, signature `061180a1`.
- `APR: f64` — token `0x040036e0`, signature `060d`.
- `Note: string` — token `0x040036e1`, signature `060e`.
- `PlanNum: i64` — token `0x040036e2`, signature `060a`.
- `CompletedAmt: f64` — token `0x040036e3`, signature `060d`.
- `InsSubNum: i64` — token `0x040036e4`, signature `060a`.
- `PaySchedule: OpenDentBusiness.PaymentSchedule` — token `0x040036e5`, signature `0611a328`.
- `NumberOfPayments: i32` — token `0x040036e6`, signature `0608`.
- `PayAmt: f64` — token `0x040036e7`, signature `060d`.
- `DownPayment: f64` — token `0x040036e8`, signature `060d`.
- `IsClosed: bool` — token `0x040036e9`, signature `0602`.
- `Signature: string` — token `0x040036ea`, signature `060e`.
- `SigIsTopaz: bool` — token `0x040036eb`, signature `0602`.
- `PlanCategory: i64` — token `0x040036ec`, signature `060a`.
- `IsDynamic: bool` — token `0x040036ed`, signature `0602`.
- `ChargeFrequency: OpenDentBusiness.PayPlanFrequency` — token `0x040036ee`, signature `0611a330`.
- `DatePayPlanStart: System.DateTime` — token `0x040036ef`, signature `061180a1`.
- `IsLocked: bool` — token `0x040036f0`, signature `0602`.
- `DateInterestStart: System.DateTime` — token `0x040036f1`, signature `061180a1`.
- `DynamicPayPlanTPOption: OpenDentBusiness.DynamicPayPlanTPOptions` — token `0x040036f2`, signature `0611a338`.
- `MobileAppDeviceNum: i64` — token `0x040036f3`, signature `060a`.
- `SecurityHash: string` — token `0x040036f4`, signature `060e`.
- `SheetDefNum: i64` — token `0x040036f5`, signature `060a`.

### OpenDentBusiness.PayPlanCharge

TypeDef `0x020008cf`, row file offset `6808868`, 19 fields.
- `PayPlanChargeNum: i64` — token `0x04003710`, signature `060a`.
- `PayPlanNum: i64` — token `0x04003711`, signature `060a`.
- `Guarantor: i64` — token `0x04003712`, signature `060a`.
- `PatNum: i64` — token `0x04003713`, signature `060a`.
- `ChargeDate: System.DateTime` — token `0x04003714`, signature `061180a1`.
- `Principal: f64` — token `0x04003715`, signature `060d`.
- `Interest: f64` — token `0x04003716`, signature `060d`.
- `Note: string` — token `0x04003717`, signature `060e`.
- `ProvNum: i64` — token `0x04003718`, signature `060a`.
- `ClinicNum: i64` — token `0x04003719`, signature `060a`.
- `ChargeType: OpenDentBusiness.PayPlanChargeType` — token `0x0400371a`, signature `0611a340`.
- `ProcNum: i64` — token `0x0400371b`, signature `060a`.
- `SecDateTEntry: System.DateTime` — token `0x0400371c`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x0400371d`, signature `061180a1`.
- `StatementNum: i64` — token `0x0400371e`, signature `060a`.
- `FKey: i64` — token `0x0400371f`, signature `060a`.
- `LinkType: OpenDentBusiness.PayPlanLinkType` — token `0x04003720`, signature `06118e00`.
- `IsOffset: bool` — token `0x04003721`, signature `0602`.
- `IsDownPayment: bool` — token `0x04003722`, signature `0602`.

### OpenDentBusiness.PaySplit

TypeDef `0x020008d1`, row file offset `6808904`, 21 fields.
- `SplitNum: i64` — token `0x04003726`, signature `060a`.
- `SplitAmt: f64` — token `0x04003727`, signature `060d`.
- `PatNum: i64` — token `0x04003728`, signature `060a`.
- `ProcDate: System.DateTime` — token `0x04003729`, signature `061180a1`.
- `PayNum: i64` — token `0x0400372a`, signature `060a`.
- `IsDiscount: bool` — token `0x0400372b`, signature `0602`.
- `DiscountType: u8` — token `0x0400372c`, signature `0605`.
- `ProvNum: i64` — token `0x0400372d`, signature `060a`.
- `PayPlanNum: i64` — token `0x0400372e`, signature `060a`.
- `DatePay: System.DateTime` — token `0x0400372f`, signature `061180a1`.
- `ProcNum: i64` — token `0x04003730`, signature `060a`.
- `DateEntry: System.DateTime` — token `0x04003731`, signature `061180a1`.
- `UnearnedType: i64` — token `0x04003732`, signature `060a`.
- `ClinicNum: i64` — token `0x04003733`, signature `060a`.
- `SecUserNumEntry: i64` — token `0x04003734`, signature `060a`.
- `SecDateTEdit: System.DateTime` — token `0x04003735`, signature `061180a1`.
- `FSplitNum: i64` — token `0x04003736`, signature `060a`.
- `AdjNum: i64` — token `0x04003737`, signature `060a`.
- `PayPlanChargeNum: i64` — token `0x04003738`, signature `060a`.
- `PayPlanDebitType: OpenDentBusiness.PayPlanDebitTypes` — token `0x04003739`, signature `0611a34c`.
- `SecurityHash: string` — token `0x0400373a`, signature `060e`.

### OpenDentBusiness.Procedure

TypeDef `0x020008f2`, row file offset `6809498`, 73 fields.
- `ProcNum: i64` — token `0x04003cc9`, signature `060a`.
- `PatNum: i64` — token `0x04003cca`, signature `060a`.
- `AptNum: i64` — token `0x04003ccb`, signature `060a`.
- `OldCode: string` — token `0x04003ccc`, signature `060e`.
- `ProcDate: System.DateTime` — token `0x04003ccd`, signature `061180a1`.
- `ProcFee: f64` — token `0x04003cce`, signature `060d`.
- `Surf: string` — token `0x04003ccf`, signature `060e`.
- `ToothNum: string` — token `0x04003cd0`, signature `060e`.
- `ToothRange: string` — token `0x04003cd1`, signature `060e`.
- `Priority: i64` — token `0x04003cd2`, signature `060a`.
- `ProcStatus: OpenDentBusiness.ProcStat` — token `0x04003cd3`, signature `061197fc`.
- `ProvNum: i64` — token `0x04003cd4`, signature `060a`.
- `Dx: i64` — token `0x04003cd5`, signature `060a`.
- `PlannedAptNum: i64` — token `0x04003cd6`, signature `060a`.
- `PlaceService: OpenDentBusiness.PlaceOfService` — token `0x04003cd7`, signature `0611a550`.
- `Prosthesis: string` — token `0x04003cd8`, signature `060e`.
- `DateOriginalProsth: System.DateTime` — token `0x04003cd9`, signature `061180a1`.
- `ClaimNote: string` — token `0x04003cda`, signature `060e`.
- `DateEntryC: System.DateTime` — token `0x04003cdb`, signature `061180a1`.
- `ClinicNum: i64` — token `0x04003cdc`, signature `060a`.
- `MedicalCode: string` — token `0x04003cdd`, signature `060e`.
- `DiagnosticCode: string` — token `0x04003cde`, signature `060e`.
- `IsPrincDiag: bool` — token `0x04003cdf`, signature `0602`.
- `ProcNumLab: i64` — token `0x04003ce0`, signature `060a`.
- `BillingTypeOne: i64` — token `0x04003ce1`, signature `060a`.
- `BillingTypeTwo: i64` — token `0x04003ce2`, signature `060a`.
- `CodeNum: i64` — token `0x04003ce3`, signature `060a`.
- `CodeMod1: string` — token `0x04003ce4`, signature `060e`.
- `CodeMod2: string` — token `0x04003ce5`, signature `060e`.
- `CodeMod3: string` — token `0x04003ce6`, signature `060e`.
- `CodeMod4: string` — token `0x04003ce7`, signature `060e`.
- `RevCode: string` — token `0x04003ce8`, signature `060e`.
- `UnitQty: i32` — token `0x04003ce9`, signature `0608`.
- `BaseUnits: i32` — token `0x04003cea`, signature `0608`.
- `StartTime: i32` — token `0x04003ceb`, signature `0608`.
- `StopTime: i32` — token `0x04003cec`, signature `0608`.
- `DateTP: System.DateTime` — token `0x04003ced`, signature `061180a1`.
- `SiteNum: i64` — token `0x04003cee`, signature `060a`.
- `HideGraphics: bool` — token `0x04003cef`, signature `0602`.
- `CanadianTypeCodes: string` — token `0x04003cf0`, signature `060e`.
- `ProcTime: System.TimeSpan` — token `0x04003cf1`, signature `061180e9`.
- `ProcTimeEnd: System.TimeSpan` — token `0x04003cf2`, signature `061180e9`.
- `DateTStamp: System.DateTime` — token `0x04003cf3`, signature `061180a1`.
- `Prognosis: i64` — token `0x04003cf4`, signature `060a`.
- `DrugUnit: OpenDentBusiness.EnumProcDrugUnit` — token `0x04003cf5`, signature `0611a3cc`.
- `DrugQty: f32` — token `0x04003cf6`, signature `060c`.
- `UnitQtyType: OpenDentBusiness.ProcUnitQtyType` — token `0x04003cf7`, signature `0611a3d0`.
- `StatementNum: i64` — token `0x04003cf8`, signature `060a`.
- `IsLocked: bool` — token `0x04003cf9`, signature `0602`.
- `BillingNote: string` — token `0x04003cfa`, signature `060e`.
- `RepeatChargeNum: i64` — token `0x04003cfb`, signature `060a`.
- `DiagnosticCode2: string` — token `0x04003cfc`, signature `060e`.
- `DiagnosticCode3: string` — token `0x04003cfd`, signature `060e`.
- `DiagnosticCode4: string` — token `0x04003cfe`, signature `060e`.
- `Discount: f64` — token `0x04003cff`, signature `060d`.
- `SnomedBodySite: string` — token `0x04003d00`, signature `060e`.
- `ProvOrderOverride: i64` — token `0x04003d01`, signature `060a`.
- `IsDateProsthEst: bool` — token `0x04003d02`, signature `0602`.
- `IcdVersion: u8` — token `0x04003d03`, signature `0605`.
- `IsCpoe: bool` — token `0x04003d04`, signature `0602`.
- `SecUserNumEntry: i64` — token `0x04003d05`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x04003d06`, signature `061180a1`.
- `DateComplete: System.DateTime` — token `0x04003d07`, signature `061180a1`.
- `OrderingReferralNum: i64` — token `0x04003d08`, signature `060a`.
- `Note: string` — token `0x04003d09`, signature `060e`.
- `UserNum: i64` — token `0x04003d0a`, signature `060a`.
- `Signature: string` — token `0x04003d0b`, signature `060e`.
- `SigIsTopaz: bool` — token `0x04003d0c`, signature `0602`.
- `IsAdditional: bool` — token `0x04003d0d`, signature `0602`.
- `TaxAmt: f64` — token `0x04003d0e`, signature `060d`.
- `Urgency: OpenDentBusiness.ProcUrgency` — token `0x04003d0f`, signature `0611a3d4`.
- `DiscountPlanAmt: f64` — token `0x04003d10`, signature `060d`.
- `_priorityOrder: i32` — token `0x04003d11`, signature `0608`.

### OpenDentBusiness.ProcedureCode

TypeDef `0x020008f6`, row file offset `6809570`, 38 fields.
- `CodeNum: i64` — token `0x04003d21`, signature `060a`.
- `ProcCode: string` — token `0x04003d22`, signature `060e`.
- `Descript: string` — token `0x04003d23`, signature `060e`.
- `AbbrDesc: string` — token `0x04003d24`, signature `060e`.
- `ProcTime: string` — token `0x04003d25`, signature `060e`.
- `ProcCat: i64` — token `0x04003d26`, signature `060a`.
- `TreatArea: OpenDentBusiness.TreatmentArea` — token `0x04003d27`, signature `06119804`.
- `NoBillIns: bool` — token `0x04003d28`, signature `0602`.
- `IsProsth: bool` — token `0x04003d29`, signature `0602`.
- `DefaultNote: string` — token `0x04003d2a`, signature `060e`.
- `IsHygiene: bool` — token `0x04003d2b`, signature `0602`.
- `GTypeNum: i32` — token `0x04003d2c`, signature `0608`.
- `AlternateCode1: string` — token `0x04003d2d`, signature `060e`.
- `MedicalCode: string` — token `0x04003d2e`, signature `060e`.
- `IsTaxed: bool` — token `0x04003d2f`, signature `0602`.
- `PaintType: OpenDentBusiness.ToothPaintingType` — token `0x04003d30`, signature `0611987c`.
- `GraphicColor: System.Drawing.Color` — token `0x04003d31`, signature `06118165`.
- `LaymanTerm: string` — token `0x04003d32`, signature `060e`.
- `IsCanadianLab: bool` — token `0x04003d33`, signature `0602`.
- `PreExisting: bool` — token `0x04003d34`, signature `0602`.
- `BaseUnits: i32` — token `0x04003d35`, signature `0608`.
- `SubstitutionCode: string` — token `0x04003d36`, signature `060e`.
- `SubstOnlyIf: OpenDentBusiness.SubstitutionCondition` — token `0x04003d37`, signature `06119834`.
- `DateTStamp: System.DateTime` — token `0x04003d38`, signature `061180a1`.
- `IsMultiVisit: bool` — token `0x04003d39`, signature `0602`.
- `DrugNDC: string` — token `0x04003d3a`, signature `060e`.
- `RevenueCodeDefault: string` — token `0x04003d3b`, signature `060e`.
- `ProvNumDefault: i64` — token `0x04003d3c`, signature `060a`.
- `CanadaTimeUnits: f64` — token `0x04003d3d`, signature `060d`.
- `procCatDescript: string` — token `0x04003d3e`, signature `060e`.
- `IsRadiology: bool` — token `0x04003d3f`, signature `0602`.
- `DefaultClaimNote: string` — token `0x04003d40`, signature `060e`.
- `DefaultTPNote: string` — token `0x04003d41`, signature `060e`.
- `BypassGlobalLock: OpenDentBusiness.BypassLockStatus` — token `0x04003d42`, signature `0611a3dc`.
- `TaxCode: string` — token `0x04003d43`, signature `060e`.
- `PaintText: string` — token `0x04003d44`, signature `060e`.
- `AreaAlsoToothRange: bool` — token `0x04003d45`, signature `0602`.
- `DiagnosticCodes: string` — token `0x04003d46`, signature `060e`.

### OpenDentBusiness.ProcTP

TypeDef `0x020008f9`, row file offset `6809624`, 27 fields.
- `ProcTPNum: i64` — token `0x04003d53`, signature `060a`.
- `TreatPlanNum: i64` — token `0x04003d54`, signature `060a`.
- `PatNum: i64` — token `0x04003d55`, signature `060a`.
- `ProcNumOrig: i64` — token `0x04003d56`, signature `060a`.
- `ItemOrder: i32` — token `0x04003d57`, signature `0608`.
- `Priority: i64` — token `0x04003d58`, signature `060a`.
- `ToothNumTP: string` — token `0x04003d59`, signature `060e`.
- `Surf: string` — token `0x04003d5a`, signature `060e`.
- `ProcCode: string` — token `0x04003d5b`, signature `060e`.
- `Descript: string` — token `0x04003d5c`, signature `060e`.
- `FeeAmt: f64` — token `0x04003d5d`, signature `060d`.
- `PriInsAmt: f64` — token `0x04003d5e`, signature `060d`.
- `SecInsAmt: f64` — token `0x04003d5f`, signature `060d`.
- `PatAmt: f64` — token `0x04003d60`, signature `060d`.
- `Discount: f64` — token `0x04003d61`, signature `060d`.
- `Prognosis: string` — token `0x04003d62`, signature `060e`.
- `Dx: string` — token `0x04003d63`, signature `060e`.
- `ProcAbbr: string` — token `0x04003d64`, signature `060e`.
- `SecUserNumEntry: i64` — token `0x04003d65`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x04003d66`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x04003d67`, signature `061180a1`.
- `FeeAllowed: f64` — token `0x04003d68`, signature `060d`.
- `TaxAmt: f64` — token `0x04003d69`, signature `060d`.
- `ProvNum: i64` — token `0x04003d6a`, signature `060a`.
- `DateTP: System.DateTime` — token `0x04003d6b`, signature `061180a1`.
- `ClinicNum: i64` — token `0x04003d6c`, signature `060a`.
- `CatPercUCR: f64` — token `0x04003d6d`, signature `060d`.

### OpenDentBusiness.Recall

TypeDef `0x02000905`, row file offset `6809840`, 16 fields.
- `RecallNum: i64` — token `0x04003e5c`, signature `060a`.
- `PatNum: i64` — token `0x04003e5d`, signature `060a`.
- `DateDueCalc: System.DateTime` — token `0x04003e5e`, signature `061180a1`.
- `DateDue: System.DateTime` — token `0x04003e5f`, signature `061180a1`.
- `DatePrevious: System.DateTime` — token `0x04003e60`, signature `061180a1`.
- `RecallInterval: OpenDentBusiness.Interval` — token `0x04003e61`, signature `0611a2c0`.
- `RecallStatus: i64` — token `0x04003e62`, signature `060a`.
- `Note: string` — token `0x04003e63`, signature `060e`.
- `IsDisabled: bool` — token `0x04003e64`, signature `0602`.
- `DateTStamp: System.DateTime` — token `0x04003e65`, signature `061180a1`.
- `RecallTypeNum: i64` — token `0x04003e66`, signature `060a`.
- `DisableUntilBalance: f64` — token `0x04003e67`, signature `060d`.
- `DisableUntilDate: System.DateTime` — token `0x04003e68`, signature `061180a1`.
- `DateScheduled: System.DateTime` — token `0x04003e69`, signature `061180a1`.
- `Priority: OpenDentBusiness.RecallPriority` — token `0x04003e6a`, signature `061198d8`.
- `TimePatternOverride: string` — token `0x04003e6b`, signature `060e`.

### OpenDentBusiness.TreatPlan

TypeDef `0x0200092d`, row file offset `6810560`, 22 fields.
- `TreatPlanNum: i64` — token `0x04003fff`, signature `060a`.
- `PatNum: i64` — token `0x04004000`, signature `060a`.
- `DateTP: System.DateTime` — token `0x04004001`, signature `061180a1`.
- `Heading: string` — token `0x04004002`, signature `060e`.
- `Note: string` — token `0x04004003`, signature `060e`.
- `Signature: string` — token `0x04004004`, signature `060e`.
- `SigIsTopaz: bool` — token `0x04004005`, signature `0602`.
- `ResponsParty: i64` — token `0x04004006`, signature `060a`.
- `DocNum: i64` — token `0x04004007`, signature `060a`.
- `TPStatus: OpenDentBusiness.TreatPlanStatus` — token `0x04004008`, signature `0611a4b8`.
- `SecUserNumEntry: i64` — token `0x04004009`, signature `060a`.
- `SecDateEntry: System.DateTime` — token `0x0400400a`, signature `061180a1`.
- `SecDateTEdit: System.DateTime` — token `0x0400400b`, signature `061180a1`.
- `UserNumPresenter: i64` — token `0x0400400c`, signature `060a`.
- `TPType: OpenDentBusiness.TreatPlanType` — token `0x0400400d`, signature `0611a4bc`.
- `SignaturePractice: string` — token `0x0400400e`, signature `060e`.
- `DateTSigned: System.DateTime` — token `0x0400400f`, signature `061180a1`.
- `DateTPracticeSigned: System.DateTime` — token `0x04004010`, signature `061180a1`.
- `SignatureText: string` — token `0x04004011`, signature `060e`.
- `SignaturePracticeText: string` — token `0x04004012`, signature `060e`.
- `MobileAppDeviceNum: i64` — token `0x04004013`, signature `060a`.
- `ListProcTPs: System.Collections.Generic.List`1<OpenDentBusiness.ProcTP>` — token `0x04004014`, signature `06151280b90112a3e4`.

## Reproduction and verification

```sh
.research/venv/bin/python .research/extract-domain-metadata.py
```

Evidence JSON SHA-256: `2919e8812a4d6f0ddf476d4929e6788dad4b20269f62b4720c3a8ef43075bf7c`.
Extraction reported no unmatched requested types. Every field signature was decoded without unresolved or trailing-byte markers. This validates declaration extraction only; product behavior and database compatibility still require separate investigation.

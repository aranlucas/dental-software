# Enamel workflow comparison

Enamel is a local development app for a fictional practice. This comparison uses public product documentation to identify work a practice needs to do. A working local feature means the workflow can be exercised with a demo database. It does not establish implementation equivalence, regulatory readiness or a live service connection.

## Clinical care

| Public reference | What to try in Enamel | Boundary |
| --- | --- | --- |
| [Open Dental chart](https://www.opendental.com/manual/chart.html) and [Dentrix Ascend conditions](https://hsps.pro/DentrixAscend/Help/Linking_conditions_to_procedures.htm) | Open Chart, record tooth findings and periodontal measurements. In Exams & health, review conditions, medications and allergies. Sign an examination with linked findings and a visit. Add a correction as an addendum. Review or print the clinical timeline. | The signature records the signed-in staff identity. The app provides no clinical decision support. |
| [Open Dental referrals](https://opendental.com/manual/referrals.html) | Create an incoming or outgoing referral from an exam, print a letter and record contacts, report receipt and closure. | Printing leaves delivery to staff. |
| [CareStack clinical workflows](https://carestack.com/dental-software/features) | Use Specialty records for implants and lot numbers, prostheses, orthodontic visits, vital signs and prescription history. Corrections link to the original record. Track laboratory cases, forms and signatures in the patient record. | These are history entries. Electronic prescribing, pharmacy routing and device capture are unavailable. |
| [Dentrix alternative cases](https://hsps.pro/Dentrix/Help/mergedProjects/Treatment%20Planner/Treatment%20Plan%20Case%20Setup/Linking_alternate_cases.htm) and [Open Dental treatment plans](https://www.opendental.com/manual/treatmentplan.html) | Add planned procedures, choose **Treatment → Cases → New case**, compare alternatives and record the decision. Schedule accepted procedures by phase. | Insurance amounts on options are staff estimates. A named patient or representative decision can be recorded by staff or on an explicitly released portal case. It does not replace a signed consent form. |

A case uses unassigned planned procedures. Procedures already booked, queued or attached to an unresolved recall stay under those workflows. Presented care is held for review. A deferred case retains the hold and a follow-up date. Withdrawal releases the procedures. Acceptance releases only the chosen care for scheduling and marks the remaining procedures declined. Reconsideration needs a reason. Charges are posted on completion. Prior treatment and ledger entries are preserved.

## Schedule and inbox

- **Schedule → Daily huddle** shows active visits, operational flags, waiting patients, due follow-ups, assigned work and role-appropriate financial totals for the chosen date. The pending queue and open-claim totals span all dates. See the [Dentrix daily huddle scheduling report](https://hsps.pro/Dentrix/Help/mergedProjects/Dentrix%20Reports%20Reference/Dentrix_Reports_Reference/D_through_E/Daily_Huddle_Report_-_Scheduling.htm).
- **Chair view** lays visits out by room and local time. Select a visit for its actions or an open half hour to prefill a draft. Saving still checks working hours, conflicts and linked care. The waiting room keeps attendance and billing independent.
- **Inbox → Team tasks** supports patient-linked and unassigned tasks, staff ownership, due dates, priority and handoff history. **Outreach** brings together unconfirmed visits and recalls. A contact entry can change one visit's confirmation and assign a callback in a single transaction. An error leaves all three unchanged. See the [Open Dental communication log](https://www.opendental.com/manual/commlog.html).
- The administrative contact log and task list are visible across staff roles. Use the clinical chart for medical details. A phone, text, letter or email entry records activity by staff. It does not send anything.

## Local patient portal

The [CareStack patient portal](https://carestack.com/dental-software/features/patient-portal) and [Open Dental eClipboard](https://www.opendental.com/manual/eclipboardworkflow.html) informed the self-service workflows.

1. Select a fictional patient and open **Inbox → Patient portal** or **Patients → Patient portal**. Create blank intake or consent drafts in **Forms** first when needed. Choose **Create patient pass**.
2. Visits and portal messages are always included. Clinicians and administrators can select specific blank forms and one unresolved treatment case. An administrator can share the current balance, recent activity and the last three statement summaries. Front desk staff can issue passes and offer booking times without including clinical or account records.
3. Copy the pass before selecting **Sign out & open kiosk**. Paste the pass on the patient screen. For a second view on the same computer open the local portal from the staff sign-in page. The pass works once for ten minutes. Replacement and revocation end prior access. Sessions expire in twenty minutes and the kiosk signs out after five minutes of inactivity. Pass and session hashes live in temporary connection storage outside the backup. No credential goes in a URL.
4. Confirm a visit, check in on the appointment date or book one offered opening. Staff see the arrival in the waiting room. Shared openings are checked again at booking. A change request opens a message and leaves the visit in place.
5. Complete an assigned form or review a shared case. A typed attestation records a declared name. It does not verify identity. The case decision creates a team task and leaves treatment consent, scheduling and charges to their respective workflows. Only a pending case at its released revision can be accepted or declined.
6. Messages are administrative and visible to staff. A patient message creates a task. A staff reply requires explicit publication. No external delivery or card payment is performed. Choose **Finish & sign out** before returning the device.

This local demonstration provides no public patient-facing service. The tests use a private loopback server and fictitious records. Review [OWASP session management guidance](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html) before considering a connected deployment.

## Insurance operations

- **Claims → Preauthorizations** assembles an estimated date, payer, frozen procedure fees, supporting document references and a follow-up date. Record an information request, approval, partial approval, denial or withdrawal. A new claim captures still-valid references with matching services and coverage. A preauthorization is no guarantee of payment. See [Open Dental preauthorizations](https://www.opendental.com/Manual/preauth.html).
- **Unbilled** lists completed services by coverage. **Claim worklist** filters drafts, outstanding balances, follow-ups and unreconciled responses. Record payer inquiries, denials, appeals, resubmissions and resolution. Select drafts to review a batch, then record a submission made outside Enamel. A batch exports the reviewed data and an attachment manifest. An administrator selects the original documents. See [Open Dental claim submission](https://opendental.com/manual/claimsend.html) and [Dentrix Ascend claim history](https://hsps.pro/DentrixAscend/Help/Viewing_a_patient_s_claim_history.htm).
- For **Post remittance**, select submitted claims from one carrier. Enter the control total and each service's payment, write-off and deductible. A zero response records a breakdown without a receipt. An optional checkbox posts write-offs as separate negative adjustments. Credits are allocated to the open service charges up to the outstanding amount. Preview displays any unallocated credit. Confirm to commit the receipt, response and allocations together. Correct a posted amount with an adjustment or refund. Use the individual claim for supplemental payments. Compare [Dentrix insurance payments](https://hsps.pro/Dentrix/Help/Routines/Processing_insurance_payments_and_guarantor_payments.htm) and [Open Dental EOB details](https://opendental.com/manual/claimseraeobdetails.html).
- **Download JSON template** in the remittance editor and **Remittances → Load JSON** use an Enamel-specific file with integer cents. Import always opens a review. No X12, clearinghouse, payer network or bank connection is used. Reports and downloadable files contain fictional data only.

## Checkout and collections

- Open **Finance → Checkout** or **Account → Checkout**. Use **Record payment** to split a payment already received across members with the same guarantor. Apply each share to the oldest open items, choose charges or leave a credit. Check the before and after balances, then confirm. A receipt provides a print preview and JSON copy. Never enter card or bank details. The app does not process a payment. Compare [Open Dental payment splits](https://www.opendental.com/manual/payment.html).
- **Move credit** applies only to available patient payments or prior family credit up to the net credit balance. An offsetting pair of adjustments preserves total household debt and the original payment. The source allocation cannot be released a second time. New charges and credits stay on the individual member accounts.
- **Collections** tracks contact, payment promises, callbacks, holds and releases. The shared task contains no billing note or amount. An open statement hold prevents new individual statements and inclusion in a run, including when a promise is logged after the hold.
- **Statements** filters by outstanding balance, oldest open charge, patient status, open claims, payment plans and recent statements. One statement is saved per selected patient, with a separate printed page per statement. The run keeps a delivery history for staff to record manual actions. No email is sent. Compare [Open Dental batch billing](https://opendental.com/manual/billing.html).

## End of day and accounting

1. **Finance → Day close** lists charges, adjustments, collections, refunds, open visits, covered services without a claim and missing charges. Choose a service date and compare counted cash with the day's net cash. A variance, missing charge or revised closeout needs an explanation. Each review preserves a snapshot. Later activity displays a warning when you revisit the date. Compare [Dentrix Ascend end-of-day tasks](https://hsps.pro/DentrixAscend/Help/performing_end-of-day_tasks.htm).
2. In **Deposits**, choose receipts and refunds, enter the independently checked net amount and save a slip for printing. Household splits and payments from one remittance stay together. This posts from undeposited funds to a bank account in the local books. An administrator can void an uncleared slip in an open period. A dated reversing entry releases its receipts for a replacement slip. Compare [Open Dental deposit slips](https://opendental.com/Manual/depositslip.html).
3. **Books** shows the balance sheet, trial balance, net income and register. A debit is positive and a credit is negative in account balances. Each patient entry produces a pair of journal postings. Account receivables, undeposited funds, service income and patient adjustments accept these automated postings only. Administrators can create accounts, enter balanced journals, record opening balances and post reversals. See [Open Dental accounting](https://www.opendental.com/manual/accounting.html).
4. In **Reconcile**, select a bank and statement date. Mark cleared items, match the ending balance and confirm. The first opening balance is zero. Record initial funding in the journal. Further statements open with the last closing balance. Outstanding items carry forward. Locking prevents backdated posts to that bank. Compare [Open Dental reconciliation](https://www.opendental.com/manual/reconcile.html).

The practice books are a fictional single-currency exercise. They perform no transfers, account linking, financial filing or bank import. Billing staff can prepare deposits and day closeouts. Journal entry, void and bank reconciliation controls require an administrator.

## Practice workflows

| Comparison area | Local coverage and limits |
| --- | --- |
| [Open Dental family management](https://opendental.com/manual/family.html) | Patient search, duplicate review, direct guarantor families, demographic details, insurance enrollment history and family balances. |
| [Curve scheduling, charting, billing and imaging](https://www.curvedental.com/feature-overview) | Daily and weekly schedules, provider timing, rooms, working hours, blockouts, confirmations, recall, waitlists, imported images, document history and account statements. No direct sensor acquisition or cross-site synchronization. |
| [Open Dental practice management](https://opendental.com/Manual/manage.html) | Staff roles, practice tasks, audit history, downloadable backup, insurance estimates, manual claim tracking, payer outcomes, adjustments, payment plans, refunds and reports. |
| [Dentrix patient engagement](https://www.dentrix.com/dental-solutions/marketing-and-patient-experience/) and [CareStack patient portal](https://carestack.com/dental-software/features/patient-portal) | Check-in, released forms, attestation, an appointment offer, case decisions, portal messages and statement summaries work locally. Live message delivery, public booking and payment processing require connected services. |
| [Dentrix practice analytics](https://www.dentrix.com/dental-solutions/practice-data-and-analytics/) | Production and collection reports, account aging, recall and payment plans can be reviewed on fictional data. |

## Verification

The browser suite exercises the signed examination, referral, alternative presentation, deferral, acceptance, scheduling and billing path against a private demo server. Rust tests cover stale data, patient isolation, roles, rejected alternatives, shared procedures, duplicate completion and audit history. Run the commands in the project README.

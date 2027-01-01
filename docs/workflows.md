# Enamel workflow comparison

Enamel is a local development app for a fictional practice. This comparison uses public product documentation to identify work a practice needs to do. A working local feature means the workflow can be exercised with a demo database. It does not establish implementation equivalence, regulatory readiness or a live service connection.

## Clinical care

| Public reference | What to try in Enamel | Boundary |
| --- | --- | --- |
| [Open Dental chart](https://www.opendental.com/manual/chart.html) and [Dentrix Ascend conditions](https://hsps.pro/DentrixAscend/Help/Linking_conditions_to_procedures.htm) | Open Chart, record tooth findings and periodontal measurements. In Exams & health, review conditions, medications and allergies. Sign an examination with linked findings and a visit. Add a correction as an addendum. Review or print the clinical timeline. | The signature records the signed-in staff identity. The app provides no clinical decision support. |
| [Open Dental referrals](https://opendental.com/manual/referrals.html) | Create an incoming or outgoing referral from an exam, print a letter and record contacts, report receipt and closure. | Printing leaves delivery to staff. |
| [CareStack clinical workflows](https://carestack.com/dental-software/features) | Use Specialty records for implants and lot numbers, prostheses, orthodontic visits, vital signs and prescription history. Corrections link to the original record. Track laboratory cases, forms and signatures in the patient record. | These are history entries. Electronic prescribing, pharmacy routing and device capture are unavailable. |
| [Dentrix alternative cases](https://hsps.pro/Dentrix/Help/mergedProjects/Treatment%20Planner/Treatment%20Plan%20Case%20Setup/Linking_alternate_cases.htm) and [Open Dental treatment plans](https://www.opendental.com/manual/treatmentplan.html) | Add planned procedures, choose **Treatment → Cases → New case**, compare alternatives and record the decision. Schedule accepted procedures by phase. | Insurance amounts on options are staff estimates. A named patient or representative decision is recorded by staff. It does not replace a signed consent form. |

A case uses unassigned planned procedures. Procedures already booked, queued or attached to an unresolved recall stay under those workflows. Presented care is held for review. A deferred case retains the hold and a follow-up date. Withdrawal releases the procedures. Acceptance releases only the chosen care for scheduling and marks the remaining procedures declined. Reconsideration needs a reason. Charges are posted on completion. Prior treatment and ledger entries are preserved.

## Schedule and inbox

- **Schedule → Daily huddle** shows active visits, operational flags, waiting patients, due follow-ups, assigned work and role-appropriate financial totals for the chosen date. The pending queue and open-claim totals span all dates. See the [Dentrix daily huddle scheduling report](https://hsps.pro/Dentrix/Help/mergedProjects/Dentrix%20Reports%20Reference/Dentrix_Reports_Reference/D_through_E/Daily_Huddle_Report_-_Scheduling.htm).
- **Chair view** lays visits out by room and local time. Select a visit for its actions or an open half hour to prefill a draft. Saving still checks working hours, conflicts and linked care. The waiting room keeps attendance and billing independent.
- **Inbox → Team tasks** supports patient-linked and unassigned tasks, staff ownership, due dates, priority and handoff history. **Outreach** brings together unconfirmed visits and recalls. A contact entry can change one visit's confirmation and assign a callback in a single transaction. An error leaves all three unchanged. See the [Open Dental communication log](https://www.opendental.com/manual/commlog.html).
- The administrative contact log and task list are visible across staff roles. Use the clinical chart for medical details. A phone, text, letter or email entry records activity by staff. It does not send anything.

## Practice workflows

| Comparison area | Local coverage and limits |
| --- | --- |
| [Open Dental family management](https://opendental.com/manual/family.html) | Patient search, duplicate review, direct guarantor families, demographic details, insurance enrollment history and family balances. |
| [Curve scheduling, charting, billing and imaging](https://www.curvedental.com/feature-overview) | Daily and weekly schedules, provider timing, rooms, working hours, blockouts, confirmations, recall, waitlists, imported images, document history and account statements. No direct sensor acquisition or cross-site synchronization. |
| [Open Dental practice management](https://opendental.com/Manual/manage.html) | Staff roles, practice tasks, audit history, downloadable backup, insurance estimates, manual claim tracking, payer outcomes, adjustments, payment plans, refunds and reports. |
| [Dentrix patient engagement](https://www.dentrix.com/dental-solutions/marketing-and-patient-experience/) and [CareStack patient portal](https://carestack.com/dental-software/features/patient-portal) | Forms, attestations, recall and confirmation records run locally. Live message delivery, public booking and payment processing require connected services. |
| [Dentrix practice analytics](https://www.dentrix.com/dental-solutions/practice-data-and-analytics/) | Production and collection reports, account aging, recall and payment plans can be reviewed on fictional data. |

## Verification

The browser suite exercises the signed examination, referral, alternative presentation, deferral, acceptance, scheduling and billing path against a private demo server. Rust tests cover stale data, patient isolation, roles, rejected alternatives, shared procedures, duplicate completion and audit history. Run the commands in the project README.

"use strict";
window.enamelSearchModel = (() => {
  const flatten = (value) =>
    String(value ?? "")
      .normalize("NFKD")
      .replace(/\p{M}/gu, "")
      .toLowerCase()
      .replace(/[^\p{L}\p{N}@]+/gu, " ")
      .trim();
  const digits = (value) => String(value || "").replace(/\D/g, "");
  const terms = {
    "Setup guide": "getting started onboard office provider rooms checklist first visit",
    Offices: "location branch site rooms letterhead",
    "Visit types": "reasons appointment presets durations colors",
    "Chart buttons": "quick chart favorites preset multi-code group",
    "Procedure codes": "catalog import categories mapping hygiene timing",
    "Benefit years": "insurance plan rules substitutions downgrades allowed fees alternate benefits coverage limits category copayment",
    "Payer directory": "insurance carrier employer group plan policy member subscriber dependent enrollment roster",
    "Fee tools": "schedules prices rates pricing billed allowed import copy adjust compare",
    "Note templates": "clinical prompts soap phrases",
    "Staff schedule": "shifts leave availability roster",
    "Time clock": "attendance clock in out punch break",
    "Pay profiles": "provider payroll compensation tiers guarantee rates",
    "Provider A/R":
      "provider aging accounts receivable balance unapplied credits collections ratio production",
    "Provider pay": "gross net production applied income collection guarantee lab payroll estimate",
    "Time cards": "timesheet payroll hours approval",
    "Sign-in & sessions": "login logout password workstation security two factor authenticator mfa",
    "Permission groups": "security access staff restrictions roles rights",
    "Audit trail": "history access log activity",
    "Backup & recovery": "download restore backup database trial integrity",
    "Opening balances": "migration prior account credit debt debit import",
    "Care import": "migration procedures treatment appointments recall",
    "History import": "migration prior care chart history",
    "Practice transfer": "export data migration csv archive",
    "Patient import": "csv roster migration family transfer",
    "Record copies": "patient export archive release records documents",
    "Message results": "campaign engagement portal reads replies booking conversion outside deliveries",
    "Campaign results": "marketing ROI monthly spending campaign sources cost per lead patient acquisition conversion seen visits CAC return budget",
    "Referral analysis": "referring doctor first visit new patient marketing performance production collections sources",
    "Treatment results": "follow up return scheduled conversion booked fees attempts contacts",
    "Treatment outreach": "callbacks phone due follow up attempts unscheduled patient tasks",
    "Treatment finder":
      "unscheduled planned accepted procedures benefits remaining year end follow up",
    "Letter templates": "mail merge fields insert correspondence template",
    Letters: "patient letter document correspondence mail",
    Correspondence: "batch printing delivery letters envelopes labels",
    "Patient campaigns": "announcements bulk mail SMS email patient lists newsletters segment audience handoff",
    "Campaign preferences": "subscription permissions marketing announcements consent opt out unsubscribe text email portal pause",
    Households: "family accounts members household registration guarantor guarantors address",
    "Duplicate review": "match merge records duplicates contact comparison compare identity patients",
    "Patient lists": "cohorts contacts filters outreach",
    "Return list": "recalls reactivation lapsed overdue",
    "Group booking": "recurring families repeated series",
    "Patient booking": "self service online times portal",
    "Welcome passes": "new patient booking requests appointment first visit kiosk contact registration leads",
    "Fill openings": "short notice asap waitlist earlier hold",
    Reminders: "confirmations appointment messages",
    "Insurance cards":"plan enrollment front back copy billing release verified card images and documents",
    Eligibility: "insurance coverage compare benefits deductibles network import 270 271 electronic checks",
    "Coverage intake": "patient insurance card upload dental carrier subscriber member group enrollment review",
    Predeterminations: "benefits patient share coverage estimate pre treatment exclusions",
    "Status inquiries": "276 277 X212 status check follow up pending denial payer trace",
    "Claim files": "837D 837P 999 277CA response rejection edi interchange medical professional cross code modifier place of service",
    "Electronic advice": "ERA 835 EOB payer import remittance",
    Coordination: "COB secondary tertiary payers",
    "Report builder": "pivot custom analysis chart table",
    "Day close": "closeout closing reconcile bank cash register",
    Books: "accounting journal trial balance",
    "Compare & measure": "side by side annotations measurements x ray radiograph",
    "Camera": "clinical photography capture intraoral extraoral pictures photos live retake snapshot",
    "Image series": "radiographs x rays reports",
    "Prior care": "history historical completed procedures",
    Implants: "implant register lot abutment fixture device passport graft UDI",
    "Endodontic reviews":"root canal recall review priority schedule overdue visit outcome",
    "Surgical follow-up":"postop surgical reports missing signatures procedure callbacks post-op followups",
    "Visit callbacks":"night call list clinical patient follow-up contacts missed appointments",
    "Callback rules":"flag visit types appointment follow-up defaults",
    Pathology:"biopsy specimens oral pathology lab orders accession results",
    "Tissue reviews":"track oral lesions findings compare exams photos referral follow-up",
    "Pathology tracker":"oral biopsy specimen overdue accession dispatch pathology report",
    "Soft tissue":"oral mucosa screening lesions lip tongue soft tissue chart",
    "Finding terms":"exam descriptors soft tissue vocabulary clinical catalog",
    "Surgical panels": "recorded medications gas agents anesthetic formulation route discharge disposition questions",
    Surgery:"surgical procedure oral surgeon OMS anesthesia sedation preop anesthetic consent clearance monitoring record disposition discharge recovery Aldrete",
    Endodontics: "endo root canal pulp tests heat cold apical percussion endodontist",
    "Incoming summaries":"FHIR CCD C-CDA transfer receive reconcile documents",
    "Summary reviews":"FHIR CCD reconcile outside medical lists",
    Orthodontics: "braces ortho banding wires aligners visits retainer appliances",
    "Chart & history":"tooth numbering system labels FDI Palmer Universal Haderup lookup notation odontogram",
    "3D chart": "interactive tooth model odontogram arches rotation roots surfaces position three dimensional",
    "Quick chart": "teeth tooth odontogram surfaces batch progress treatment",
    "Medical lists": "allergies allergy medications reconciliation problem list alerts conditions",
    "Health summary": "after visit clinical summary encounter patient health handout care history print",
    "Patient instructions": "post-op post op handout aftercare home care visit letters",
    "Patient surveys": "questionnaire templates feedback visit ratings satisfaction recommendation",
    "Survey passes": "patient feedback kiosk invitation post visit survey",
    "Feedback review": "survey results follow up portal reply comment customer service inbox requests",
    "Survey invitations": "patient feedback requests opt in decline timing checkout satisfaction survey automation",
    "Survey results": "patient experience NPS recommendation CSAT satisfaction feedback comments",
    "Form languages": "translations Spanish bilingual wording intake consent questionnaire language interpreter",
    "Instruction templates": "post-op language procedure handouts aftercare",
    "Aftercare review": "post-op instructions callback follow up handout",
    "Clinical notes": "missing documentation incomplete clinical note task unsigned progress notes co-signatures providers unlinked",
    "Progress notes": "clinical notes sign off templates addendum",
    "Exams & health": "physical history health review signed examination SOAP",
    Prescriptions: "rx medication prescription history pharmacy renewal templates",
    "Rx review": "prescriptions medication renewal pharmacy refill review",
    "Vital signs":
      "vitals blood pressure bp weight height glucose heart rate pulse temperature oxygen bmi trends",
    "Specialty records": "implant orthodontic prescription vitals prosthesis",
    "Virtual visits": "patient video teledentistry remote visit room appointment consultation telehealth",
    "Daily huddle": "morning meetings schedule summary",
    Outreach: "recalls reminders confirmations followup short notice",
    "Time rules": "staff overtime wages weekend hours payroll rate hourly time card differential approval",
    "Pay periods": "team payroll status calendar weekly monthly check payday time cards submit",
    "Provider workload": "provider hours utilization unfilled capacity visiting chair minutes production doctor hygiene staffing schedule",
    "Office comparison": "region locations group multi practice clinics production collections revenue goals new patients chair occupancy",
    "Hours by office": "staff by location time clock shifts planned recorded approved payroll branch clinic leave",
    "Provider hours": "shift scheduler copy paste repeat day week room operatory calendar availability working hours holidays",
    Closures: "holiday office hours closed whole day partial close reopen exceptions annual practice clinic",
    "Compare openings": "available appointments slot chair times earliest all offices providers multi location room availability",
    Appointments: "calendar booking queue reschedule availability provider room",
    "Family & contacts": "relatives guardian emergency permissions flags alerts caregiver",
    Conversations:
      "inbox patient messages portal replies archive assign read unread threads private note",
    "Inquiry routing":"rules leads matching automatic assignment response ownership new patient",
    "First visits":"registered appointment tracking cancellations new patient intake missing reschedule no shows",
    "Inquiry results":"conversion reporting leads receipt response times acquisition targets performance clinic campaign",
    "Referred services": "referred procedures external requests referrals treatments sent outside completion provider tracking",
    "Referral intake": "outside provider referrals incoming dentist clinical review unlinked patient registration",
    "Referral follow-up": "specialist referrals receiving sending incoming outside consultations letters reports review",
    "Inquiries": "new patients prospects inquiries leads registration callers web requests acquisition referrals callbacks inbox",
    "Referral sources": "referred by specialist directory marketing acquisition source acknowledgment doctor thank you",
    "Representatives": "family portal pass authorized access proxy caregivers guardian billing scheduling representative",
    "Patient portal": "kiosk check in pass patient messaging",
    "Intake review": "demographics contact changes health history",
    Consents: "procedure consent treatment patient signature witness provider signed dental case option scheduled requirements missing rules",
    "Form packets": "paperwork bundle forms",
    Packets: "paperwork bundle forms",
    Gallery: "photos x-rays radiographs xray comparison image editor",
    "File intake": "patient uploads pending documents insurance card photo referral review",
    "Incoming files": "patient upload pending documents insurance card photo accept review",
    "File sharing":
      "share patient portal releases documents files download PDF attachment access image",
    Documents: "attachments upload pdf imaging images",
    Periodontal: "perio probing depths bleeding",
    Screenings: "periodontal screening sextant PSR BPE BEWE tooth wear",
    "Practice setup":
      "settings providers operatories backup security staff fees hours insurance templates",
    Directory: "patients demographics names address new registration",
    "Ortho claims": "orthodontic appliance placement remaining months periodic eligibility",
    "Ortho billing":
      "ortho orthodontic contract staged placement visits fee braces transfer debond",
    "Ledger & insurance":
      "balances receipts refunds bills claims payments benefits enrollments charges",
    "Claim worklist": "insurance carrier outstanding claims denial appeals",
    Remittances: "insurance payment posting explanation benefits EOB adjustments",
    "Visit checklists":
      "setup preparation custom steps appointment requirements specialty lead days",
    "Planned visits":
      "unscheduled planned appointment tracker ASAP visit queue booking pinboard sequence",
    "Visit sequences":
      "treatment cases phases planned visits handoff queue appointment interval order",
    "Visit preparation":
      "preparation checks pre-visit checklist huddle due forms incomplete patient tasks routing slips",
    "Visit checkout":
      "patient exit handoff front desk chair routing missing contact recall dismissal",
    "Payment worksheets":
      "outside recurring card EFT payment CSV batch authorization matching decline reconciliation import receipt",
    "Membership register":
      "members renewals savings history usage expiring in house discount report subscribers subscriptions dues",
    "Membership benefits":
      "membership enrollment allowance benefits savings self pay discount usage credit reverse",
    "DICOM studies":
      "dental X-ray xray DICOM IO DX intraoral import radiograph grayscale scan study",
    "Membership offers": "in house self pay club household savings discount join subscription",
    "Membership plans":
      "in house savings discount membership benefits fees caps code allowance simulation",
    "Payment requests": "deposit text to pay patient portal pay link payment inbox reconcile",
    "Outside payments":
      "recurring authorization external receipt failed declined installments processing",
    "Claim attachments": "claim supporting documentation images xray narrative periodontics EOB",
    "Attachment files":
      "claim support 275 824 response rejection 837D paired file delivery x12 test receipt",
    "Claim support": "clinical documents evidence claims request",
    "Claim requests": "assigned attachment review material",
    "Attachment rules": "payer plan procedure code checklist guideline",
    "Statement messages":
      "dunning aged billing payment reminders rules balance guarantor statements",
    "Billing cycles":
      "household grouped family statement billing type mail aging monthly guarantor balances due",
    "Family statements":
      "guarantor grouped bills family household statement runs billing cycles delivery",
    Receivables:
      "aging collections manager invoices promises to pay past due accounts receivable payment",
    "Plan manager": "installments payments overdue aging interest collections guarantor",
    Financing: "installments payment plans interest comparison schedule offers",
    Walkouts: "checkout visit statement receipt family daily charges",
    Checkout: "household payment transfer credit allocate balance",
    Procedures: "plans tooth fees chart codes",
    Cases: "treatment options estimates prices accept consent",
    "My work": "today dashboard overview open priorities my assignments urgent due overdue pending daily work",
    "Task lists": "unread watched followed tasks lists subscription personal work inbox reminder recurring repeat office routines calendar",
    "Team tasks": "task list assign urgent due",
    Supplies: "inventory lots supplier goods purchase orders",
    "Lab tracking":
      "shipment courier quality review return remake receipt delivery overdue follow-up",
    "Lab invoices": "receipt match laboratory statements fees expenses accounts payable",
    "Diagnosis coding":
      "diagnostic codes ICD-10 CM principal diagnosis service tooth claims procedure",
    "Diagnosis list": "ICD-10-CM code dictionary pick list terms",
    Dentition:
      "tooth status missing dentition unerupted extracted extraction primary mixed teeth chart reconciliation",
    Prostheses:
      "prosthesis dentures removable partial bridge crown pontics abutment guard retainer appliance replacement reline repair lab",
    "Lab cases": "case status tracking work order shade delivery history laboratory",
    "Lab services": "turnaround shade dental lab work orders price holidays delivery",
    "Instrument packs": "scan sterilization sterilisation trace autoclave patient pack barcode visit label",
    "Pack trace": "equipment autoclave hold failure exposure trace affected visits locate pack review removed recall",
    "Instrument loads": "sterilization sterilisation instrument scan record autoclave pack load review test hold barcode",
    "Instrument setup": "machine directory equipment instrument kit pack type serial cycle type",
    "Physical counts": "cycle count physical counts audit variance inventory stock shelf lot barcode count sheet supplies",
    "Office transfers": "transfer supplies dispatch request stock receive return shipment lot inventory location office shelf courier",
    "Office stock": "stock levels restock shelves targets reorder purchasing inventory location branch transfer",
    "Product notices": "recall stock hold serial lot recall affected patients manufacturer trace",
    "Checkout report":
      "workflow compliance visit routing duration waiting time operations check out tasks exceptions",
    "Payment credits": "patient unapplied income cash manual payment splits",
    "Overdue charges": "billing fees apply monthly finance interest late charges family accounts",
    "Charge rules": "billing late fees household percentage finance charge rules flat",
    "Credit manager":
      "unapplied credits unearned income allocate oldest payment splits receipt balance",
    "Income allocation":
      "provider production collections allocated income unearned unapplied credits prepayments receipts cash transfers deposit",
    Performance: "analytics production collections goals reports",
  };
  const patientIndex = (person) => {
    const d = String(person.dob || "").split("-");
    const fields = [
      person.name,
      person.preferred_name,
      person.first_name,
      person.last_name,
      person.email,
      person.dob,
      person.phone,
      person.mobile_phone,
      person.home_phone,
      person.work_phone,
      person.city,
      person.postal_code,
      person.address,
      person.address2,
      person.region,
    ];
    return {
      kind: "patient",
      key: `#${person.id}`,
      person,
      heading: person.name,
      normalized: flatten(person.name),
      haystack: flatten(fields.filter(Boolean).join(" ")),
      numbers: [...fields.slice(6, 10), person.dob, d.length === 3 ? d[1] + d[2] + d[0] : ""]
        .map(digits)
        .filter(Boolean),
    };
  };
  const routeIndex = (route) => ({
    ...route,
    kind: "route",
    heading: route.primary ? route.tab : route.label,
    normalized: flatten(route.primary ? route.tab : route.label),
    haystack: flatten(
      [route.tab, route.label, terms[route.tab], terms[route.label]].filter(Boolean).join(" "),
    ),
  });
  function rank(item, tokens, q, raw, num) {
    if (raw.startsWith("#")) return item.kind === "patient" && item.key === raw ? 0 : Infinity;
    const name = item.normalized ?? flatten(item.heading);
    if (name === q) return 0;
    if (item.kind === "patient" && String(item.person.id) === q) return 1;
    if (name.startsWith(q)) return 2;
    if (item.kind === "patient" && num.length >= 3 && item.numbers.some((v) => v.includes(num)))
      return 3;
    if (!tokens.every((t) => item.haystack.includes(t))) return Infinity;
    if (tokens.every((t) => name.includes(t))) return 3;
    return item.kind === "patient" ? 5 : 6;
  }
  const numberQuery = (raw) => (/^[\d\s./()+-]+$/.test(raw) ? digits(raw) : "");
  function matches(value) {
    const raw = value.trim();
    if (!raw) return () => true;
    const q = flatten(raw),
      tokens = q.split(" "),
      num = numberQuery(raw);
    return (item) => !!q && Number.isFinite(rank(item, tokens, q, raw, num));
  }
  const search = (index, value, limit = 40) => {
    const raw = value.trim(),
      q = flatten(raw);
    if (!q) return [];
    const tokens = q.split(" "),
      num = numberQuery(raw);
    return index
      .map((item) => [item, rank(item, tokens, q, raw, num)])
      .filter(([, score]) => Number.isFinite(score))
      .sort(
        ([a, ai], [b, bi]) =>
          ai - bi || a.heading.localeCompare(b.heading) || a.key.localeCompare(b.key),
      )
      .slice(0, limit)
      .map(([item]) => item);
  };
  return { patientIndex, routeIndex, search, matches };
})();

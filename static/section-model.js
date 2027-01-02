"use strict";
const sectionDirectory = (() => {
  const groups = {
    Supplies: [
      ["Inventory", ["Inventory", "Office stock", "Office transfers", "Physical counts", "Movement log", "Product notices"]],
      ["Purchasing", ["Suppliers", "Orders", "Invoices"]],
      ["Instruments", ["Instrument loads", "Pack trace", "Instrument setup"]],
      ["Laboratory", ["Lab work", "Lab tracking", "Lab services"]],
    ],
    Manage: [
      [
        "Offices & appointments",
        ["Practice setup", "Setup guide", "Offices", "Visit types", "Visit checklists", "Inquiry routing"],
      ],
      ["Team & hours", ["Provider hours", "Staff schedule", "Time clock", "Time cards", "Hours by office", "Pay periods", "Time rules", "Pay profiles"]],
      ["Security", ["Sign-in & sessions", "Permission groups", "Audit trail"]],
      [
        "Clinical setup",
        [
          "Diagnosis list",
          "Chart buttons",
          "Note templates",
          "Instruction templates",
          "Surgical panels",
          "Finding terms",
          "Callback rules",
          "Patient surveys",
          "Survey invitations",
          "Letter templates",
        ],
      ],
      ["Codes & coverage", ["Procedure codes", "Fee tools", "Membership plans", "Payer directory", "Benefit years"]],
      [
        "Import & recovery",
        [
          "Patient import",
          "Opening balances",
          "Care import",
          "History import",
          "Practice transfer",
          "Backup & recovery",
        ],
      ],
    ],
    Schedule: [
      ["Today", ["Appointments", "Chair view", "Compare openings", "Waiting room", "Virtual visits", "Visit checkout", "Daily huddle"]],
      ["Booking", ["Closures", "Group booking", "Patient booking", "Welcome passes", "First visits", "Fill openings", "Planned visits"]],
      [
        "Preparation & follow-up",
        ["Visit preparation", "Eligibility", "Coverage intake", "Coverage review", "Recall center"],
      ],
    ],
    Chart: [
      [
        "Records",
        [
          "Chart & history",
          "3D chart",
          "Dentition",
          "Diagnosis coding",
          "Quick chart",
          "Prior care",
          "Progress notes",
          "Claim support",
          "Patient instructions",
          "Health summary",
          "Incoming summaries",
        ],
      ],
      [
        "Clinical",
        [
          "Exams & health",
          "Medical lists",
          "Vital signs",
          "Prescriptions",
          "Periodontal",
          "Screenings",
          "Surgery",
          "Endodontics",
          "Pathology",
          "Soft tissue",
          "Orthodontics",
          "Implants",
          "Prostheses",
          "Specialty records",
          "Lab cases",
        ],
      ],
      ["Care team", ["Contacts", "Referrals", "Materials", "Instrument packs"]],
    ],
    Patients: [
      ["Patients", ["Directory", "Overview", "Patient lists", "Households", "Duplicate review", "Home office", "Letters", "Referral sources","Campaign preferences"]],
      ["Access & intake", ["Family & contacts", "Representatives", "Patient portal", "Intake", "Record copies"]],
    ],
    Claims: [
      [
        "Claims",
        [
          "Claim worklist",
          "Claim attachments",
          "Attachment files",
          "Attachment rules",
          "Unbilled",
          "Preauthorizations",
          "Predeterminations",
          "Ortho claims",
          "Coordination",
        ],
      ],
      [
        "Files & payments",
        ["Batches", "Claim files", "Status inquiries", "Electronic advice", "Remittances"],
      ],
    ],
    Inbox: [
      [
        "Team",
        [
          "Team tasks",
          "My work",
          "Task lists",
          "Note review",
          "Claim requests",
          "Aftercare review",
          "Rx review",
          "Endodontic reviews",
          "Surgical follow-up",
          "Pathology tracker",
          "Tissue reviews",
          "Visit callbacks",
          "Summary reviews",
          "Referral intake",
          "Referral follow-up",
          "Referred services",
          "Imaging review",
          "Intake review",
          "File intake",
        ],
      ],
      [
        "Patient communication",
        [
          "Inquiries",
          "Outreach",
          "Patient portal",
          "Reminders",
          "Return list",
          "Contact log",
          "Treatment outreach",
          "Correspondence",
          "Conversations",
          "Survey passes",
          "Patient campaigns",
          "Feedback review",
        ],
      ],
    ],
    Reports: [
      [
        "Reports",
        [
          "Practice reports",
          "Report builder",
          "Performance",
          "Office comparison",
          "Income allocation",
          "Provider A/R",
          "Provider pay",
          "Goals",
        ],
      ],
      [
        "Patient care",
        [
          "Chair capacity",
          "Provider workload",
          "Checkout report",
          "Clinical notes",
          "Treatment follow-up",
          "Treatment finder",
          "Treatment results",
          "Referral analysis",
          "Inquiry results",
          "Campaign results",
          "Message results",
          "Survey results",
        ],
      ],
    ],
    Finance: [
      [
        "Accounts",
        [
          "Checkout",
          "Visit checkout",
          "Walkouts",
          "Statements",
          "Credit manager",
          "Billing cycles",
          "Statement messages",
          "Overdue charges",
          "Charge rules",
          "Family statements",
          "Collections",
          "Receivables",
          "Plan manager",
          "Membership offers",
          "Membership register",
          "Payment requests",
          "Outside payments",
          "Payment worksheets",
          "Payables",
          "Lab invoices",
        ],
      ],
      ["Practice accounting", ["Day close", "Deposits", "Books", "Reconcile"]],
    ],
  };
  function organize(tab, routes) {
    const available = new Map(routes.filter((r) => r.tab === tab).map((r) => [r.label, r]));
    const result = [];
    for (const [name, labels] of groups[tab] || []) {
      const entries = labels.map((label) => available.get(label)).filter(Boolean);
      entries.forEach((r) => available.delete(r.label));
      if (entries.length) result.push({ name, entries });
    }
    if (available.size)
      result.push({ name: result.length ? "More" : tab, entries: [...available.values()] });
    return result;
  }
  const valid = (list, label) => (list.some((s) => s.label === label) ? label : "");
  return Object.freeze({ organize, valid });
})();
if (typeof module !== "undefined") module.exports = sectionDirectory;

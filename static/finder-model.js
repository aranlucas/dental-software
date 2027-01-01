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
    "Quick chart": "teeth tooth odontogram surfaces batch progress treatment",
    "Medical lists": "allergies allergy medications reconciliation problem list alerts conditions",
    "Progress notes": "clinical notes sign off templates addendum",
    "Exams & health": "physical history health review signed examination SOAP",
    "Specialty records": "implant orthodontic prescription vitals prosthesis",
    "Daily huddle": "morning meetings schedule summary",
    Outreach: "recalls reminders confirmations followup short notice",
    Appointments: "calendar booking queue reschedule availability provider room",
    "Family & contacts": "relatives guardian emergency permissions flags alerts caregiver",
    "Patient portal": "kiosk check in pass patient messaging",
    "Intake review": "demographics contact changes health history",
    "Form packets": "paperwork bundle forms",
    Packets: "paperwork bundle forms",
    Gallery: "photos x-rays radiographs xray comparison image editor",
    Documents: "attachments upload pdf imaging images",
    Periodontal: "perio probing depths bleeding",
    "Practice setup":
      "settings providers operatories backup security staff fees hours insurance templates",
    Directory: "patients demographics names address new registration",
    "Ledger & insurance":
      "balances receipts refunds bills claims payments benefits enrollments charges",
    "Claim worklist": "insurance carrier outstanding claims denial appeals",
    Remittances: "insurance payment posting explanation benefits EOB adjustments",
    Checkout: "household payment transfer credit allocate balance",
    Procedures: "plans tooth fees chart codes",
    Cases: "treatment options estimates prices accept consent",
    "Team tasks": "task list assign urgent due",
    Supplies: "inventory lots supplier goods purchase orders",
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
    ];
    return {
      kind: "patient",
      key: `#${person.id}`,
      person,
      heading: person.name,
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
    haystack: flatten(
      [route.tab, route.label, terms[route.tab], terms[route.label]].filter(Boolean).join(" "),
    ),
  });
  function rank(item, tokens, q, raw) {
    if (raw.startsWith("#")) return item.kind === "patient" && item.key === raw ? 0 : Infinity;
    const name = flatten(item.heading);
    if (name === q) return 0;
    if (item.kind === "patient" && String(item.person.id) === q) return 1;
    if (name.startsWith(q)) return 2;
    if (item.kind === "patient" && /^[\d\s./()+-]+$/.test(raw)) {
      const n = digits(raw);
      if (n.length >= 3 && item.numbers.some((v) => v.includes(n))) return 3;
    }
    if (!tokens.every((t) => item.haystack.includes(t))) return Infinity;
    if (tokens.every((t) => name.includes(t))) return 3;
    return item.kind === "patient" ? 5 : 6;
  }
  const search = (index, value, limit = 40) => {
    const raw = value.trim(),
      q = flatten(raw);
    if (!q) return [];
    const tokens = q.split(" ");
    return index
      .map((item) => [item, rank(item, tokens, q, raw)])
      .filter(([, score]) => Number.isFinite(score))
      .sort(
        ([a, ai], [b, bi]) =>
          ai - bi || a.heading.localeCompare(b.heading) || a.key.localeCompare(b.key),
      )
      .slice(0, limit)
      .map(([item]) => item);
  };
  return { patientIndex, routeIndex, search };
})();

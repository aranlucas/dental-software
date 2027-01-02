"use strict";
(() => {
  const { section, role, button: b, actions, facts, notice, paper, action } = workspace;
  const clinical = () => role("admin", "clinician", "read_only"),
    finances = () => role("admin", "billing", "read_only");
  const when = (visit) => visit.start.slice(0, 16).replace("T", " · ");
  const line = (label, value, sub, href) =>
    `<button type="button" class="ov-line" data-work="${esc(href)}"><span><b>${esc(label)}</b><small>${esc(sub)}</small></span><strong>${esc(value)}</strong><span aria-hidden="true">›</span></button>`;
  const launch = (tab, label = "") => `jump:${tab}:${patientId}:${label}`;
  const sorted = (items, field) => items.slice().sort((a, b) => a[field].localeCompare(b[field]));
  const human = (value) => String(value || "").replaceAll("_", " ");
  const detail = (p) =>
    facts({
      Phone: p.mobile_phone || p.phone || "No phone on file",
      Email: p.email || "No email on file",
      Address: [p.address, p.address2, p.city, p.region, p.postal_code].filter(Boolean).join(", "),
      Language: p.language,
      "Preferred contact": human(p.contact_preference),
      "Text consent": p.consent_text || "Unknown",
      Guarantor: patient(p.guarantor_id)?.name || "Self",
      Provider: p.primary_provider,
    });
  function followUp() {
    const tasks = sorted(
      related("tasks").filter((t) => t.status !== "done"),
      "due_date",
    );
    const recalls = sorted(
      related("recalls").filter((r) => r.status === "due"),
      "due_date",
    );
    const requests = [...related("contact_intakes"), ...related("health_intakes")].filter(
      (r) => r.status === "pending",
    );
    const forms = related("patient_forms").filter((f) => f.status === "draft");
    const team = role("read_only") ? launch("Inbox") : `task-edit:${tasks[0]?.id}`;
    const follow = [
      requests.length
        ? line(
            "Intake reviews",
            requests.length,
            "Patient submitted changes",
            launch("Patients", "Intake"),
          )
        : "",
      tasks.length
        ? line("Team tasks", tasks.length, `${tasks[0].due_date} · ${tasks[0].title}`, team)
        : "",
      recalls.length
        ? line(
            "Recall",
            recalls.length,
            `${recalls[0].due_date} · ${recalls[0].kind}`,
            launch("Inbox", "Outreach"),
          )
        : "",
      forms.length
        ? line("Unsigned forms", forms.length, forms[0].template_snapshot.title, launch("Forms"))
        : "",
      clinical() && window.enamelMedical?.due(patientId, localDate())
        ? line(
            "Medical lists",
            "Due",
            "Review the current entries",
            launch("Chart", "Medical lists"),
          )
        : "",
    ].filter(Boolean);
    return panel(
      "Follow-up",
      follow.join("") || notice("No open tasks, requests or recalls in the available records."),
    );
  }
  function care() {
    const last = related("examinations").sort((a, b) => b.exam_date.localeCompare(a.exam_date))[0],
      plans = related("treatment_cases").filter((t) =>
        ["presented", "deferred"].includes(t.status),
      ),
      procedures = related("procedures").filter((p) => ["planned", "accepted"].includes(p.status));
    const review = related("health_reviews").at(-1),
      note = related("signed_notes").at(-1),
      images = related("documents");
    const alerts = window.enamelMedical?.alertText(current());
    return panel(
      "Clinical record",
      (alerts ? `<div class="ov-alert">${esc(alerts)}</div>` : "") +
        line(
          "Exams & health",
          last?.exam_date || "Open",
          review ? `Health review · ${review.reviewed_on}` : "No health review",
          launch("Chart", "Exams & health"),
        ) +
        line(
          "Treatment",
          procedures.length,
          `${plans.length} cases awaiting a decision`,
          launch("Treatment", "Cases"),
        ) +
        line(
          "Progress notes",
          related("signed_notes").length,
          note ? `${note.service_date} · ${note.title}` : "No signed note on file",
          launch("Chart", "Progress notes"),
        ) +
        line(
          "Documents",
          images.length,
          "Patient files and imaging",
          launch("Imaging", "Documents"),
        ),
      b("View chart", launch("Chart")),
    );
  }
  function account() {
    const amount = related("ledger")
      .filter((l) => (l.service_date || l.created_at.slice(0, 10)) <= localDate())
      .reduce((s, l) => s + l.amount_cents, 0);
    const open = related("claims").filter(
      (c) => !["received", "void", "voided"].includes(c.status),
    );
    const plans = related("enrollments").filter(
      (e) =>
        e.status !== "inactive" &&
        (!e.effective_date || e.effective_date <= localDate()) &&
        (!e.end_date || e.end_date >= localDate()),
    );
    return panel(
      "Account & coverage",
      line(
        "Ledger balance",
        money(amount),
        `As of ${localDate()} · All payers`,
        launch("Account"),
      ) +
        line("Coverage", plans.length, "Review enrollments and benefits", launch("Account")) +
        line("Open claims", open.length, "Open the practice worklist", launch("Claims")),
      b("Go to checkout", launch("Finance", "Checkout")),
    );
  }
  function visits(all, print = false) {
    return table(
      print ? ["Date", "Visit", "Provider", "Status"] : ["Date", "Visit", "Provider", "Status", ""],
      all.map((a) =>
        row([
          esc(when(a)),
          `<b>${esc(a.reason || "Visit")}</b><small>${esc(a.operatory)}</small>`,
          esc(a.provider),
          badge(a.status),
          ...(!print
            ? [
                ["cancelled", "broken"].includes(a.status)
                  ? b("Show day", `ov-day:${a.id}`)
                  : b("Locate visit", `ov-day:${a.id}`),
              ]
            : []),
        ]),
      ),
    );
  }
  function recent() {
    const contacts = related("communications").slice(-3).reverse();
    return panel(
      "Recent conversations",
      contacts.length
        ? contacts
            .map(
              (c) =>
                `<div class="ov-contact"><small>${esc(date(c.created_at))} · ${esc(human(c.channel))} · ${esc(c.direction)}</small><b>${esc(c.subject)}</b><p>${esc((c.body || "").slice(0, 140))}${c.body?.length > 140 ? "…" : ""}</p></div>`,
            )
            .join("")
        : notice("No contact log entries for this patient."),
      b("Contact history", launch("Chart", "Contacts")),
    );
  }
  function overview() {
    const p = current();
    if (!p) return notice("Choose a patient to see the overview.");
    const list = sorted(related("appointments"), "start");
    const today = localDate(),
      upcoming = list.filter(
        (a) =>
          a.end.slice(0, 10) >= today && !["completed", "cancelled", "broken"].includes(a.status),
      ),
      a = upcoming[0];
    const prior = list.filter((v) => !upcoming.includes(v)).reverse(),
      home = window.enamelOffice.home(p.id);
    return (
      `<section class="ov-heading">
     <div><small>Patient #${p.id} · ${esc(p.status)}${home?.site_id ? " · " + esc(window.enamelOffice.siteName(home.site_id)) : ""}</small><h2>${esc(p.name)}${p.preferred_name ? ` <span>(${esc(p.preferred_name)})</span>` : ""}</h2><p>${esc([p.dob, patientAge(p.dob), p.primary_provider].filter(Boolean).join(" · ") || "No birth date recorded")}</p></div>
     ${actions(b("Visit summary", "overview-visits"), !role("read_only") ? b("Log contact", `contact:${p.id}`) : "", role("admin", "clinician", "receptionist") ? btn("Book appointment", "appointment") : "")}
     </section>` +
      `<div class="ov-grid"><div>
       <section class="ov-next"><div><small>${a ? "Next visit" : "Schedule"}</small><h3>${a ? esc(when(a)) : "No upcoming visit"}</h3>${a ? `<p>${esc(a.reason)}</p><p>${esc(a.provider)} · ${esc(a.operatory)} · ${esc(a.status)}</p>` : "<p>Check upcoming care and recall dates.</p>"}</div>${a ? b("Open visit", `ov-day:${a.id}`) : b("See schedule", launch("Schedule"))}</section>
       ${window.enamelPhotos?.overview(p) || ""}${followUp()}${panel("Patient details", `<div class="body">${detail(p)}</div>`, b("Family and contacts", launch("Patients", "Family & contacts")))}
       ${recent()}</div><div>
       ${clinical() ? care() : ""}${finances() ? account() : ""}${panel("Visits", list.length ? visits([...upcoming, ...prior].slice(0, 6)) : notice("No visits on file."), list.length > 6 ? b("All visits", "overview-visits") : "")}</div></div>`
    );
  }
  section("Patients", "Directory", "Overview", overview);
  action("overview-visits", () => {
    const p = current(),
      all = sorted(related("appointments"), "start").reverse();
    paper(
      "Visit summary",
      `<article><h1>${esc(p.name)}</h1><p>Visit summary · Patient #${p.id} · ${localDate()}</p>${detail(p)}<h2>Appointments</h2>${visits(all, true)}</article>`,
    );
  });
})();

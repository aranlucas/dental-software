"use strict";
(() => {
  const {
    records: rows,
    byId: get,
    role,
    action,
    section,
    dialog,
    button: b,
    check,
    confirm,
    select,
    actions,
    notice,
    note,
    events,
    paper,
    facts,
  } = workspace;
  const editor = () => role("admin", "receptionist", "billing", "clinician");
  const permissions = {
    emergency: "Emergency contact",
    scheduling: "Appointment coordination",
    billing: "Billing contact",
    caregiver: "Caregiver",
    guardian: "Guardian",
  };
  const pages = {
    Patients: "Patients",
    Schedule: "Schedule and huddle",
    Chart: "Chart, treatment and imaging",
    Account: "Account",
  };
  const dates = (r) => `${r.starts_on} – ${r.ends_on || "open"}`;
  const status = (r, when = localDate()) =>
    r.status !== "active"
      ? r.status
      : r.starts_on > when
        ? "upcoming"
        : r.ends_on && r.ends_on < when
          ? "expired"
          : "active";
  const household = () => {
    const p = current();
    return rows("patients").filter((r) => (r.guarantor_id || r.id) === (p.guarantor_id || p.id));
  };
  const existing = (id) =>
    rows("patients")
      .filter((p) => p.id !== Number(id) && !["archived", "deceased"].includes(p.status))
      .sort((a, b) => a.name.localeCompare(b.name));
  const flags = (pid, surface, date = localDate()) =>
    rows("practice_flags")
      .filter(
        (r) =>
          r.patient_id === Number(pid) && r.pages.includes(surface) && status(r, date) === "active",
      )
      .reverse()
      .sort((a, b) => a.priority.localeCompare(b.priority));
  const readers = (r) => rows("flag_reads").filter((a) => a.flag_id === r.id);
  const read = (r) =>
    readers(r).some((a) => a.recorded_by.id === window.enamelStaff?.id && a.day === localDate());
  const mayClose = (r) => role("admin") || (editor() && r.recorded_by.id === window.enamelStaff.id);
  const brief = (r, buttons = true) => {
    const ack = read(r);
    return `<div class="rel-note ${r.priority === "important" && !ack ? "rel-urgent" : ""}">
   <div><b>${esc(r.title)}</b><small>${r.priority === "important" ? "Important · " : ""}${ack ? "Acknowledged today" : esc(dates(r))}</small>
    <p>${esc(r.body)}</p></div>
    ${buttons ? actions(!ack && editor() ? b("Mark reviewed", `rel-ack:${r.id}`) : "", b("Alert details", `rel-flag-detail:${r.id}`)) : ""}</div>`;
  };
  function banner(name) {
    const surface = ["Treatment", "Imaging"].includes(name) ? "Chart" : name;
    if (!current() || !Object.hasOwn(pages, surface)) return "";
    const alerts = flags(patientId, surface);
    return !alerts.length
      ? ""
      : `<section class="rel-alerts" aria-label="Office alerts for ${esc(current().name)}"><b>${esc(current().name)} · Office alerts</b>${alerts.map((r) => brief(r)).join("")}</section>`;
  }
  function schedule(pid) {
    const p = patient(Number(pid));
    if (!p) return "";
    const f = flags(p.id, "Schedule");
    return f.length
      ? `<div class="rel-alerts"><b>${esc(p.name)} · Office alerts</b>${f.map((r) => brief(r, false)).join("")}</div>`
      : "";
  }
  window.enamelPeople = { banner, flags, schedule };
  document.addEventListener("change", (e) => {
    if (e.target.matches('#fields [name="patient_id"]')) {
      const target = $("#fields #rel-booking");
      if (target) target.innerHTML = schedule(e.target.value);
    }
  });
  function directory() {
    const p = current();
    if (!p) return notice("Select a patient in the header.");
    const contacts = related("patient_contacts").reverse(),
      active = contacts.filter((r) => status(r) === "active");
    const members = household();
    const data = (contacts) =>
      table(
        ["Contact", "Permissions and roles", "Phone and email", "Effective", ""],
        contacts.map((r) =>
          row([
            `<b>${esc(r.name)}</b><small>${esc(r.relationship)}</small>${r.relative_id ? `<small>Patient #${r.relative_id}</small>` : ""}`,
            r.permissions.map((k) => `<div>${esc(permissions[k])}</div>`).join(""),
            `${esc(r.phone)}<small>${esc(r.email)}</small>`,
            `${badge(status(r))}<small>${esc(dates(r))}</small>`,
            actions(
              editor() &&
                status(r) === "active" &&
                r.permissions.some((k) => ["billing", "scheduling", "emergency"].includes(k))
                ? b("Log conversation", `contact:${p.id}::relative:${r.id}`)
                : "",
              b("Contact details", `rel-detail:${r.id}`),
              editor() && r.status === "active"
                ? b("Revise", `rel-edit:${r.id}`) + b("Revoke", `rel-revoke:${r.id}`)
                : "",
            ),
          ]),
        ),
      );
    const other = contacts.filter((r) => status(r) !== "active");
    const alertRows = related("practice_flags").reverse();
    return (
      toolbar(
        "Family & contacts",
        `${esc(p.name)} · Contact permissions are recorded separately from financial responsibility.`,
        editor() ? b("Add contact", "rel-edit", "") : "",
      ) +
      panel(
        "Current contacts",
        active.length
          ? data(active)
          : notice(
              "No current contacts recorded. Add an emergency contact, guardian or person who coordinates visits.",
            ),
        active.length ? b("Print directory", "rel-print") : "",
      ) +
      (other.length
        ? panel(
            "Prior and future contacts",
            `<details class="work-details"><summary>${other.length} contact records</summary>${data(other)}</details>`,
          )
        : "") +
      panel(
        "Office alerts",
        alertRows.length
          ? table(
              ["Alert", "Visible in", "Dates", "State", ""],
              alertRows.map((r) =>
                row([
                  `<strong>${esc(r.title)}</strong><small>${esc(r.recorded_by.name)}</small>`,
                  r.pages.map((k) => esc(pages[k])).join(" · "),
                  esc(dates(r)),
                  badge(status(r)),
                  actions(
                    b("Review history", `rel-flag-detail:${r.id}`),
                    mayClose(r) && r.status === "active"
                      ? b("Close alert", `rel-close:${r.id}`)
                      : "",
                  ),
                ]),
              ),
            )
          : notice(
              "Show administrative reminders in selected workspaces for this patient or named family members.",
            ),
        editor() ? b("Create office alert", "rel-flag") : "",
      ) +
      panel(
        "Guarantor family",
        table(
          ["Patient", "Role", "Current phone", ""],
          members.map((r) =>
            row([
              person(r),
              r.guarantor_id ? "Dependent" : "Guarantor",
              esc(r.phone),
              actions(
                r.id !== patientId
                  ? b("View family", `jump:Patients:${r.id}:Family & contacts`)
                  : "",
                editor() && r.id !== patientId && !["archived", "deceased"].includes(r.status)
                  ? b("Use as contact", `rel-edit::${r.id}`)
                  : "",
              ),
            ]),
          ),
        ),
      ) +
      notice(
        "A family relationship or a guardian label alone does not grant appointment, billing or portal access. Verify the documentation with the practice before acting.",
      )
    );
  }
  section("Patients", "Directory", "Family & contacts", directory);
  const range = (r) =>
    field("starts_on", "Effective from", "date", r?.starts_on || localDate(), "required") +
    field("ends_on", "Through (optional)", "date", r?.ends_on || "");
  const population = (opts, prefix, checked = []) =>
    `<div class="wide rel-checks">${Object.entries(opts)
      .map(([k, label]) => check(prefix + k, label, checked.includes(k) ? "checked" : ""))
      .join("")}</div>`;
  const marked = (d, opts, prefix) => Object.keys(opts).filter((k) => !!d[prefix + k]);
  action("rel-edit", (id, linked) => {
    const r = get("patient_contacts", id),
      link = linked || r?.relative_id,
      other = link ? patient(Number(link)) : null;
    dialog(
      r ? "Revise contact" : "Add contact",
      note(
        `${current().name} · Visible to all staff. Keep medical and account information in the appropriate chart or account.`,
      ) +
        (window.enamelChartPicker.large()
          ? window.enamelChartPicker.field({name:"relative",title:"Link to another patient",scope:"contact",except:patientId,selected:link||"",empty:"Independent contact"})
          : select(
          "relative",
          "Link to another patient",
          [
            ["", "Independent contact"],
            ...existing(patientId).map((p) => [p.id, `${p.name} · #${p.id}`]),
          ],
          link || "",
        )) +
        field(
          "name",
          "Contact name",
          "text",
          r?.name || other?.name || "",
          "required maxlength=180",
        ) +
        field(
          "relationship",
          "Relationship",
          "text",
          r?.relationship || "",
          "required maxlength=180",
        ) +
        field(
          "phone",
          "Contact phone",
          "tel",
          r?.phone || other?.mobile_phone || other?.phone || "",
          "required maxlength=180",
        ) +
        field("email", "Contact email", "email", r?.email || other?.email || "") +
        field("source", "Verification source", "text", r?.source || "", "required") +
        range(r) +
        `<div class="wide"><b>Permissions and roles</b></div>` +
        population(permissions, "role_", r?.permissions) +
        field("notes", "Office notes (optional)", "textarea", r?.notes || "") +
        (r
          ? note(
              "Saving replaces the previous contact immediately, even if the new start is in the future.",
            ) + field("reason", "Reason for change", "textarea", "", "required")
          : "") +
        confirm("I verified this contact’s details and the permissions recorded above."),
      (d) =>
        api("people/contacts", {
          patient_id: patientId,
          name: d.name,
          phone: d.phone,
          relative_id: Number(d.relative) || null,
          relationship: d.relationship,
          email: d.email,
          permissions: marked(d, permissions, "role_"),
          starts_on: d.starts_on,
          ends_on: d.ends_on || null,
          source: d.source,
          notes: d.notes,
          attest: true,
          ...(r ? { previous_id: r.id, revision: r.revision, reason: d.reason } : {}),
        }),
      "Save contact record",
      true,
    );
    const target = $("#fields [name=relative]"),
      name = $("#fields [name=name]");
    name.readOnly = !!target.value;
    target.addEventListener("change", () => {
      const p = target.value ? patient(Number(target.value)) : null;
      name.value = p?.name || "";
      name.readOnly = !!p;
      $("#fields [name=phone]").value = p?.mobile_phone || p?.phone || "";
      $("#fields [name=email]").value = p?.email || "";
    });
  });
  const details = (r) =>
    `<h2>${esc(r.name)} · ${esc(r.relationship)}</h2>${facts({ "Current state": status(r), Phone: r.phone, Email: r.email, "Roles and permissions": r.permissions.map((k) => permissions[k]).join(", "), Dates: dates(r), Source: r.source, "Office notes": r.notes, "Linked patient": r.relative_id, "Recorded by": r.recorded_by.name, Recorded: date(r.created_at), "Previous contact": r.previous_id })}${events(r)}`;
  action("rel-detail", (id) => {
    const r = get("patient_contacts", id);
    paper(
      "Related contact",
      `<article><p>${esc(current().name)} · Contact #${r.id}</p>${details(r)}</article>`,
    );
  });
  action("rel-print", () =>
    paper(
      "Current contacts",
      `<article><h1>${esc(current().name)}</h1><p>Current contacts · ${localDate()} · Patient #${patientId}</p>${related(
        "patient_contacts",
      )
        .filter((r) => status(r) === "active")
        .map(details)
        .join("")}</article>`,
    ),
  );
  const end = (kind, id) => {
    const record = get(kind === "flag" ? "practice_flags" : "patient_contacts", id),
      isFlag = kind === "flag";
    dialog(
      isFlag ? "Close office alert" : "Revoke contact",
      note(
        `${patient(record.patient_id)?.name} · ${record.title || record.name}. This ends the record immediately. History is retained.`,
      ) + field("reason", "Reason", "textarea", "", "required"),
      (d) =>
        api(`people/${isFlag ? "flags" : "contacts"}/${record.id}/${isFlag ? "close" : "revoke"}`, {
          patient_id: record.patient_id,
          revision: record.revision,
          reason: d.reason,
        }),
      isFlag ? "End alert" : "Revoke permission",
    );
  };
  action("rel-revoke", (id) => end("contact", id));
  action("rel-close", (id) => end("flag", id));
  action("rel-flag", () => {
    const others = Object.fromEntries(
      household()
        .filter((p) => p.id !== patientId)
        .map((p) => [p.id, `${p.name} · #${p.id}`]),
    );
    dialog(
      "Create office alert",
      note(
        `${current().name} · All staff can see this message. Use the clinical chart for medical alerts.`,
      ) +
        field("title", "Alert title", "text", "", "required maxlength=180") +
        select("priority", "Alert priority", ["routine", "important"]) +
        range() +
        field("body", "Administrative message", "textarea", "", "maxlength=1200 required") +
        '<div class="wide"><b>Show in</b></div>' +
        population(pages, "page_", ["Patients"]) +
        (Object.keys(others).length
          ? note(
              "Also create a separate alert for the following family members. Each copy will be closed independently.",
            ) + population(others, "other_")
          : "") +
        confirm("I checked the patients and this message is appropriate for all staff."),
      (d) =>
        api("people/flags", {
          patient_id: patientId,
          also_for: marked(d, others, "other_").map(Number),
          title: d.title,
          priority: d.priority,
          starts_on: d.starts_on,
          ends_on: d.ends_on || null,
          body: d.body,
          pages: marked(d, pages, "page_"),
          attest: true,
        }),
      "Save alert",
      true,
    );
  });
  action("rel-ack", async (id) => {
    const r = get("practice_flags", id);
    await api(`people/flags/${r.id}/read`, { patient_id: r.patient_id, revision: r.revision });
    await load();
  });
  action("rel-flag-detail", (id) => {
    const r = get("practice_flags", id),
      logs = readers(r);
    paper(
      "Office alert",
      `<article><h1>${esc(r.title)}</h1><p>${esc(patient(r.patient_id).name)} · Alert #${r.id}</p>
   ${facts({ Message: r.body, State: status(r), Priority: r.priority, Pages: r.pages.map((k) => pages[k]).join(", "), Dates: dates(r), Author: r.recorded_by.name, Created: date(r.created_at) })}
   ${events(r)}<h2>Staff review history</h2>${
     logs.length
       ? table(
           ["Staff member", "Date", "Recorded"],
           logs.map((a) => row([esc(a.recorded_by.name), a.day, esc(date(a.created_at))])),
         )
       : notice("No acknowledgments recorded.")
   }</article>`,
    );
  });
})();

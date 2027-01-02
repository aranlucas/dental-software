"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    notice,
    facts,
    requestId,
    paper,
    download,
    summary,
    actions,
    byId: get,
    records: rows,
    note,
    confirm,
    events,
  } = workspace;
  const canEdit = () => role("admin", "clinician"),
    canRead = () => canEdit() || role("read_only");
  const disclaimer = "Fictional history only · Invalid for dispensing";
  const hint =
    "Local documentation only. This demo does not authorize, transmit or dispense prescriptions.";
  const reviewers = () => rows("team").filter((s) => ["admin", "clinician"].includes(s.role));
  const currentPref = () => related("rx_preferences").at(-1);
  const pharmacies = () => rows("rx_pharmacies").filter((p) => p.status === "active");
  const templates = () => rows("rx_templates").filter((t) => t.status === "active");
  const medName = (m) => [m.name, m.strength, m.form].filter(Boolean).join(" · ");
  const older = () =>
    related("specialty_records").filter((r) => r.record_type === "Prescription history");
  const draftHistory = () => rows("rx_drafts"),
    history = () => rows("rx_history");
  const onChart = (r) => r.patient_id === patientId;
  function pending() {
    const used = new Set([
      ...draftHistory().map((d) => d.prior_draft_id),
      ...history().map((r) => r.draft_id),
    ]);
    return draftHistory()
      .filter((d) => d.status === "draft" && !used.has(d.id))
      .sort((a, b) => a.due_date.localeCompare(b.due_date) || a.id - b.id);
  }
  function latest() {
    const previous = new Set(history().map((r) => r.previous_id));
    return history()
      .filter((r) => !previous.has(r.id))
      .slice()
      .reverse();
  }
  const findRx = (id) => latest().find((r) => onChart(r) && r.id === Number(id));
  const findDraft = (id) => pending().find((r) => r.id === Number(id));
  const dateField = (name, label, value = localDate()) =>
    field(name, label, "date", value, `required max="${localDate()}"`);
  const textField = (key, label, value, required = false) =>
    field(key, label, "text", value || "", "maxlength=240" + (required ? " required" : ""));
  const compact = (title, sub) =>
    `<strong class="rx-key">${esc(title)}</strong><small class="rx-sub">${esc(sub)}</small>`;
  const byName = (a, b) => a.name.localeCompare(b.name);
  const pharmacyText = (p) => (p ? `${p.name} · ${p.address}` : "No pharmacy recorded");
  const pharmacyField = (ps, id) =>
    select(
      "pharmacy_id",
      "Pharmacy",
      [["", "No pharmacy"], ...ps.map((p) => [p.id, pharmacyText(p)])],
      id || "",
    );
  const pharmacyData = (ps, d) => {
    const p = ps.find((p) => p.id === Number(d.pharmacy_id));
    return { pharmacy_id: p?.id || null, pharmacy_revision: p?.revision || null };
  };
  const metadata = (r) =>
    facts({
      "Record date": r.service_date,
      Source: r.source,
      "Provider or source": r.provider,
      Purpose: r.purpose,
      "Linked appointment": r.appointment_id,
      "Linked procedure": r.procedure_id,
      "Specialty record": r.legacy_id,
      "Previous entry": r.previous_id,
      Reason: r.reason,
    });
  const details = (m) =>
    facts({
      Medication: m.name,
      Strength: m.strength,
      Form: m.form,
      "Recorded directions": m.directions,
      Quantity: m.quantity,
      "Days of supply": m.days,
      Refills: m.refills,
      Substitution: m.substitution,
    });
  const report = (r) =>
    `<div class="rx-data">${metadata(r)}${r.medication ? details(r.medication) : ""}${facts({ Pharmacy: r.pharmacy ? pharmacyText(r.pharmacy) : "", Phone: r.pharmacy?.phone, Notes: r.notes, "Review note": r.review_note, "Reviewed flags": r.warnings?.join(" · ") })}</div>`;
  let mode = "chart",
    term = "",
    filter = "current",
    due = "all",
    search = "",
    directoryKind = "pharmacy",
    directoryTerm = "",
    showArchived = false,
    from = "",
    to = "",
    asOfPatient = 0;
  function clear() {
    mode = "chart";
    term = "";
    filter = "current";
    due = "all";
    search = "";
    directoryKind = "pharmacy";
    directoryTerm = "";
    showArchived = false;
    from = "";
    to = "";
    asOfPatient = patientId;
  }
  window.addEventListener("enamel-logout", clear);
  function chart(id = patientId) {
    mode = "chart";
    go("Chart", "Prescriptions", Number(id));
  }
  action("rx-chart", chart);
  const warning = () =>
    `<div class="rx-disclaimer">${esc(disclaimer)}<span>${esc(hint)}</span></div>`;
  function directoryTable() {
    const isPharmacy = directoryKind === "pharmacy";
    const results = rows(isPharmacy ? "rx_pharmacies" : "rx_templates")
      .filter((r) => showArchived || r.status === "active")
      .filter((r) =>
        [r.name, r.address, r.phone, r.medication?.name]
          .join(" ")
          .toLowerCase()
          .includes(directoryTerm.trim().toLowerCase()),
      )
      .slice()
      .sort(byName);
    return results.length
      ? table(
          [
            isPharmacy ? "Pharmacy" : "Template",
            isPharmacy ? "Contact" : "Recorded form",
            "Status",
            "",
          ],
          results.map((r) =>
            row([
              compact(r.name, isPharmacy ? r.address : medName(r.medication)),
              esc(
                isPharmacy
                  ? [r.phone, r.fax].filter(Boolean).join(" · ") || "—"
                  : r.medication.quantity || "—",
              ),
              badge(r.status),
              actions(
                b("Details", `rx-library-detail:${r.id}`),
                canEdit() ? b("Edit", `rx-library-edit:${r.id}`) : "",
                !isPharmacy && canEdit() && current() && r.status === "active"
                  ? b("Use template", `rx-start:${r.id}`)
                  : "",
              ),
            ]),
          ),
        )
      : notice(
          isPharmacy
            ? "No matching pharmacies. Add a fictional location to the directory."
            : "No matching history templates.",
        );
  }
  function directory() {
    return (
      toolbar(
        "Pharmacies & templates",
        hint,
        b("Patient history", "rx-chart") +
          (canEdit()
            ? b(
                directoryKind === "pharmacy" ? "Add pharmacy" : "Add template",
                "rx-library-edit",
                "",
              )
            : ""),
      ) +
      panel(
        "Practice directory",
        `<div class="rcm-filters" id="rx-library">${select(
          "kind",
          "Directory",
          [
            ["pharmacy", "Pharmacies"],
            ["template", "History templates"],
          ],
          directoryKind,
        )}${field("query", "Search directory", "search", directoryTerm)}${select(
          "archive",
          "Entries",
          [
            ["", "Active only"],
            ["yes", "Include archived"],
          ],
          showArchived ? "yes" : "",
        )}</div><div id="rx-library-rows">${directoryTable()}</div>`,
      )
    );
  }
  action("rx-directory", () => {
    mode = "directory";
    go("Chart", "Prescriptions");
  });
  action("rx-library-detail", (id) => {
    const r = get(directoryKind === "pharmacy" ? "rx_pharmacies" : "rx_templates", id);
    paper(
      "Directory entry",
      `<article><h2>${esc(r.name)} · v${r.revision}</h2>${warning()}${r.medication ? details(r.medication) : facts({ Address: r.address, Phone: r.phone, Fax: r.fax })}${events(r)}</article>`,
    );
  });
  function medFields(m = {}) {
    return (
      textField("name", "Medication name", m.name, true) +
      textField("strength", "Recorded strength", m.strength) +
      textField("form", "Medication form", m.form) +
      field("directions", "Recorded directions", "textarea", m.directions || "") +
      textField("quantity", "Recorded quantity", m.quantity) +
      field(
        "days",
        "Days of supply",
        "number",
        m.days || "",
        'min="0.01" max="9999.99" step="0.01"',
      ) +
      field("refills", "Recorded refills", "number", m.refills ?? "", "min=0 max=999 step=1") +
      select(
        "substitution",
        "Substitution",
        ["Unspecified", "Allowed", "As written"],
        m.substitution || "Unspecified",
      )
    );
  }
  function medication(d) {
    return {
      name: d.name,
      strength: d.strength,
      form: d.form,
      directions: d.directions,
      quantity: d.quantity,
      days: d.days,
      refills: d.refills === "" ? null : Number(d.refills),
      substitution: d.substitution,
    };
  }
  action("rx-library-edit", (id) => {
    const ph = directoryKind === "pharmacy",
      r = get(ph ? "rx_pharmacies" : "rx_templates", id) || {};
    const type = directoryKind;
    dialog(
      `${id ? "Edit" : "Add"} ${ph ? "pharmacy" : "template"}`,
      note(
        ph
          ? "Use fictional locations. Contact details are stored for internal reference."
          : "Use fictional medication names and instructions only. Templates can prefill a draft history entry.",
      ) +
        (ph
          ? textField("name", "Pharmacy name", r.name, true) +
            textField("address", "Location and address", r.address, true) +
            textField("phone", "Phone", r.phone) +
            textField("fax", "Fax", r.fax)
          : textField("title", "Template name", r.name, true) + medFields(r.medication)) +
        (id
          ? select("status", "Directory status", ["active", "archived"], r.status) +
            field("reason", "Reason for change", "textarea", "", "required")
          : ""),
      (d) =>
        api("rx/directory", {
          type,
          status: d.status || "active",
          ...(r.id ? { id: r.id, revision: r.revision, reason: d.reason } : {}),
          ...(ph
            ? { name: d.name, address: d.address, phone: d.phone, fax: d.fax }
            : { name: d.title, medication: medication(d) }),
        }),
      ph ? "Save pharmacy" : "Save template",
      true,
    );
  });
  action("rx-pref", () => {
    const p = currentPref(),
      ps = pharmacies(),
      request_id = requestId();
    dialog(
      "Preferred pharmacy",
      note(`${current().name} · ${pharmacyText(p?.pharmacy)}`) +
        pharmacyField(ps, p?.pharmacy?.id) +
        field("reason", "Reason for preference", "textarea", "", "required") +
        confirm("Record this patient preference."),
      (d) =>
        api("rx/preference", {
          patient_id: patientId,
          previous_id: p?.id || null,
          ...pharmacyData(ps, d),
          reason: d.reason,
          confirm: !!d.confirm,
          request_id,
        }),
      "Save preference",
    );
  });
  function edit({ d = {}, model = {}, previous = {}, purpose = "record", legacy = {} } = {}) {
    const pid = patientId,
      epoch = window.enamelSessionEpoch,
      request_id = requestId();
    const ps = pharmacies(),
      presets = templates(),
      pref = currentPref()?.pharmacy;
    const previous_id = d.previous_id || previous.id || null;
    const source = d.id ? d : previous;
    purpose = d.purpose || purpose;
    const pharmacy = source.id ? source.pharmacy : pref;
    const hasPharmacy =
      pharmacy && ps.some((p) => p.id === pharmacy.id && p.revision === pharmacy.revision);
    const stale = pharmacy && !hasPharmacy;
    const linkedModel = model.id
      ? model
      : presets.find((t) => t.id === d.template_id && t.revision === d.template_revision);
    const values = source.medication || model.medication || {};
    const day =
      d.service_date ||
      (purpose === "correction" ? previous.service_date : null) ||
      legacy.service_date ||
      localDate();
    const title = d.id
      ? "Edit draft"
      : purpose === "correction"
        ? "Correct history"
        : purpose === "renewal"
          ? "Record renewal request"
          : "New history draft";
    const visits = related("appointments").filter(
      (a) => !["cancelled", "broken"].includes(a.status),
    );
    const appts = (v) => [
      ["", "No appointment"],
      ...visits
        .filter((a) => a.start.startsWith(v + "T"))
        .map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.provider}`]),
    ];
    const procedures = related("procedures").filter((p) =>
      ["planned", "accepted", "completed"].includes(p.status),
    );
    const directlyLinked = purpose !== "renewal" || !!d.id;
    dialog(
      title,
      note(`${current().name} · ${hint}`) +
        (legacy.id
          ? note(
              `Earlier note #${legacy.id} · ${legacy.description} · ${legacy.reference} · ${legacy.notes || ""}`,
            )
          : "") +
        (previous_id
          ? note(`Based on #${previous_id}. Verify every field against the new information.`)
          : "") +
        (stale
          ? note(
              "The stored pharmacy is no longer current. Review the directory and select its replacement or leave it unlinked.",
            )
          : "") +
        (d.template_id && !linkedModel
          ? note(
              "The original template changed. Select a new version or retain the draft text without a template.",
            )
          : "") +
        dateField("service_date", "Record date", day) +
        select(
          "source",
          "Source",
          ["Patient report", "Outside record", "Practice simulation"],
          source.source || (legacy.id ? "Outside record" : "Patient report"),
        ) +
        textField("provider", "Provider or source", source.provider, true) +
        select(
          "reviewer_id",
          "Assigned reviewer",
          reviewers().map((r) => [r.id, r.name]),
          d.reviewer?.id || window.enamelStaff.id,
          "required",
        ) +
        field("due_date", "Review by", "date", d.due_date || localDate(), "required") +
        pharmacyField(ps, hasPharmacy ? pharmacy.id : "") +
        select(
          "appointment_id",
          "Linked visit",
          appts(day),
          directlyLinked ? source.appointment_id || "" : "",
        ) +
        select(
          "procedure_id",
          "Linked procedure",
          [
            ["", "No procedure"],
            ...procedures.map((p) => [p.id, `${p.code} · ${p.description} · ${p.status}`]),
          ],
          directlyLinked ? source.procedure_id || "" : "",
        ) +
        (presets.length
          ? `<div class="wide rx-preset">${select("template_id", "History template", [["", "Manual entry"], ...presets.map((t) => [t.id, `${t.name} · v${t.revision}`])], linkedModel?.id || "")}<small>Choosing a template replaces the fields below. Manual entry keeps the text.</small></div>`
          : "") +
        medFields(values) +
        field(
          "notes",
          "Internal notes",
          "textarea",
          d.notes || (purpose === "correction" ? source.notes : "") || "",
        ) +
        (purpose !== "record"
          ? field(
              "reason",
              purpose === "renewal" ? "Renewal request details" : "Reason for correction",
              "textarea",
              d.reason || "",
              "required",
            )
          : "") +
        confirm("Save this fictional entry for review. Nothing will be issued."),
      async (form) => {
        const template = presets.find((t) => t.id === Number(form.template_id));
        const result = await api("rx/draft", {
          patient_id: pid,
          prior_draft_id: d.id || null,
          purpose,
          previous_id,
          source: form.source,
          provider: form.provider,
          service_date: form.service_date,
          due_date: form.due_date,
          reason: form.reason || "",
          notes: form.notes,
          medication: medication(form),
          reviewer_id: Number(form.reviewer_id),
          appointment_id: Number(form.appointment_id) || null,
          procedure_id: Number(form.procedure_id) || null,
          template_id: template?.id || null,
          template_revision: template?.revision || null,
          legacy_id: d.legacy_id || legacy.id || null,
          ...pharmacyData(ps, form),
          confirm: !!form.confirm,
          request_id,
        });
        if (epoch === window.enamelSessionEpoch && pid === patientId) {
          mode = "chart";
          if (tab === "Inbox") due = "all";
        }
        return result;
      },
      "Save draft",
      true,
    );
    const form = $("#form").elements;
    form.service_date.onchange = () =>
      form.appointment_id.replaceChildren(
        ...appts(form.service_date.value).map(([v, s]) => new Option(s, v)),
      );
    if (form.template_id)
      form.template_id.onchange = () => {
        const t = presets.find((t) => t.id === Number(form.template_id.value));
        if (!t) return;
        for (const [key, value] of Object.entries(t.medication))
          if (form.namedItem(key)) form.namedItem(key).value = value ?? "";
      };
  }
  action("rx-start", (tid) => edit({ model: get("rx_templates", tid) }));
  action("rx-transcribe", (id) => edit({ legacy: older().find((r) => r.id === Number(id)) }));
  action("rx-link", (id, purpose) => edit({ previous: findRx(id), purpose }));
  action("rx-edit", (id) => {
    const d = findDraft(id);
    if (!d) throw Error("Refresh the review queue.");
    if (!onChart(d)) chart(d.patient_id);
    edit({ d });
  });
  action("rx-discard", (id) => {
    const d = findDraft(id),
      request_id = requestId();
    dialog(
      "Close draft",
      note(`${patient(d.patient_id).name} · ${medName(d.medication)} · ${d.purpose}`) +
        field("reason", "Reason for closure", "textarea", "", "required") +
        confirm("Close this review without adding to prescription history."),
      (f) =>
        api("rx/discard", {
          patient_id: d.patient_id,
          draft_id: d.id,
          reason: f.reason,
          confirm: !!f.confirm,
          request_id,
        }),
      "Close draft",
    );
  });
  action("rx-end", (id, status) => {
    const r = findRx(id),
      request_id = requestId();
    const title = status === "void" ? "Void history entry" : "Record end";
    dialog(
      title,
      note(
        `${current().name} · ${r.description}. This changes prescription history only. Reconcile the medical list separately.`,
      ) +
        dateField("service_date", "Date recorded") +
        field("reason", "Reason", "textarea", "", "required") +
        confirm("Preserve the original and add this change to the record."),
      (d) =>
        api("rx/close", {
          patient_id: patientId,
          previous_id: r.id,
          status,
          service_date: d.service_date,
          reason: d.reason,
          request_id,
          confirm: !!d.confirm,
        }),
      title,
    );
  });
  action("rx-review", async (id) => {
    const d = findDraft(id);
    if (!d) throw Error("Open the latest draft for this patient.");
    if (!onChart(d)) chart(d.patient_id);
    const epoch = window.enamelSessionEpoch,
      contextTab = tab,
      request_id = requestId();
    const params = { patient_id: d.patient_id, draft_id: d.id };
    const r = await api("rx/preview", params);
    if (epoch !== window.enamelSessionEpoch || tab !== contextTab || !onChart(d)) return;
    const medical = r.active_entries
      .map(
        (a) =>
          `<li>${esc(a.category)} · <b>${esc(a.title)}</b> · ${esc(a.body)}${a.reaction ? ` · ${esc(a.reaction)} · ${esc(a.severity)}` : ""}</li>`,
      )
      .join("");
    const h = r.health_review;
    dialog(
      "Review history draft",
      `<div class="wide">${warning()}<h3>${esc(r.chart_name)} · #${r.patient_id} · ${esc(r.dob || "Date of birth unknown")}</h3>${report(r.draft)}
    <h3>Chart information</h3>${r.warnings.length ? `<div class="rx-alert">${r.warnings.map((line) => `<p>${esc(line)}</p>`).join("")}</div>` : ""}
    ${facts({ "Medical alerts": r.medical_alerts || "No alert text", "Preferred pharmacy": pharmacyText(r.preference?.pharmacy), "Health review": h?.reviewed_on || "None recorded", Allergies: h?.allergies, Conditions: h?.conditions, Medications: h?.medications })}
    ${medical ? `<ul>${medical}</ul>` : notice("No active medical list entries.")}</div>` +
        note(
          "Name matching checks exact text only. This does not check interactions, doses or suitability.",
        ) +
        field(
          "note",
          r.warnings.length ? "Flag review notes" : "Review notes",
          "textarea",
          "",
          r.warnings.length ? "required" : "",
        ) +
        confirm(
          `I reviewed the original information and recorded flags. Sign this history as ${r.reviewer.name}.`,
        ),
      (f) =>
        api("rx/sign", {
          ...params,
          digest: r.digest,
          confirm: !!f.confirm,
          note: f.note,
          request_id,
        }),
      "Sign history",
      true,
    );
  });
  function draftLog(d) {
    const chain = [],
      seen = new Set();
    let item = d;
    while (item && item.patient_id === d.patient_id && !seen.has(item.id)) {
      seen.add(item.id);
      chain.push(item);
      item = get("rx_drafts", item.prior_draft_id);
    }
    return chain
      .map(
        (r) =>
          `<details class="work-details"><summary>#${r.id} · ${esc(r.status)} · ${esc(r.recorded_by.name)} · ${esc(date(r.created_at))}</summary>${r.medication ? report(r) : `<p>${esc(r.reason)}</p>`}${facts({ Reviewer: r.reviewer?.name, "Due date": r.due_date })}</details>`,
      )
      .join("");
  }
  action("rx-log", (id) => {
    const d = get("rx_drafts", id);
    paper(
      "Draft history",
      `<article>${warning()}<h2>${esc(patient(d.patient_id)?.name)} · Draft history</h2>${draftLog(d)}</article>`,
    );
  });
  function draftTable(list, practice = false) {
    if (!list.length) return notice("No drafts in this view.");
    return table(
      [...(practice ? ["Patient"] : []), "Entry", "Review by", "Actions"],
      list.map((d) => {
        const my = d.reviewer.id === window.enamelStaff.id;
        return row([
          ...(practice
            ? [b(patient(d.patient_id)?.name || "Patient", `rx-chart:${d.patient_id}`)]
            : []),
          compact(medName(d.medication), `${d.purpose} · ${d.service_date} · #${d.id}`),
          compact(d.due_date, d.reviewer.name) + (d.due_date < localDate() ? badge("Overdue") : ""),
          actions(
            b("Versions", `rx-log:${d.id}`),
            canEdit()
              ? b("Edit draft", `rx-edit:${d.id}`) +
                  b("Close draft", `rx-discard:${d.id}`) +
                  (my ? b("Review draft", `rx-review:${d.id}`, "") : "")
              : "",
          ),
        ]);
      }),
    );
  }
  const includeText = (s, q) => s.toLowerCase().includes(q.trim().toLowerCase());
  function queueRows() {
    const list = pending().filter(
      (d) =>
        (due === "all" ||
          (due === "mine" && d.reviewer.id === window.enamelStaff.id) ||
          (due === "late" && d.due_date < localDate()) ||
          (due === "renewal" && d.purpose === "renewal")) &&
        includeText(
          `${patient(d.patient_id)?.name} ${medName(d.medication)} ${d.reviewer.name} ${d.provider}`,
          search,
        ),
    );
    return draftTable(list, true);
  }
  function queue() {
    const list = pending();
    return (
      toolbar(
        "Prescription reviews",
        hint,
        b("Refresh", "refresh") + b("Practice history", "rx-register"),
      ) +
      summary([
        ["Awaiting review", list.length, "All drafts"],
        [
          "Assigned to me",
          list.filter((d) => d.reviewer.id === window.enamelStaff.id).length,
          window.enamelStaff.display_name,
        ],
        [
          "Renewal requests",
          list.filter((d) => d.purpose === "renewal").length,
          "Recorded by staff",
        ],
        ["Overdue", list.filter((d) => d.due_date < localDate()).length, "Past review date"],
      ]) +
      panel(
        "Open reviews",
        `<div class="rcm-filters" id="rx-queue">${field("q", "Chart, medication or staff", "search", search)}${select(
          "due",
          "Show",
          [
            ["all", "All reviews"],
            ["mine", "Assigned to me"],
            ["late", "Overdue"],
            ["renewal", "Renewals"],
          ],
          due,
        )}</div><div id="rx-work">${queueRows()}</div>`,
      )
    );
  }
  action("rx-queue", () => go("Inbox", "Rx review"));
  window.enamelWorkday?.source(
    "rx",
    "Rx review",
    "Clinical",
    () =>
      pending().map((d) => ({
        id: d.id,
        pid: d.patient_id,
        owner: d.reviewer,
        due: d.due_date,
        label: d.purpose === "renewal" ? "Renewal review" : "Prescription review",
        action: `rx-chart:${d.patient_id}`,
      })),
    canRead,
  );
  section("Inbox", "Team tasks", "Rx review", queue, canRead);
  const wasReplaced = (r) => history().some((h) => h.previous_id === r.id);
  const status = (r) => (wasReplaced(r) ? "superseded" : r.status);
  const historyRows = (practice = false) => {
    const all =
      filter === "current"
        ? latest().filter((r) => r.status === "recorded")
        : history().slice().reverse();
    return all
      .filter(
        (r) =>
          (practice || onChart(r)) &&
          (!from || r.service_date >= from) &&
          (!to || r.service_date <= to) &&
          includeText(
            [
              r.provider,
              patient(r.patient_id)?.name,
              r.source,
              r.description,
              r.notes,
              r.pharmacy?.name,
              r.reason,
              r.purpose,
            ].join(" "),
            term,
          ),
      )
      .sort((a, b) => b.service_date.localeCompare(a.service_date) || b.id - a.id);
  };
  function reportTable() {
    const list = historyRows(true);
    return list.length
      ? table(
          ["Chart", "Date", "Medication", "Status", ""],
          list.map((r) =>
            row([
              b(patient(r.patient_id)?.name || "Open chart", `rx-chart:${r.patient_id}`),
              compact(r.service_date, r.provider || r.recorded_by.name),
              compact(r.description, r.pharmacy?.name || r.source || r.reason),
              badge(status(r)),
              b("Details", `rx-one:${r.id}`),
            ]),
          ),
        )
      : notice("No matching records.");
  }
  function filters() {
    return `<div id="rx-filters" class="rcm-filters">${field("q", "Find history", "search", term)}${field("from", "From", "date", from)}${field("to", "Through", "date", to)}${select(
      "include",
      "History view",
      [
        ["current", "Current records"],
        ["all", "All versions"],
      ],
      filter,
    )}${b("Reset", "rx-reset")}</div>`;
  }
  function register() {
    return (
      toolbar(
        "Practice history",
        "Search prescription records across charts. Current history does not establish medication use.",
        b("Review queue", "rx-queue") +
          b("Patient history", "rx-chart") +
          b("Export CSV", "rx-export"),
      ) +
      warning() +
      panel("Prescription history", filters() + `<div id="rx-table">${reportTable()}</div>`)
    );
  }
  action("rx-register", () => {
    asOfPatient = patientId;
    mode = "register";
    term = "";
    filter = "current";
    from = "";
    to = "";
    go("Chart", "Prescriptions");
  });
  action("rx-export", () =>
    download(
      "fictional-prescription-history-" + localDate(),
      [
        [
          "Demonstration",
          "Patient ID",
          "Patient",
          "Entry",
          "Date",
          "Status",
          "Type",
          "Source",
          "Provider",
          "Medication",
          "Pharmacy",
          "Previous entry",
          "Recorded by",
          "Recorded on",
        ],
        ...historyRows(true).map((r) => [
          disclaimer,
          r.patient_id,
          patient(r.patient_id)?.name,
          r.id,
          r.service_date,
          status(r),
          r.purpose,
          r.source,
          r.provider,
          r.description,
          r.pharmacy?.name,
          r.previous_id,
          r.recorded_by.name,
          r.created_at,
        ]),
      ],
      "csv",
    ),
  );
  function detail(r, print = false) {
    const present = !wasReplaced(r) && r.status === "recorded";
    const pendingChange = pending().some((d) => d.previous_id === r.id);
    const reportLink = related("medical_entries").find((m) => m.rx_history_id === r.id);
    return `<article class="rx-record"><div class="rx-head"><div><h3>${esc(r.description)}</h3><small>${esc(r.service_date)} · #${r.id} · ${esc(r.source || r.purpose)}</small></div>${badge(status(r))}</div>
   <div class="rx-facts">${facts({ Provider: r.provider, Pharmacy: r.pharmacy?.name, "Review note": r.review_note, "Medication report": reportLink ? `#${reportLink.id}` : null, Reason: r.reason })}</div>
   <details ${print ? "open" : ""}><summary>Recorded details · ${esc(r.recorded_by.name)} · ${esc(date(r.created_at))}</summary>${report(r)}${!print && onChart(r) ? window.enamelMedical?.evidence(r.medical_snapshot) || "" : ""}</details>
   ${pendingChange ? notice("A change to this entry is waiting for review.") : ""}
   ${print ? "" : actions(r.draft_id ? b("Draft versions", `rx-log:${r.draft_id}`) : "", present && canEdit() ? (!reportLink ? b("Verify reported use", `ml-edit:medication::${r.id}`) : "") + (pendingChange ? "" : b("Correct", `rx-link:${r.id}:correction`) + b("Record end", `rx-end:${r.id}:ended`) + b("Void", `rx-end:${r.id}:void`) + b("Renewal request", `rx-link:${r.id}:renewal`, "")) : "")}
   </article>`;
  }
  function historyList() {
    return (
      historyRows()
        .map((r) => detail(r))
        .join("") || notice("No entries in this view. Switch to all versions to see older records.")
    );
  }
  action("rx-print", () => {
    const all = historyRows();
    if (!all.length) throw Error("Select one or more history entries.");
    paper(
      "Prescription history",
      all
        .map(
          (r) =>
            `<article>${warning()}<h2>${esc(current().name)} · History only</h2>${detail(r, true)}</article>`,
        )
        .join(""),
    );
  });
  action("rx-one", (id) => {
    const r = get("rx_history", id);
    paper(
      "Prescription history",
      `<article>${warning()}<h2>${esc(patient(r.patient_id)?.name)} · History only</h2>${detail(r, true)}</article>`,
    );
  });
  function previousNotes() {
    const olderNotes = older(),
      replace = new Set(olderNotes.map((n) => n.supersedes_id));
    const list = olderNotes.filter(
      (r) => !replace.has(r.id) && ![...pending(), ...history()].some((d) => d.legacy_id === r.id),
    );
    return list.length
      ? panel(
          "Earlier notes",
          table(
            ["Date", "Record", ""],
            list.map((r) =>
              row([
                esc(r.service_date),
                compact(r.description, r.reference),
                canEdit() ? b("Transcribe", `rx-transcribe:${r.id}`) : "",
              ]),
            ),
          ),
        )
      : "";
  }
  function draw() {
    if (asOfPatient !== patientId) clear();
    if (mode === "directory") return directory();
    if (mode === "register") return register();
    const toolbarButtons =
      b("Directory", "rx-directory") +
      b("Practice history", "rx-register") +
      b("Review queue", "rx-queue") +
      (canEdit() && current() ? b("New draft", "rx-start", "") : "");
    const head = toolbar(
      "Prescriptions",
      current()
        ? `${esc(current().name)} · History and renewal requests`
        : "Select a patient to review medication history.",
      toolbarButtons,
    );
    if (!current()) return head;
    const p = currentPref()?.pharmacy,
      list = pending().filter(onChart);
    const earlier = related("rx_drafts").filter((d) => d.status === "discarded");
    return (
      head +
      warning() +
      `<div class="rx-preference"><div><small>Preferred pharmacy</small><b>${esc(pharmacyText(p))}</b>${p && p.revision !== get("rx_pharmacies", p.id)?.revision ? "<small>Directory changed. Review this preference.</small>" : ""}</div>${actions(b("Open medical lists", "rx-medical"), canEdit() ? b("Set preference", "rx-pref") : "")}</div>` +
      (list.length ? panel("Awaiting review", draftTable(list)) : "") +
      panel(
        "Prescription history",
        filters() + `<div id="rx-table">${historyList()}</div>`,
        b("Print history", "rx-print"),
      ) +
      previousNotes() +
      (earlier.length
        ? `<details class="work-details"><summary>Closed drafts · ${earlier.length}</summary>${earlier.map((d) => `<p>#${d.id} · ${esc(d.reason)} ${b("Versions", `rx-log:${d.id}`)}</p>`).join("")}</details>`
        : "")
    );
  }
  section("Chart", "Chart & history", "Prescriptions", draw, canRead);
  action("rx-medical", () => go("Chart", "Medical lists"));
  action("rx-reset", () => {
    term = "";
    from = "";
    to = "";
    filter = "current";
    render();
  });
  document.addEventListener("input", (e) => {
    const { name, value } = e.target;
    if (e.target.closest("#rx-library")) {
      if (name === "kind") {
        directoryKind = value;
        directoryTerm = "";
        render();
        return;
      }
      if (name === "query") directoryTerm = value;
      if (name === "archive") showArchived = value === "yes";
      $("#rx-library-rows").innerHTML = directoryTable();
    }
    if (e.target.closest("#rx-filters")) {
      if (name === "q") term = value;
      if (name === "from") from = value;
      if (name === "to") to = value;
      if (name === "include") filter = value;
      $("#rx-table").innerHTML =
        from && to && from > to
          ? notice("Choose a valid date interval.")
          : mode === "register"
            ? reportTable()
            : historyList();
    }
    if (e.target.closest("#rx-queue")) {
      if (name === "q") search = value;
      if (name === "due") due = value;
      $("#rx-work").innerHTML = queueRows();
    }
  });
})();

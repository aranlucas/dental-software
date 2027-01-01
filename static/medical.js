"use strict";
(() => {
  const {
    records: rows,
    byId: get,
    role,
    section,
    button: b,
    action,
    actions,
    select,
    check,
    dialog,
    summary,
    paper,
    confirm,
    note,
    notice,
    facts,
    events,
  } = workspace;
  const canWrite = () => role("admin", "clinician");
  const canRead = () => canWrite() || role("read_only");
  const kinds = { allergy: "Allergies", condition: "Conditions", medication: "Medications" };
  const singular = { allergy: "Allergy", condition: "Condition", medication: "Medication" };
  const of = (kind, pid) => rows(kind).filter((r) => r.patient_id === Number(pid));
  const entries = (pid) => {
    const all = of("medical_entries", pid),
      replaced = new Set(all.map((i) => i.previous_id));
    return all.filter((i) => !replaced.has(i.id));
  };
  const latest = (pid) => of("list_reviews", pid).at(-1);
  const history = (pid) => of("health_reviews", pid).at(-1);
  const alerts = (pid) => entries(pid).filter((r) => r.status === "active" && r.flag);
  const snapshot = (pid) => ({
    entry_ids: entries(pid).map((i) => i.id),
    review_id: latest(pid)?.id ?? null,
  });
  const stale = (pid) => {
    const r = latest(pid),
      ids = entries(pid).map((i) => i.id);
    return r
      ? r.entry_ids.join(",") !== ids.join(",") || r.health_review_id !== (history(pid)?.id ?? null)
      : ids.length > 0;
  };
  const due = (pid, date) =>
    stale(pid) ||
    (latest(pid)?.next_date
      ? latest(pid).next_date <= date
      : Object.values(latest(pid)?.findings || {}).includes("needs follow-up"));
  const context = (entry) => `${singular[entry.category]} · ${entry.title}`;
  const banner = (name) => {
    if (!canRead() || !current() || !["Chart", "Treatment", "Imaging"].includes(name)) return "";
    const items = alerts(patientId),
      review = due(patientId, localDate());
    if (!items.length && !review) return "";
    return `<section class="ml-banner ${items.length ? "ml-warn" : ""}" aria-label="Patient clinical flags"><div><strong>${esc(current().name)} · ${items.length ? `${items.length} active medical ${items.length === 1 ? "alert" : "alerts"}` : "Medical lists"}</strong><div>${esc(items.slice(0, 4).map(context).join(" • "))}${items.length > 4 ? ` and ${items.length - 4} more` : ""}</div>${review ? "<small>List review due</small>" : ""}</div>${b("View medical lists", `jump:Chart:${patientId}:Medical lists`)}</section>`;
  };
  function detail(item) {
    return facts({
      State: item.status,
      "Reported onset or start": item.started_on,
      Details: item.body,
      Reaction: item.reaction,
      Severity: item.severity,
      Provider: item.provider,
      "Prescription history entry": item.rx_history_id,
      "Incoming summary": item.summary_receipt_id
        ? "#" + item.summary_receipt_id + " · Line " + item.summary_line
        : null,
      Source: `${item.source}${item.health_review_id ? ` · Review #${item.health_review_id}` : ""}`,
      "Term code": item.code,
      "Visible alert": item.flag ? "Yes" : "No",
      "Reason for change": item.reason,
      Recorded: `${date(item.created_at)} · ${item.recorded_by?.name}`,
    });
  }
  function line(r) {
    return `<div class="ml-detail"><strong>${esc(context(r))}</strong><small> #${r.id} · ${esc(r.status)}</small>${detail(r)}</div>`;
  }
  const versions = (pid, ids) =>
    (ids || [])
      .map((id) => get("medical_entries", id))
      .filter((e) => e && e.patient_id === Number(pid));
  function evidence(data) {
    if (!data?.entry_ids?.length && !data?.review_id) return "";
    const last = get("list_reviews", data.review_id),
      active = versions(patientId, data.entry_ids).filter((e) => e.status === "active");
    return `<details class="work-details wide ml-evidence"><summary>Medical lists · ${active.length} active ${active.length === 1 ? "item" : "items"}${last ? ` · Review #${last.id}` : ""}</summary>${active.map(line).join("")}${last ? `<p>${esc(last.description)}</p>` : ""}</details>`;
  }
  const alertText = (p) =>
    canRead() ? [p.medical_alerts, ...alerts(p.id).map(context)].filter(Boolean).join(" · ") : "";
  window.enamelMedical = { alertText, snapshot, alerts, due, banner, evidence, stale };
  function itemTable(data) {
    return table(
      ["Item", "Details", "Source", ""],
      data.map((e) =>
        row([
          `<b>${esc(e.title)}</b>${e.flag ? '<small class="ml-flag">Alert</small>' : ""}<small>${esc(e.status)} · #${e.id}</small>`,
          `<div class="ml-entry">${e.category === "allergy" ? `<b>${esc(e.reaction)}</b> · ${esc(e.severity)}<br>` : ""}${esc(e.body)}</div>`,
          `${esc(e.source)}<small>${esc(e.provider || e.recorded_by.name)} · ${e.service_date}</small>`,
          actions(
            e.summary_receipt_id ? b("Review source", "inc-link:" + e.summary_receipt_id) : "",
            b("History", `ml-one:${e.id}`),
            canWrite() && e.status !== "entered in error"
              ? b("Update item", `ml-edit:${e.category}:${e.id}`)
              : "",
          ),
        ]),
      ),
    );
  }
  const listSummary = (pid, all) => {
    const last = latest(pid);
    return summary([
      ...Object.entries(kinds).map(([key, name]) => [
        name,
        all.filter((r) => r.category === key).length,
        "Active items",
      ]),
      [
        "List review",
        last ? last.service_date : "No review",
        stale(pid)
          ? "Updated since review"
          : last?.next_date
            ? `Next · ${last.next_date}`
            : "No date set",
      ],
    ]);
  };
  const reportText = (h) =>
    facts({
      Allergies: h.allergies,
      Medications: h.medications,
      Conditions: h.conditions,
      Notes: h.notes,
    });
  function chart() {
    if (!current()) return notice("Select a patient to review medical lists.");
    const data = entries(patientId),
      active = data.filter((r) => r.status === "active"),
      past = data.filter((r) => r.status !== "active");
    const h = history(patientId),
      reviews = related("list_reviews").reverse();
    return (
      toolbar(
        "Medical lists",
        `${esc(current().name)} · Patient-reported and clinician-recorded history`,
        actions(
          b("Compare outside summaries", "inc-home"),
          b("Prescription history", "rx-chart"),
          b("Print summary", "ml-print"),
          canWrite() ? b("Reconcile lists", "ml-review", "") : "",
        ),
      ) +
      listSummary(patientId, active) +
      (current().medical_alerts
        ? notice(`Patient record alert · ${current().medical_alerts}`)
        : "") +
      (h
        ? panel(
            `Health review #${h.id} · ${h.reviewed_on}`,
            `<div class="body">${reportText(h)}</div>`,
            b("Exams and history", `jump:Chart:${patientId}:Exams & health`),
          )
        : notice(
            "There is no separate health questionnaire on file. Record each item explicitly and review the lists with the patient.",
          )) +
      Object.entries(kinds)
        .map(([key, label]) => {
          const group = active.filter((e) => e.category === key);
          const last = latest(patientId);
          return panel(
            label,
            group.length
              ? itemTable(group)
              : notice(
                  last && !stale(patientId)
                    ? `Last reconciliation · ${last.findings[key]}`
                    : `No active ${label.toLowerCase()} recorded.`,
                ),
            canWrite() ? b("Add " + singular[key].toLowerCase(), `ml-edit:${key}`) : "",
          );
        })
        .join("") +
      (past.length ? panel("Inactive and corrected entries", itemTable(past)) : "") +
      panel(
        "Reconciliation history",
        reviews.length
          ? table(
              ["Reviewed", "Findings", "Follow-up", ""],
              reviews.map((r) =>
                row([
                  `${r.service_date}<small>${esc(r.recorded_by.name)}</small>`,
                  esc(r.description),
                  esc(r.next_date || "—"),
                  b("View reconciliation", `ml-print:${r.id}`),
                ]),
              ),
            )
          : notice(
              "Unknown and none reported are distinct review outcomes. An empty list alone does not certify either.",
            ),
      ) +
      (role("admin") ? library() : "")
    );
  }
  section("Chart", "Chart & history", "Medical lists", chart, canRead);
  function library() {
    const terms = rows("medical_terms")
      .slice()
      .sort((a, b) => a.title.localeCompare(b.title));
    return panel(
      "Reusable medical terms",
      terms.length
        ? `<details class="work-details"><summary>${terms.length} practice terms</summary>${table(
            ["Name", "List", "State", ""],
            terms.map((t) =>
              row([
                `<b>${esc(t.title)}</b><small>${esc(t.code)}</small>`,
                esc(kinds[t.category]),
                badge(t.status),
                actions(
                  b("View term", `ml-term-log:${t.id}`),
                  b(t.status === "active" ? "Deactivate" : "Reactivate", `ml-term-toggle:${t.id}`),
                ),
              ]),
            ),
          )}</details>`
        : notice(
            "A practice term can be selected when recording an item. Inactivating a term leaves existing patient records unchanged.",
          ),
      b("Create term", "ml-term"),
    );
  }
  action("ml-term", () =>
    dialog(
      "Create medical term",
      select("category", "Medical list", Object.entries(kinds)) +
        field("title", "Term name", "text", "", "required maxlength=200") +
        field("code", "Reference code (optional)", "text", "", "maxlength=60"),
      (d) => api("medical/terms", d),
      "Save term",
    ),
  );
  action("ml-term-toggle", (id) => {
    const t = get("medical_terms", id);
    dialog(
      t.status === "active" ? "Deactivate term" : "Reactivate term",
      note(`${t.title} · This affects future choices only.`) +
        field("reason", "Reason", "textarea", "", "required"),
      (d) =>
        api(`medical/terms/${id}`, {
          revision: t.revision,
          status: t.status === "active" ? "inactive" : "active",
          reason: d.reason,
        }),
      "Confirm change",
    );
  });
  action("ml-term-log", (id) => {
    const t = get("medical_terms", id);
    paper(
      "Medical term",
      `<article><h2>${esc(t.title)}</h2>${facts({ List: kinds[t.category], "Recorded by": t.recorded_by.name, Code: t.code, Created: date(t.created_at), Status: t.status })}${events(t)}</article>`,
    );
  });
  action("ml-edit", (category, id, rxId) => {
    const rx =
      category === "medication" && !id && rxId
        ? related("rx_history").find((r) => r.id === Number(rxId))
        : null;
    if (rxId && !rx) throw Error("Reopen the prescription history on this chart.");
    const item = get("medical_entries", id),
      terms = rows("medical_terms").filter(
        (t) => t.category === category && (t.status === "active" || item?.term_id === t.id),
      );
    const reviews = related("health_reviews").reverse(),
      last = reviews[0];
    const label = singular[category].toLowerCase(),
      allergy = category === "allergy";
    const options = [
      "Patient",
      "Representative",
      "Referring office",
      "Prior chart",
      ...(last ? ["Health review"] : []),
      "Other",
    ];
    const section =
      category === "allergy"
        ? "allergies"
        : category === "condition"
          ? "conditions"
          : "medications";
    dialog(
      `${item ? "Update" : "Add"} ${label}`,
      note(
        `${current().name} · ${item ? `Entry #${item.id} · An update keeps the previous version.` : "Enter the information as reported. Record unknown details explicitly."}`,
      ) +
        (rx
          ? note(
              `From history #${rx.id} · ${rx.description}. Verify actual reported use independently.`,
            )
          : "") +
        (last
          ? `<div class="wide ml-reference"><small>Latest health review · ${last.reviewed_on}</small><p>${esc(last[section])}</p></div>`
          : "") +
        (terms.length && !rx
          ? select(
              "term",
              "Practice term",
              [
                ["", "Enter manually"],
                ...terms.map((t) => [
                  t.id,
                  `${t.title}${t.status !== "active" ? " (inactive)" : ""}`,
                ]),
              ],
              item?.term_id ?? "",
            )
          : "") +
        field(
          "title",
          singular[category] + " name",
          "text",
          item?.title || rx?.medication.name || "",
          "required maxlength=200",
        ) +
        field(
          "started_on",
          "Onset or start (optional)",
          "date",
          item?.started_on || "",
          `max="${localDate()}"`,
        ) +
        select(
          "source",
          "Information source",
          rx ? ["Prior chart"] : options,
          rx ? "Prior chart" : item?.source || "Patient",
        ) +
        (last
          ? select(
              "linked",
              "Source review",
              reviews.map((r) => [r.id, `#${r.id} · ${r.reviewed_on}`]),
              item?.health_review_id || last.id,
            )
          : "") +
        field(
          "provider",
          "Reported provider (optional)",
          "text",
          item?.provider || rx?.provider || "",
        ) +
        (allergy
          ? field("reaction", "Reported reaction", "text", item?.reaction || "", "required") +
            select(
              "severity",
              "Reported severity",
              ["Unknown", "Mild", "Moderate", "Severe"],
              item?.severity || "Unknown",
            )
          : "") +
        field(
          "body",
          category === "medication" ? "Reported use and notes" : "Details and notes",
          "textarea",
          item?.body || "",
          "required",
        ) +
        (item
          ? select(
              "status",
              "Entry status",
              ["active", "inactive", "entered in error"],
              item.status,
            ) + field("reason", "Reason for update", "textarea", "", "required")
          : "") +
        `<div class="wide">${check("flag", "Show an active alert in the chart, treatment and imaging views", (item ? item.flag : allergy) ? "checked" : "")}</div>` +
        confirm("I checked this information and its source. Record this version under my name."),
      (d) =>
        api("care/medical-items", {
          patient_id: patientId,
          category,
          title: d.title,
          rx_history_id: rx?.id ?? null,
          previous_id: item?.id ?? null,
          term_id: Number(d.term) || null,
          status: d.status || "active",
          source: d.source,
          health_review_id: d.source === "Health review" ? Number(d.linked) : null,
          started_on: d.started_on || null,
          body: d.body,
          provider: d.provider,
          ...(allergy ? { severity: d.severity, reaction: d.reaction } : {}),
          flag: !!d.flag,
          reason: d.reason || "",
          attest: true,
        }),
      "Record item",
      true,
    );
    const term = $("#fields [name=term]"),
      title = $("#fields [name=title]"),
      source = $("#fields [name=source]"),
      linked = $("#fields [name=linked]"),
      flag = $("#fields [name=flag]"),
      status = $("#fields [name=status]");
    function update() {
      if (linked) {
        linked.disabled = source.value !== "Health review";
        linked.closest("label").hidden = linked.disabled;
      }
      const selected = get("medical_terms", term?.value);
      if (selected) title.value = selected.title;
      title.readOnly = !!selected || !!rx;
      if (status) flag.disabled = status.value !== "active";
    }
    [term, source, status].forEach((el) => el?.addEventListener("change", update));
    update();
  });
  action("ml-one", (id) => {
    let item = get("medical_entries", id);
    const timeline = [],
      seen = new Set();
    while (item && item.patient_id === patientId && !seen.has(item.id)) {
      seen.add(item.id);
      timeline.push(line(item));
      item = get("medical_entries", item.previous_id);
    }
    paper(
      "Item history",
      `<article><h1>Medical item history</h1><p>${esc(current().name)} · #${patientId}</p>${timeline.join("")}</article>`,
    );
  });
  action("ml-review", () => {
    const view = snapshot(patientId),
      active = entries(patientId).filter((e) => e.status === "active"),
      h = history(patientId);
    const appointments = related("appointments").filter(
      (a) => a.start.slice(0, 10) === localDate() && !["cancelled", "broken"].includes(a.status),
    );
    const prompts = Object.entries(kinds)
      .map(([k, name]) => {
        const items = active.filter((r) => r.category === k);
        return `<div class="wide ml-check"><h3>${name}</h3>${items.length ? items.map((r) => `<p><b>${esc(r.title)}</b> ${r.reaction ? `· ${esc(r.reaction)} · ${esc(r.severity)}` : ""}<br>${esc(r.body)}</p>`).join("") : "<p>No active items</p>"}${select(
          k,
          `${name} review`,
          [
            ["", "Choose a result"],
            ...(items.length
              ? [
                  ["reviewed", "Reviewed"],
                  ["needs follow-up", "Needs follow-up"],
                ]
              : [
                  ["none reported", "None reported"],
                  ["unknown", "Unknown"],
                ]),
          ],
          "",
          "required",
        )}</div>`;
      })
      .join("");
    dialog(
      "Reconcile medical lists",
      note(
        `${current().name} · Compare active items with the patient and the latest health review. Close this window to make corrections before signing.`,
      ) +
        (h
          ? `<div class="wide ml-reference"><small>Health history #${h.id} · ${h.reviewed_on}</small>${reportText(h)}</div>`
          : "") +
        prompts +
        select("appointment_id", "Today’s visit", [
          ["", "No linked visit"],
          ...appointments.map((a) => [a.id, `#${a.id} · ${a.start.slice(11, 16)} ${a.reason}`]),
        ]) +
        field("next", "Next review (optional)", "date", "", `min="${dayOffset(localDate(), 1)}"`) +
        field("notes", "Reconciliation notes", "textarea", "", "required") +
        confirm("I reviewed the three lists and recorded any unresolved information."),
      (d) =>
        api("care/list-reviews", {
          patient_id: patientId,
          health_review_id: h?.id ?? null,
          appointment_id: Number(d.appointment_id) || null,
          medical_snapshot: view,
          findings: { allergy: d.allergy, condition: d.condition, medication: d.medication },
          next_date: d.next || null,
          notes: d.notes,
          attest: true,
        }),
      "Sign list review",
      true,
    );
  });
  action("ml-print", (id) => {
    const check = id ? get("list_reviews", id) : latest(patientId);
    const items = (id ? versions(patientId, check.entry_ids) : entries(patientId)).filter(
      (i) => i.status === "active",
    );
    const h = id ? get("health_reviews", check.health_review_id) : history(patientId);
    const heading = id ? `Reconciliation #${id}` : "Current medical lists";
    const summary = check
      ? facts({
          Reviewed: `${check.service_date} · ${check.recorded_by.name}`,
          Visit: check.appointment_id,
          Results: check.description,
          Notes: check.notes,
          "Next review": check.next_date,
        })
      : notice("No prior list reconciliation on record.");
    paper(
      heading,
      `<article><h1>${heading}</h1><p>${esc(current().name)} · Patient #${patientId} · DOB ${esc(current().dob || "Unknown")}</p>${id ? "" : `<p>${esc(localDate())}</p>`}
   ${items.map(line).join("") || "<p>No active items recorded</p>"}<h2>List review</h2>${!id && stale(patientId) ? notice("Previous review does not reflect all current entries.") : ""}${summary}
   ${h ? `<h2>Linked health review #${h.id}</h2>${reportText(h)}` : ""}</article>`,
    );
  });
})();

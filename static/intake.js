"use strict";
(() => {
  const intakeFields = window.enamelIntakeFields;
  const {
    records: rows,
    byId: get,
    role,
    section,
    action,
    button: b,
    go,
    dialog,
    note,
    notice,
    actions,
    confirm,
    check,
    summary,
    paper,
  } = workspace;
  const access = () => role("admin", "clinician", "receptionist", "read_only");
  const canReview = (kind) =>
    role("admin", "clinician") || (kind === "contact_intakes" && role("receptionist"));
  const health = (r) => r.report != null;
  const signer = (r) => `${r.signer.name} · ${r.signer.relationship || r.signer.role}`;
  const title = (r) => (health(r) ? "Health history" : "Contact details");
  const priorReview = (pid) => rows("health_reviews").findLast((h) => h.patient_id === pid);
  const intakeKey = (k) => (k === "health_intakes" ? "health" : "contact");
  const fields = (p) =>
    Object.fromEntries(
      Object.keys(intakeFields.contact).map((k) => [
        k,
        p[k] ?? (k === "consent_text" ? "unknown" : ""),
      ]),
    );
  const value = (v) => `<span class="ik-value">${esc(v || "—")}</span>`;
  const patientInfo = (r) =>
    `${patient(r.patient_id).name} · Record #${r.patient_id} · Submitted by ${signer(r)} · ${date(r.created_at)}${r.source ? ` · Signed form #${r.source.form_id} on ${date(r.source.signed_at)}` : ""}`;
  function rowsFor(me) {
    return [...rows("contact_intakes"), ...rows("health_intakes")]
      .filter((r) => !me || r.patient_id === patientId)
      .sort((a, z) => z.id - a.id);
  }
  function worklist(me) {
    if (me && !current()) return notice("Select a patient to view submissions.");
    const all = rowsFor(me),
      pending = all.filter((r) => r.status === "pending"),
      complete = all.filter((r) => r.status !== "pending");
    const contact = pending.filter((r) => !health(r)).length;
    const overview = summary([
      ["Pending", pending.length, "Need review"],
      ["Contact", contact, "Requested changes"],
      ...(role("receptionist") ? [] : [["Health", pending.length - contact, "Clinical review"]]),
      ["Reviewed", complete.length, "Including confirmations"],
    ]);
    const data = (items) =>
      items.map((r) => {
        const kind = health(r) ? "health_intakes" : "contact_intakes";
        const details = health(r)
          ? "Patient report"
          : `${Object.keys(r.changes).length} fields changed`;
        return row([
          person(patient(r.patient_id)),
          `<b>${title(r)}</b><small>${esc(date(r.created_at))}</small>`,
          esc(signer(r)),
          `${badge(r.status)}<small>${r.opted_out ? "Texts stopped · " : ""}${details}</small>`,
          actions(
            b("Submission", `ik-paper:${kind}:${r.id}`),
            r.source && !role("receptionist")
              ? b(`Form #${r.source.form_id}`, `fp-open:${r.source.form_id}`)
              : "",
            r.status === "pending" && canReview(kind)
              ? b(
                  health(r) ? "Review health" : "Review contact",
                  `ik-${intakeKey(kind)}:${r.id}`,
                  "",
                )
              : "",
            !me ? b("Patient", `jump:Patients:${r.patient_id}:Intake`) : "",
            r.health_review_id
              ? b("Open health review", `jump:Chart:${r.patient_id}:Exams & health`)
              : "",
          ),
        ]);
      });
    const headers = ["Patient", "Submission", "Signed by", "Status", ""];
    return (
      toolbar(
        me ? "Patient intake" : "Intake review",
        me
          ? `${esc(current().name)} · Review patient submissions and staff decisions.`
          : "Review requests before updating a patient record. Text opt-outs are applied immediately.",
        actions(
          b("Refresh", "refresh"),
          current() && role("admin", "clinician", "receptionist")
            ? b("Open patient portal", `jump:Patients:${patientId}:Patient portal`)
            : "",
        ),
      ) +
      overview +
      panel(
        "Awaiting review",
        pending.length
          ? table(headers, data(pending))
          : notice("No submissions waiting for review."),
      ) +
      (complete.length ? panel("Submission history", table(headers, data(complete))) : "")
    );
  }
  section("Inbox", "Team tasks", "Intake review", () => worklist(false), access);
  section("Patients", "Directory", "Intake", () => worklist(true), access);
  function showRecord(row) {
    if (patientId !== row.patient_id) go("Inbox", "Intake review", row.patient_id);
  }
  action("ik-contact", (id) => {
    const r = get("contact_intakes", id);
    showRecord(r);
    const currentValues = fields(patient(r.patient_id)),
      keys = Object.keys(r.changes);
    let conflicts = false;
    const changes = keys.map((k) => {
      const done = k === "consent_text" && r.opted_out;
      const changed = !done && r.before[k] !== currentValues[k];
      if (changed) conflicts = true;
      return row([
        `<b>${esc(intakeFields.contact[k])}</b>${changed ? "<small>Changed by office</small>" : ""}`,
        value(r.before[k]),
        value(currentValues[k]),
        value(r.changes[k]),
        done ? "Already stopped" : check(`field_${k}`, `Apply ${intakeFields.contact[k]}`),
      ]);
    });
    dialog(
      "Review contact update",
      note(patientInfo(r)) +
        `<div class="wide ik-sheet">${table(["Field", "When submitted", "Current", "Requested", "Accept"], changes)}</div>` +
        note(
          "Select each change to accept. A blank requested value clears that field. Explain any values you are declining.",
        ) +
        (conflicts
          ? check("conflicts", "I checked newer office edits against the patient’s request.")
          : "") +
        field("reason", "Reason for any declined changes", "textarea", "") +
        confirm("I reviewed the current contact details and selected changes."),
      (d) =>
        api(`intake/contacts/${id}/review`, {
          patient_id: r.patient_id,
          revision: r.revision,
          expected: currentValues,
          fields: keys.filter((k) => d["field_" + k]),
          resolve_conflicts: !!d.conflicts,
          reason: d.reason,
          attest: true,
        }),
      "Apply review",
      true,
    );
  });
  action("ik-health", (id) => {
    const r = get("health_intakes", id),
      prior = priorReview(r.patient_id);
    showRecord(r);
    const comparisons = Object.entries(intakeFields.health)
      .map(
        ([k, label]) =>
          `<div class="ik-review wide"><div><h4>${label}</h4>${value(r.report[k])}${b("Use response", `ik-copy:${id}:${k}:response`)}</div><div><h4>Latest chart</h4>${value(prior?.[k])}${prior ? b("Use previous", `ik-copy:${id}:${k}:prior`) : ""}</div>${field("new_" + k, "Reviewed " + label.toLowerCase(), "textarea", "", "required")}</div>`,
      )
      .join("");
    dialog(
      "Review health history",
      note(patientInfo(r)) +
        note(
          "Verify the submission with the patient. Choose or type the full text to put on the next chart review. The previous review and original response stay on file.",
        ) +
        (r.report.concerns
          ? `<div class="wide ik-concern"><b>Patient concerns</b>${value(r.report.concerns)}</div>`
          : "") +
        comparisons +
        field("notes", "New chart notes", "textarea", "") +
        field("reason", "Review summary", "textarea", "", "required") +
        confirm(`Record this review as ${window.enamelStaff.display_name}.`) +
        `<div class="wide">${b("Close without chart update", "ik-close:" + id)}</div>`,
      (d) =>
        api(`care/intake/${id}/review`, {
          patient_id: r.patient_id,
          revision: r.revision,
          health_review_id: prior?.id || null,
          status: "reviewed",
          attest: true,
          allergies: d.new_allergies,
          conditions: d.new_conditions,
          medications: d.new_medications,
          notes: d.notes,
          reason: d.reason,
        }),
      "Record health review",
      true,
    );
  });
  action("ik-copy", (id, key, which) => {
    const r = get("health_intakes", id);
    const target = $("#fields [name=new_" + key + "]");
    target.value = which === "prior" ? priorReview(r.patient_id)[key] : r.report[key];
    target.focus();
  });
  action("ik-close", (id) => {
    const r = get("health_intakes", id);
    $("#dialog").close();
    dialog(
      "Close without updating health history",
      note(patientInfo(r)) +
        field("why", "Reason for closing", "textarea", "", "required") +
        confirm("Keep the submission in history without changing the chart."),
      (d) =>
        api(`care/intake/${id}/review`, {
          patient_id: r.patient_id,
          revision: r.revision,
          status: "declined",
          attest: true,
          reason: d.why,
        }),
      "Close submission",
    );
  });
  action("ik-paper", (kind, id) => {
    const r = get(kind, id),
      event = r.events.at(-1);
    const answer = health(r)
      ? table(
          ["Question", "Response"],
          Object.entries(r.report).map(([key, text]) =>
            row([esc(intakeFields.health[key] || "Other concerns"), value(text)]),
          ),
        )
      : table(
          ["Field", "Original", "Requested", "Recorded at review"],
          Object.keys(r.changes).map((k) =>
            row([
              esc(intakeFields.contact[k]),
              value(r.before[k]),
              value(r.changes[k]),
              value(event?.after?.[k] || (k === "consent_text" && r.opted_out ? "no" : "")),
            ]),
          ),
        );
    paper(
      title(r),
      `<article class="ik-print"><h2>${title(r)} · ${esc(patient(r.patient_id).name)}</h2><p>${esc(patientInfo(r))}</p><p>${badge(r.status)} ${r.opted_out ? "Text opt-out recorded immediately." : ""}</p><h3>Patient submission</h3>${answer}${event ? `<h3>Staff review</h3><p>${esc(event.recorded_by?.name)} · ${esc(date(event.recorded_at))}</p>${value(event.note)}${r.health_review_id ? `<p>Linked chart review #${r.health_review_id}</p>` : ""}` : ""}</article>`,
    );
  });
})();

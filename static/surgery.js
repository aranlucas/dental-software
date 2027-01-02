"use strict";
(() => {
  const {
    role,
    section,
    go,
    button: b,
    action,
    actions,
    select,
    dialog,
    confirm,
    notice,
    note,
    requestId,
    paper,
    check,
    byId: get,
    facts,
  } = workspace;
  const title = "Surgery";
  const methods = {
    none: "None recorded",
    local: "Local anesthesia",
    minimal: "Minimal sedation",
    moderate: "Moderate sedation",
    deep: "Deep sedation",
    general: "General anesthesia",
    other: "Other",
    pending: "Undecided",
  };
  const stages = { evaluation: "Evaluation recorded", hold: "On hold", cancelled: "Cancelled" };
  const read = () => role("admin", "clinician", "read_only");
  const write = () => role("admin", "clinician") && current()?.status === "active";
  const cases = () => (read() ? related("surgery_cases") : []);
  const find = (id) => cases().find((c) => c.id === Number(id));
  const events = (c) => related("surgery_events").filter((e) => e.case_id === c.id);
  const evaluation = (c) => events(c).find((e) => e.id === c.evaluation_id);
  const allowed = (c) => ["evaluation", "hold"].includes(c.stage);
  const patientName = () => ({ name: current().name, dob: current().dob ?? null });
  const visit = (a) => ({
    id: a.id,
    start: a.start,
    end: a.end,
    provider: a.provider,
    operatory: a.operatory,
    office_id: a.office_id ?? null,
    procedure_ids: a.procedure_ids ?? null,
  });
  const appointments = () =>
    related("appointments")
      .filter((a) => !["cancelled", "broken"].includes(a.status))
      .sort((a, b) => b.start.localeCompare(a.start));
  const available = () =>
    appointments().filter(
      (a) => !cases().some((c) => c.stage !== "cancelled" && c.appointment_id === a.id),
    );
  const appointmentName = (a) =>
    `${a.start.replace("T", " ")} · ${a.provider} · ${a.operatory} · ${a.status}`;
  const procedureName = (p) =>
    `${p.code} · ${p.description}${p.tooth ? " · Tooth #" + p.tooth : ""}`;
  const services = (a) =>
    (a?.procedure_ids || [])
      .map((id) => get("procedures", id))
      .filter(
        (s) =>
          s?.patient_id === patientId && ["planned", "accepted", "completed"].includes(s.status),
      );
  const forms = () => {
    const rows = related("patient_forms"),
      changed = new Set(rows.map((r) => r.correction?.source_id));
    return rows.filter(
      (r) =>
        r.status === "final" &&
        !changed.has(r.id) &&
        r.patient_snapshot.name === current().name &&
        r.patient_snapshot.dob === current().dob,
    );
  };
  const vitals = () => {
    const rows = related("vital_signs"),
      changed = new Set(rows.map((r) => r.supersedes_id));
    return rows.filter((r) => r.status === "signed" && !changed.has(r.id)).reverse();
  };
  const history = () => related("health_reviews").at(-1);
  const navigate = (id) => {
    go("Chart", title);
    document.getElementById("surgery-" + id)?.scrollIntoView({ block: "start" });
  };
  const helpers = {};
  function changed(e) {
    const flags = [],
      a = appointments().find((r) => r.id === e.appointment_id);
    if (
      !a ||
      Object.entries(visit(a)).some(([k, v]) => JSON.stringify(v) !== JSON.stringify(e.visit[k]))
    )
      flags.push("Appointment or attached services");
    if (e.identity.name !== current().name || e.identity.dob !== (current().dob ?? null))
      flags.push("Patient details");
    if ((history()?.id || null) !== e.health_review_id) flags.push("Health history");
    const snapshot = window.enamelMedical.snapshot(patientId);
    if (
      snapshot.review_id !== e.medical_snapshot.review_id ||
      snapshot.entry_ids.join(",") !== e.medical_snapshot.entry_ids.join(",")
    )
      flags.push("Medical lists");
    if (e.vital_id && !vitals().some((v) => v.id === e.vital_id))
      flags.push("Baseline measurements");
    if (e.form_ids.some((id) => !forms().some((f) => f.id === id))) flags.push("Signed forms");
    if (
      e.services.some(
        (s) =>
          !services(a).some(
            (p) =>
              p.id === s.id &&
              ["code", "description", "tooth", "surfaces", "provider"].every(
                (k) => (p[k] ?? null) === s[k],
              ),
          ),
      )
    )
      flags.push("Procedure details");
    return flags;
  }
  function evaluationDetail(e) {
    return `<p class="surgery-narrative">${esc(e.surgery_summary)}</p>${facts({ Appointment: e.appointment_start?.replace("T", " "), Room: e.visit.operatory, Services: e.service_summary, Referral: e.referral ? `#${e.referral.id} · ${e.referral.contact}` : "", "Health history": e.health_review_id ? `#${e.health_review_id}` : "", "List review": e.medical_snapshot.review_id ? `#${e.medical_snapshot.review_id}` : "", "Medical entry versions": e.medical_snapshot.entry_ids.map((i) => `#${i}`).join(", "), Baseline: e.vital_reading, Forms: e.forms.map((f) => `#${f.id} · ${f.title} · ${f.signer} (${f.role}) · ${new Date(f.signed_at).toLocaleString()}`).join("\n") })}`;
  }
  function record(c, e, print) {
    const replaced = events(c).find((r) => r.supersedes_id === e.id);
    const label = `${e.service_date} · ${e.title} · #${e.id}${replaced ? " · Superseded by #" + replaced.id : ""}`;
    const body = `<p class="muted">${esc(stages[e.stage] || "")} · ${esc(e.recorded_by.name)} · ${esc(new Date(e.created_at).toLocaleString())}</p>
 ${e.reason ? `<p><strong>${e.void ? "Voids" : "Revises"} #${e.supersedes_id}</strong> · ${esc(e.reason)}</p>` : ""}
 ${e.evaluation ? evaluationDetail(e) : helpers.details?.(c, e, print) || ""}`;
    return print
      ? `<section class="surgery-entry"><h3>${esc(label)}</h3>${body}</section>`
      : `<details class="surgery-entry"><summary>${esc(label)}</summary>${body}</details>`;
  }
  function card(c) {
    const e = evaluation(c),
      flags = allowed(c) ? changed(e) : [];
    const editable = write() && allowed(c);
    const linked = appointments().find((a) => a.id === c.appointment_id);
    return `<article class="panel surgery-chart" id="surgery-${c.id}">
 <div class="surgery-head"><div><small>Case #${c.id} · ${esc(c.visit_date)}</small><h3>${esc(c.procedure)}</h3><span>${esc(c.site)}${e.evaluation.teeth.length ? ` · Teeth ${esc(e.evaluation.teeth.join(", "))}` : ""}</span></div>
 <b class="surgery-stage ${c.stage === "hold" ? "surgery-hold" : ""}">${esc(stages[c.stage])}</b></div>
 <div class="surgery-facts">${facts({ Surgeon: c.surgeon, "Planned anesthesia": methods[c.method], Visit: linked ? appointmentName(linked) : "Unavailable", Evaluation: `${e.service_date} · ${e.recorded_by.name}` })}
 ${flags.length ? notice("Review changed sources before proceeding · " + flags.join(" · ")) : ""}
 ${c.stage === "hold" ? notice(`Hold recorded · ${e.evaluation.assessment}`) : ""}</div>
 <div class="surgery-tools">${actions(b("Print surgical record", `surgery-print:${c.id}`), linked ? b("View visit", `surgery-visit:${linked.id}`) : "")}
 ${actions(editable ? b("Cancel case", `surgery-cancel:${c.id}`) : "", editable && linked ? b("Revise evaluation", `surgery-edit:${c.id}`) : "", helpers.buttons?.(c, e, flags) || "")}</div>
 ${helpers.summary?.(c, e, flags) || ""}
 <details class="surgery-entries"><summary>Signed history · ${events(c).length}</summary>${events(c)
   .reverse()
   .map((r) => record(c, r, false))
   .join("")}</details>
 </article>`;
  }
  function draw() {
    const rows = cases().sort(
      (a, b) =>
        Number(a.stage === "cancelled") - Number(b.stage === "cancelled") ||
        b.visit_date.localeCompare(a.visit_date) ||
        b.id - a.id,
    );
    return (
      toolbar(
        "Surgical records",
        current() ? `${esc(current().name)} · Fictional documentation only` : "Choose a patient",
        (helpers.nav?.() || "") + (write() ? b("New evaluation", "surgery-new", "") : ""),
      ) +
      (rows.length
        ? rows.map(card).join("")
        : notice(
            "No surgical record on this chart. Choose a scheduled or historical visit to document an evaluation. A signed record does not provide clinical clearance.",
          ))
    );
  }
  section("Chart", "Chart & history", title, draw, read);
  function inspector(tooth) {
    if (!read()) return "";
    const linked = cases().filter(
      (c) => c.stage !== "cancelled" && evaluation(c).evaluation.teeth.includes(tooth),
    );
    return linked.length
      ? `<h4>Surgery</h4>${linked.map((c) => b(`Case #${c.id} · ${stages[c.stage]}`, `surgery-open:${c.id}`)).join("")}`
      : "";
  }
  action("surgery-open", navigate);
  action("surgery-visit", (id) => window.enamelCalendar.openVisit(+id, patientId));
  action("surgery-print", (id) => {
    const c = find(id);
    if (!c) return;
    paper(
      "Surgical record",
      `<article class="surgery-chart"><h2>Surgical record · Case #${c.id}</h2><p>${esc(current().name)} · Born ${esc(current().dob || "Date not recorded")} · ${esc(stages[c.stage])}</p>
 <p>Staff history including revisions · ${esc(localDate())} · Fictional documentation only</p>${helpers.print?.(c) || ""}${events(
   c,
 )
   .map((r) => record(c, r, true))
   .join("")}</article>`,
    );
  });
  const serviceSnapshot = (p) => ({
    id: p.id,
    code: p.code ?? null,
    description: p.description ?? null,
    tooth: p.tooth ?? null,
    surfaces: p.surfaces ?? null,
    provider: p.provider ?? null,
  });
  const inputs = [
    ["procedure", "Proposed care", 1000, true],
    ["site", "Site and laterality", 500, true],
    ["surgeon", "Surgeon", 150, true],
    ["anesthesia_lead", "Anesthesia provider", 150],
    ["history", "History and examination", 3000, true],
    ["medication_review", "Allergy and medication review", 2000],
    ["prior_reactions", "Prior anesthetics and reactions", 1500],
    ["consult", "Consultation", 1500],
    ["baseline", "Baseline observations", 1500],
    ["airway", "Airway evaluation", 1500],
    ["classification", "Recorded physical status", 200],
    ["last_intake", "Reported last intake", 500],
    ["instructions", "Instructions given", 2000],
    ["consent", "Consent documentation", 1500, true],
    ["assessment", "Clinician assessment and plan", 3000, true],
    ["notes", "Additional notes", 3000],
  ];
  function associated(rows, selected, key, describe) {
    return (
      rows
        .map((r) => check(`${key}_${r.id}`, describe(r), selected?.includes(r.id) ? "checked" : ""))
        .join("") || `<span class="muted">None available</span>`
    );
  }
  function edit(c) {
    if (!write() || (c && !allowed(c))) return;
    const previous = c ? evaluation(c) : null;
    const options = c ? appointments().filter((a) => a.id === c.appointment_id) : available();
    if (!options.length)
      throw Error(
        "Choose a visit without an active surgery record. Schedule an appointment first if needed.",
      );
    const at =
      options.find((a) => a.start.startsWith(localDate())) ||
      options.findLast((a) => a.start.slice(0, 10) > localDate()) ||
      options[0];
    const e = previous?.evaluation || {},
      health = history(),
      patient_id = patientId;
    const medical_snapshot = window.enamelMedical.snapshot(patient_id);
    const base = {
      patient_id,
      action: "evaluate",
      identity: patientName(),
      case_id: c?.id ?? null,
      revision: c?.revision || 0,
      previous_id: previous?.id ?? null,
      medical_snapshot,
      health_review_id: health?.id ?? null,
      request_id: requestId(),
    };
    const idList = (list, key, d) => list.filter((item) => d[`${key}_${item.id}`]).map((r) => r.id);
    const formOptions = forms();
    const input = ([key, label, n, required]) =>
      field(
        key,
        label,
        n > 1000 ? "textarea" : "text",
        e[key] ?? (key === "surgeon" ? at.provider : ""),
        `${required ? "required " : ""}maxlength="${n}"`,
      );
    const date = previous?.service_date || [localDate(), at.start.slice(0, 10)].sort()[0];
    const diff = previous ? changed(previous) : [];
    dialog(
      c ? `Revise evaluation · Case #${c.id}` : "Preoperative evaluation",
      note(
        `${current().name} · ${current().dob || "Birth date unavailable"} · For fictional documentation only. A signature does not establish clinical clearance.`,
      ) +
        (diff.length
          ? note(
              "Review changes to " +
                diff.join(", ") +
                ". Replaced or unavailable sources are no longer selected.",
            )
          : "") +
        select(
          "appointment_id",
          "Procedure visit",
          options.map((a) => [a.id, appointmentName(a)]),
          at.id,
          "required",
        ) +
        field("service_date", "Evaluation date", "date", date, `max="${localDate()}" required`) +
        `<div class="wide surgery-selection"><strong>Linked procedures</strong><div id="surgery-services"></div></div>` +
        inputs.slice(0, 2).map(input).join("") +
        field(
          "teeth",
          "Teeth (comma separated, optional)",
          "text",
          (e.teeth || []).join(", "),
          'placeholder="14, 15" maxlength="320"',
        ) +
        select(
          "referral_id",
          "Related referral",
          [
            ["", "None"],
            ...related("referrals").map((r) => [r.id, `#${r.id} · ${r.contact} · ${r.direction}`]),
          ],
          previous?.referral_id,
        ) +
        inputs.slice(2, 4).map(input).join("") +
        select(
          "method",
          "Planned anesthesia",
          Object.entries(methods),
          e.method || "pending",
          "required",
        ) +
        select(
          "vital_id",
          "Baseline readings",
          [
            ["", "No readings linked"],
            ...vitals().map((r) => [r.id, `${r.service_date} ${r.time || ""} · ${r.measurements}`]),
          ],
          previous?.vital_id,
        ) +
        (health
          ? `<details class="wide work-details"><summary>Health history #${health.id} · ${esc(health.reviewed_on)}</summary>${facts({ Allergies: health.allergies, Medications: health.medications, Conditions: health.conditions, Notes: health.notes })}</details>`
          : note("No signed health history recorded.")) +
        window.enamelMedical.evidence(medical_snapshot) +
        inputs.slice(4, 13).map(input).join("") +
        `<div class="wide surgery-selection"><strong>Reviewed signed forms</strong>${associated(formOptions, previous?.form_ids, "form", (r) => `#${r.id} · ${r.template_snapshot.title} · ${r.signature.signer_name} · ${new Date(r.finalized_at).toLocaleDateString()}`)}</div>` +
        inputs.slice(13).map(input).join("") +
        select(
          "stage",
          "Record status",
          [
            ["evaluation", "Evaluation recorded"],
            ["hold", "On hold"],
          ],
          c?.stage || "evaluation",
          "required",
        ) +
        (c ? field("reason", "Reason for revision", "text", "", "required maxlength=1000") : "") +
        confirm("I reviewed the selected chart records, evaluation and plan. Sign this version."),
      async (d) => {
        const a = options.find((r) => r.id === Number(d.appointment_id));
        const items = services(a);
        const selected = items.filter((s) => d["service_" + s.id]);
        const values = Object.fromEntries(inputs.map(([k]) => [k, d[k]]));
        await api("surgery/evaluation", {
          ...base,
          appointment_id: a.id,
          visit: visit(a),
          service_date: d.service_date,
          stage: d.stage,
          form_ids: idList(formOptions, "form", d),
          procedure_ids: selected.map((p) => p.id),
          selected_services: selected.map(serviceSnapshot),
          referral_id: Number(d.referral_id) || null,
          vital_id: Number(d.vital_id) || null,
          evaluation: {
            ...values,
            method: d.method,
            teeth: d.teeth
              .toUpperCase()
              .split(/[,\s]+/)
              .filter(Boolean),
          },
          reason: d.reason || "",
          confirm: !!d.confirm,
        });
      },
      c ? "Sign revision" : "Sign evaluation",
      true,
    );
    const f = $("#form").elements;
    let last = at;
    const update = () => {
      const a = options.find((i) => i.id === Number(f.appointment_id.value));
      const cutoff = [a.start.slice(0, 10), localDate()].sort()[0];
      f.service_date.max = cutoff;
      if (f.service_date.value > cutoff && !c) f.service_date.value = cutoff;
      if (!c && f.surgeon.value === last.provider) f.surgeon.value = a.provider;
      $("#surgery-services").innerHTML = associated(
        services(a),
        previous?.procedure_ids,
        "service",
        procedureName,
      );
      last = a;
    };
    f.appointment_id.addEventListener("change", update);
    update();
  }
  action("surgery-new", () => edit(null));
  action("surgery-edit", (id) => edit(find(id)));
  action("surgery-cancel", (id) => {
    const c = find(id);
    if (!write() || !c || !allowed(c)) return;
    const key = requestId();
    dialog(
      "Cancel surgical case",
      note(
        `Case #${id} · ${c.procedure}. This cancels the surgical record only. The appointment, charges and treatment plan stay unchanged.`,
      ) +
        field("reason", "Reason for cancellation", "textarea", "", "required maxlength=1000") +
        confirm("Cancel this case and keep its signed history."),
      async (d) =>
        api("surgery/evaluation", {
          action: "cancel",
          patient_id: c.patient_id,
          case_id: c.id,
          revision: c.revision,
          previous_id: c.evaluation_id,
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Sign cancellation",
    );
  });
  window.enamelSurgery = {
    read,
    write,
    find,
    events,
    cases,
    evaluation,
    helpers,
    navigate,
    inspector,
    stages,
    changed,
    methods,
    appointmentName,
  };
})();

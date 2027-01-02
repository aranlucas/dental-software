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
    cents,
    events,
  } = workspace;
  const canRead = () => role("admin", "clinician", "read_only");
  const author = (item) => esc(item.recorded_by?.name || "System");
  const currentItem = (kind, id) => related(kind).find((r) => r.id === Number(id));
  const careAction = (key, run) =>
    action(key, (...params) => {
      if (!clinicalRole() || !current()) throw Error("Choose a patient with clinical access.");
      return run(...params);
    });
  const empty = () => notice("Choose or add a patient to get started.");
  const review = () => related("health_reviews").at(-1);
  const fromToday = (n) => dayOffset(localDate(), n);
  const exams = () => related("examinations").reverse();
  const baseFields = () => ({ patient_id: patientId, health_review_id: review()?.id ?? null });
  const examSelect = (id) =>
    select(
      "exam_id",
      "Linked exam",
      [
        ["", "No linked exam"],
        ...exams().map((e) => [e.id, `${e.exam_date} · ${e.exam_type} #${e.id}`]),
      ],
      id,
    );
  const dateField = (name, label, value = localDate()) =>
    field(name, label, "date", value, `required max="${localDate()}"`);
  const note = (name, label, value = "") =>
    field(name, label, "textarea", value, 'required maxlength="20000"');
  const attest = (label) =>
    `<label class="wide work-check"><input type="checkbox" name="attest" required><span>${esc(label)}</span></label>`;
  const healthFacts = (h) =>
    facts({
      Allergies: h.allergies,
      Medications: h.medications,
      Conditions: h.conditions,
      "Review notes": h.notes,
    });
  function healthPanel() {
    const h = review();
    const body = h
      ? `<div class="body"><p class="muted">Reviewed ${esc(h.reviewed_on)} by ${author(h)} · Review #${h.id}</p>${healthFacts(h)}</div>`
      : notice(
          "No structured health review on file. Record what was reviewed, including unknowns.",
        );
    const prior = related("health_reviews").reverse().slice(1);
    return panel(
      "Health history",
      (current().medical_alerts
        ? `<div class="alert"><b>Patient alerts</b> · ${esc(current().medical_alerts)}</div>`
        : "") +
        body +
        (prior.length
          ? `<details class="work-details"><summary>Previous reviews (${prior.length})</summary>${prior.map((r) => `<h4>${esc(r.reviewed_on)} · ${author(r)} · #${r.id}</h4>${healthFacts(r)}`).join("")}</details>`
          : ""),
      clinicalRole() ? b(h ? "Update health history" : "Review health history", "health", "") : "",
    );
  }
  function examCard(e) {
    const addenda = related("exam_addenda").filter((a) => a.exam_id === e.id);
    const linked = currentItem("health_reviews", e.health_review_id);
    const observations = e.finding_ids
      .map((id) => currentItem("tooth_findings", id))
      .filter(Boolean);
    return panel(
      `${esc(e.exam_type)} exam · ${esc(e.exam_date)} · #${e.id}`,
      `<div class="body">${badge(e.status)} <span class="muted"> ${author(e)} · ${esc(date(e.created_at))}${e.appointment_id ? ` · Visit #${e.appointment_id}` : ""}</span>` +
        facts({
          Subjective: e.subjective,
          Objective: e.objective,
          "Vital signs at signing": e.vital_reading,
          "Later correction":
            e.vital_id && related("vital_signs").some((v) => v.supersedes_id === e.vital_id)
              ? "See Vital signs for the updated history."
              : "",
          Assessment: e.assessment,
          Plan: e.plan,
        }) +
        (linked
          ? `<details><summary>Health review #${linked.id} at signing</summary>${healthFacts(linked)}</details>`
          : '<p class="muted">No linked health review.</p>') +
        (window.enamelMedical?.evidence(e.medical_snapshot) || "") +
        observations
          .map(
            (f) =>
              `<p>Finding #${f.id} · Tooth ${esc(f.tooth)} ${esc(f.surfaces)} · ${esc(f.finding)} ${esc(f.note)}</p>`,
          )
          .join("") +
        addenda
          .map(
            (a) =>
              `<div class="work-event"><b>Addendum</b> · ${author(a)} · ${esc(date(a.created_at))}<p>${esc(a.body)}</p></div>`,
          )
          .join("") +
        "</div>",
      clinicalRole()
        ? `<div class="actions">${b("Addendum", `addendum:${e.id}`)}${b("Refer", `referral:${e.id}`)}${b("Plan care", `plan-exam:${e.id}`, "")}</div>`
        : "",
    );
  }
  section(
    "Chart",
    "Chart & history",
    "Exams & health",
    () =>
      !current()
        ? empty()
        : toolbar(
            "Examinations",
            `${esc(current().name)} · Signed notes and clinical history`,
            b("Print", "print") + (clinicalRole() ? b("New exam", "exam", "") : ""),
          ) +
          healthPanel() +
          (window.enamelVitals?.panel() || "") +
          (exams().map(examCard).join("") || notice("No signed examinations yet.")),
    canRead,
  );
  careAction("health", () => {
    const prior = review() || {},
      model = baseFields();
    dialog(
      "Review health history",
      dateField("reviewed_on", "Review date") +
        `<p class="muted">For ${esc(current().name)}. Review each entry before saving a new version.</p>` +
        note("allergies", "Allergies and reactions", prior.allergies) +
        note("medications", "Current medications", prior.medications) +
        note("conditions", "Medical conditions", prior.conditions) +
        field("notes", "Review notes", "textarea", prior.notes || ""),
      (d) => api("care/health", { ...d, ...model }),
      "Save review",
      true,
    );
  });
  careAction("exam", () => {
    const model = { ...baseFields(), medical_snapshot: window.enamelMedical?.snapshot(patientId) };
    const visits = related("appointments")
      .filter(
        (a) => !["cancelled", "broken"].includes(a.status) && a.start.slice(0, 10) <= localDate(),
      )
      .sort((a, b) => b.start.localeCompare(a.start));
    const findings = currentFindings();
    dialog(
      "New examination",
      select("exam_type", "Exam type", [
        "Comprehensive",
        "Periodic",
        "Limited",
        "Emergency",
        "Postoperative",
        "Consultation",
      ]) +
        dateField("exam_date", "Exam date") +
        select("appointment_id", "Visit", [
          ["", "No linked visit"],
          ...visits.map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.reason}`]),
        ]) +
        `<p class="muted">${review() ? `Health review #${review().id} · Allergies: ${esc(review().allergies)}` : "No structured health history on file."}</p>` +
        (window.enamelMedical?.evidence(model.medical_snapshot) || "") +
        (window.enamelVitals?.select() || "") +
        (findings.length
          ? `<details class="wide"><summary>Link chart findings</summary>${findings
              .map(
                (f) =>
                  `<label class="work-check"><input type="checkbox" name="exam_finding" value="${f.id}"><span>${esc(f.observed_date)} · #${esc(f.tooth)} ${esc(f.surfaces)} · ${esc(f.finding)}</span></label>`,
              )
              .join("")}</details>`
          : "") +
        window.enamelDictation.button("soap") +
        note("subjective", "Subjective · patient concerns") +
        note("objective", "Objective · observations") +
        note("assessment", "Assessment") +
        note("plan", "Plan") +
        attest(
          `I reviewed this examination for ${current().name}. Sign as ${window.enamelStaff.display_name}. Corrections will be addenda.`,
        ),
      (d) => {
        delete d.exam_finding;
        return api("care/exams", {
          ...model,
          ...d,
          appointment_id: Number(d.appointment_id) || null,
          vital_id: Number(d.vital_id) || null,
          finding_ids: checkedIds("exam_finding"),
          attest: d.attest === "on",
        });
      },
      "Sign exam",
      true,
    );
  });
  document.addEventListener("change", ({ target }) => {
    if (target.name === "appointment_id" && $("#fields [name=exam_date]")) {
      const visit = currentItem("appointments", target.value);
      if (visit) $("#fields [name=exam_date]").value = visit.start.slice(0, 10);
    }
  });
  careAction("addendum", (id) =>
    dialog(
      `Addendum to exam #${id}`,
      note("body", "Addendum"),
      (d) => api(`care/exams/${id}/addenda`, { ...d, patient_id: patientId }),
      "Attach addendum",
    ),
  );
  careAction("plan-exam", (id) => {
    go("Treatment", "Cases");
    newCase(id);
  });

  function referralCard(r) {
    const closed = ["closed", "cancelled", "declined"].includes(r.status);
    return panel(
      `${esc(r.contact)} · ${esc(r.specialty)}`,
      `<div class="body">${badge(r.status)} · ${esc(r.direction)} · ${author(r)} ${closed ? "" : `· Follow up ${esc(r.due_date)}`}` +
        facts({
          ...(r.directory
            ? {
                Organization: r.directory.organization,
                Directory: "Source #" + r.directory.source_id,
              }
            : {}),
          Phone: r.phone,
          Tooth: r.tooth,
          "Linked exam": r.exam_id,
          Reason: r.reason,
        }) +
        (window.enamelConsults?.status(r) || "") +
        events(r) +
        "</div>",
      `<div class="actions">${b("Follow-up", "consult-open:" + r.id)}${b("Referral letter", `letter:${r.id}`)}${clinicalRole() && !closed ? b("Log progress", `refer-progress:${r.id}`, "") : ""}</div>`,
    );
  }
  let letterId = 0;
  section(
    "Chart",
    "Chart & history",
    "Referrals",
    () => {
      if (!current()) return empty();
      const letter = currentItem("referrals", letterId);
      if (letter) {
        return (
          toolbar(
            "Referral letter",
            "Review before printing. No message will be sent.",
            b("Back to referrals", "letter:0") + b("Print letter", "print", ""),
          ) +
          `<article class="panel body work-letter"><h2>${esc($(".practice")?.firstChild?.textContent || "Dental practice")}</h2><p>${esc(localDate())}</p><h3>${esc(letter.direction === "outgoing" ? "To" : "From")} ${esc(letter.contact)} · ${esc(letter.specialty)}</h3><p>${esc(current().name)} · Born ${esc(current().dob || "Unknown")}</p>` +
          facts({
            ...(letter.directory
              ? { Organization: letter.directory.organization, Address: letter.directory.address }
              : {}),
            Tooth: letter.tooth,
            "Reason for referral": letter.reason,
            "Recorded by": letter.recorded_by?.name,
          }) +
          "<p>Fictional demonstration record</p></article>"
        );
      }
      return (
        toolbar(
          "Referrals",
          `${esc(current().name)} · Incoming and outgoing care`,
          clinicalRole() ? b("New referral", "referral", "") : "",
        ) +
        (related("referrals").reverse().map(referralCard).join("") ||
          notice("No referrals for this patient."))
      );
    },
    canRead,
  );
  action("letter", (id) => {
    letterId = Number(id);
    render();
  });
  window.addEventListener("enamel-logout", () => {
    letterId = 0;
  });
  $("#patient-select").addEventListener(
    "change",
    () => {
      letterId = 0;
    },
    true,
  );
  careAction("referral", (exam) =>
    dialog(
      "New referral",
      select("direction", "Direction", ["outgoing", "incoming"]) +
        examSelect(exam) +
        (window.enamelSources?.doctors() || "") +
        field("contact", "Referral contact", "text", "", "required") +
        field("specialty", "Specialty or service", "text", "", "required") +
        field("phone", "Contact phone", "tel") +
        field("tooth", "Tooth (optional)") +
        field("due_date", "Follow-up date", "date", fromToday(14), "required") +
        note("reason", "Reason for referral"),
      async (d) => {
        const result = await api("care/referrals", {
          ...d,
          source_version_id: Number(d.source_version_id) || null,
          exam_id: Number(d.exam_id) || null,
          patient_id: patientId,
        });
        if (window.enamelStaff && result.patient_id === patientId) {
          letterId = 0;
          go("Chart", "Referrals");
        }
        return result;
      },
      "Save referral",
      true,
    ),
  );
  careAction("refer-progress", (id) => {
    const r = currentItem("referrals", id);
    dialog(
      "Referral progress",
      select("status", "Progress", [
        "contacted",
        "scheduled",
        "report received",
        "closed",
        "cancelled",
      ]) +
        field("due_date", "Follow-up date", "date", r.due_date, "required") +
        note("note", "Outcome or next step"),
      (d) =>
        api(`care/referrals/${id}/progress`, { ...d, revision: r.revision, patient_id: patientId }),
    );
  });

  const specialtyTypes = [
    "Implant",
    "Orthodontic visit",
    "Prescription history",
    "Vital signs",
    "Prosthesis",
  ];
  section(
    "Chart",
    "Chart & history",
    "Specialty records",
    () => {
      if (!current()) return empty();
      const items = related("specialty_records").reverse(),
        superseded = new Set(items.map((i) => i.supersedes_id));
      return (
        toolbar(
          "Specialty records",
          `${esc(current().name)} · Device tracking, visits and historical documentation`,
          b("Open vitals", "vs-show") +
            b("Open implants", "imp-back") +
            b("Open prostheses", "prost-open") +
            b("Open orthodontics", "ortho-back") +
            (clinicalRole() ? b("Add record", "specialty", "") : ""),
        ) +
        (items
          .map((i) =>
            panel(
              `${esc(i.record_type)} · ${esc(i.service_date)} · #${i.id}`,
              `<div class="body">${author(i)} ${superseded.has(i.id) ? badge("corrected") : ""}${facts({ Tooth: i.tooth, Description: i.description, Reference: i.reference, Notes: i.notes, "Corrects record": i.supersedes_id })}</div>`,
              clinicalRole() && !superseded.has(i.id) ? b("Correct", `specialty:${i.id}`) : "",
            ),
          )
          .join("") || notice("No specialty records for this patient."))
      );
    },
    canRead,
  );
  careAction("specialty", (id) => {
    const prior = currentItem("specialty_records", id) || {};
    dialog(
      id ? "Correct specialty record" : "Add specialty record",
      select("record_type", "Record type", id ? [prior.record_type] : specialtyTypes) +
        dateField("service_date", "Service date", prior.service_date) +
        field("tooth", "Tooth (required for implants)", "text", prior.tooth) +
        field("reference", "Lot, source or reference", "text", prior.reference, "required") +
        note("description", "Description", prior.description) +
        field("notes", "Notes", "textarea", prior.notes) +
        '<p class="wide muted">Historical documentation only. No prescription is issued or transmitted.</p>',
      (d) =>
        api("care/specialty", { ...d, patient_id: patientId, supersedes_id: prior.id ?? null }),
      "Save record",
      true,
    );
  });
  const activeVisit = (id) =>
    related("appointments").find(
      (a) => !["broken", "cancelled"].includes(a.status) && a.procedure_ids?.includes(id),
    );
  function eligibility(p) {
    return (
      p.status === "planned" &&
      !activeVisit(p.id) &&
      !related("appointment_queue").some(
        (q) =>
          ["planned", "unscheduled", "scheduled"].includes(q.status) &&
          q.procedure_ids?.includes(p.id),
      ) &&
      !related("recalls").some((r) => r.status !== "completed" && r.procedure_ids?.includes(p.id))
    );
  }
  function phaseTargets(item, phase) {
    const option = item.options[item.selected_option];
    return (
      option?.lines
        .filter(
          (l) =>
            l.phase === phase &&
            currentItem("procedures", l.procedure_id)?.status === "accepted" &&
            !activeVisit(l.procedure_id) &&
            !related("appointment_queue").some(
              (q) =>
                ["planned", "unscheduled", "scheduled"].includes(q.status) &&
                q.procedure_ids?.includes(l.procedure_id),
            ) &&
            !related("recalls").some(
              (r) => r.status !== "completed" && r.procedure_ids?.includes(l.procedure_id),
            ),
        )
        .map((l) => l.procedure_id) || []
    );
  }

  function quotesFor(lines) {
    if (!lines.length) return [];
    return related("case_estimates").flatMap((q) => {
      const matches = lines.map((line) =>
        q.lines.find(
          (old) =>
            old.procedure_id === (line.procedure_id ?? line.id) &&
            ["fee_cents", "code", "description", "tooth", "surfaces"].every(
              (k) => (old[k] ?? "") === (line[k] ?? ""),
            ),
        ),
      );
      if (matches.some((v) => !v)) return [];
      if (
        q.source === "office" &&
        (q.lines.length !== lines.length ||
          q.lines.some((entry, i) => {
            const phase = (x) => lines[matches.indexOf(x)]?.phase ?? 1;
            return i > 0 && phase(entry) < phase(q.lines[i - 1]);
          }))
      )
        return [];
      const sum = (key) => matches.reduce((n, l) => n + l[key], 0);
      return [
        {
          ...q,
          lines: matches,
          benefit_cents: sum("benefit_cents"),
          patient_cents: sum("patient_cents"),
          reduction_cents: sum("reduction_cents"),
          deductible_cents: sum("deductible_cents"),
        },
      ];
    });
  }
  function estimateText(o) {
    if (o.discount) return window.enamelDiscounts.describe(o.discount);
    if (o.membership) return window.enamelMemberPricing.describe(o.membership);
    const q = o.estimate;
    return q
      ? `${q.source === "office" ? `Office projection · ${q.service_date} · Pending claims ${q.include_pending ? "included" : "excluded"} · ` : ""}${q.carrier} · ${q.plan_name} · Through ${q.expires} · Est. insurance ${money(q.benefit_cents)} · Reduction ${money(q.reduction_cents)} · Est. patient ${money(q.patient_cents)}${q.plans ? ` · ${q.plans.map((p) => `${p.carrier} ${money(p.benefit_cents)}`).join(" / ")}` : ` including ${money(q.deductible_cents)} deductible`}`
      : o.insurance_cents == null
        ? "Insurance not estimated"
        : `Est. insurance ${money(o.insurance_cents)}${o.total_cents != null ? " · Est. patient " + money(o.total_cents - o.insurance_cents) : ""}`;
  }
  const keyOf = (q) => (q ? `${q.id}-${q.revision}` : "");
  function isStale(o) {
    if (o.discount)
      return related("treatment_cases").some(
        (c) => state.stale_discount_cases?.includes(c.id) && c.options.includes(o),
      );
    if (o.membership) return state.stale_membership_quotes?.includes(o.membership.digest);
    return o.estimate && !quotesFor(o.lines).some((q) => keyOf(q) === keyOf(o.estimate));
  }
  function quoteControls(lines, selected = "") {
    const choices = quotesFor(lines);
    const chosen = choices.find((q) => keyOf(q) === selected);
    return (
      select(
        "quote",
        "Payer response or office projection",
        [
          ["", "Manual or no estimate"],
          ...choices.map((q) => [
            keyOf(q),
            `${q.source === "office" ? "Office projection" : "Payer response"} · ${q.carrier} · #${q.id} · ${q.received_on} · Plan ${money(q.benefit_cents)}`,
          ]),
        ],
        selected,
      ) +
      `<div class="wide" aria-live="polite">${chosen ? notice(estimateText({ estimate: chosen })) : choices.length ? "" : notice("No current payer response or office projection matches this selection.")}</div>`
    );
  }
  function captureEstimate(root) {
    const discount = window.enamelDiscounts.capture(root);
    if (discount) return { discount };
    const membership = window.enamelMemberPricing?.capture(root);
    if (membership) return { membership };
    const key = root.querySelector("[name=quote]")?.value;
    if (key) {
      const q = related("case_estimates").find((q) => keyOf(q) === key);
      if (!q) throw Error("Review current insurance estimates.");
      return { estimate: { id: q.id, revision: q.revision, source: q.source } };
    }
    const amount = root.querySelector("[name=insurance]").value;
    return { insurance_cents: amount ? cents(amount) : null };
  }
  function linkControls(root, lines, initial, replace = true) {
    const fieldset = root.querySelector(".care-quote");
    const picker = fieldset.querySelector("[name=quote]");
    const old = initial ?? picker?.value ?? "";
    if (replace || !picker) {
      fieldset.hidden = !lines.length || !related("case_estimates").length;
      fieldset.innerHTML = fieldset.hidden ? "" : quoteControls(lines, old);
    } else {
      const q = quotesFor(lines).find((q) => keyOf(q) === old);
      fieldset.querySelector("[aria-live]").innerHTML = q
        ? notice(estimateText({ estimate: q }))
        : "";
    }
    const linked = !!fieldset.querySelector("[name=quote]")?.value;
    const field = root.querySelector("[name=insurance]");
    field.disabled = linked;
    field.parentElement.hidden = linked;
    window.enamelMemberPricing?.sync(root);
    window.enamelDiscounts.sync(root);
  }
  careAction("case-estimate", (id, index) => {
    const c = currentItem("treatment_cases", id),
      o = c.options[index];
    dialog(
      "Review case estimate",
      `<div class="wide"><b>${esc(o.name)} · ${money(o.total_cents)}</b><p>Current · ${esc(estimateText(o))}</p></div><div class="care-quote wide work-grid"></div>` +
        field(
          "insurance",
          "Est. insurance ($), optional",
          "number",
          !o.estimate && o.insurance_cents != null ? (o.insurance_cents / 100).toFixed(2) : "",
          `step="0.01" min="0" max="${o.total_cents / 100}"`,
        ) +
        workspace.note(
          "Use one plan for these services, enter a manual estimate or leave the amount blank to remove it. Give the patient a new pass after making changes.",
        ) +
        note("note", "Reason for change") +
        workspace.confirm("I reviewed the revised figures and the planned services."),
      (d) =>
        api(`care/cases/${id}/estimate`, {
          patient_id: patientId,
          option_index: Number(index),
          revision: c.revision,
          ...captureEstimate($("#fields")),
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Update estimate",
      true,
    );
    const root = $("#fields");
    linkControls(root, o.lines, keyOf(o.estimate));
    window.enamelMemberPricing.attach(root, o);
    window.enamelDiscounts.attach(root, o);
    const picker = root.querySelector("[name=quote]");
    picker?.addEventListener("change", () => linkControls(root, o.lines, undefined, false));
  });
  function estimateHistory(item) {
    const changes = item.events.filter((e) => e.kind === "estimate");
    return changes.length
      ? `<details class="work-details care-estimate-history"><summary>Estimate changes (${changes.length})</summary>${changes.map((e) => `<div class="work-event"><b>${esc(item.options[e.option_index].name)} · ${esc(date(e.recorded_at))}</b><p>Before · ${esc(estimateText(e.before))}</p><p>After · ${esc(estimateText(e.after))}</p><small>${esc(e.note)} · ${esc(e.recorded_by?.name)}</small></div>`).join("")}</details>`
      : "";
  }
  function optionCard(item, option, index) {
    const chosen = index === item.selected_option,
      pending = ["presented", "deferred"].includes(item.status);
    const phases = [...new Set(option.lines.map((l) => l.phase))];
    const summary =
      `<small>${esc(estimateText(option))}</small>` +
      (pending && isStale(option)
        ? notice("This estimate needs review before the patient can accept the case.")
        : "");
    const phaseCards = phases
      .map((phase) => {
        const lines = option.lines.filter((l) => l.phase === phase);
        const projection = option.membership?.schedule.find((s) => s.phase === phase);
        const schedule =
          chosen && clinicalRole() && phaseTargets(item, phase).length
            ? b(`Schedule phase ${phase}`, `phase:${item.id}:${phase}`)
            : "";
        return (
          `<div class="work-phase"><div class="work-line"><b>Phase ${phase}</b><span>${money(lines.reduce((sum, l) => sum + l.fee_cents, 0))}</span></div>` +
          (projection
            ? `<p class="muted">${esc(window.enamelMemberPricing.phaseText(projection))}</p>`
            : "") +
          lines
            .map((l) => {
              const p = currentItem("procedures", l.procedure_id),
                visit = activeVisit(l.procedure_id);
              const status = chosen
                ? p?.status === "completed"
                  ? "Completed"
                  : visit
                    ? `Booked ${visit.start.replace("T", " ")}`
                    : p?.status
                : "";
              const disposition = chosen
                ? state.case_discount_updates?.find(
                    (x) => x.case_id === item.id && x.procedure_id === l.procedure_id,
                  )?.status
                : null;
              const concession = option.discount?.lines.find(
                (x) => x.procedure_id === l.procedure_id,
              );
              const priced = option.membership?.lines.find(
                (x) => x.procedure_id === l.procedure_id,
              )?.line;
              const reconsider =
                p?.declined_case_id === item.id && clinicalRole()
                  ? b("Reconsider", `reconsider:${item.id}:${p.id}`)
                  : "";
              return `<div class="work-line"><div>${esc(l.description)}<small>${esc(l.code)} ${l.tooth ? `· Tooth ${esc(l.tooth)} ${esc(l.surfaces)}` : ""} ${status ? `· ${esc(status)}` : ""}</small>${concession?.discount_cents ? `<small>Self-pay discount ${money(concession.discount_cents)} · Est. ${money(concession.net_cents)}${disposition ? ` · ${esc(disposition)}` : ""}</small>` : ""}${priced ? `<small>${esc(window.enamelMemberships.explain(priced))} · ${money(priced.discount_cents)} off · Est. ${money(priced.net_cents)}</small>` : ""}</div><span>${money(l.fee_cents)}</span></div>${reconsider}`;
            })
            .join("") +
          schedule +
          "</div>"
        );
      })
      .join("");
    return `<article class="work-option ${chosen ? "chosen" : ""}"><div class="work-line"><h4>${esc(option.name)}</h4>${chosen ? badge("Accepted") : !pending && item.status !== "withdrawn" ? badge("Declined") : ""}</div><strong>${money(option.total_cents)}</strong>${summary}<p>${esc(option.notes)}</p>${phaseCards}${pending && clinicalRole() ? workspace.actions(b("Review estimate", `case-estimate:${item.id}:${index}`), item.options.some(isStale) ? "" : b("Accept option", `decision:${item.id}:accepted:${index}`, "")) : ""}</article>`;
  }

  function decisionInfo(item, final) {
    if (!final?.attested) return "";
    const d = related("treatment_decisions").find((x) => x.case_id === item.id),
      review = d && related("decision_reviews").find((x) => x.decision_id === d.id);
    if (!d)
      return `<p>Decision recorded for <b>${esc(final.signer)}</b> by ${esc(final.recorded_by?.name)} on ${esc(date(final.recorded_at))}.</p>`;
    const source = d.source === "portal" ? "Patient portal" : "Office";
    const label =
      d.method === "reported"
        ? "Reported decision"
        : d.method === "drawn"
          ? "Drawn signature"
          : "Typed signature";
    return `<div class="decision-entry"><div><strong>${esc(d.signer)} · ${label}</strong>
       <small>${source} · ${esc(date(d.signed_at))} · Receipt #${d.id}</small>
       <small>${review ? `Countersigned by ${esc(review.recorded_by?.name)} on ${esc(date(review.created_at))}` : "Awaiting practice review"}</small></div>
       ${b(review || !clinicalRole() ? "View decision" : "Review decision", `case-evidence:${d.id}`)}</div>`;
  }
  function caseCard(item) {
    const pending = ["presented", "deferred"].includes(item.status);
    const final = item.events.at(-1);
    const decisions =
      pending && clinicalRole()
        ? b("Defer", `decision:${item.id}:deferred`) +
          b("Decline all", `decision:${item.id}:declined`) +
          b("Withdraw", `decision:${item.id}:withdrawn`)
        : "";
    const prior = (item.reconsiderations || [])
      .map(
        (r) =>
          `<p>Procedure #${r.procedure_id} reconsidered · ${esc(r.reason)} · ${esc(r.recorded_by?.name)}</p>`,
      )
      .join("");
    return panel(
      `${esc(item.name)} · #${item.id}`,
      `<div class="body"><div class="work-line"><div>${badge(item.status)} ${item.exam_id ? `· Exam #${item.exam_id}` : ""} · ${author(item)} · ${esc(date(item.created_at))}</div>${pending ? `<b>Follow up ${esc(item.follow_up)}</b>` : ""}</div>` +
        `<div class="work-options">${item.options.map((option, i) => optionCard(item, option, i)).join("")}</div><p class="muted">Fees at presentation. Estimates do not guarantee insurance payment or reserve membership benefits. Actual benefits may change.</p>` +
        decisionInfo(item, final) +
        estimateHistory(item) +
        events({ ...item, events: item.events.filter((e) => e.kind !== "estimate") }) +
        prior +
        "</div>",
      `<div class="actions">${item.status === "accepted" && clinicalRole() && window.enamelSequences?.available(item).length ? b("Plan visits", "sq-start:" + item.id) : ""}${item.status === "withdrawn" ? "" : b("Print case", `case-print:${item.id}`)}${decisions}</div>`,
    );
  }
  section(
    "Treatment",
    "Procedures",
    "Cases",
    () =>
      !current()
        ? empty()
        : toolbar(
            "Treatment cases",
            `${esc(current().name)} · Compare options and schedule accepted care`,
            clinicalRole()
              ? btn("+ Add procedure", "procedure", "secondary") + b("New case", "new-case", "")
              : "",
          ) +
          (related("treatment_cases").reverse().map(caseCard).join("") ||
            notice(
              "Choose planned procedures to present them as one or more options. Procedures can be shared between options.",
            )),
    canRead,
  );

  function newCase(examId) {
    const eligible = related("procedures").filter(eligibility);
    if (!eligible.length) {
      notify(
        "Add an unassigned planned procedure before presenting a case. Scheduled, queued and recall items are already assigned.",
      );
      return;
    }
    const lineControls = eligible
      .map(
        (p) =>
          `<div class="work-procedure"><label class="work-check"><input type="checkbox" name="case_procedure" value="${p.id}"><span>${esc(p.description)}<small>${esc(p.code)} ${p.tooth ? `· #${esc(p.tooth)} ${esc(p.surfaces)}` : ""} · ${money(p.fee_cents)}</small></span></label>${field("phase", "Phase", "number", 1, 'min="1" max="20" required')}</div>`,
      )
      .join("");
    function option(number) {
      return `<fieldset class="wide work-case-option"><legend>Option ${number}</legend><div class="work-grid">${field("option_name", "Option name", "text", "", 'required maxlength="150"')}${field("insurance", "Est. insurance ($), optional", "number", "", 'step="0.01" min="0"')}${field("option_notes", "Option notes", "textarea")}</div>${lineControls}<div class="care-quote wide work-grid" hidden></div><div class="work-line"><output>Total ${money(0)}</output>${number > 1 ? b("Remove option", `remove-option:${number}`) : ""}</div></fieldset>`;
    }
    dialog(
      "Present a treatment case",
      field("name", "Case name", "text", "", 'required maxlength="150"') +
        examSelect(examId) +
        field("follow_up", "Follow-up date", "date", fromToday(7), "required") +
        '<p class="muted">Number visits starting with phase 1. Presented procedures are held until the case is resolved. No charges are posted.</p>' +
        `<div id="case-options" class="wide">${option(1)}</div><div class="wide">${b("Add alternative", "add-option")}</div>`,
      (d) => {
        const options = [...document.querySelectorAll("#case-options fieldset")].map((f) => {
          const get = (name) => f.querySelector(`[name=${name}]`).value;
          const lines = [...f.querySelectorAll("[name=case_procedure]:checked")].map((box) => {
            const procedure_id = Number(box.value);
            return {
              procedure_id,
              fee_cents: eligible.find((p) => p.id === procedure_id).fee_cents,
              phase: Number(box.closest(".work-procedure").querySelector("[name=phase]").value),
            };
          });
          if (!lines.length) throw Error("Choose at least one procedure for every option.");
          return {
            name: get("option_name"),
            notes: get("option_notes"),
            ...captureEstimate(f),
            lines,
          };
        });
        return api("care/cases", {
          patient_id: patientId,
          name: d.name,
          exam_id: Number(d.exam_id) || null,
          follow_up: d.follow_up,
          options,
        });
      },
      "Present case",
      true,
    );
    const container = $("#case-options");
    window.enamelMemberPricing.attach(container.firstElementChild);
    window.enamelDiscounts.attach(container.firstElementChild);
    const renumber = () => {
      [...container.children].forEach((el, i) => {
        el.querySelector("legend").textContent = `Option ${i + 1}`;
        const remove = el.querySelector('[data-work^="remove-option:"]');
        if (remove) remove.dataset.work = `remove-option:${i + 1}`;
      });
      $("#fields [data-work=add-option]").hidden = container.childElementCount >= 5;
    };
    // Keep draft controls local to this form. Rebuilding would discard choices.
    $("#fields [data-work=add-option]").onclick = () => {
      if (container.childElementCount >= 5) return;
      container.insertAdjacentHTML("beforeend", option(container.childElementCount + 1));
      window.enamelMemberPricing.attach(container.lastElementChild);
      window.enamelDiscounts.attach(container.lastElementChild);
      renumber();
      container.lastElementChild.querySelector("[name=option_name]").focus();
    };
    container.addEventListener("click", (e) => {
      const remove = e.target.closest('[data-work^="remove-option:"]');
      if (remove) {
        remove.closest("fieldset").remove();
        renumber();
      }
    });
    container.addEventListener("change", (e) => {
      const option = e.target.closest("fieldset");
      if (!option) return;
      const boxes = [...option.querySelectorAll("[name=case_procedure]:checked")];
      const total = boxes.reduce(
        (sum, box) => sum + eligible.find((p) => p.id === Number(box.value)).fee_cents,
        0,
      );
      option.querySelector("output").textContent = `Total ${money(total)}`;
      if (["case_procedure", "quote"].includes(e.target.name))
        linkControls(
          option,
          boxes.map((box) => eligible.find((p) => p.id === Number(box.value))),
          undefined,
          e.target.name !== "quote",
        );
    });
  }
  careAction("new-case", newCase);
  careAction("decision", (id, status, index) => {
    const item = currentItem("treatment_cases", id),
      accept = status === "accepted",
      sign = accept || status === "declined";
    let signature = () => null;
    const option = item.options[index];
    const descriptions = {
      accepted: `Accept ${option?.name} · Original fees ${money(option?.total_cents)}. ${option ? estimateText(option) : ""}. Unselected procedures will be declined.`,
      declined: "Decline all options. No procedures will be scheduled.",
      withdrawn: "Withdraw this presentation and release all options back to planned treatment.",
      deferred: "Keep the case open and choose a new follow-up date.",
    };
    const title = {
      accepted: "Accept treatment",
      declined: "Decline treatment",
      withdrawn: "Withdraw case",
      deferred: "Defer decision",
    }[status];
    dialog(
      title,
      `<div class="wide"><b>${esc(item.name)} · ${esc(current().name)}</b><p>${esc(descriptions[status])}</p></div>` +
        (sign
          ? field(
              "signer",
              "Patient or representative name",
              "text",
              "",
              "required maxlength=200",
            ) +
            window.enamelCaseInk.fields(true) +
            attest("The named person reviewed the options and confirmed this decision.")
          : status === "deferred"
            ? field(
                "follow_up",
                "Next follow-up",
                "date",
                fromToday(14),
                `required min="${localDate()}"`,
              )
            : "") +
        field("note", sign ? "Decision notes" : "Reason", "textarea", "", sign ? "" : "required"),
      (d) =>
        api(`care/cases/${id}/decision`, {
          ...d,
          attest: d.attest === "on",
          signature: signature(),
          status,
          option_index: accept ? Number(index) : null,
          patient_id: patientId,
          revision: item.revision,
        }),
      title,
    );
    if (sign) signature = window.enamelCaseInk.bind($("#dialog"));
  });
  careAction("reconsider", (id, pid) =>
    dialog(
      "Reconsider declined care",
      note("reason", "Reason for returning to planned care"),
      (d) =>
        api(`care/procedures/${pid}/reconsider`, {
          ...d,
          case_id: Number(id),
          patient_id: patientId,
        }),
      "Return to planned",
    ),
  );
  careAction("phase", async (id, phase) => {
    const item = currentItem("treatment_cases", id),
      ids = phaseTargets(item, Number(phase));
    if (!ids.length) throw Error("There are no remaining procedures to book in this phase.");
    await act("appointment");
    const editor = $("#appointment-procedures");
    if (!editor || !$("#dialog").open) return;
    editor.innerHTML = appointmentProcedures(patientId, ids);
    $("#fields [name=reason]").value = `${item.name} · Phase ${phase}`;
    await procedureTimingSelectionChanged();
  });
})();

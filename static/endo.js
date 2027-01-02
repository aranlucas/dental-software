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
    facts,
    confirm,
    check,
    note,
    notice,
    dialog,
    requestId,
    paper,
  } = workspace;
  const read = () => role("admin", "clinician", "read_only");
  const write = () => role("admin", "clinician") && current()?.status === "active";
  const stages = {
    assessment: "In assessment",
    planned: "Planned",
    treating: "In treatment",
    monitor: "Monitor",
    referred: "Referred",
    closed: "Closed",
    void: "Voided",
  };
  const open = (c) => !["void", "closed"].includes(c.stage);
  const cases = () => (read() ? related("endo_cases") : []);
  const byCase = (id) => cases().find((c) => c.id === Number(id));
  const log = (c) => related("endo_events").filter((e) => e.case_id === c.id);
  const active = (c) =>
    [...new Map(log(c).map((e) => [e.sequence, e])).values()]
      .filter((e) => !e.void)
      .sort((a, b) => a.sequence - b.sequence);
  const tests = {
    cold: "Cold",
    heat: "Heat",
    electric: "Electric pulp test",
    percussion: "Percussion",
    palpation: "Palpation",
    bite: "Bite",
    probing: "Probing",
    mobility: "Mobility",
    other: "Other findings",
  };
  function matrix(a, subject) {
    if (!a.tests.length) return `<p>${esc(`Tests omitted · ${a.no_tests_reason}`)}</p>`;
    const columns = [...a.tests].sort(
      (x, y) => Number(y.tooth === subject) - Number(x.tooth === subject),
    );
    return `<div class="endo-results" tabindex="0" aria-label="Signed tooth comparison"><table><thead><tr><th scope="col">Test</th>${columns.map((r) => `<th scope="col">${r.tooth === subject ? "Target" : "Comparison"} #${esc(r.tooth)}</th>`).join("")}</tr></thead><tbody>${Object.entries(
      tests,
    )
      .filter(([k]) => columns.some((r) => r[k]?.trim()))
      .map(
        ([k, label]) =>
          `<tr><th scope="row">${label}</th>${columns.map((r) => `<td>${esc(r[k]?.trim() || "—")}</td>`).join("")}</tr>`,
      )
      .join("")}</tbody></table></div>`;
  }
  const extensions = {
    assessment: {
      label: "Assessment",
      stages: ["assessment", "planned", "monitor", "referred", "closed"],
      button: "New assessment",
      editor: assessment,
      collect: assessmentAnswers,
      details: (e) =>
        `<p>${esc(e.endo_details)}</p>${matrix(e.assessment, e.tooth)}<p class="endo-impressions">${esc(e.description)}</p>`,
    },
  };
  function sources(e) {
    const labels = {
      "Health history": e.health_review_id && `#${e.health_review_id}`,
      "List review": e.medical_snapshot?.review_id && `#${e.medical_snapshot.review_id}`,
      "Medical entries": e.medical_snapshot?.entry_ids?.map((id) => `#${id}`).join(", "),
      Visit: e.appointment_id && `#${e.appointment_id} · ${e.appointment_start.replace("T", " ")}`,
      Referral: e.referral_id && `#${e.referral_id}`,
      Procedure:
        e.procedure_id &&
        `#${e.procedure_id} · ${e.procedure.code} ${e.procedure.description} · ${e.procedure.status}`,
      "Progress note": e.signed_note_id && `#${e.signed_note_id}`,
      "Image series": e.images?.map((i) => `#${i.id} ${i.title} · ${i.service_date}`).join("\n"),
    };
    return Object.values(labels).some(Boolean) ? facts(labels) : "";
  }
  function history(c, print = false) {
    const events = log(c),
      currentIds = new Set(active(c).map((e) => e.id));
    return events
      .slice()
      .reverse()
      .map((e) => {
        const editable = write() && currentIds.has(e.id) && !print;
        const newer = events.find((i) => i.supersedes_id === e.id);
        const status = e.void ? "Voided" : newer ? `Replaced by #${newer.id}` : stages[e.stage];
        const meta = `#${e.id} · ${extensions[e.action].label} · ${e.service_date} · ${status}`;
        const body = `<p class="muted">${esc(e.provider || "")} · Signed by ${esc(e.recorded_by?.name)} · ${esc(new Date(e.created_at).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }))}</p>
 ${e.supersedes_id ? `<p><strong>${e.void ? "Voids" : "Corrects"} #${e.supersedes_id}</strong> · ${esc(e.reason)}</p>` : ""}
 ${e.void ? "" : `${extensions[e.action].details(e)}${facts({ Plan: e.plan, "Next review": e.next_date, Notes: e.notes })}${sources(e)}`}
 ${editable ? actions(b("Correct entry", `endo-correct:${c.id}:${e.id}`), b("Void entry", `endo-void:${c.id}:${e.id}`)) : ""}`;
        return print
          ? `<section class="endo-signed"><h4>${esc(meta)}</h4>${body}</section>`
          : `<details class="endo-signed" ${e.id === c.current_event_id ? "open" : ""}><summary>${esc(meta)}</summary>${body}</details>`;
      })
      .join("");
  }
  function card(c) {
    const latestAssessment = active(c)
      .filter((e) => e.action === "assessment")
      .at(-1);
    return `<article class="panel endo-case" id="endo-case-${c.id}">
 <div class="endo-head"><div class="endo-number"><small>Tooth</small><strong>${esc(c.tooth)}</strong></div>
 <div class="endo-name"><h3>${esc(stages[c.stage])} · Case #${c.id}</h3>
 <span>${esc(c.started_on ? `${c.started_on === c.service_date ? c.service_date : c.started_on + " to " + c.service_date} · ${c.provider}` : "All entries voided")}</span></div>
 ${c.next_date ? `<span class="endo-due ${c.next_date <= localDate() ? "endo-now" : ""}">Review ${esc(c.next_date)}</span>` : ""}</div>
 ${latestAssessment ? `<div class="endo-brief">${facts({ Pulpal: latestAssessment.assessment.pulpal, Apical: latestAssessment.assessment.apical, Plan: c.plan })}</div>` : ""}
 ${Object.values(extensions)
   .map((ext) => ext.summary?.(c) || "")
   .join("")}
 <div class="endo-tools">${actions(b("Print case", `endo-print:${c.id}`), ...Object.values(extensions).map((ext) => ext.tools?.(c) || ""))}
 ${open(c) && write() ? actions(...Object.entries(extensions).map(([key, ext]) => b(ext.button, `endo-add:${c.id}:${key}`, key === "assessment" ? "secondary" : ""))) : ""}</div>
 <details class="endo-log"><summary>Signed history · ${log(c).length}</summary>${history(c)}</details>
 </article>`;
  }
  const draw = () => {
    const records = cases().sort((a, b) => Number(open(b)) - Number(open(a)) || b.id - a.id);
    return (
      toolbar(
        "Endodontics",
        current()
          ? `${esc(current().name)} · Tooth tests, clinical findings and review dates`
          : "Select a patient",
        Object.values(extensions)
          .map((ext) => ext.nav?.() || "")
          .join("") + (write() ? b("Start assessment", "endo-new", "") : ""),
      ) +
      (records.length
        ? records.map(card).join("")
        : notice(
            "No endodontic case on this chart. Begin with an assessment of one tooth and compare responses from up to seven other teeth.",
          ))
    );
  };
  section("Chart", "Chart & history", "Endodontics", draw, read);
  function inspector(tooth) {
    if (!read()) return "";
    const selected = cases().filter((c) => c.tooth === tooth && c.stage !== "void");
    const currentCase = selected.find(open) || selected.at(-1);
    return currentCase
      ? `<h4>Endodontics</h4><p>${esc(stages[currentCase.stage])}${currentCase.next_date ? ` · Review ${esc(currentCase.next_date)}` : ""}</p>${b("View endodontic case", `endo-open:${patientId}:${currentCase.id}`)}`
      : write()
        ? b(`Assess tooth #${tooth}`, `endo-new:${tooth}`)
        : "";
  }
  action("endo-open", (pid, id) => {
    go("Chart", "Endodontics", Number(pid));
    const el = document.getElementById("endo-case-" + id);
    if (el) {
      el.querySelector(".endo-log").open = true;
      el.scrollIntoView({ block: "start" });
    }
  });
  action("endo-print", (id) => {
    const c = byCase(id);
    if (c)
      paper(
        "Endodontic record",
        `<article class="endo-print"><h2>Endodontics · Tooth #${esc(c.tooth)}</h2><p>${esc(current().name)} · Born ${esc(current().dob)} · Case #${c.id} · ${esc(stages[c.stage])}</p><p>Signed history including corrections and voids · Printed ${esc(localDate())}</p>${history(c, true)}</article>`,
      );
  });
  const teeth = () => [
    ["", "Select a tooth"],
    ...permanentTeeth,
    ...primaryTeeth,
    ...supernumeraryTeeth,
  ];
  function column(index, record = {}) {
    const label = index ? `Comparison ${index}` : "Target";
    return `<fieldset class="endo-test" data-index="${index}"><legend>${label}</legend>${index ? select(`site_${index}`, `Comparison tooth ${index}`, teeth(), record.tooth, "required") : `<div id="endo-target" class="endo-tooth"></div>`}${Object.entries(
      tests,
    )
      .map(([key, title]) =>
        field(
          `${key}_${index}`,
          title,
          "text",
          record[key],
          `aria-label="${label} ${title.toLowerCase()}" maxlength="${key === "other" ? 500 : 100}"`,
        ),
      )
      .join("")}
 ${index ? `<button type="button" class="secondary" data-remove-column="${index}">Remove comparison ${index}</button>` : ""}</fieldset>`;
  }
  function assessment(old) {
    const a = old?.assessment || {};
    const target = a.tests?.find((r) => r.tooth === old.tooth);
    const compared = a.tests?.filter((r) => r.tooth !== old.tooth) || [];
    return (
      field("complaint", "Chief complaint", "text", a.complaint, 'required maxlength="1500"') +
      field("pain", "Reported pain (0–10)", "number", a.pain ?? "", 'min="0" max="10" step="1"') +
      field("course", "Symptom history", "textarea", a.course, 'maxlength="3000"') +
      `<section class="wide endo-tests"><div class="endo-tools"><strong>Tooth comparison</strong>${check("omit_tests", "Tests omitted", a.no_tests_reason ? "checked" : "")}</div>
 <div id="endo-omitted">${field("no_tests_reason", "Reason for omitting tests", "text", a.no_tests_reason, 'required maxlength="500"')}</div>
 <div id="endo-results"><p class="muted">Describe the response to each test performed. Leave unrecorded tests blank.</p>
 <div id="endo-columns">${column(0, target)}${compared.map((r, i) => column(i + 1, r)).join("")}</div>
 <button type="button" class="secondary" id="endo-add-comparison">Add comparison tooth</button>
 </div></section>` +
      field("clinical", "Clinical findings", "textarea", a.clinical, 'maxlength="3000"') +
      field("radiographic", "Imaging findings", "textarea", a.radiographic, 'maxlength="3000"') +
      field("pulpal", "Pulpal assessment", "text", a.pulpal, 'required maxlength="250"') +
      field("apical", "Apical assessment", "text", a.apical, 'required maxlength="250"')
    );
  }
  function setupTests(form) {
    const cols = $("#endo-columns"),
      add = $("#endo-add-comparison"),
      omit = form.elements.omit_tests;
    const adjust = () => {
      $("#endo-omitted").hidden = !omit.checked;
      form.elements.no_tests_reason.disabled = !omit.checked;
      $("#endo-results").hidden = omit.checked;
      cols.querySelectorAll("fieldset").forEach((el) => (el.disabled = omit.checked));
      add.hidden = cols.children.length >= 8;
    };
    const refresh = () =>
      ($("#endo-target").textContent = `Tooth #${form.elements.tooth.value || "—"}`);
    form.elements.tooth.addEventListener("change", refresh);
    omit.addEventListener("change", adjust);
    add.addEventListener("click", () => {
      if (cols.children.length >= 8) return;
      let index = 1;
      while (cols.querySelector(`[data-index="${index}"]`)) index++;
      cols.insertAdjacentHTML("beforeend", column(index));
      adjust();
      form.elements[`site_${index}`].focus();
    });
    cols.addEventListener("click", (e) => {
      if (e.target.closest("[data-remove-column]")) {
        e.target.closest(".endo-test").remove();
        adjust();
        add.focus();
      }
    });
    adjust();
    refresh();
  }
  function assessmentAnswers(d) {
    const rows = d.omit_tests
      ? []
      : [...$("#endo-columns").children].map((el) => {
          const i = el.dataset.index;
          const entry = { tooth: i === "0" ? d.tooth : d[`site_${i}`] };
          for (const key of Object.keys(tests)) entry[key] = d[`${key}_${i}`].trim();
          return entry;
        });
    return {
      assessment: {
        complaint: d.complaint,
        course: d.course,
        clinical: d.clinical,
        radiographic: d.radiographic,
        pain: d.pain === "" ? null : Number(d.pain),
        tests: rows,
        no_tests_reason: d.omit_tests ? d.no_tests_reason : "",
        pulpal: d.pulpal,
        apical: d.apical,
      },
    };
  }
  extensions.assessment.setup = setupTests;
  function evidence(old = {}) {
    const link = (name, label, items, describe) =>
      select(
        name,
        label,
        [["", "No link"], ...items.map((o) => [o.id, `#${o.id} · ${describe(o)}`])],
        old[name] ?? "",
      );
    const images = related("image_series").filter((s) => s.status === "final");
    return `<details class="wide work-details endo-attribution" ${old.id ? "open" : ""}><summary>Link care and imaging</summary><div class="endo-pairs">
 ${link(
   "appointment_id",
   "Same-day visit",
   related("appointments").filter((p) => !["cancelled", "broken"].includes(p.status)),
   (p) => `${p.start.replace("T", " ")} · ${p.provider}`,
 )}
 ${link(
   "procedure_id",
   "Procedure",
   related("procedures").filter((p) => ["planned", "accepted", "completed"].includes(p.status)),
   (p) => `${p.code} · ${p.tooth ? `Tooth #${p.tooth}` : "General"} · ${p.status}`,
 )}
 ${link("signed_note_id", "Same-day progress note", related("signed_notes"), (e) => `${e.service_date} · ${e.title}`)}
 ${link("referral_id", "Referral", related("referrals"), (r) => `${r.contact} · ${r.direction}${r.tooth ? ` · Tooth #${r.tooth}` : ""}`)}</div>
 ${images.length ? `<p>Signed image series through the service date · Select up to eight</p>` + images.map((s) => check("endo_series", `#${s.id} · ${s.service_date} · ${s.title}`, `value="${s.id}" ${old.series_ids?.includes(s.id) ? "checked" : ""}`)).join("") : ""}
 </details>`;
  }
  function edit(kind, c, old, site = "") {
    const ext = extensions[kind];
    if (!write() || !ext) return;
    const patient_id = patientId,
      health = related("health_reviews").at(-1);
    const medical_snapshot = window.enamelMedical.snapshot(patient_id);
    const base = {
      patient_id,
      action: kind,
      case_id: c?.id ?? null,
      revision: c?.revision || 0,
      supersedes_id: old?.id ?? null,
      request_id: requestId(),
      medical_snapshot,
      health_review_id: health?.id ?? null,
    };
    const label = ext.label.toLowerCase();
    dialog(
      `${old ? "Correct" : c ? "Record" : "Start"} ${label}`,
      `<div class="wide endo-person"><strong>${esc(current().name)}</strong> · ${esc(current().dob || "Birth date unavailable")}${c ? ` · Case #${c.id}` : ""}</div>` +
        (c
          ? field("tooth", "Case tooth", "text", c.tooth, "readonly")
          : select("tooth", "Case tooth", teeth(), site, "required")) +
        field(
          "service_date",
          "Service date",
          "date",
          old?.service_date || localDate(),
          `required max="${localDate()}"`,
        ) +
        field(
          "provider",
          "Provider",
          "text",
          old?.provider || c?.provider || "",
          'required maxlength="150"',
        ) +
        select(
          "stage",
          "Case stage",
          Object.entries(stages).filter(
            ([k]) => k !== "void" && (!ext.stages || ext.stages.includes(k)),
          ),
          old?.stage || ext.defaultStage || "assessment",
          "required",
        ) +
        (old
          ? field("reason", "Reason for correction", "textarea", "", 'required maxlength="1000"')
          : "") +
        ext.editor(old, c) +
        field("plan", "Plan and next steps", "textarea", old?.plan, 'required maxlength="4000"') +
        field("next_date", "Next review date", "date", old?.next_date) +
        field("notes", "Additional notes", "textarea", old?.notes, 'maxlength="4000"') +
        evidence(old || {}) +
        (health
          ? `<details class="wide work-details"><summary>Health history #${health.id}</summary>${facts({ Allergies: health.allergies, Medications: health.medications, Conditions: health.conditions, Notes: health.notes })}</details>`
          : note("No health history is recorded.")) +
        window.enamelMedical.evidence(medical_snapshot) +
        confirm(
          `I reviewed the chart, medical information and ${label} for ${current().name}. Sign this entry.`,
        ),
      async (d) =>
        api("endo/record", {
          ...base,
          tooth: d.tooth,
          service_date: d.service_date,
          provider: d.provider,
          stage: d.stage,
          plan: d.plan,
          next_date: d.next_date || "",
          notes: d.notes,
          reason: d.reason || "",
          confirm: !!d.confirm,
          appointment_id: Number(d.appointment_id) || null,
          procedure_id: Number(d.procedure_id) || null,
          signed_note_id: Number(d.signed_note_id) || null,
          referral_id: Number(d.referral_id) || null,
          series_ids: checkedIds("endo_series"),
          ...ext.collect(d, c),
        }),
      old ? "Sign correction" : `Sign ${label}`,
      true,
    );
    const form = $("#form");
    const update = () => {
      const closed = form.elements.stage.value === "closed";
      form.elements.next_date.disabled = closed;
      form.elements.next_date.closest("label").hidden = closed;
    };
    form.elements.stage.addEventListener("change", update);
    update();
    ext.setup?.(form, c, old);
  }
  action("endo-new", (site) => edit("assessment", null, null, site));
  action("endo-add", (id, kind) => {
    const c = byCase(id);
    if (c && open(c)) edit(kind, c);
  });
  action("endo-correct", (id, event) => {
    const c = byCase(id),
      e = c && active(c).find((i) => i.id === Number(event));
    if (e) edit(e.action, c, e);
  });
  action("endo-void", (id, event) => {
    const c = byCase(id),
      e = c && active(c).find((i) => i.id === Number(event));
    if (!e || !write()) return;
    const data = {
      patient_id: patientId,
      tooth: c.tooth,
      case_id: c.id,
      revision: c.revision,
      supersedes_id: e.id,
      void: true,
      request_id: requestId(),
    };
    dialog(
      "Void endodontic entry",
      note(
        `${current().name} · Tooth #${c.tooth} · ${e.title} · ${e.service_date}. The signed entry and reason will remain visible. The latest remaining entry determines the current plan and review date.`,
      ) +
        field("reason", "Reason for voiding", "textarea", "", 'required maxlength="1000"') +
        confirm("I reviewed the case and will void this entry."),
      (d) => api("endo/record", { ...data, reason: d.reason, confirm: !!d.confirm }),
      "Sign void",
    );
  });
  window.enamelEndo = { cases, inspector, extensions, active, open, stages, byCase, read, write };
})();

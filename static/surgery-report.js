"use strict";
(() => {
  const surgery = window.enamelSurgery;
  const { write, helpers, find, events, stages, timeline } = surgery;
  const {
    actions,
    action,
    button: b,
    facts,
    paper,
    notice,
    note,
    check,
    confirm,
    dialog,
    select,
    requestId,
  } = workspace;
  const { extensions, effective, editable, base } = timeline;
  stages.signed = "Report signed and locked";
  const report = (c) => events(c).find((r) => r.id === c.report_id);
  const addenda = (c) =>
    events(c).filter((r) => r.action === "addendum" && r.report_id === c.report_id);
  const who = (r) => `${r.author} · ${new Date(r.signed).toLocaleString()}`;
  const gapList = (doc) => (doc.exceptions.length ? notice(doc.exceptions.join(" ")) : "");
  const minutes = (m) => (Number.isInteger(m) ? `${m} min` : "Unrecorded");
  function line(r) {
    return `<section class="operative-line"><h4>${esc(r.title)} · #${r.id}</h4><small>${esc(who(r))}</small>
 ${r.replaced ? `<p>Replaces #${r.replaced} · ${esc(r.reason)}</p>` : ""}
 <p class="surgery-narrative">${esc(r.summary)}</p>
 ${r.form_summary || r.service_summary || r.vital_reading || r.health_review || r.list_review ? facts({ Forms: r.form_summary, Services: r.service_summary, Baseline: r.vital_reading, "Health history": r.health_review ? `#${r.health_review}` : "", "Medical list review": r.list_review ? `#${r.list_review}` : "" }) : ""}</section>`;
  }
  function render(r) {
    const d = r.document;
    const sums = d.agents?.amounts || [];
    return `<article class="operative-report">
 <header><div><small>Fictional staff record · Local visit times</small><h2>Operative report · Case #${d.case_id}</h2>
 <p><b>${esc(d.identity.name)}</b> · ${esc(d.identity.dob || "Date of birth unavailable")} · Visit #${d.appointment_id} · ${esc(d.date)}</p>
 <p>${r.signed ? `Locked by ${esc(who({ author: d.author, signed: r.signed }))} · Report #${r.report_id}` : `For review by ${esc(d.author)} · Unsigned`}</p></div></header><div class="operative-body"><div>
 ${gapList(d)}
 ${r.addenda?.length ? `<section class="operative-amendments"><h3>Signed addenda · ${r.addenda.length}</h3>${r.addenda.map(line).join("")}</section>` : ""}
 ${facts({ "Evaluation surgeon": d.clinician, Room: d.operatory, Site: d.site, Teeth: d.teeth?.join(", ") })}
 <h3>Operative narrative</h3><p class="surgery-narrative">${esc(d.summary)}</p>
 ${line(d.evaluation)}
 <h3>Visit timeline</h3>${facts({ "Surgery elapsed": minutes(d.elapsed.surgery), "Anesthesia elapsed": minutes(d.elapsed.anesthesia), "Breaks included": minutes(d.elapsed.breaks) })}
 ${
   sums.length
     ? `<h4>Recorded totals</h4>${table(
         ["Agent", "Formulation", "Route", "Total"],
         sums.map((a) =>
           row([esc(a.name), esc(a.formulation), esc(a.route), esc(`${a.total} ${a.unit}`)]),
         ),
       )}`
     : ""
 }
 ${d.timeline.map(line).join("")}
 <footer>Includes current entries at sign-off. Staff history keeps previous versions and retractions.</footer></div></div></article>`;
  }
  const originalButtons = helpers.buttons,
    originalDetails = helpers.details,
    originalSummary = helpers.summary;
  helpers.buttons = (c, e, flags) =>
    c.stage === "signed"
      ? actions(
          b("View signed report", `operative-copy:${c.id}`),
          write() ? b("Add report addendum", `operative-amend:${c.id}`) : "",
        )
      : originalButtons(c, e, flags);
  helpers.summary = (c, e, flags) => {
    const signed = report(c),
      amendments = addenda(c);
    return (
      (signed
        ? `<section class="operative-signature"><strong>Locked by ${esc(signed.recorded_by.name)} · ${esc(new Date(signed.created_at).toLocaleString())}</strong>
 <p class="surgery-narrative">${esc(signed.surgery_summary)}</p>${gapList(signed)}
 ${amendments.length ? `<h4>Signed addenda · ${amendments.length}</h4>` + amendments.map((r) => `<p class="surgery-narrative">${esc(r.surgery_summary)}<br><small>${esc(r.recorded_by.name)} · ${esc(new Date(r.created_at).toLocaleString())}</small></p>`).join("") : ""}</section>`
        : "") + originalSummary(c, e, flags)
    );
  };
  helpers.details = (c, e, print) =>
    ["report", "addendum"].includes(e.action)
      ? timeline.detail(e) + (e.action === "report" ? gapList(e) : "")
      : originalDetails(c, e, print);
  extensions.report = {
    tools: (c) => (c.timing.departure ? b("Finalize report", `operative-prepare:${c.id}`, "") : ""),
  };
  const fields = [
    ["actual", "Procedure performed", 600],
    ["indication", "Indication", 1000],
    ["findings", "Operative findings", 2000],
    ["method", "Anesthesia used", 600],
    ["procedure", "Technique and course", 5000],
    ["materials", "Materials and devices", 1000, true],
    ["specimens", "Specimens", 1000, true],
    ["loss", "Blood loss", 500, true],
    ["complications", "Complications or events", 1500],
    ["course", "Condition at completion", 1000],
    ["plan", "Plan after surgery", 1500],
  ];
  action("operative-prepare", (id) => {
    const c = find(id);
    if (!c || !editable(c) || !c.timing?.departure) return;
    const { patient_id, identity, case_id, evaluation_id, revision, request_id } = base(c);
    const epoch = window.enamelSessionEpoch;
    let reviewed = null,
      step = 0;
    dialog(
      "Finalize operative report",
      note(
        `${current().name} · ${c.visit_date} · Review the record before signing. Locking preserves this timeline. Later changes require separate signed addenda.`,
      ) +
        `<div class="wide operative-editor">${fields.map(([k, label, max, optional]) => field(k, label, max >= 1500 ? "textarea" : "text", "", `maxlength=${max} ${optional ? "" : "required"}`)).join("")}</div>` +
        `<div class="wide"><button id="operative-preview" type="button">Preview report</button></div><div class="wide" id="operative-document" aria-live="polite"></div>`,
      async (d) => {
        if (!reviewed) throw Error("Preview this report before signing.");
        return api("surgery/report/lock", {
          ...reviewed,
          request_id,
          confirm: !!d.confirm,
          acknowledge_gaps: !!d.gaps,
        });
      },
      "Sign and lock",
      true,
    );
    const form = $("#form"),
      editor = form.querySelector(".operative-editor"),
      output = $("#operative-document"),
      button = $("#operative-preview");
    const invalidate = () => {
      ++step;
      reviewed = null;
      output.replaceChildren();
    };
    editor.addEventListener("input", invalidate);
    button.addEventListener("click", async () => {
      if ([...editor.querySelectorAll("input,textarea")].some((el) => !el.reportValidity())) return;
      invalidate();
      const at = step;
      const query = {
        patient_id,
        identity,
        case_id,
        evaluation_id,
        revision,
        narrative: Object.fromEntries(fields.map(([k]) => [k, form.elements.namedItem(k).value])),
      };
      const valid = () =>
        at === step &&
        button.isConnected &&
        $("#dialog").open &&
        epoch === window.enamelSessionEpoch &&
        patientId === patient_id;
      button.disabled = true;
      $("#form-error").textContent = "";
      try {
        const preview = await api("surgery/report/preview", query);
        if (!valid()) return;
        output.innerHTML =
          render(preview) +
          (preview.document.exceptions.length
            ? check("gaps", "I reviewed the documentation gaps recorded for this case.", "required")
            : "") +
          confirm("I reviewed this report and its timeline. Sign and lock this case.");
        reviewed = { query, digest: preview.digest };
        output.scrollIntoView({ block: "start" });
      } catch (error) {
        if (valid()) $("#form-error").textContent = error.message;
      } finally {
        button.disabled = false;
      }
    });
  });
  const fetchReport = (c) => api(`surgery/report/${c.id}`, undefined, "GET");
  action("operative-copy", async (id) => {
    const c = find(id),
      epoch = window.enamelSessionEpoch;
    if (!c || c.stage !== "signed") return;
    const value = await fetchReport(c);
    if (patientId !== c.patient_id || window.enamelSessionEpoch !== epoch || !window.enamelStaff)
      return;
    if (value.report_id !== c.report_id)
      throw Error("Refresh this chart before opening the report.");
    paper("Signed operative report", render(value), "", async () => {
      const next = await fetchReport(c);
      if (next.revision !== value.revision || next.digest !== value.digest)
        throw Error("Report updated. Reopen it to review the latest addenda.");
    });
  });
  action("operative-amend", (id) => {
    const c = find(id);
    if (!c || c.stage !== "signed" || !write()) return;
    const r = report(c);
    const q = {
      case_id: c.id,
      patient_id: c.patient_id,
      identity: { name: current().name, dob: current().dob ?? null },
      revision: c.revision,
      report_id: r.id,
      digest: r.digest,
      request_id: requestId(),
    };
    const links = [surgery.evaluation(c), ...effective(c), ...addenda(c)];
    dialog(
      "Add operative addendum",
      note(
        `${current().name} · Report #${r.id} · ${c.visit_date} · The signed report remains intact. Addenda appear above the original when printed.`,
      ) +
        select(
          "topic",
          "Addendum type",
          [
            ["", "Choose type"],
            ["correction", "Correction"],
            ["clarification", "Clarification"],
            ["late", "Late entry"],
          ],
          "",
          "required",
        ) +
        select("entry_id", "Reference", [
          ["", "Whole report"],
          ...links.map((i) => [
            i.id,
            `#${i.id} · ${i.at ? timeline.time(c, i.at) + " · " : ""}${i.title}`,
          ]),
        ]) +
        field("explanation", "Reason for addendum", "text", "", "required maxlength=1000") +
        field("text", "Addendum", "textarea", "", "required maxlength=5000") +
        confirm("I reviewed the signed report. Append this dated statement."),
      async (d) =>
        api("surgery/report/amend", {
          ...q,
          topic: d.topic,
          entry_id: Number(d.entry_id) || null,
          explanation: d.explanation,
          text: d.text,
          confirm: !!d.confirm,
        }),
      "Sign addendum",
      true,
    );
  });
})();

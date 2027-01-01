"use strict";
(() => {
  const {
    action,
    button: b,
    actions,
    go,
    byId: get,
    records,
    role,
    section,
    notice,
    dialog,
    confirm,
    requestId,
    select,
    facts,
  } = workspace;
  const { active, headings, local, describe, show } = window.enamelOutside;
  const kind = "incoming_summaries",
    history = "summary_reconciliations";
  const canRead = () => role("admin", "clinician", "read_only");
  const canWrite = () => role("admin", "clinician") && current()?.status === "active";
  const meaning = {
    add: "Add a new entry",
    revise: "Revise a chart entry",
    match: "Already recorded",
    skip: "Leave out",
  };
  const outcomeCount = (n) => (n === 1 ? "1 decision" : n + " decisions");
  const signed = (r) =>
    records(history).filter((e) => e.receipt_id === r.id && e.patient_id === r.patient_id);
  const pending = (r) => {
    const done = new Set(signed(r).flatMap((e) => e.decisions.map((d) => d.line)));
    return r.source.items.filter((e) => !done.has(e.line));
  };
  const count = (r) => pending(r).length;
  const link = (id) => b("Review source", "inc-link:" + id);
  action("inc-link", (id) => {
    const r = get(kind, id);
    if (!r || !canRead()) throw Error("The incoming summary is unavailable.");
    show(r.id, r.patient_id);
  });
  const changes = (r, data) =>
    data
      .map((d) => {
        const x = r.source.items.find((i) => i.line === d.line);
        const prior = d.entry_id ? get("medical_entries", d.entry_id) : null;
        const saved = d.saved_id ? get("medical_entries", d.saved_id) : null;
        return `<div class="inc-result"><h4>${esc(d.line + ". " + d.title)} · ${esc(meaning[d.action])}</h4>
      ${facts({ List: headings[d.category], Reason: d.note, "Chart entry": prior && `#${prior.id} · ${prior.title}`, "New record": saved && `#${saved.id}` })}
      ${prior ? `<details><summary>${d.action === "match" ? "Matched entry" : "Previous version"}</summary>${local(prior)}</details>` : ""}
      ${d.body ? facts({ "Details for the chart": d.body, "Visible alert": d.flag ? "Yes" : "No", "Reported onset or start": x.started_on, Reaction: x.reaction, Severity: x.severity, Source: `Prior chart · Summary #${r.id} · Line ${x.line}` }) : ""}</div>`;
      })
      .join("");
  function log(r) {
    const remaining = count(r),
      done = signed(r);
    const stale = window.enamelMedical.stale(r.patient_id);
    return panel(
      "Reconciliation",
      `<div class="body">${notice(remaining ? `${remaining} of ${r.source.items.length} pending. Check the source and the current chart before deciding each entry.` : "All supplied entries have a decision. Use Medical lists to correct an item or complete the full list review.")}
      ${stale ? `<p class="inc-review-note">The active lists still need a current clinical review.</p>` : ""}
      ${done
        .reverse()
        .map(
          (e) =>
            `<details class="work-details inc-trail"><summary>${esc(e.recorded_by.name)} · ${esc(date(e.created_at))} · ${outcomeCount(e.decisions.length)}</summary>${changes(r, e.decisions)}</details>`,
        )
        .join("")}
    </div>`,
      remaining && canWrite() ? b("Reconcile entries", "inc-review:" + r.id, "") : "",
    );
  }
  const queue = () => {
    const rows = records(kind)
      .map((r) => ({ r, n: count(r) }))
      .filter((x) => x.n > 0)
      .sort((a, b) => a.r.id - b.r.id);
    return (
      toolbar("Summary reviews", "Incoming clinical information still awaiting decisions") +
      panel(
        "Awaiting review",
        rows.length
          ? table(
              ["Received", "Patient", "Document", "Source", "Pending", "Action"],
              rows.map(({ r, n }) =>
                row([
                  esc(r.service_date),
                  person(patient(r.patient_id)),
                  esc(r.source.title),
                  esc(r.received_from),
                  `${n} of ${r.source.items.length}`,
                  link(r.id),
                ]),
              ),
            )
          : `<div class="body">${notice("All incoming summary entries have been reviewed.")}</div>`,
      )
    );
  };
  section("Inbox", "Team tasks", "Summary reviews", queue, canRead);
  window.enamelOutsideDecisions = { count, log };
  const boxes = new WeakMap();
  function fields(x, prior) {
    const options = [["", "Leave pending"]];
    if (!x.blocked) {
      if (prior.length) options.push(["match", meaning.match], ["revise", meaning.revise]);
      options.push(["add", meaning.add]);
    }
    options.push(["skip", meaning.skip]);
    return `<fieldset class="inc-choice" data-inc-line="${x.line}"><legend>${esc(headings[x.category])} · ${x.line}</legend>
      <div class="inc-side"><div><h4>Outside entry</h4>${describe(x, prior)}</div><div><h4>Active entries</h4>${prior.map(local).join("") || "<p>No available matches.</p>"}</div></div>
      ${select("decision" + x.line, `Decision for ${x.title}`, options, "", "data-inc-action")}
      <div data-inc-previous hidden>${select("target" + x.line, "Current entry", [["", "Select a current item"], ...prior.map((e) => [e.id, `#${e.id} · ${e.title}`])], "", "required disabled")}</div>
      <div data-inc-change hidden>${field("body" + x.line, "Reviewed chart details", "textarea", "", "required disabled maxlength=3000 rows=3")}${select(
        "alert" + x.line,
        "Visible alert",
        [
          ["", "Choose an alert setting"],
          ["yes", "Show a clinical alert"],
          ["no", "Keep off the alert banner"],
        ],
        "",
        "required disabled",
      )}</div>
      <div data-inc-note hidden>${field("note" + x.line, "Reason for decision", "text", "", "required disabled maxlength=1000")}</div></fieldset>`;
  }
  function toggle(box) {
    const action = box.querySelector("[data-inc-action]").value;
    for (const [name, show] of [
      ["previous", ["match", "revise"].includes(action)],
      ["change", ["add", "revise"].includes(action)],
      ["note", !!action],
    ]) {
      const group = box.querySelector(`[data-inc-${name}]`);
      group.hidden = !show;
      group.querySelectorAll("input,textarea,select").forEach((e) => (e.disabled = !show));
    }
  }
  function build(r, items, snapshot) {
    const f = new FormData($("#form")),
      decisions = [];
    for (const { line } of items) {
      const action = f.get("decision" + line);
      if (!action) continue;
      const row = { line, action, note: f.get("note" + line) };
      if (["match", "revise"].includes(action)) row.entry_id = Number(f.get("target" + line));
      if (["add", "revise"].includes(action)) {
        row.body = f.get("body" + line);
        row.flag = f.get("alert" + line) === "yes";
      }
      decisions.push(row);
    }
    return { patient_id: r.patient_id, receipt_id: r.id, medical_snapshot: snapshot, decisions };
  }
  action("inc-review", (id) => {
    const r = get(kind, id);
    if (!canWrite() || !r || patientId !== r.patient_id)
      throw Error("Reopen this patient's summary.");
    const snapshot = window.enamelMedical.snapshot(patientId),
      items = pending(r),
      used = new Set(
        signed(r).flatMap((e) => e.decisions.flatMap((d) => [d.entry_id, d.saved_id])),
      );
    const candidates = active().filter((e) => !used.has(e.id));
    const epoch = window.enamelSessionEpoch;
    let reviewed = null;
    const patient = current();
    dialog(
      "Reconcile outside entries",
      `<div class="wide incoming-preview">
         ${facts({ Patient: patient.name, "Birth date": patient.dob, Source: r.received_from, Summary: r.source.title })}
         <div id="inc-decisions">${notice("Review the original with the patient. Add or revise writes a new version using the reported name, start date and any reaction details. Enter the verified chart text yourself. Matching and leaving out preserve the current chart. Leave unresolved lines pending.")}
          ${items
            .map((x) =>
              fields(
                x,
                candidates.filter((e) => e.category === x.category),
              ),
            )
            .join("")}
          ${actions(b("Preview decisions", "inc-plan", ""))}</div>
         <div id="inc-plan" hidden></div>
       </div>`,
      async (data) => {
        if (
          !reviewed ||
          !data.confirm ||
          JSON.stringify(reviewed.plan) !== JSON.stringify(build(r, items, snapshot))
        )
          throw Error("Preview the current decisions first.");
        await api("summaries/incoming/resolve", { ...reviewed, confirm: true });
      },
      "Sign decisions",
      true,
    );
    const editor = $("#inc-decisions"),
      proof = $("#inc-plan");
    editor.addEventListener("change", (e) => {
      if (e.target.matches("[data-inc-action]")) toggle(e.target.closest("[data-inc-line]"));
    });
    boxes.set(editor, {
      edit() {
        reviewed = null;
        editor.hidden = false;
        proof.hidden = true;
        proof.replaceChildren();
        $("#form-error").textContent = "";
        editor.scrollIntoView({ block: "start" });
      },
      async preview() {
        if (!$("#form").reportValidity()) return;
        const plan = build(r, items, snapshot);
        if (!plan.decisions.length)
          throw Error("Choose at least one line and provide the reason for that decision.");
        const result = await api("summaries/incoming/compare", plan);
        if (
          !editor.isConnected ||
          !$("#dialog").open ||
          patientId !== r.patient_id ||
          window.enamelSessionEpoch !== epoch
        )
          return;
        if (JSON.stringify(plan) !== JSON.stringify(build(r, items, snapshot)))
          throw Error("The selections changed. Preview the decisions again.");
        reviewed = { plan, digest: result.digest, request_id: requestId() };
        $("#form-error").textContent = "";
        editor.hidden = true;
        proof.innerHTML = `<h3>Proposed decisions</h3>${actions(b("Edit decisions", "inc-edit"))}
          ${notice(`${outcomeCount(result.decisions.length)} · ${result.remaining} pending. Confirm each change below. Complete the overall medical list review separately.`)}
          ${changes(r, result.decisions)}
          ${confirm("I verified this patient and the source. I reviewed the current chart, each decision and any alert changes.")}`;
        proof.hidden = false;
        proof.scrollIntoView({ block: "start" });
      },
    });
  });
  action("inc-plan", () => boxes.get($("#inc-decisions"))?.preview());
  action("inc-edit", () => boxes.get($("#inc-decisions"))?.edit());
})();

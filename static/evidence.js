"use strict";
(() => {
  const {
    role,
    section,
    records,
    byId,
    actions,
    action,
    button: b,
    go,
    check,
    confirm,
    select,
    summary,
    dialog,
    note,
    notice,
    requestId,
    remote,
  } = workspace;
  const types = {
    radiograph: "Radiograph",
    photo: "Photograph",
    perio: "Periodontal chart",
    narrative: "Clinical narrative",
    eob: "Prior payer EOB",
    document: "Other document",
  };
  const stages = {
    none: "No checklist match",
    suggested: "Checklist match",
    requested: "Clinical request",
    changed: "Recheck required",
    external: "Outside reference",
    exempt: "Exception recorded",
    closed: "Claim closed",
    proposed: "Awaiting approval",
    returned: "Returned to clinician",
    approved: "Approved",
    paired: "Linked to 275 test",
  };
  const admin = () => role("admin"),
    billing = () => role("billing", "admin"),
    read = () => billing() || role("read_only"),
    clinical = () => role("admin", "clinician");
  const policies = () => records("claim_attachment_policies"),
    history = () => records("claim_attachment_events");
  const label = (r) => `${r.carrier} · ${r.plan_name || r.plan}`;
  const plans = () => records("insurance_plans").filter((p) => !p.is_medical);
  const present = (id) => policies().findLast((p) => p.plan_id === +id);
  const codes = (value) =>
    Object.entries(value)
      .map(
        ([k, a]) =>
          `<p><b>${esc(types[k])}</b> · ${a.includes("*") ? "All procedures" : a.map(esc).join(", ")}</p>`,
      )
      .join("") || "<p>Checklist cleared</p>";
  const tags = (list) =>
    `<div class="ev-tags">${(list || []).map((k) => `<span>${esc(types[k])}</span>`).join("")}</div>`;
  let current = null,
    mode = "claims",
    q = {},
    page = 0;
  window.enamelEvidence = { types, find: (id) => find(id) };
  function reset() {
    current = null;
    q = {};
    page = 0;
  }
  window.addEventListener("enamel-logout", reset);
  const planTitle = "Attachment rules",
    title = "Claim attachments";
  function catalog() {
    const list = plans().sort((a, b) => label(a).localeCompare(label(b)));
    return `<div class="ev-work">${toolbar(planTitle, "Set practice checklists by plan and procedure code.", b("Review claims", "jump:Claims:0:Claim attachments"))}
 ${notice("Use fictional rules only. Enamel does not look up payer requirements. A required checklist puts a claim on hold for review before submission. A changed checklist can also affect pending files.")}
 ${
   list
     .map((p) => {
       const x = present(p.id),
         old = policies()
           .filter((r) => r.plan_id === p.id)
           .reverse();
       return `<article class="ev-card"><div class="ev-top"><div><h3>${esc(label(p))}</h3><small>Plan #${p.id} · ${x ? (Object.keys(x.by_type).length ? (x.enforce ? "Review required" : "Advisory only") : "Cleared") : "No checklist"}</small></div>${admin() ? b(x ? "Edit checklist" : "Create checklist", `ev-policy:${p.id}`, "") : ""}</div>
     ${x ? `<div class="ev-codes">${codes(x.by_type)}</div><details><summary>Checklist history</summary>${old.map((h) => `<section><b>${esc(date(h.created_at))} · ${esc(h.recorded_by.name)} · ${h.enforce ? "Required" : "Advisory"}</b><p>${esc(h.basis)}</p>${codes(h.by_type)}</section>`).join("")}</details>` : ""}</article>`;
     })
     .join("") || notice("Create a dental insurance plan to define an attachment checklist.")
 }</div>`;
  }
  section("Claims", "Claim worklist", planTitle, catalog, read);
  action("ev-policy", (id) => {
    const p = byId("insurance_plans", id),
      old = present(id),
      req = requestId();
    dialog(
      "Attachment checklist",
      note(
        `${label(p)}. Enter exact local procedure codes separated by commas or spaces. A single * matches all services. Leave a row blank to skip it. A required match blocks submission until supporting material or an exception is recorded.`,
      ) +
        Object.entries(types)
          .map(([key, text]) =>
            field(
              key,
              text + " codes",
              "text",
              old?.by_type?.[key]?.join(", ") || "",
              `placeholder="Any code with *" maxlength=3500 autocomplete=off`,
            ),
          )
          .join("") +
        select(
          "enforce",
          "Before submitting",
          [
            ["no", "Suggest review"],
            ["yes", "Require review"],
          ],
          old?.enforce ? "yes" : "no",
        ) +
        field("basis", "Source or reason", "text", "", "required maxlength=180") +
        (old
          ? note("To clear this checklist, empty all code fields and choose Suggest review.")
          : "") +
        confirm("I reviewed the plan, codes and effect on pending claims."),
      (f) => {
        const by_type = {};
        for (const key of Object.keys(types)) {
          const codes = f[key]
            .trim()
            .split(/[\s,]+/)
            .filter(Boolean);
          if (codes.length) by_type[key] = codes;
        }
        return api("evidence/policy", {
          plan_id: +id,
          last_id: old?.id || null,
          by_type,
          enforce: f.enforce === "yes",
          basis: f.basis,
          request_id: req,
          confirm: true,
        });
      },
      "Save checklist",
      true,
    );
  });
  function lines(r) {
    return r.lines
      .map(
        (x) =>
          `<li><b>${esc(x.code)}</b> ${esc(x.tooth ? "· Tooth " + x.tooth : "")} ${esc(x.surfaces || "")} ${x.suggestions.length ? ` · ${x.suggestions.map((k) => types[k]).join(", ")}` : ""}</li>`,
      )
      .join("");
  }
  const stage = (r) => stages[r.stage] || r.stage;
  const workStatus = (r) => ["requested", "returned", "proposed"].includes(r.stage);
  const overdue = (r) => workStatus(r) && r.due && r.due < current.today;
  function timeline(r) {
    const list = history()
      .filter((v) => v.claim_id === r.claim_id)
      .reverse();
    return list.length
      ? `<details><summary>Attachment history (${list.length})</summary>${list
          .map(
            (
              v,
            ) => `<section><b>${esc(stages[v.status] || v.status)} · ${esc(date(v.created_at))} · ${esc(v.recorded_by.name)}</b>
 ${tags(v.needs)}<p>${esc(v.note)}</p>${v.assignee ? `<p>Assigned to ${esc(v.assignee.name)} · Due ${esc(v.due_date)}</p>` : ""}
 ${v.reference ? `<p>Reference ${esc(v.reference)}</p>` : ""}</section>`,
          )
          .join("")}</details>`
      : "";
  }
  function buttons(r) {
    const id = r.claim_id,
      closed = r.stage === "closed";
    const busy = window.enamelRetry.busy(r.claim_id);
    const control = clinical() && !busy ? window.enamelClaimPackage?.control(r) || "" : "";
    if (mode !== "claims")
      return actions(
        control,
        b("Open imaging", `jump:Imaging:${r.patient_id}`),
        b("Review notes", `jump:Chart:${r.patient_id}:Progress notes`),
      );
    return actions(
      control,
      window.enamel275?.controls(r) || "",
      billing() && !closed && !r.paired && !busy
        ? b("Review attachments", `ev-review:${id}`, "")
        : "",
      b("Open worklist", `jump:Claims:${r.patient_id}:Claim worklist`),
    );
  }
  function card(r) {
    const fin = mode === "claims";
    const assigned = workStatus(r) && r.assignee;
    return `<article class="ev-card"><div class="ev-top"><div><small>Claim #${r.claim_id} · ${r.service_date}</small><h3>${esc(r.name)} <small>#${r.patient_id}</small></h3>${fin ? `<small>${esc(label(r))} · ${esc(r.claim_status)}</small>` : ""}</div>
 <div class="ev-activity"><strong>${esc(stage(r))}</strong>
 ${fin && r.blocked ? `<small class="ev-stop">${r.stage === "paired" ? "Record with the 837D only" : r.claim_status === "submitted" ? "Review before resubmitting" : "Submission on hold"}</small>` : ""}
 ${assigned ? `<small class="${overdue(r) ? "ev-stop" : ""}">${esc(r.assignee.name)} · Due ${esc(r.due)}</small>` : ""}
 ${r.reference ? `<small>Reference ${esc(r.reference)}</small>` : ""}</div></div>
 ${tags(r.stage === "changed" || !r.needs ? r.suggestions : r.needs)}
 ${!fin ? `<p>${esc(r.note || "")}</p>` : ""}
 <details><summary>Services and checklist</summary><ul>${lines(r)}</ul></details>
 ${fin ? timeline(r) : ""}
 ${buttons(r)}
 </article>`;
  }
  function results() {
    const term = q.search?.toLowerCase().trim() || "";
    const filtered = current.rows.filter(
      (r) =>
        (!term ||
          [
            r.name,
            `#${r.claim_id}`,
            r.carrier,
            r.plan,
            r.reference,
            r.assignee?.name,
            ...r.lines.map((x) => x.code),
          ].some((x) => x?.toLowerCase().includes(term))) &&
        (!q.stage ||
          (q.stage === "open"
            ? r.stage !== "closed"
            : q.stage === "blocked"
              ? r.blocked
              : q.stage === "overdue"
                ? overdue(r)
                : q.stage === r.stage)) &&
        (!q.kind || r.suggestions?.includes(q.kind) || r.needs?.includes(q.kind)) &&
        (!q.plan || r.plan_id === +q.plan),
    );
    const size = 25,
      from = page * size;
    if (!filtered.length)
      return notice(
        mode === "claims"
          ? "No claims match this review."
          : "No clinical attachment requests in this view.",
      );
    return (
      `<div class="bcy-tools"><span>${from + 1}–${Math.min(from + size, filtered.length)} of ${filtered.length}</span>${actions(from ? b("Previous", "ev-page:-1") : "", from + size < filtered.length ? b("Next", "ev-page:1") : "")}</div>` +
      filtered
        .slice(from, from + size)
        .map(card)
        .join("")
    );
  }
  function view(data, next) {
    if (next !== mode) {
      reset();
      mode = next;
    }
    const fin = mode === "claims";
    if (!fin) {
      data.rows = data.rows.filter(
        (r) =>
          (workStatus(r) || (r.stage === "approved" && admin())) &&
          (mode !== "chart" || r.patient_id === patientId),
      );
      if (admin())
        for (const r of data.rows) r.note = byId("claim_attachment_events", r.event_id)?.note || "";
    }
    current = data;
    const list = data.rows;
    list.sort(
      (a, b) =>
        Number(!!b.blocked) - Number(!!a.blocked) ||
        Number(!!overdue(b)) - Number(!!overdue(a)) ||
        (a.due || "9999").localeCompare(b.due || "9999") ||
        b.claim_id - a.claim_id,
    );
    page = 0;
    const choices = fin
      ? [
          ["open", "Active claims"],
          ["blocked", "On hold"],
          ["overdue", "Overdue"],
          ["", "All statuses"],
          ...Object.entries(stages),
        ]
      : [
          ["", "All requests"],
          ["overdue", "Overdue"],
          ["requested", "Clinical request"],
          ["returned", "Returned"],
          ["proposed", "Awaiting approval"],
          ...(admin() ? [["approved", "Approved"]] : []),
        ];
    if (!("stage" in q)) q.stage = fin ? "open" : "";
    return `<div id="ev-work" class="ev-work">${toolbar(
      fin ? title : mode === "chart" ? "Claim support" : "Claim requests",
      fin
        ? "Review local attachment rules, assign clinical work and record outside references."
        : admin()
          ? "Review pending requests across the clinical team."
          : "Review supporting material assigned to you.",
      actions(
        fin ? b("Review rules", "jump:Claims:0:Attachment rules") : "",
        b("Refresh", "refresh"),
      ),
    )}
 ${
   fin
     ? summary([
         ["Submission holds", list.filter((r) => r.blocked).length, "Need a current review"],
         ["Clinical requests", list.filter(workStatus).length, "Open across the team"],
         ["Overdue", list.filter(overdue).length, "Past the review date"],
         ["Outside references", list.filter((r) => r.reference).length, "Recorded by staff"],
       ])
     : ""
 }
 <div class="rcm-filters" id="ev-filters">${field("search", "Search attachments", "search", q.search || "", 'autocomplete="off"')}${select("stage", "Review status", choices, q.stage)}
 ${select("kind", "Material", [["", "Any type"], ...Object.entries(types)], q.kind)}
 ${fin ? select("plan", "Insurance plan", [["", "All plans"], ...plans().map((p) => [p.id, label(p)])], q.plan) : ""}</div>
 <div id="ev-results">${results()}</div></div>`;
  }
  function launch(next) {
    return () => remote("evidence/work", (d) => view(d, next));
  }
  section("Claims", "Claim worklist", title, launch("claims"), read);
  section("Chart", "Chart & history", "Claim support", launch("chart"), clinical);
  section("Inbox", "Team tasks", "Claim requests", launch("inbox"), clinical);
  document.addEventListener("input", (e) => {
    if (!e.target.closest?.("#ev-filters")) return;
    q[e.target.name] = e.target.value;
    page = 0;
    $("#ev-results").innerHTML = results();
  });
  action("ev-page", (delta) => {
    page = Math.max(0, page + Number(delta));
    $("#ev-results").innerHTML = results();
    $("#ev-results").scrollIntoView({ block: "start" });
  });
  const find = (id) => current.rows.find((r) => r.claim_id === +id);
  function update() {
    const status = $("#form [name=status]")?.value;
    if (!$("#ev-needs")) return;
    for (const [id, on] of [
      ["ev-needs", status === "requested" || status === "external"],
      ["ev-clinician", status === "requested"],
      ["ev-external", status === "external"],
    ]) {
      const target = $("#" + id);
      target.hidden = !on;
      target.querySelectorAll("input,select").forEach((e) => (e.disabled = !on));
    }
    $("#ev-info").textContent =
      status === "requested"
        ? "The assigned reviewer will see this note and the selected services in Claim requests."
        : status === "exempt"
          ? "Document why evidence is unnecessary. This clears the current attachment hold."
          : status === "cancelled"
            ? "Cancel this review. Current practice rules still apply."
            : "Record a reference for material handled outside Enamel. This action does not send anything.";
  }
  document.addEventListener("change", (e) => {
    if (e.target.matches("#form [name=status]") && $("#ev-needs")) update();
  });
  action("ev-review", (id) => {
    const r = find(id),
      req = requestId();
    const options = [
      ["requested", "Request clinical material"],
      ...(["approved", "proposed"].includes(r.stage)
        ? []
        : [["external", "Record outside attachment"]]),
      ["exempt", "Document an exception"],
      ...(r.event_id ? [["cancelled", "Cancel this review"]] : []),
    ];
    const team = records("team").filter((s) => ["admin", "clinician"].includes(s.role));
    const selected = new Set([...(r.needs || []), ...r.suggestions]);
    dialog(
      "Review claim attachments",
      note(`Claim #${r.claim_id} · ${r.name} · ${label(r)} · ${r.service_date}`) +
        `<div class="wide ev-basis"><b>${r.enforce ? "Required material" : "Suggestions"}</b><ul>${lines(r)}</ul></div>` +
        select("status", "Review action", options, "requested") +
        `<div class="wide work-note" id="ev-info"></div>
   <div class="wide" id="ev-needs">${Object.entries(types)
     .map(([k, label]) => check("ev_" + k, label, selected.has(k) ? "checked" : ""))
     .join("")}</div>
   <div class="wide" id="ev-clinician">${select("assignee_id", "Clinical reviewer", [["", "Choose staff"], ...team.map((s) => [s.id, s.name])], r.assignee?.id || "", "required")}${field("due_date", "Review by", "date", current.today, `min="${current.today}" required`)}</div>
   <div class="wide" id="ev-external">${field("reference", "Attachment control number", "text", "", "required maxlength=30 minlength=2 autocomplete=off")}</div>` +
        field("note", "Request or review reason", "text", "", "maxlength=600 required") +
        confirm("I checked the patient, claim and attachment requirements."),
      (f) =>
        api("evidence/event", {
          patient_id: r.patient_id,
          claim_id: r.claim_id,
          digest: r.digest,
          status: f.status,
          note: f.note,
          ...(["requested", "external"].includes(f.status)
            ? { needs: Object.keys(types).filter((k) => f["ev_" + k]) }
            : {}),
          ...(f.status === "requested"
            ? { assignee_id: +f.assignee_id, due_date: f.due_date }
            : {}),
          ...(f.status === "external" ? { reference: f.reference } : {}),
          request_id: req,
          confirm: true,
        }),
      "Save review",
      true,
    );
    update();
  });
})();

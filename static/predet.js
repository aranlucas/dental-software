"use strict";
(() => {
  const {
    role,
    select,
    section,
    byId: get,
    records: rows,
    button: b,
    action,
    dialog,
    summary,
    notice,
    note,
    actions,
    requestId,
    confirm,
    check,
    facts,
    paper,
    cents,
    go,
    download,
  } = workspace;
  const title = "Predeterminations",
    kind = "predeterminations";
  const write = () => role("admin", "billing");
  const open = (r) => ["draft", "sent", "information"].includes(r.status);
  const follow = (r) => open(r) && r.follow_up <= localDate();
  const active = (r) =>
    r.status === "quoted" &&
    r.estimate.effective <= localDate() &&
    r.estimate.expires >= localDate();
  const status = (r) =>
    r.status === "quoted"
      ? active(r)
        ? "Estimate received"
        : r.estimate.expires < localDate()
          ? "Expired"
          : "Future estimate"
      : r.status === "information"
        ? "Needs information"
        : r.status;
  const lineName = (l) =>
    [l.code, l.description, l.tooth && `#${l.tooth} ${l.surfaces || ""}`]
      .filter(Boolean)
      .join(" · ");
  const decisions = [
    ["covered", "Covered"],
    ["excluded", "Excluded"],
    ["alternative", "Alternate benefit"],
  ];
  const decision = (k) => decisions.find(([code]) => code === k)?.[1] || "";
  const byId = (id) => get(kind, id);
  const enrolled = () =>
    rows("enrollments").filter(
      (e) => e.patient_id === patientId && !get("insurance_plans", e.plan_id)?.is_medical,
    );
  const services = () => state.billable_services || rows("procedures");
  let filter = "all",
    scope = "all",
    carrier = "";
  window.addEventListener("enamel-logout", () => {
    filter = scope = "all";
    carrier = "";
  });

  function patientLines(r, q) {
    const lines = r.lines.map((l, i) => {
      const result = q.lines[i];
      return row([
        `${esc(lineName(l))}<small>${esc(decision(result.decision))}${result.deductible_cents ? " · Deductible " + money(result.deductible_cents) : ""}</small>`,
        ...[l.fee_cents, result.reduction_cents, result.benefit_cents, result.patient_cents].map(
          (n) => esc(money(n)),
        ),
      ]);
    });
    lines.push(
      row([
        "<b>Total</b>",
        ...[r.total_cents, q.reduction_cents, q.benefit_cents, q.patient_cents].map(
          (n) => `<b>${money(n)}</b>`,
        ),
      ]),
    );
    return `<div class="pde-result">${table(["Service and coverage", "Fee", "Reduction", "Plan estimate", "Patient share"], lines)}</div>`;
  }
  function results(r, q) {
    const headers = q
      ? ["Service", "Result", "Fee", "Reduction", "Deductible", "Plan estimate", "Patient estimate"]
      : ["Service", "Proposed fee"];
    const lines = r.lines.map((l, i) => {
      const info = q?.lines[i];
      const line = esc(lineName(l));
      return row(
        info
          ? [
              line,
              esc(decision(info.decision)) +
                (info.message ? `<small>${esc(info.message)}</small>` : ""),
              money(l.fee_cents),
              money(info.reduction_cents),
              money(info.deductible_cents),
              money(info.benefit_cents),
              money(info.patient_cents),
            ]
          : [line, money(l.fee_cents)],
      );
    });
    if (q)
      lines.push(
        row([
          "<b>Total</b>",
          "",
          ...[
            r.total_cents,
            q.reduction_cents,
            q.deductible_cents,
            q.benefit_cents,
            q.patient_cents,
          ].map((n) => `<b>${money(n)}</b>`),
        ]),
      );
    return `<div class="pde-result">${table(headers, lines)}</div>`;
  }
  const docList = (a) =>
    a?.length ? `<p>Separate documents · ${a.map((d) => esc(d.name)).join(", ")}</p>` : "";
  function history(r) {
    return r.events
      .slice()
      .reverse()
      .map(
        (
          e,
        ) => `<div class="work-event">${badge(e.status)} <small>${esc([date(e.recorded_at), e.recorded_by?.name, e.reference || e.estimate?.reference].filter(Boolean).join(" · "))}</small>
       <p>${esc(e.note)}</p>${docList(e.attachments)}
       ${
         e.estimate
           ? `<details><summary>Response · ${esc(e.estimate.received_on)} · ${money(e.estimate.benefit_cents)}</summary>
           <p>Valid ${esc(e.estimate.effective)} through ${esc(e.estimate.expires)}</p>${results(r, e.estimate)}</details>`
           : ""
       }</div>`,
      )
      .join("");
  }
  function actionsFor(r) {
    const q = r.status === "quoted",
      held = window.enamelEstimateFiles.held(r);
    return actions(
      b("Print request", `pde-paper:${r.id}`),
      q ? b("Print estimate", `pde-estimate:${r.id}`) : "",
      b("Export history", `pde-export:${r.id}`),
      !held && write() && ["draft", "information"].includes(r.status)
        ? b("Record handoff", `pde-update:${r.id}:sent`, "")
        : "",
      write() && ["sent", "information"].includes(r.status)
        ? b("Request more information", `pde-update:${r.id}:information`)
        : "",
      write() && (q || ["sent", "information"].includes(r.status))
        ? b(
            q ? "Amend estimate" : "Enter estimate",
            `pde-update:${r.id}:quoted`,
            q ? "secondary" : "",
          )
        : "",
      !held && write() && r.status !== "withdrawn"
        ? b("Withdraw request", `pde-update:${r.id}:withdrawn`)
        : "",
      b("Open account", `pde-account:${r.patient_id}`),
    );
  }
  function changed(r) {
    const enrollment = get("enrollments", r.enrollment_id);
    if (
      !enrollment ||
      ["subscriber_id", "subscriber_name", "plan_id", "priority", "relationship"].some(
        (k) => r[k] !== enrollment[k],
      ) ||
      enrollment.effective_date > r.service_date ||
      (enrollment.end_date && enrollment.end_date < r.service_date)
    )
      return "Coverage has changed. Check this request before using the estimate.";
    if (
      r.lines.some((l) => {
        const p = services().find((p) => p.id === l.procedure_id);
        return (
          !p ||
          ["code", "description", "fee_cents", "tooth", "surfaces"].some(
            (k) => (p[k] ?? "") !== (l[k] ?? ""),
          )
        );
      })
    )
      return "Planned services or fees have changed. The original amounts are shown here.";
    return "";
  }
  function entry(r) {
    const q = r.estimate;
    const warning = changed(r);
    return `<details class="pde-entry work-details" data-request="${r.id}" ${window.enamelEstimateFiles.focused(r) ? "open" : ""}><summary><span><b>${esc(r.name)}</b><small>#${r.id} · ${esc(r.carrier)}</small></span>
 <span>${badge(status(r))}<small class="${follow(r) ? "rcm-warning" : ""}">${esc(open(r) ? `Follow up ${r.follow_up}` : q ? `Through ${q.expires}` : "Closed")}</small></span>
 <span><b>${money(r.total_cents)}</b><small>${r.lines.length} ${r.lines.length === 1 ? "service" : "services"} · ${esc(r.service_date)}</small></span>
 <span>${q ? `<b>${money(q.benefit_cents)}</b><small>Plan estimate</small>` : `<b>${esc(r.plan_name)}</b><small>Priority ${esc(r.priority)}</small>`}</span></summary>
 <div class="pde-details">${warning ? notice(warning) : ""}${facts({ Subscriber: r.subscriber_name, "Member ID": r.subscriber_id, Plan: r.plan_name, Narrative: r.narrative, "Payer reference": q?.reference, Received: q?.received_on, Effective: q?.effective, Expires: q?.expires })}
 ${docList(r.attachments)}${results(r, q)}${q ? notice("The deductible is included in the patient estimate. Figures reflect this plan alone and do not guarantee benefits.") : ""}
 ${actionsFor(r)}${window.enamelEstimateFiles.draw(r)}${history(r)}</div></details>`;
  }
  function display() {
    const all = rows(kind).slice().reverse();
    const filtered = all.filter(
      (r) =>
        (scope !== "patient" || r.patient_id === patientId) && (!carrier || carrier === r.carrier),
    );
    const queue = filtered.filter(
      (r) =>
        filter === "all" ||
        (filter === "open" && open(r)) ||
        (filter === "due" && follow(r)) ||
        (filter === "active" && active(r)) ||
        filter === r.status,
    );
    return (
      toolbar(
        title,
        "Review projected benefits per service. No payments, authorizations or treatment decisions are posted.",
        b("Approvals", "pde-preauth") +
          (write() && current() ? b("Request estimate", "pde-new", "") : ""),
      ) +
      summary([
        ["Awaiting handoff", filtered.filter((r) => r.status === "draft").length, "Draft requests"],
        [
          "With payer",
          filtered.filter((r) => ["sent", "information"].includes(r.status)).length,
          "Includes information requests",
        ],
        ["Follow up", filtered.filter(follow).length, "Due today or earlier"],
        ["Current estimates", filtered.filter(active).length, "Inside the validity dates"],
      ]) +
      panel(
        "Pre-treatment requests",
        `<div class="rcm-filters" id="pde-filters">${select(
          "pde_scope",
          "Patients",
          [
            ["all", "All patients"],
            ["patient", current()?.name || "Current patient"],
          ],
          scope,
        )}
    ${select("pde_payer", "Carrier", [["", "All carriers"], ...Array.from(new Set(all.map((r) => r.carrier))).sort()], carrier)}
    ${select(
      "pde_filter",
      "Request status",
      [
        ["all", "All requests"],
        ["open", "Open"],
        ["due", "Follow-up due"],
        ["draft", "Drafts"],
        ["sent", "Sent"],
        ["information", "Needs information"],
        ["quoted", "Estimates received"],
        ["active", "Current estimates"],
        ["withdrawn", "Withdrawn"],
      ],
      filter,
    )}</div>` +
          (queue.map(entry).join("") ||
            `<div class="body">${notice(all.length ? "No requests match these filters." : "Choose a patient with dental coverage and planned care to request a benefit estimate.")}</div>`),
      ) +
      notice(
        "Use Preauthorizations when approval for treatment is needed. This worklist records estimates for fictional patients.",
      )
    );
  }
  section("Claims", "Claim worklist", title, display, () => role("admin", "billing", "read_only"));
  document.addEventListener("change", (e) => {
    if (!e.target.closest("#pde-filters")) return;
    const value = e.target.value;
    if (e.target.name === "pde_scope") scope = value;
    if (e.target.name === "pde_filter") filter = value;
    if (e.target.name === "pde_payer") carrier = value;
    render();
  });
  window.enamelWorkday?.source(
    "predet",
    title,
    "Billing",
    () =>
      rows(kind)
        .filter(open)
        .map((r) => ({
          id: r.id,
          pid: r.patient_id,
          due: r.follow_up,
          label: "Estimate · " + status(r),
          detail: r.carrier,
          action: `wd-predet:${r.id}`,
        })),
    () => role("admin", "billing", "read_only"),
  );
  action("wd-predet", (id) => {
    const r = byId(id);
    if (!r) return;
    scope = "patient";
    filter = "all";
    carrier = "";
    go("Claims", title, r.patient_id);
    const node = document.querySelector(`.pde-entry[data-request="${r.id}"]`);
    if (node) {
      node.open = true;
      node.scrollIntoView({ block: "start" });
    }
  });
  action("pde-preauth", () => go("Claims", "Preauthorizations"));
  action("pde-account", (id) => go("Account", "", Number(id)));
  action("pde-paper", (id) => window.enamelClaimPaper.proposal(byId(id)));
  action("pde-export", (id) =>
    download(`pretreatment-${id}`, { type: "Fictional estimate history", record: byId(id) }),
  );
  action("pde-estimate", (id) => {
    const r = byId(id),
      q = r.estimate;
    if (!q || r.status !== "quoted") throw Error("Open a response before printing.");
    paper(
      "Patient estimate",
      `<article class="pde-print"><h2>Pre-treatment estimate</h2><p>${esc(r.name)} · ${esc(r.carrier)} · ${esc(r.plan_name)}</p>
 ${facts({ "Estimate date": q.received_on, "Valid from": q.effective, "Valid through": q.expires, Status: status(r) })}
 ${changed(r) ? notice(changed(r)) : ""}${patientLines(r, q)}
 <h3>Estimated patient share · ${money(q.patient_cents)}</h3>
 <p>Includes ${money(q.deductible_cents)} in estimated deductibles. Based on one plan. Actual benefits and patient costs can change.</p>
 <p>Fictional data · Estimate only · No payment due</p></article>`,
    );
  });
  function evidence(pid) {
    if (!role("admin")) return "";
    const docs = rows("documents").filter((d) => d.patient_id === pid);
    return docs.length
      ? `<fieldset class="wide pde-checks"><legend>Documents held separately</legend>${docs.map((d) => check(`evidence_${d.id}`, d.name)).join("")}</fieldset>`
      : "";
  }
  const documentIds = (d) =>
    Object.keys(d)
      .filter((k) => k.startsWith("evidence_"))
      .map((k) => Number(k.slice(9)));
  const dueField = () =>
    field(
      "follow_up",
      "Follow-up date",
      "date",
      dayOffset(localDate(), 7),
      `required min="${localDate()}"`,
    );
  action("pde-new", () => {
    const pid = patientId;
    const plans = enrolled();
    if (!plans.length) throw Error("Enroll this patient in a dental plan first.");
    const options = services().filter(
      (p) => p.patient_id === pid && ["planned", "proposed", "accepted"].includes(p.status),
    );
    if (!options.length) throw Error("Add proposed or planned treatment first.");
    const request_id = requestId();
    dialog(
      "Request a pre-treatment estimate",
      note(
        `${current().name} · Select the planned services and the dental plan. Save a draft before recording any handoff.`,
      ) +
        select(
          "enrollment_id",
          "Dental coverage",
          plans.map((e) => [
            e.id,
            `${get("insurance_plans", e.plan_id)?.carrier} · ${e.subscriber_id} · Priority ${e.priority}`,
          ]),
        ) +
        field(
          "service_date",
          "Proposed service date",
          "date",
          localDate(),
          `required min="${localDate()}"`,
        ) +
        `<fieldset class="wide pde-checks" id="pde-services"><legend>Planned services</legend>${options.map((p) => check(`svc_${p.id}`, `${lineName(p)} · ${money(p.fee_cents)} · ${p.status}`)).join("")}<output aria-live="polite">0 selected</output></fieldset>` +
        dueField() +
        field("narrative", "Request narrative", "textarea", "", "required maxlength=4000") +
        evidence(pid) +
        confirm("I checked the treatment, eligibility dates and requested fees."),
      async (d) => {
        const lines = options
          .filter((p) => d[`svc_${p.id}`])
          .map((p) => ({
            procedure_id: p.id,
            description: p.description,
            tooth: p.tooth || "",
            surfaces: p.surfaces || "",
            code: p.code,
            fee_cents: p.fee_cents,
          }));
        if (!lines.length) throw Error("Select the planned care to include.");
        await api("predet/request", {
          patient_id: pid,
          enrollment_id: Number(d.enrollment_id),
          procedure_ids: lines.map((l) => l.procedure_id),
          expected_lines: lines,
          service_date: d.service_date,
          follow_up: d.follow_up,
          narrative: d.narrative,
          document_ids: documentIds(d),
          request_id,
          confirm: !!d.confirm,
        });
        filter = scope = "all";
        carrier = "";
      },
      "Save estimate request",
      true,
    );
    const group = $("#pde-services");
    group.addEventListener("change", () => {
      const selected = options.filter((p) => group.querySelector(`[name=svc_${p.id}]`).checked);
      group.querySelector("output").value =
        `${selected.length} selected · ${money(selected.reduce((sum, p) => sum + p.fee_cents, 0))}`;
    });
  });
  function priced(l, i, q) {
    const result = q?.lines[i];
    const price = (k, title, required = false) =>
      field(
        `${k}_${i}`,
        `${title} ${i + 1} ($)`,
        "number",
        result ? (result[`${k}_cents`] / 100).toFixed(2) : required ? "" : "0.00",
        `required min="0" step="0.01" max="${(l.fee_cents / 100).toFixed(2)}"`,
      );
    return `<fieldset class="wide pde-line"><legend>${i + 1}. ${esc(lineName(l))} · ${money(l.fee_cents)}</legend>
 ${select("decision_" + i, `Result ${i + 1}`, decisions, result?.decision)}
 ${price("benefit", "Plan estimate", true)}${price("reduction", "Estimated reduction")}${price("deductible", "Deductible")}
 ${field("message_" + i, `Payer explanation ${i + 1}`, "text", result?.message || "", 'maxlength="1000"')}<output>Enter the estimated amount</output></fieldset>`;
  }
  function updateTotal(r) {
    const f = $("#form");
    const d = Object.fromEntries(new FormData(f));
    let shares = 0,
      benefits = 0,
      valid = true;
    for (const [i, l] of r.lines.entries()) {
      const output = f.querySelectorAll(".pde-line output")[i];
      try {
        const benefit = cents(d["benefit_" + i]),
          reduction = cents(d["reduction_" + i]),
          ded = cents(d["deductible_" + i]),
          patient = l.fee_cents - benefit - reduction;
        shares += patient;
        benefits += benefit;
        if (ded > patient || (d["decision_" + i] === "excluded" && (benefit || ded))) throw Error();
        output.value = "Patient estimate " + money(patient);
      } catch {
        output.value = "Check amounts";
        valid = false;
      }
    }
    $("#pde-total").value = valid
      ? `Estimated benefits ${money(benefits)} · Estimated patient share ${money(shares)}`
      : "Complete all service amounts.";
  }
  const labels = {
    sent: "Record handoff",
    information: "Record information request",
    quoted: "Save payer estimate",
    withdrawn: "Withdraw request",
  };
  action("pde-update", (id, target) => {
    const r = byId(id),
      q = r.estimate,
      isQuote = target === "quoted",
      sent = target === "sent";
    const ref = field(
      "reference",
      isQuote ? "Payer reference" : "Handoff reference",
      "text",
      isQuote ? q?.reference || "" : "",
      "required maxlength=80",
    );
    const content = isQuote
      ? ref +
        field(
          "received_on",
          "Response date",
          "date",
          localDate(),
          `required min="${r.sent_on}" max="${localDate()}"`,
        ) +
        field("effective", "Effective date", "date", q?.effective || localDate(), "required") +
        field("expires", "Expiration date", "date", q?.expires || "", "required") +
        note(
          "Use amounts for this plan alone. The deductible is part of the patient share. Explain excluded and alternate benefits. Enter zero benefits and deductible for exclusions.",
        ) +
        r.lines.map((l, i) => priced(l, i, q)).join("") +
        '<output id="pde-total" class="wide" aria-live="polite"></output>'
      : sent
        ? ref +
          field("sent_on", "Handoff date", "date", localDate(), `required max="${localDate()}"`) +
          dueField() +
          note("Record an outside simulation. Enamel does not send a request to the payer.")
        : target === "information"
          ? dueField()
          : note(
              "Close this request and preserve the history. Existing claims and treatment decisions keep the earlier details.",
            );
    dialog(
      `${labels[target]} · #${id}`,
      note(`${r.name} · ${r.carrier} · ${money(r.total_cents)} · ${r.service_date}`) +
        content +
        field(
          "note",
          isQuote && q ? "Reason for amendment" : "Staff note",
          "textarea",
          "",
          "required maxlength=4000",
        ) +
        evidence(r.patient_id) +
        confirm("I reviewed the request and the information entered."),
      async (d) => {
        const body = {
          patient_id: r.patient_id,
          revision: r.revision,
          status: target,
          confirm: !!d.confirm,
          note: d.note,
          document_ids: documentIds(d),
        };
        if (isQuote) {
          const lines = r.lines.map((l, i) => ({
            procedure_id: l.procedure_id,
            decision: d["decision_" + i],
            benefit_cents: cents(d["benefit_" + i]),
            reduction_cents: cents(d["reduction_" + i]),
            deductible_cents: cents(d["deductible_" + i]),
            message: d["message_" + i],
          }));
          Object.assign(body, {
            reference: d.reference,
            received_on: d.received_on,
            effective: d.effective,
            expires: d.expires,
            lines,
          });
        } else if (sent)
          Object.assign(body, {
            reference: d.reference,
            sent_on: d.sent_on,
            follow_up: d.follow_up,
          });
        else if (target === "information") body.follow_up = d.follow_up;
        await api(`predet/${id}/status`, body);
        filter = "all";
      },
      labels[target],
      true,
    );
    if (isQuote) {
      const container = $("#fields");
      const update = () => updateTotal(r);
      container.addEventListener("input", update);
      $("#dialog").addEventListener("close", () => container.removeEventListener("input", update), {
        once: true,
      });
      update();
    }
  });
})();

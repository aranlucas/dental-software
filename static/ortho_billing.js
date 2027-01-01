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
    note,
    confirm,
    cents,
    requestId,
    facts,
    download,
    summary,
    paper,
    remote,
    actions,
    byId: get,
  } = workspace;
  const canWrite = () => role("admin", "billing");
  const name = "Ortho billing";
  const labels = {
    schedule: "Fee schedule",
    link: "Link service",
    release: "Release service",
    payment_plan: "Payment plan",
    close: "Close schedule",
    reopen: "Reopen schedule",
  };
  const event = (id) => get("ortho_billing_events", id);
  let chosen = 0,
    data = null;
  window.addEventListener("enamel-logout", () => {
    chosen = 0;
    data = null;
  });
  function currentBill() {
    if (!data || data.patient_id !== patientId)
      throw Error("Reopen this patient’s orthodontic billing record.");
    return data.cases.find((x) => x.case.id === chosen) || data.cases[0];
  }
  function cashRow(k, n, title) {
    return `<div><small>${esc(k)}</small><strong>${money(n)}</strong><span>${esc(title || "")}</span></div>`;
  }
  function totals(entry) {
    const charges = entry.production.totals,
      terms = entry.schedule.terms;
    return `<section class="ob-amounts">
    <div class="ob-strip"><h4>Estimate</h4>${cashRow("Case fee", terms.total_cents, `${terms.visits} visits`)}${cashRow("Primary", terms.primary_cents)}${cashRow("Secondary", terms.secondary_cents)}${cashRow("Patient share", entry.schedule.patient_cents, `${entry.schedule.payments.length} targets`)}</div>
    <div class="ob-strip ob-actual"><h4>Posted</h4>${cashRow("Charges", charges.amount_cents, `${charges.completed} completed services`)}${cashRow("Insurance", charges.insurance_cents, "Applied payments")}${cashRow("Patient", charges.patient_cents, `${money(charges.other_cents)} other credits`)}${cashRow("Outstanding", charges.outstanding_cents, "Linked charges only")}</div></section>`;
  }
  function serviceTitle(p) {
    return `#${p.id} · ${p.code} · ${money(p.fee_cents)} · ${p.status}`;
  }
  function stageTable(production, schedule, edits = false) {
    const headings = ["Stage", "Target", "Estimate", "Procedure", "Charged", "Outstanding"];
    if (edits) headings.push("");
    return `<div class="ob-stages">${table(
      headings,
      production.lines.map((x) => {
        const p = x.service,
          c = p?.charge;
        const diff = x.variance_cents
          ? `<small class="ob-diff">${esc(money(x.variance_cents))} variance</small>`
          : "";
        const lines = [
          `<strong>${esc(x.title)}</strong>`,
          esc(date(x.target)),
          money(x.amount_cents),
          p
            ? `<b>${esc(p.code)} · #${p.id}</b><small>${esc(p.status)} · ${money(p.fee_cents)}</small>${diff}`
            : x.key === "start" && schedule.is_transfer
              ? "Prior office"
              : "—",
          c ? `${money(c.amount_cents)}<small>Charge #${c.id}</small>` : "—",
          c
            ? `${money(c.outstanding_cents)}${c.payment_plan_id ? `<small>Plan #${c.payment_plan_id}</small>` : ""}`
            : "—",
        ];
        if (edits)
          lines.push(
            p
              ? b("Release", `ob-link:${x.key}:release`)
              : x.key === "start" && schedule.is_transfer
                ? ""
                : b("Link", `ob-link:${x.key}:link`),
          );
        return row(lines);
      }),
    )}</div>`;
  }
  function installments(list) {
    return list.length
      ? table(
          ["Payment", "Target date", "Amount"],
          list.map((p) =>
            row([
              p.number ? `Installment ${p.number}` : "Down payment",
              esc(date(p.due_date)),
              money(p.amount_cents),
            ]),
          ),
        )
      : notice("No estimated patient payments.");
  }
  function plans(entry) {
    const list = related("payment_plans").filter((p) => p.ortho_case_id === entry.case.id);
    const add =
      canWrite() &&
      !entry.closed &&
      entry.production.lines.some(
        (x) => x.service?.charge?.outstanding_cents > 0 && !x.service.charge.payment_plan_id,
      );
    if (!add && !list.length) return "";
    return panel(
      "Installment plans for posted charges",
      list.length
        ? table(
            ["Plan", "Principal", "First due", "Status", ""],
            list.map((p) =>
              row([
                `#${p.id}`,
                money(p.principal_cents),
                esc(date(p.first_due_date)),
                badge(p.status),
                b("View plan", `ob-plan:${p.id}`),
              ]),
            ),
          )
        : notice("Only unpaid ledger charges are eligible for a payment plan."),
      add ? b("Create payment plan", "ob-finance") : "",
    );
  }
  function history(entry) {
    const events = entry.event_ids.map(event).filter(Boolean).reverse();
    return panel(
      "Billing history",
      table(
        ["Recorded", "Action", "Reason", ""],
        events.map((e) =>
          row([
            `${esc(date(e.created_at))}<small>${esc(e.recorded_by?.name)}</small>`,
            `#${e.id} · ${esc(labels[e.action])}${e.stage ? `<small>${esc(e.stage.title)} · ${esc(e.service.code)} #${e.procedure_id}</small>` : e.payment_plan_id ? `<small>Plan #${e.payment_plan_id} · ${money(e.principal_cents)}</small>` : ""}`,
            esc(e.reason),
            e.schedule ? b("View estimate", `ob-estimate:${e.id}`) : "",
          ]),
        ),
      ) +
        (events.length !== entry.event_ids.length
          ? notice("The billing history changed. Refresh for the latest entries.")
          : ""),
    );
  }
  function display(response) {
    if (response.patient_id !== patientId) return notice("Patient changed. Reopen the account.");
    data = response;
    const entry = currentBill();
    if (!entry)
      return notice(
        "This patient has no orthodontic case. A clinician can start one in the chart.",
      );
    const c = entry.case,
      w = canWrite(),
      controls = actions(
        role("admin", "read_only") ? b("Clinical case", `ortho-back:${c.id}`) : "",
        entry.schedule ? b("Claim schedule", "oc-open:" + c.id) : "",
        entry.schedule
          ? b("Print estimate", `ob-estimate:${entry.schedule_id}`) +
              b("Export stages", "ob-export")
          : "",
        w && entry.schedule
          ? b(
              entry.closed ? "Reopen" : "Close schedule",
              `ob-status:${entry.closed ? "reopen" : "close"}`,
            )
          : "",
        w && !entry.closed ? b(entry.schedule ? "Revise fees" : "Set fees", "ob-terms", "") : "",
      );
    const intro = `<div class="ob-title"><div>${
      data.cases.length > 1
        ? select(
            "case",
            "Orthodontic case",
            data.cases.map((x) => [
              x.case.id,
              `#${x.case.id} · ${x.case.provider} · ${x.case.status}`,
            ]),
            c.id,
            'id="ob-case"',
          )
        : `<b>Case #${c.id} · ${esc(c.provider)}</b> ${badge(c.status)}`
    }
   <small>${c.is_transfer ? "Transfer" : "Placement"} · ${esc(date(c.start_date || c.opened_on))} · ${c.target_visits || "No"} planned visits${entry.closed ? " · Billing closed" : ""}</small></div>${controls}</div>`;
    if (!entry.schedule)
      return (
        intro +
        notice(
          "Set the local fee and expected coverage to preview the cost of each stage and the patient’s payment targets.",
        )
      );
    const s = entry.schedule;
    return (
      intro +
      totals(entry) +
      panel(
        `Production schedule · #${entry.schedule_id}`,
        stageTable(entry.production, s, w && !entry.closed),
        `<span class="muted">${entry.production.totals.linked} linked · ${s.days} days</span>`,
      ) +
      `<details class="ob-details"><summary>Estimated payments · ${money(s.patient_cents)} patient share</summary><p>These are planning dates only. Posted debt and active payment plans appear separately.</p>${installments(s.payments)}</details>` +
      plans(entry) +
      history(entry)
    );
  }
  function draw() {
    data = null;
    const top = toolbar(
      "Orthodontic billing",
      current()
        ? `${esc(current().name)} · Estimated and posted amounts for each case`
        : "Select a patient.",
      b("Refresh", "refresh"),
    );
    return top + (current() ? remote(`ortho-billing/${patientId}`, display) : "");
  }
  section("Account", "Ledger & insurance", name, draw, () => role("admin", "billing", "read_only"));
  document.addEventListener("change", (e) => {
    if (e.target.id === "ob-case") {
      chosen = Number(e.target.value);
      render();
    }
  });
  action("ob-open", (id, pid) => {
    chosen = Number(id);
    go("Account", name, Number(pid) || patientId);
  });
  action("ob-plan", async (id) => {
    const p = get("payment_plans", id);
    if (!p || p.patient_id !== patientId)
      throw Error("Reopen the payment plan from the patient’s ledger.");
    await openPaymentPlan(p.id);
  });
  action("ob-export", () => {
    const { case: c, production } = currentBill();
    return download(
      `orthodontic-stages-${c.id}`,
      [
        [
          "Patient ID",
          "Case",
          "Stage",
          "Target",
          "Estimate cents",
          "Procedure",
          "Code",
          "Status",
          "Service fee cents",
          "Variance cents",
          "Charge",
          "Posted cents",
          "Outstanding cents",
          "Plan",
        ],
        ...production.lines.map((x) => {
          const p = x.service,
            ch = p?.charge;
          return [
            patientId,
            c.id,
            x.title,
            x.target,
            x.amount_cents,
            p?.id,
            p?.code,
            p?.status,
            p?.fee_cents,
            x.variance_cents,
            ch?.id,
            ch?.amount_cents,
            ch?.outstanding_cents,
            ch?.payment_plan_id,
          ];
        }),
      ],
      "csv",
    );
  });
  function costs(s) {
    return summary([
      ["Total fee", money(s.terms.total_cents), `${s.days} days`],
      ["Primary estimate", money(s.terms.primary_cents)],
      ["Secondary estimate", money(s.terms.secondary_cents)],
      ["Patient share", money(s.patient_cents)],
    ]);
  }
  action("ob-estimate", (id) => {
    const entry = currentBill(),
      e = event(id);
    if (!e || e.case_id !== entry.case.id || !e.schedule)
      throw Error("Refresh to review the latest versions.");
    const s = e.schedule,
      t = s.terms;
    paper(
      "Orthodontic estimate",
      `<article><h2>Orthodontic cost estimate</h2><p>${esc(current().name)} · Case #${e.case_id} · Estimate #${e.id} · ${esc(date(e.created_at))}</p>${Number(id) !== entry.schedule_id || entry.closed ? notice("Historical estimate") : ""}
    <p>Coverage and timing may change. These estimates do not establish a balance due.</p>${costs(s)}<h3>Estimated treatment stages</h3>
    ${table(
      ["Stage", "Target date", "Amount"],
      s.stages.map((x) => row([esc(x.title), esc(date(x.target)), money(x.amount_cents)])),
    )}
    <h3>Estimated patient payments</h3>${installments(s.payments)}<p>${esc(t.start)} – ${esc(t.end)} · Prepared by ${esc(e.recorded_by?.name)}</p></article>`,
    );
  });
  function optionAmount(name, title, value = 0, extra = "") {
    return field(
      name,
      title,
      "number",
      value == null ? "" : (value / 100).toFixed(2),
      `required min=0 max=1000000 step=0.01 ${extra}`,
    );
  }
  const freq = [
    ["monthly", "Monthly"],
    ["biweekly", "Every two weeks"],
    ["weekly", "Weekly"],
  ];
  function previewHtml(p) {
    const e = p.event;
    if (e.schedule)
      return (
        costs(e.schedule) +
        `<details class="ob-preview" open><summary>Estimated production and existing links</summary>${stageTable(p.production, e.schedule)}</details>` +
        `<details class="ob-preview"><summary>Estimated patient payments</summary>${installments(e.schedule.payments)}</details>`
      );
    if (e.service) {
      const diff = e.service.fee_cents - e.stage.amount_cents;
      return (
        facts({
          Stage: e.stage.title,
          Estimate: money(e.stage.amount_cents),
          Service: serviceTitle(e.service),
          Difference: money(diff),
          Posted: money(e.service.charge?.amount_cents || 0),
          "Remaining on this charge": money(e.service.charge?.outstanding_cents || 0),
        }) +
        notice(
          `${diff ? "The procedure fee differs from the estimate. " : ""}${e.action === "link" ? "Linking" : "Releasing"} changes tracking only. Procedure fees and ledger entries stay the same.`,
        )
      );
    }
    if (p.payment_plan)
      return `<h3>Current principal · ${money(p.payment_plan.principal_cents)}</h3>${installments(p.payment_plan.schedule)}${notice("This reserves the existing debt for an interest-free plan. It adds no charges and takes no payment.")}`;
    return notice(
      e.action === "close"
        ? "Closing locks schedule changes until reopened. Clinical care and active payment plans continue independently."
        : "Reopening enables changes to this fee schedule and its links.",
    );
  }
  function review(entry, actionName, title, fields, payload, saveLabel) {
    if (!canWrite()) return;
    const c = entry.case,
      base = {
        patient_id: patientId,
        case_id: c.id,
        version: entry.version,
        plan_id: c.plan_id,
        action: actionName,
      };
    let reviewed = null,
      sequence = 0;
    const build = () => {
      const form = new FormData($("#form")),
        d = Object.fromEntries(form);
      return { ...base, reason: d.reason.trim(), payload: payload(d, form) };
    };
    dialog(
      title,
      note(`${current().name} · Case #${c.id} · ${c.provider}`) +
        fields +
        field("reason", "Reason for this change", "textarea", "", "required maxlength=2000") +
        `<div class="wide ob-review"><button type="button" class="secondary" id="ob-review">Review changes</button><div id="ob-preview" aria-live="polite"></div></div>`,
      (d) => {
        if (!reviewed || JSON.stringify(reviewed.request) !== JSON.stringify(build()))
          throw Error("Review changes before saving.");
        return api("ortho-billing/record", {
          ...reviewed.request,
          request_id: reviewed.id,
          token: reviewed.token,
          confirm: Boolean(d.confirm),
        });
      },
      saveLabel,
      true,
    );
    const button = $("#ob-review"),
      out = $("#ob-preview"),
      form = $("#form"),
      submit = form.querySelector("button[type=submit]");
    const showSave = (on) => {
      submit.hidden = !on;
    };
    showSave(false);
    const reset = (e) => {
      if (e.target.name === "confirm") return;
      sequence++;
      reviewed = null;
      out.replaceChildren();
      showSave(false);
      $("#form-error").textContent = "";
    };
    const cleanup = () => {
      form.removeEventListener("input", reset);
      showSave(true);
    };
    form.addEventListener("input", reset);
    $("#dialog").addEventListener("close", cleanup, { once: true });
    button.addEventListener("click", async () => {
      if (reviewed) {
        out.replaceChildren();
        reviewed = null;
        showSave(false);
      }
      if (!form.reportValidity()) return;
      const i = ++sequence;
      button.disabled = true;
      $("#form-error").textContent = "";
      try {
        const request = build();
        const p = await api("ortho-billing/preview", request);
        if (
          !button.isConnected ||
          !$("#dialog").open ||
          i !== sequence ||
          patientId !== base.patient_id
        )
          return;
        reviewed = { request, token: p.token, id: requestId() };
        out.innerHTML =
          previewHtml(p) + confirm("I reviewed the amounts, patient and resulting changes.");
        showSave(true);
        button.scrollIntoView({ block: "start" });
      } catch (err) {
        if (button.isConnected && i === sequence) $("#form-error").textContent = err.message;
      } finally {
        button.disabled = false;
      }
    });
  }
  action("ob-terms", () => {
    const entry = currentBill(),
      c = entry.case,
      t = entry.schedule?.terms || {},
      start = t.start || c.start_date || c.opened_on;
    review(
      entry,
      "schedule",
      entry.schedule ? "Revise fee schedule" : "Orthodontic fee schedule",
      field(
        "start",
        c.is_transfer ? "Transfer date" : "Placement date",
        "date",
        start,
        "required",
      ) +
        field("end", "Expected removal", "date", t.end || c.expected_end || "", "required") +
        optionAmount("total", "Total case fee ($)", t.total_cents ?? null) +
        field(
          "visits",
          "Interim visits",
          "number",
          t.visits ?? Math.min(c.target_visits, 240),
          "min=0 max=240 required step=1",
        ) +
        optionAmount(
          "placement",
          "Placement ($)",
          t.placement_cents || 0,
          c.is_transfer ? "readonly" : "",
        ) +
        optionAmount("removal", "Removal ($)", t.removal_cents || 0) +
        `<div class="wide ob-calc" id="ob-production"></div>` +
        optionAmount("primary", "Primary insurance estimate ($)", t.primary_cents || 0) +
        optionAmount("secondary", "Secondary insurance estimate ($)", t.secondary_cents || 0) +
        `<div class="wide ob-calc" id="ob-share"></div>` +
        optionAmount("down", "Expected down payment ($)", t.down_cents || 0) +
        field(
          "payments",
          "Estimated installments",
          "number",
          t.payments ?? 6,
          "required min=0 max=120 step=1",
        ) +
        field("first_due", "First payment target", "date", t.first_due || start, "required") +
        select("frequency", "Payment frequency", freq, t.frequency || "monthly") +
        note(
          "The balance after placement and removal is divided across the visits. Payment targets are estimates only. Use zero installments if the patient has no remaining share.",
        ),
      (d) => ({
        start: d.start,
        end: d.end,
        total_cents: cents(d.total),
        visits: Number(d.visits),
        placement_cents: cents(d.placement),
        removal_cents: cents(d.removal),
        primary_cents: cents(d.primary),
        secondary_cents: cents(d.secondary),
        down_cents: cents(d.down),
        payments: Number(d.payments),
        first_due: d.first_due,
        frequency: d.frequency,
      }),
      "Save schedule",
    );
    const totals = () => {
      try {
        const data = Object.fromEntries(new FormData($("#form"))),
          total = cents(data.total || "0");
        const remaining = total - cents(data.placement || "0") - cents(data.removal || "0");
        const visits = Number(data.visits),
          share = total - cents(data.primary || "0") - cents(data.secondary || "0");
        $("#ob-production").textContent =
          `Visit pool · ${money(remaining)}${visits ? ` · ${money(Math.floor(remaining / visits))} each${remaining % visits ? " plus remainder cents" : ""}` : ""}`;
        $("#ob-share").textContent = `Estimated patient share · ${money(share)}`;
      } catch {
        $("#ob-share").textContent = "Check the amounts.";
        $("#ob-production").textContent = "";
      }
    };
    $("#fields")
      .querySelectorAll("input")
      .forEach((x) => x.addEventListener("input", totals));
    totals();
  });
  action("ob-link", (key, kind) => {
    const entry = currentBill(),
      stage = entry.production.lines.find((x) => x.key === key);
    if (!stage) throw Error("Refresh to review the current stage.");
    const releasing = kind === "release";
    if (!releasing && !data.available.length)
      throw Error("No unlinked procedures. Record planned care in the patient’s chart first.");
    review(
      entry,
      kind,
      `${labels[kind]} · ${stage.title}`,
      note(
        `Target ${date(stage.target)} · ${money(stage.amount_cents)}. This step leaves the service and ledger unchanged.`,
      ) +
        (releasing
          ? note(serviceTitle(stage.service))
          : `<div class="wide">${select("service", "Procedure", [["", "Select a procedure"], ...data.available.map((p) => [p.id, serviceTitle(p)])], entry.case.procedure_id || "", "required")}</div>`),
      (d) => ({ key, procedure_id: releasing ? stage.service.id : Number(d.service) }),
      labels[kind],
    );
  });
  action("ob-status", (kind) =>
    review(currentBill(), kind, labels[kind], "", () => ({}), labels[kind]),
  );
  action("ob-finance", () => {
    const e = currentBill(),
      eligible = e.production.lines.filter(
        (x) => x.service?.charge?.outstanding_cents > 0 && !x.service.charge.payment_plan_id,
      );
    review(
      e,
      "payment_plan",
      "Schedule posted debt",
      note(
        "Select the existing unpaid charges to include. Estimated coverage does not reduce posted debt. Apply any payments first.",
      ) +
        `<div class="wide ob-eligible">${eligible.map((x) => `<label class="work-check"><input type="checkbox" name="charges" value="${x.service.charge.id}" checked>${esc(x.title)} · #${x.service.charge.id} · ${esc(x.service.code)} · ${money(x.service.charge.outstanding_cents)}</label>`).join("")}</div>` +
        field("first", "First due date", "date", localDate(), `required min="${localDate()}"`) +
        select("frequency", "Frequency", freq, "monthly") +
        field("count", "Number of installments", "number", 6, "required min=1 max=120 step=1") +
        optionAmount("down", "Planned down payment ($)"),
      (d, form) => ({
        frequency: d.frequency,
        first_due_date: d.first,
        installment_count: Number(d.count),
        down_payment_cents: cents(d.down),
        charge_ids: form.getAll("charges").map(Number),
      }),
      "Create plan",
    );
  });
})();

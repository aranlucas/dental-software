"use strict";
(() => {
  const {
    action,
    actions,
    dialog,
    confirm,
    button: b,
    notice,
    requestId,
    paper,
    role,
    check,
    summary,
    note,
  } = workspace;
  const write = () => role("admin", "billing");
  let editor = null;
  const joint = window.enamelJointProjections;
  const serviceText = (l) =>
    [l.code, l.tooth ? `Tooth ${l.tooth}` : "", l.surfaces, l.description]
      .filter(Boolean)
      .join(" · ");
  const textDate = (r) =>
    `Services on ${r.service_date} · Pending claims ${r.include_pending ? "included" : "excluded"}`;
  function active() {
    const d = editor;
    if (!d || d.currentReview() !== d.s || !$("#by-projections"))
      throw Error("Review the selected benefit balance before estimating services.");
    return d;
  }
  const candidates = () =>
    related(role("billing") ? "billable_services" : "procedures").filter((x) =>
      ["planned", "proposed", "accepted"].includes(x.status),
    );
  const saved = () => related("office_projections");
  const byId = (id) => {
    const d = active(),
      item = saved().find((x) => x.id === +id && x.enrollment_id === d.s.enrollment_id);
    if (!item) throw Error("Review the saved projection for this enrollment.");
    return item;
  };
  const isCurrent = (id) =>
    role("billing")
      ? state.current_projection_ids?.includes(id)
      : related("case_estimates").some((x) => x.id === id && x.source === "office");
  function rows(r, combined = false) {
    const labels = [
      "Service",
      "Fee",
      "Allowed",
      "Rate",
      "Deductible",
      "Insurance",
      combined ? "Prior payers" : "Patient",
    ];
    return `<div class="prj-scroll"><table class="by-table prj-table"><thead><tr>${labels.map((x) => `<th scope="col">${x}</th>`).join("")}</tr></thead><tbody>${r.lines
      .map(
        (
          l,
          i,
        ) => `<tr><td><b>${i + 1}. ${esc(l.code)}</b> ${esc(l.description)}<small>${esc([l.tooth ? "Tooth " + l.tooth : "", l.surfaces, l.exclusion.excluded ? "Excluded" : l.coinsurance.rule?.label || "Plan rate"].filter(Boolean).join(" · "))}</small>${window.enamelBenefitLimits.explanation(l)}${window.enamelCategories.explanation(l)}</td>
 <td data-key="${labels[1]}">${money(l.fee_cents)}${l.contract ? window.enamelContracts.line(l) : ""}</td><td data-key="${labels[2]}">${money(l.allowed_fee.allowed_cents)}${window.enamelSubstitutions.reason(l.allowed_fee)}${l.coordination?.adjusted_allowed_cents != null ? `<small>Adjusted allowance ${money(l.coordination.adjusted_allowed_cents)}</small>` : ""}</td>
 <td data-key="${labels[3]}">${l.exclusion.excluded || l.limits?.blocked || l.limits?.review_needed ? "0%" : benefitPaymentLabel(l.coinsurance.rule || l.coinsurance)}</td>
 <td data-key="${labels[4]}">${money(l.deductible_cents)}</td><td data-key="${labels[5]}">${money(l.insurance_cents)}</td><td data-key="${labels[6]}">${combined ? (l.coordination ? money(l.coordination.prior_payment_cents) : "—") : money(l.patient_cents)}</td></tr>`,
      )
      .join(
        "",
      )}<tr class="by-sum"><td>Total</td><td data-key="${labels[1]}">${money(r.totals.fee_cents)}</td><td colspan="2"></td><td data-key="${labels[4]}">${money(r.totals.deductible_cents)}</td><td data-key="${labels[5]}">${money(r.totals.insurance_cents)}</td><td data-key="${labels[6]}">${combined ? money(r.lines.reduce((n, l) => n + (l.coordination?.prior_payment_cents || 0), 0)) : money(r.totals.patient_cents)}</td></tr>
</tbody></table></div>`;
  }
  function statement(r) {
    if (r.plans) return joint.statement(r, rows, serviceText);
    return (
      rows(r) +
      `<div class="prj-notes">${summary([
        ["Available after care", money(r.remaining_cents), `${money(r.available_cents)} before`],
        ["Unmet deductible", money(r.remaining_deductible_cents), `${money(r.unmet_cents)} before`],
        [
          "Estimated insurance",
          money(r.totals.insurance_cents),
          r.include_pending ? "With pending claims" : "Pending claims excluded",
        ],
        [
          "Estimated patient share",
          money(r.totals.patient_cents),
          r.totals.reduction_cents != null
            ? money(r.totals.reduction_cents) + " estimated reduction"
            : "Before any write-offs",
        ],
      ])}
<p class="muted">This calculation applies the selected plan to the listed services on one date. Check eligibility, limits and other coverage separately. No benefits are reserved and no charges are posted.</p></div>`
    );
  }
  function history(item) {
    const x = related("projection_withdrawals").find((w) => w.projection_id === item.id);
    const r = item.report;
    const status = x
      ? "Withdrawn"
      : item.expires < localDate()
        ? "Expired"
        : isCurrent(item.id)
          ? "Current"
          : "Needs review";
    return `<details class="work-details prj-saved"><summary>${esc(status)} · ${item.issued_on} · ${r.lines.length} service${r.lines.length === 1 ? "" : "s"} · Patient ${money(r.totals.patient_cents)} · #${item.id}</summary>
 <div class="body">${esc(textDate(r))} · Review by ${item.expires} · ${esc(item.recorded_by.name)}</div>${statement(r)}
 ${
   x
     ? `<div class="work-note">Withdrawn by ${esc(x.recorded_by.name)} on ${esc(new Date(x.created_at).toLocaleDateString())} · ${esc(x.reason)}</div>`
     : actions(
         status === "Current" ? b("Print projection", "prj-copy:" + item.id) : "",
         write() ? b("Withdraw projection", "prj-withdraw:" + item.id) : "",
       )
 }</details>`;
  }
  function mount(s, currentReview) {
    editor = { s, currentReview, order: [], pending: true };
    const items = saved()
      .filter((x) => x.enrollment_id === s.enrollment_id)
      .reverse();
    const past = items.length
      ? panel("Saved office projections", `<div class="body">${items.map(history).join("")}</div>`)
      : "";
    return '<div id="by-projections"></div>' + past;
  }
  function picks(d, focus) {
    const records = candidates();
    const selected = d.order.map((id) => records.find((l) => l.id === id));
    const open = records.filter((l) => !d.order.includes(l.id));
    const list = [...selected, ...open];
    const wrap = $("#prj-items");
    wrap.innerHTML = list
      .map((l, i) => {
        const isSelected = i < d.order.length;
        const order = isSelected ? `${i + 1}. ` : "";
        return `<div class="prj-row${isSelected ? " chosen" : ""}">${check("service", order + serviceText(l), `data-line="${l.id}"${isSelected ? " checked" : ""}`)}
 <small>${esc(l.status)}</small><strong>${money(l.fee_cents)}</strong>
 ${isSelected ? actions(b("↑", "prj-up:" + l.id, "secondary", `aria-label="Move ${esc(l.code)} earlier" ${i === 0 ? "disabled" : ""}`), b("↓", "prj-down:" + l.id, "secondary", `aria-label="Move ${esc(l.code)} later" ${i === d.order.length - 1 ? "disabled" : ""}`)) : ""}</div>`;
      })
      .join("");
    if (focus) wrap.querySelector(`[data-line="${focus}"]`)?.focus({ preventScroll: true });
    invalidate(d);
  }
  function invalidate(d) {
    d.preview = null;
    d.generation = (d.generation || 0) + 1;
    if ($("#prj-review")) $("#prj-review").innerHTML = "";
    const calc = $("#prj-count");
    if (calc)
      calc.textContent = `${d.order.length} selected · ${money(
        candidates()
          .filter((l) => d.order.includes(l.id))
          .reduce((n, l) => n + l.fee_cents, 0),
      )}`;
  }
  function render(d) {
    const target = $("#by-projections");
    invalidate(d);
    d.order = [];
    d.joint = null;
    d.loading = null;
    d.pending = true;
    const body = candidates().length
      ? `<div class="body"><p class="muted">Select open services in the order to apply the deductible and annual maximum. Match the order of any treatment phases.</p>
 ${joint.offer(d.s)}<div id="prj-items"></div>
 <div class="prj-footer">${check("pending", "Reserve pending claim estimates", "checked")}<strong id="prj-count" aria-live="polite"></strong>${b("Calculate estimate", "prj-preview", "")}</div></div><div id="prj-review" aria-live="polite" tabindex="-1"></div>`
      : `<div class="body">${notice("Add planned care or review a proposed or accepted service to estimate benefits.")}</div>`;
    target.innerHTML = panel(
      `Office projection · ${esc(d.s.plan_name)} · ${d.s.service_date}`,
      body,
      b("Close", "prj-close"),
    );
    if ($("#prj-items")) picks(d);
    target.scrollIntoView({ block: "nearest" });
  }
  action("prj-start", () => render(active()));
  action("prj-close", () => {
    const d = active();
    invalidate(d);
    $("#by-projections").innerHTML = "";
  });

  action("prj-joint", async () => {
    const d = active(),
      target = $("#prj-joint");
    if (!target || d.loading) return;
    const { patient_id, enrollment_id, digest, service_date } = d.s;
    const request = { patient_id, enrollment_id, digest, service_date };
    invalidate(d);
    d.loading = request;
    try {
      const result = await api("benefits/coordination", request);
      if (d !== editor || !target.isConnected || d.loading !== request || active() !== d) return;
      invalidate(d);
      d.joint = result;
      target.innerHTML = joint.choices(d.joint, d.pending);
      target.querySelector("[data-co-rule]")?.focus();
    } finally {
      if (d.loading === request) d.loading = null;
    }
  });
  action("prj-one", () => {
    const d = active();
    invalidate(d);
    d.joint = null;
    $("#prj-joint").innerHTML = joint.start(d.s);
  });
  document.addEventListener("change", (event) => {
    const input = event.target;
    if (!input.closest("#by-projections")) return;
    const d = active();
    if (input.dataset.line) {
      const id = +input.dataset.line;
      d.order = d.order.filter((x) => x !== id);
      if (input.checked) d.order.push(id);
      picks(d, id);
    } else if (input.name === "pending") {
      d.pending = input.checked;
      if (d.joint) joint.refresh(d.joint, d.pending);
      invalidate(d);
    } else if (input.closest("#prj-joint")) {
      invalidate(d);
    }
  });
  function move(id, delta) {
    const d = active(),
      i = d.order.indexOf(+id),
      target = i + delta;
    if (i < 0 || target < 0 || target >= d.order.length) return;
    [d.order[i], d.order[target]] = [d.order[target], d.order[i]];
    picks(d, +id);
  }
  action("prj-up", (id) => move(id, -1));
  action("prj-down", (id) => move(id, 1));
  action("prj-preview", async () => {
    const d = active();
    if (!d.order.length) throw Error("Select at least one service.");
    invalidate(d);
    const { patient_id, enrollment_id, service_date, digest } = d.s,
      rev = d.generation;
    const query = {
      patient_id,
      enrollment_id,
      service_date,
      digest,
      procedure_ids: d.order.slice(),
      include_pending: d.pending,
    };
    if (d.loading) throw Error("Wait for all plans before calculating.");
    if (d.joint) query.coordination = joint.query(d);
    const r = await api("benefits/estimate", query);
    const area = $("#prj-review");
    if (d !== editor || d.generation !== rev || !area || active() !== d) return;
    d.preview = { query, r };
    area.innerHTML =
      statement(r) +
      (r.review_needed
        ? notice(
            "Resolve service, substitution, contract or benefit warnings before saving. For unpriced claims, exclude pending claims and recalculate.",
          )
        : service_date < localDate()
          ? notice("Past service dates are available for comparison only.")
          : write()
            ? `<div class="prj-actions">${actions(b("Save projection", "prj-release", ""))}</div>`
            : "");
    area.focus({ preventScroll: true });
    area.scrollIntoView({ block: "nearest" });
  });
  action("prj-release", () => {
    const d = active(),
      view = d.preview,
      req = requestId();
    if (!view) throw Error("Refresh this calculation first.");
    const { query, r } = view;
    dialog(
      "Save office projection",
      note(`${r.patient_name} · ${r.plan_name} · ${textDate(r)}`) +
        note(
          r.plans
            ? `Combined insurance ${money(r.totals.insurance_cents)} · Reduction ${money(r.totals.reduction_cents)} · Patient ${money(r.totals.patient_cents)}. Each plan has a separate deductible. Review all coordination methods and active dental plans.`
            : `Insurance ${money(r.totals.insurance_cents)} · Patient ${money(r.totals.patient_cents)} including ${money(r.totals.deductible_cents)} deductible. This projection can be attached to the same set of services in a treatment case.`,
        ) +
        field(
          "expires",
          "Review by",
          "date",
          r.service_date,
          `min="${localDate()}" max="${r.service_date}" required`,
        ) +
        confirm(
          "I reviewed the amounts and limits for these services. The payer has not guaranteed payment.",
        ),
      (data) => {
        if (d !== active() || d.preview !== view)
          throw Error("Review the current balance and calculation first.");
        return api("benefits/release", {
          query,
          digest: r.digest,
          expires: data.expires,
          confirm: true,
          request_id: req,
        });
      },
      "Save projection",
    );
  });
  action("prj-withdraw", (id) => {
    const item = byId(id),
      req = requestId();
    dialog(
      "Withdraw office projection",
      note(
        `${item.report.patient_name} · #${id} · ${textDate(item.report)}. Pending cases that use this amount will need review. Signed decisions retain their original terms.`,
      ) +
        field("reason", "Reason", "textarea", "", "required maxlength=500") +
        confirm("Remove this projection from available estimates."),
      (data) =>
        api("benefits/withdraw", {
          patient_id: item.patient_id,
          projection_id: item.id,
          confirm: true,
          request_id: req,
          reason: data.reason,
        }),
      "Withdraw projection",
    );
  });
  action("prj-copy", async (id) => {
    const d = active(),
      item = byId(id);
    const copy = await api("benefits/copy", {
      projection_id: item.id,
      patient_id: item.patient_id,
      digest: item.report.digest,
    });
    if (d !== editor || !$("#by-projections") || d !== active()) return;

    const deductibleLabel = copy.plans ? "Primary deductible" : "Deductible";
    const cells = (l) =>
      `<td data-key="Fee">${money(l.fee_cents)}</td>${copy.reduction_cents ? `<td data-key="Est. reduction">${money(l.reduction_cents)}</td>` : ""}<td data-key="${deductibleLabel}">${money(l.deductible_cents)}</td><td data-key="Est. insurance">${money(l.benefit_cents)}</td><td data-key="Your share">${money(l.patient_cents)}</td>`;
    paper(
      "Office projection",
      `<article class="by-print"><small>FICTIONAL PATIENT · ESTIMATED COST OF CARE</small>
 <h2>${esc(copy.patient_name)}</h2>
 <p>Office projection · ${esc(copy.carrier)} · ${esc(copy.plan_name)}</p>
 <p><span class="bc-on">Prepared ${esc(copy.received_on)}</span> · <span class="bc-on">Review by ${esc(copy.expires)}</span><br>${esc(textDate(copy))}</p>
 <table class="by-table prj-table"><thead><tr><th>Service</th><th>Fee</th>${copy.reduction_cents ? "<th>Est. reduction</th>" : ""}<th>${deductibleLabel}</th><th>Est. insurance</th><th>Your share</th></tr></thead>
 <tbody>${copy.lines.map((l) => `<tr><td>${esc(serviceText(l))}</td>${cells(l)}</tr>`).join("")}
 <tr class="by-sum"><td>Total</td>${cells(copy)}</tr></tbody></table>
 <h3>Estimated patient share ${money(copy.patient_cents)}</h3>
 ${copy.plans ? joint.copy(copy) : `<p>Your share includes the estimated deductible. ${copy.reduction_cents ? "The practice has estimated a contract reduction of " + money(copy.reduction_cents) + " under one plan. The final reduction may change." : "This practice calculation covers a single plan before any write-offs."}</p>`}<p>Actual benefits can change with the order and dates of treatment, limitations and other claims. Confirm coverage with the payer. This is not a bill.</p></article>`,
      "",
      async () => {
        if (d !== editor || !$("#by-projections") || d !== active())
          throw Error("Reopen the current patient and estimate before printing.");
        await api("benefits/copy", {
          projection_id: item.id,
          patient_id: item.patient_id,
          digest: item.report.digest,
        });
      },
    );
  });
  window.addEventListener("enamel-logout", () => {
    editor = null;
  });
  window.enamelProjections = { mount };
})();

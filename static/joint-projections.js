"use strict";
window.enamelJointProjections = (() => {
  const { button: b, actions, summary, notice, select, byId: get } = workspace;
  const adjust = [
    ["primary", "Use the primary contract"],
    ["lowest", "Use the lowest applicable contract fee"],
    ["none", "Before estimated reductions"],
  ];
  const methods = window.enamelCoordination;
  function offer(s) {
    const relevant = related("enrollments").filter(
      (e) =>
        e.effective_date <= s.service_date &&
        (!e.end_date || e.end_date >= s.service_date) &&
        !get("insurance_plans", e.plan_id)?.is_medical,
    );
    if (relevant.length < 2 || !relevant.some((x) => x.id === s.enrollment_id)) return "";
    return `<div id="prj-joint" class="prj-joint">${start(s)}</div>`;
  }
  function start(s) {
    return `<div class="prj-joint-head"><div><b>Using ${esc(s.carrier)} · ${esc(s.plan_name)}</b><small>Other dental coverage applies on this date.</small></div>${b("Coordinate dental plans", "prj-joint")}</div>`;
  }
  function available(joint, pending) {
    return joint.coverages.map((p) => {
      const left = pending ? p.available_cents : p.remaining_cents;
      const unmet = pending ? p.projected_unmet_cents : p.unmet_cents;
      return `<span>${money(left)} available · ${money(unmet)} unmet</span>`;
    });
  }
  function refresh(joint, pending) {
    const amounts = available(joint, pending);
    document
      .querySelectorAll("#prj-joint [data-prj-available]")
      .forEach((el, i) => (el.innerHTML = amounts[i]));
  }
  function choices(joint, pending) {
    const amounts = available(joint, pending);
    return `<div class="prj-joint-head"><div><b>${joint.coverages.length} active dental plans</b><small>In priority order for this date. Review medical coverage separately.</small></div>${b("Use one plan", "prj-one")}</div>
        ${joint.coverages
          .map(
            (p, i) => `<div class="prj-payer">
          <div><b>${i + 1}. ${esc(p.carrier)} · ${esc(p.plan_name)}</b><small>Year ${esc(p.from)} – ${esc(p.through)}</small>
          <span data-prj-available>${amounts[i]}</span></div>
          ${i ? methods.select("prj_rule_" + i, "", "Plan " + (i + 1) + " coordination", false) : "<strong>Primary coverage</strong>"}
          </div>`,
          )
          .join("")}
          <div class="prj-payer"><div><b>One reduction per service</b><small>Any reduction is limited to the balance after all estimated payments.</small></div>${select("prj_contract", "Contract calculation", [["", "Choose a basis"], ...adjust], "", "required")}</div>`;
  }
  function query(d) {
    const contract = $("#prj-joint [name=prj_contract]")?.value;
    if (!contract) throw Error("Select a contract calculation for this projection.");
    const coverages = d.joint.coverages.map(({ enrollment_id, digest }, i) => {
      const rule = i ? $("#prj-joint [name=prj_rule_" + i + "]")?.value : "primary";
      if (!rule) throw Error(`Choose a coordination method for plan ${i + 1}.`);
      return { enrollment_id, digest, rule };
    });
    return { contract, coverages };
  }
  function statement(r, rows, describe) {
    const plans = r.plans;
    const body = r.lines
      .map((l, i) => {
        const reduction = money(l.contract.reduction_cents);
        const payments = plans
          .map((p, j) => `<td data-key="Plan ${j + 1}">${money(p.lines[i].insurance_cents)}</td>`)
          .join("");
        const method = l.contract.position
          ? `<small>Plan ${l.contract.position}${l.contract.before_cap_cents > l.contract.reduction_cents ? " · capped" : ""}</small>`
          : "";
        return `<tr><td>${esc(describe(l))}</td><td data-key="Fee">${money(l.fee_cents)}</td>${payments}
           <td data-key="Est. reduction">${reduction}${method}</td>
           <td data-key="Patient"><b>${money(l.patient_cents)}</b></td></tr>`;
      })
      .join("");
    const total = r.totals;
    return `<section class="prj-combined">
       <div class="prj-joint-head"><h3>Combined estimate</h3><span>${esc(adjust.find(([value]) => value === r.contract_basis)?.[1])}</span></div>
       ${summary([
         ["Service fees", money(total.fee_cents), r.lines.length + " selected"],
         ["Est. insurance", money(total.insurance_cents), plans.length + " dental plans"],
         ["Est. reduction", money(total.reduction_cents), "Applied once per service"],
         ["Patient share", money(total.patient_cents), "Estimated balance"],
       ])}
       <div class="prj-scroll"><table class="by-table prj-table"><thead><tr><th>Service</th><th>Fee</th>${plans.map((p, i) => `<th>Plan ${i + 1}</th>`).join("")}<th>Est. reduction</th><th>Patient</th></tr></thead>
       <tbody>${body}<tr class="by-sum"><td>Total</td><td data-key="Fee">${money(total.fee_cents)}</td>${plans.map((p, i) => `<td data-key="Plan ${i + 1}">${money(p.totals.insurance_cents)}</td>`).join("")}<td data-key="Est. reduction">${money(total.reduction_cents)}</td><td data-key="Patient">${money(total.patient_cents)}</td></tr></tbody></table></div>
       ${plans
         .map(
           (p, i) => `<details class="prj-split work-details"${p.review_needed ? " open" : ""}>
         <summary>Plan ${i + 1} · ${esc(p.carrier)} · ${esc(p.plan_name)} · ${i ? esc(methods.name(p.rule)) : "Primary"} · ${money(p.totals.insurance_cents)}${p.review_needed ? " · Review required" : ""}</summary>
         <div class="body"><p>${i ? esc(methods.detail(p.rule)) : "Primary coverage. Benefits apply in the selected service order."}</p>
          ${p.review_needed ? notice("Check this plan’s balances, unpriced services and benefit terms.") : ""}
          <p>Available ${money(p.available_cents)} → ${money(p.remaining_cents)} · Deductible unmet ${money(p.unmet_cents)} → ${money(p.remaining_deductible_cents)}</p>
          ${rows(p, true)}
         </div>
       </details>`,
         )
         .join("")}
       <p class="muted">Each plan tracks its deductible separately. The combined balance accounts for all estimated payments and a single reduction. No benefits have been reserved.</p></section>`;
  }
  function copy(q) {
    return `<div class="prj-public">
       ${q.plans.map((p, i) => `<p><b>${i + 1}. ${esc(p.carrier)} · ${esc(p.name)}</b><br>Estimated payment ${money(p.benefit_cents)} · Applied deductible ${money(p.deductible_cents)}</p>`).join("")}
       <p>Each plan applies its own deductible. The first plan’s deductible is shown in the service table. These amounts are already reflected in the estimated payments. Do not add them to your share.${q.reduction_cents ? " Estimates include one reduction per service when applicable." : ""}</p>
       </div>`;
  }
  return { offer, start, choices, refresh, query, statement, copy };
})();

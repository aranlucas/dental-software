"use strict";
// The plan estimate is always calculated server-side. Use the same
// terminology for manual comparisons and office projections.
window.enamelCoordination = (() => {
  const methods = {
    basic: ["Basic", "Limit the normal benefit to the allowed fee left after earlier payments."],
    traditional: [
      "Traditional",
      "Limit the normal benefit to the billed fee left after earlier payments. Review any excess from supplied write-offs.",
    ],
    standard: [
      "Standard",
      "Limit the normal benefit to the bill left after earlier payments and write-offs.",
    ],
    maintenance: [
      "Maintenance of benefits",
      "Subtract earlier payments from the allowed fee before the deductible, fixed share or percentage. Apply limits last.",
    ],
    carve_out: [
      "Carve-out / non-duplication",
      "Subtract earlier payments from the normal benefit, then apply annual limits.",
    ],
    secondary_medicaid: [
      "Secondary Medicaid",
      "At position two, cap the benefit at the remaining allowance. Later plans use Standard. Enter any required adjustment separately.",
    ],
  };
  const name = (rule) => methods[rule]?.[0] || "Unspecified";
  const detail = (key) =>
    methods[key]?.[1] ||
    "Use the method in the secondary plan’s terms. Check effective dates before relying on a result.";
  function select(field, current = "", label = "Coordination rule", includePublic = true) {
    const choices = Object.entries(methods).filter(
      ([key]) => includePublic || key !== "secondary_medicaid",
    );
    return `<div class="co-rule">
      <label>${esc(label)}<select required name="${esc(field)}" aria-describedby="${esc(field)}-help" data-co-rule>
      <option value="">Choose rule</option>${choices.map(([k, [title]]) => `<option value="${k}"${current === k ? " selected" : ""}>${esc(title)}</option>`).join("")}</select></label>
      <small class="muted" id="${esc(field)}-help" aria-live="polite">${esc(detail(current))}</small></div>`;
  }
  function refresh(select) {
    const h = select.closest(".co-rule")?.querySelector("small");
    if (h) h.textContent = detail(select.value);
  }
  document.addEventListener("change", (event) => {
    if (event.target.matches?.("[data-co-rule]")) refresh(event.target);
  });
  function moneyBefore(info) {
    if (info.base_estimate_cents === null) return "Unavailable";
    const adjusted = info.adjusted_allowed_cents;
    const basis = adjusted == null ? "" : `<small>Adjusted allowance ${money(adjusted)}</small>`;
    return `${money(info.base_estimate_cents)}${basis}`;
  }

  const totals = (r) =>
    workspace.summary([
      ["Total fees", money(r.totals.fee_cents), `${r.lines.length} selected`],
      [
        "Insurance",
        money(r.lines.reduce((n, l) => n + l.payment_cents, 0)),
        `${r.coverage_results.length} plans`,
      ],
      ["Write-offs", money(r.lines.reduce((n, l) => n + l.writeoff_cents, 0)), "Supplied by staff"],
      [
        "Remaining",
        money(r.totals.remaining_cents),
        r.totals.excess_cents ? `${money(r.totals.excess_cents)} excess` : "Estimated balance",
      ],
    ]);
  function sheet(r) {
    const first = r.coverage_results[0];
    const tr = (labels, rows) =>
      `<table class="co-sheet-table"><thead><tr>${labels.map((label) => `<th scope="col">${esc(label)}</th>`).join("")}</tr></thead><tbody>${rows.map((cells) => `<tr>${cells.map((cell, i) => `<td data-key="${esc(labels[i])}">${cell}</td>`).join("")}</tr>`).join("")}</tbody></table>`;
    const lines = r.lines.map((l, i) => [
      `${esc(first.lines[i].code)} · ${esc(first.lines[i].description)}`,
      money(l.fee_cents),
      money(l.payment_cents),
      money(l.writeoff_cents),
      money(l.remaining_cents),
    ]);
    return `<article class="co-sheet">
         <small>FICTIONAL PATIENT · STAFF PLANNING WORKSHEET</small>
         <h2>${esc(r.patient_name)} · ${esc(r.service_date)}</h2>
         <p>Estimated remaining balance <b>${money(r.totals.remaining_cents)}</b> on ${money(r.totals.fee_cents)} in services. Benefits and supplied amounts are unverified.</p>
         ${r.totals.excess_cents ? `<p><b>Review ${money(r.totals.excess_cents)} in excess payments or adjustments.</b></p>` : ""}
         ${tr(["Service", "Fee", "Insurance", "Write-offs", "Remaining"], lines)}
         ${r.coverage_results
           .map(
             (
               p,
               i,
             ) => `<h3>${i + 1}. ${esc(p.plan_snapshot.carrier)} · ${esc(p.plan_snapshot.plan_name)}</h3>
          <p>${i ? `${esc(name(p.coordination_inputs.rule))} · ${esc(detail(p.coordination_inputs.rule))}` : "Primary coverage"}</p>
          ${tr(
            ["Code", "Allowed", "Prior payments", "Deductible", "Payment", "Amount source"],
            p.lines.map((l) => [
              esc(l.code),
              money(l.allowed_fee.allowed_cents),
              money(l.coordination.prior_payment_cents),
              money(l.deductible_cents),
              money(l.insurance_cents),
              esc(coordinationSource(l.carried_forward.provenance.source)),
            ]),
          )}`,
           )
           .join("")}
         <p>${esc(r.notice)}</p></article>`;
  }
  workspace.action("co-print", async () => {
    const view = coordinationView,
      reviewed = view?.result;
    if (!coordinationValid(view) || !reviewed) return;
    const valid = () => coordinationValid(view) && reviewed === view.result;
    async function recheck() {
      if (!valid()) throw Error("Reopen this calculation first.");
      const fresh = await api("insurance/coordinated-estimate", view.request);
      if (!valid() || JSON.stringify(fresh) !== JSON.stringify(reviewed))
        throw Error(
          "The patient, services or terms changed. Calculate the estimate again before printing.",
        );
    }
    await recheck();
    if (valid()) workspace.paper("Coordination worksheet", sheet(reviewed), "", recheck);
  });
  return { select, name, detail, moneyBefore, refresh, totals };
})();

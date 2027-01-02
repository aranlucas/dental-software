"use strict";
(() => {
  const {
    records,
    byId,
    dialog,
    notice,
    section,
    role,
    action,
    actions,
    button: b,
    select,
    go,
    confirm,
    requestId,
    summary,
    remote,
    paper,
    cents,
  } = workspace;
  const visible = () => role("admin", "billing", "read_only"),
    write = () => role("admin", "billing");
  const months = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
  ];
  const plans = () => records("insurance_plans");
  const name = (p) => `${p.carrier} · ${p.plan_name}`;
  const label = (e) =>
    `#${e.priority} · ${name(byId("insurance_plans", e.plan_id))} · Enrollment #${e.id}`;
  const price = (n) => (Number.isInteger(n) ? money(n) : "—");
  const asDollars = (n) => (Number.isInteger(n) ? (n / 100).toFixed(2) : "");
  const rules = (p) =>
    records("benefit_calendars")
      .filter((r) => r.plan_id === p.id)
      .reverse();
  const terms = (p) => rules(p)[0]?.terms || { renewal_month: 1 };
  const history = (p) =>
    rules(p)
      .map(
        (v) =>
          `<div class="work-event"><b>Edition ${v.edition} · ${esc(months[v.terms.renewal_month - 1])}</b> · ${esc(v.recorded_by?.name)} · ${esc(new Date(v.created_at).toLocaleString())}<p>Family maximum ${price(v.terms.family_max_cents)} · Family deductible ${price(v.terms.family_deductible_cents)}</p><small>${esc(v.source)}</small></div>`,
      )
      .join("");
  let selection = null,
    active = null;
  function planList() {
    const rows = plans().map((p) => {
      const latest = terms(p),
        past = history(p);
      return row([
        `<b>${esc(p.carrier)}</b><small>${esc(p.plan_name)} · #${p.id}</small>${past ? `<details class="work-details"><summary>History</summary>${past}</details>` : ""}`,
        `${months[latest.renewal_month - 1]} 1<small>${past ? "Custom terms" : "Calendar year"}</small>`,
        `${money(p.annual_max_cents)}<small>Deductible ${money(p.deductible_cents)}</small>`,
        `${price(latest.family_max_cents)}<small>Deductible ${price(latest.family_deductible_cents)}</small>`,
        records("enrollments").filter((e) => e.plan_id === p.id).length,
        actions(
          write() ? b("Edit terms", `by-edit:${p.id}`) : "",
          b("Plan rules", `bl-show:${p.id}`),
          b("Substitutions", `bl-substitutions:${p.id}`),
          window.enamelContracts.button(p),
        ),
      ]);
    });
    return (
      toolbar(
        "Benefit years",
        "Review annual limits and the start of each shared plan year.",
        b("Patient balances", "by-patient"),
      ) +
      window.enamelSubstitutions.tools() +
      window.enamelContracts.view() +
      window.enamelBenefitLimits.manage() +
      panel(
        "Insurance plans",
        `<div class="body">${notice("Individual amounts come from the insurance plan. A dash means no family limit is configured. Zero is an explicit limit. Shared amounts use matching subscriber details on the same plan.")}</div>` +
          (rows.length
            ? table(
                ["Plan", "Resets", "Individual maximum", "Family maximum", "Enrollments", ""],
                rows,
              )
            : `<div class="body">${notice("Create a plan from the patient account to begin.")}</div>`),
      )
    );
  }
  section("Manage", "Practice setup", "Benefit years", planList, visible);
  function amount(key, title, value, required = false) {
    return field(
      key,
      title,
      "number",
      asDollars(value),
      `min="0" max="1000000" step="0.01" inputmode="decimal" ${required ? "required" : ""}`,
    );
  }
  const reference = () =>
    field("source", "Source or correction reason", "textarea", "", "required maxlength=500");
  const fee = (value) => (value === "" ? null : cents(value));
  action("by-edit", (id) => {
    const p = byId("insurance_plans", id),
      prior = rules(p)[0],
      t = terms(p),
      request = requestId();
    dialog(
      "Edit benefit year",
      `<div class="wide"><b>${esc(name(p))}</b>
      <p>Maximum ${money(p.annual_max_cents)} · Deductible ${money(p.deductible_cents)} per person.</p>
      ${notice("Applies to every enrollment in this plan. Changes require another benefits review. Prior entries remain in history. Outside amounts for different year boundaries must be reviewed again.")}</div>` +
        select(
          "renewal_month",
          "First month of benefit year",
          months.map((x, i) => [i + 1, x]),
          t.renewal_month,
        ) +
        `<p class="muted">The year resets on the first of this month. Leave family amounts empty if no shared limit applies.</p>` +
        amount("family_max_cents", "Family annual maximum ($)", t.family_max_cents) +
        amount("family_deductible_cents", "Family deductible ($)", t.family_deductible_cents) +
        reference() +
        confirm("I reviewed this plan’s renewal date and shared limits."),
      (d) =>
        api("benefits/calendar", {
          plan_id: p.id,
          expected_plan: p,
          previous_id: prior?.id ?? null,
          renewal_month: Number(d.renewal_month),
          family_max_cents: fee(d.family_max_cents),
          family_deductible_cents: fee(d.family_deductible_cents),
          source: d.source,
          confirm: !!d.confirm,
          request_id: request,
        }),
      "Save benefit year",
      true,
    );
  });
  action("by-patient", () => go("Account", "Benefit balances"));
  action("by-plans", () => go("Manage", "Benefit years"));
  function warnings(s) {
    const flags = window.enamelCategories.flags(s);
    if (s.unpriced_claims)
      flags.push(`${s.unpriced_claims} pending claim(s) have no reviewed estimate.`);
    if (s.unknown_deductibles)
      flags.push(`${s.unknown_deductibles} payment(s) lack a current deductible breakdown.`);
    if (s.different_subscriber)
      flags.push(
        "Another enrollment has a different name on the same subscriber number. It is excluded from family totals.",
      );
    if (s.earlier_period_entries)
      flags.push(
        "Outside entries with overlapping dates but different benefit periods or subscriber details were excluded. Review the previous amounts.",
      );
    if (s.review_claims)
      flags.push("Review claims with changed subscriber details or receipt history.");
    return flags.length
      ? `<div class="by-warning"><b>Incomplete figures</b><ul>${flags.map((x) => `<li>${esc(x)}</li>`).join("")}</ul></div>`
      : "";
  }
  function breakdown(s) {
    const items = [
      ["Annual maximum", "annual_max_cents"],
      ["Outside benefits used", "outside_cents"],
      ["Recorded insurance payments", "paid_cents"],
      ["Remaining before pending", "remaining_cents"],
      ["Pending payment estimates", "pending_cents"],
      ["After pending payments", "available_cents"],
      ["Annual deductible", "deductible_cents"],
      ["Outside deductible met", "outside_met_cents"],
      ["Recorded deductible met", "applied_cents"],
      ["Unmet deductible", "unmet_cents"],
      ["Estimated deductible on pending claims", "pending_met_cents"],
      ["Unmet after pending", "projected_unmet_cents"],
    ];
    const columns = [s.individual, ...(s.family ? [s.family] : [])];
    return `<table class="by-table"><thead><tr><th>Benefit</th><th>Individual</th>${s.family ? `<th>Family · ${s.member_count}</th>` : ""}</tr></thead><tbody>${items.map(([title, k], i) => `<tr class="${[3, 5, 9, 11].includes(i) ? "by-sum" : ""}"><td>${title}</td>${columns.map((x) => `<td>${price(x[k])}</td>`).join("")}</tr>`).join("")}</tbody></table>`;
  }

  function claimCard(x, s) {
    const old = related("benefit_reserves")
      .filter((r) => r.claim_id === x.id)
      .reverse();
    const edit =
      x.pending && write() && x.enrollment_id === s.enrollment_id
        ? b(x.reserve_id ? "Revise estimate" : "Reserve estimate", `by-entry:${x.id}`)
        : x.pending
          ? "Review on source enrollment"
          : x.outcome_id
            ? `Outcome #${x.outcome_id}`
            : "Check breakdown";
    return `<div class="by-claim"><div><strong>#${x.id} · ${esc(x.service_date)}</strong>${badge(x.status)}${x.changed_subscriber || x.check_receipt ? `<small>Review required</small>` : ""}${edit}</div>
         <dl><div><dt>Claim fee</dt><dd>${price(x.total_cents)}</dd></div><div><dt>${x.pending ? "Est. payment" : "Payment"}</dt><dd>${price(x.used_cents)}</dd></div><div><dt>Deductible</dt><dd>${price(x.deductible_cents)}</dd></div></dl>
         ${window.enamelCategories.claim(x, s)}
         ${old.length ? `<details class="work-details"><summary>Reserve history (${old.length})</summary>${old.map((r) => `<div class="work-event"><b>${money(r.used_cents)} payment · ${money(r.deductible_cents)} deductible</b><p>${esc(r.source)}</p><small>${esc(r.recorded_by?.name)} · ${esc(new Date(r.created_at).toLocaleString())}</small></div>`).join("")}</details>` : ""}</div>`;
  }
  function detail(s) {
    const claims = s.claims.map((x) => claimCard(x, s));
    const events = s.history
      .map(
        (
          x,
        ) => `<div class="work-event"><b>${money(x.used_cents)} used · ${money(x.deductible_cents)} deductible</b><p>${esc(x.source)}</p>
       <small>${esc(x.recorded_by)} · ${esc(new Date(x.recorded_at).toLocaleString())}</small></div>`,
      )
      .join("");
    return (
      panel(
        "This patient’s claims",
        claims.length
          ? claims.join("")
          : `<div class="body">${notice("No non-void claims in this benefit year.")}</div>`,
      ) +
      panel(
        "Outside usage for this enrollment",
        `<div class="body">${events || notice("No outside usage recorded. Check for activity at other practices or before migration.")}</div>`,
        write() ? b("Record outside usage", "by-entry", "") : "",
      )
    );
  }
  function panelFor(s) {
    active = s;
    return (
      summary([
        ["Year starts", s.from, `Through ${s.through}`],
        ["Remaining", price(s.remaining_cents), "Before pending claims"],
        ["After pending", price(s.available_cents), "Includes reviewed estimates"],
        [
          "Deductible left",
          price(s.unmet_cents),
          `${price(s.projected_unmet_cents)} after pending`,
        ],
      ]) +
      warnings(s) +
      window.enamelProjections.mount(s, currentReview) +
      window.enamelBenefitLimits.patient(s, currentReview) +
      window.enamelCategories.display(s, currentReview) +
      `<div class="by-layout"><div>${panel("Benefit calculation", breakdown(s) + `<div class="body muted">These are current records for the entire year containing the selected date. Any family cap limits the individual balance. Figures do not guarantee payment.</div>`, b("Print summary", "by-print"))}</div><div>${detail(s)}</div></div>`
    );
  }
  function draw() {
    active = null;
    const list = related("enrollments").sort((a, b) => a.priority - b.priority);
    const heading = toolbar(
      "Benefit balances",
      current()
        ? `${esc(current().name)} · Planning only. Review the source figures with the payer.`
        : "Select a patient",
      actions(
        ...(list.length ? [b("Coverage rules", "bl-open")] : []),
        b("Plan years", "by-plans"),
        b("View ledger", "jump:Account:" + patientId + ":Ledger & insurance"),
      ),
    );
    if (!list.length) {
      selection = null;
      return heading + notice("Add coverage to this patient’s account to review benefits.");
    }
    const today = localDate();
    const e =
      list.find((e) => selection?.patient_id === patientId && e.id === selection.enrollment_id) ||
      list.find((e) => e.effective_date <= today && (!e.end_date || e.end_date >= today)) ||
      list[0];
    if (selection?.enrollment_id !== e.id)
      selection = {
        patient_id: patientId,
        enrollment_id: e.id,
        service_date:
          today < e.effective_date
            ? e.effective_date
            : e.end_date && today > e.end_date
              ? e.end_date
              : today,
      };
    const controls = `<div id="by-fields" class="rcm-filters">
       ${select(
         "coverage",
         "Enrollment",
         list.map((x) => [x.id, label(x)]),
         e.id,
       )}
       ${field("as_of", "Date in benefit year", "date", selection.service_date, "required")}
       ${b("Review year", "by-refresh", "")}${b("Estimate services", "prj-start")}</div>`;
    return (
      heading +
      controls +
      `<div id="by-balance">${remote("benefits/balance", panelFor, { ...selection })}</div>`
    );
  }
  section("Account", "Ledger & insurance", "Benefit balances", draw, visible);
  action("by-refresh", () => {
    const when = $("#by-fields [name=as_of]");
    if (!when.reportValidity()) return;
    selection = {
      patient_id: patientId,
      enrollment_id: +$("#by-fields [name=coverage]").value,
      service_date: when.value,
    };
    go("Account", "Benefit balances");
  });
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#by-fields")) return;
    active = null;
    $("#by-balance").innerHTML = notice(
      "Choose Review year to update the selected coverage and date.",
    );
  });
  function currentReview() {
    if (
      !active ||
      active.patient_id !== patientId ||
      !$("#by-fields") ||
      +$("#by-fields [name=coverage]").value !== active.enrollment_id ||
      $("#by-fields [name=as_of]").value !== active.service_date
    )
      throw Error("Review the selected benefit year first.");
    return active;
  }
  action("by-entry", (id) => {
    const s = currentReview(),
      r = id ? s.claims.find((x) => x.id === +id) : s.outside,
      req = requestId();
    if (id && !r?.pending) throw Error("Review the current pending claims first.");
    dialog(
      id ? `Pending claim #${id}` : "Record outside usage",
      `<div class="wide"><b>${esc(current().name)} · ${s.from} – ${s.through}</b>
      <p>${esc(label(byId("enrollments", s.enrollment_id)))}</p>
      ${notice(id ? `Claim fee ${price(r.total_cents)}. These figures reduce projected availability only while the claim is pending. Use zero for an expected zero payment.` : "Enter general amounts used outside this app for this enrollment and benefit year. Include services within the general maximum. Exclude payments that only use a separate maximum. Exclude local claim payments, other enrollments and unprocessed claims. This replaces the prior figures. Record zero to clear them.")}</div>` +
        amount(
          "used_cents",
          id ? "Expected payment ($)" : "Outside benefits used ($)",
          r?.used_cents,
          true,
        ) +
        amount(
          "deductible_cents",
          id ? "Expected deductible ($)" : "Outside deductible met ($)",
          r?.deductible_cents,
          true,
        ) +
        reference() +
        confirm("I checked the source, coverage and year and excluded duplicate amounts."),
      (d) =>
        api("benefits/record", {
          ...selection,
          claim_id: id ? +id : null,
          used_cents: cents(d.used_cents),
          deductible_cents: cents(d.deductible_cents),
          digest: s.digest,
          source: d.source,
          request_id: req,
          confirm: !!d.confirm,
        }),
      id ? "Save reserve" : "Save outside usage",
      true,
    );
  });
  action("by-print", async () => {
    const original = currentReview(),
      epoch = window.enamelSessionEpoch;
    const s = await api("benefits/balance", { ...selection });
    if (
      original !== active ||
      epoch !== window.enamelSessionEpoch ||
      patientId !== s.patient_id ||
      !$("#by-balance")
    )
      return;
    if (original.digest !== s.digest)
      throw Error("Usage or plan details changed. Review the benefit year again.");
    paper(
      "Benefit summary",
      `<article class="by-print"><small>FICTIONAL PATIENT · PLANNING FIGURES</small>
      <h2>${esc(s.patient_name)}</h2><p>${esc(name(s))} · ${s.from} – ${s.through}</p>
      ${warnings(s)}
      <h3>Available after pending ${price(s.available_cents)}</h3>
      <p>Deductible remaining ${price(s.unmet_cents)} · Projected after pending claims ${price(s.projected_unmet_cents)}</p>
      ${s.family ? "<p>These amounts include shared limits. The table below shows individual figures before applying those limits.</p>" : ""}
      ${breakdown({ ...s, family: null })}${window.enamelCategories.print(s)}
      <p>Estimated from current records in this benefit year. Unpriced claims and missing breakdowns may change these amounts. Verify benefits with the carrier before relying on this summary.</p></article>`,
    );
  });
  function open(pid, date, enrollmentId) {
    const chosen = records("enrollments")
      .filter(
        (e) =>
          (!enrollmentId || e.id === enrollmentId) &&
          e.patient_id === pid &&
          e.effective_date <= date &&
          (!e.end_date || date <= e.end_date),
      )
      .sort((a, b) => a.priority - b.priority)[0];
    selection = chosen ? { patient_id: pid, enrollment_id: chosen.id, service_date: date } : null;
    go("Account", "Benefit balances", pid);
  }
  window.enamelBalances = { open };
  window.addEventListener("enamel-logout", () => {
    selection = null;
    active = null;
  });
})();

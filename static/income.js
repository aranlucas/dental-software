"use strict";
(() => {
  const {
    section,
    action,
    role,
    button: b,
    actions,
    summary,
    select,
    remote,
    paper,
    download,
    notice,
  } = workspace;
  const model = window.enamelIncomeModel;
  const basis = {
    allocation: "Allocation activity",
    receipt: "Original payment date",
    service: "Service date",
    deposit: "Bank deposit date",
  };
  const groups = {
    provider: "Treating provider",
    office: "Service location",
    procedure: "Procedure code",
    method: "Payment method",
    movement: "Allocation day",
  };
  const classes = {
    procedure: "Completed procedure",
    other: "Other charge",
    adjustment: "Adjustment",
    opening: "Opening balance",
  };
  const titles = { providers: "Applied income", pool: "Unapplied cash", open: "Open charges" };
  const allowed = () => role("admin", "billing", "read_only");
  const unassigned = "Unassigned";
  let data, dates, q, view, group, page;
  function reset() {
    data = null;
    dates = null;
    q = {};
    view = "providers";
    group = "provider";
    page = 0;
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  const total = (rows, k) => rows.reduce((n, r) => n + r[k], 0);
  function draw() {
    data = null;
    page = 0;
    const today = localDate();
    dates ||= { from: today.slice(0, 8) + "01", through: today, basis: "allocation", as_of: today };
    return `<div id="income">${toolbar("Income allocation", "Follow money from its original receipt to the provider and office on each charge.", actions(b("Apply credits", "jump:Finance:0:Credit manager"), b("Refresh", "refresh")))}
    <div class="inc-period">${select("inc-basis", "Measure by", Object.entries(basis), dates.basis, 'id="inc-basis"')}${field("inc-from", "From", "date", dates.from, `id="inc-from" max="${today}" required`)}${field("inc-to", "Through", "date", dates.through, `id="inc-to" max="${today}" required`)}
    ${field("inc-cutoff", "Apply through", "date", dates.as_of, `id="inc-cutoff" max="${today}" required ${dates.basis === "allocation" ? "disabled" : ""}`)}
    ${b("Run report", "inc-run", "")}</div>
    <div id="inc-body">${remote("income/report", show, dates)}</div></div>`;
  }
  section("Reports", "Practice reports", "Income allocation", draw, allowed);
  function controls(day) {
    const auto = $("#inc-basis").value === "allocation";
    const cutoff = $("#inc-cutoff");
    cutoff.disabled = auto;
    if (auto || day > cutoff.value) cutoff.value = day;
  }
  document.addEventListener("change", (e) => {
    if (!e.target.closest(".inc-period")) return;
    controls($("#inc-to").value);
    $("#inc-body").innerHTML = notice("Run the report to apply these dates.");
    data = null;
  });
  action("inc-run", () => {
    const from = $("#inc-from").value,
      through = $("#inc-to").value,
      as_of = $("#inc-cutoff").value;
    if (!from || !through || !as_of || from > through || through > as_of || as_of > localDate())
      throw Error("Select a valid period and a cutoff from the end date through today.");
    dates = { from, through, as_of, basis: $("#inc-basis").value };
    q = {};
    render();
  });
  function show(r) {
    data = r;
    return `${reconciliation()}
     <div class="inc-views">${Object.entries(titles)
       .map(([key, label]) =>
         b(label, `inc-view:${key}`, "secondary", `aria-pressed="${view === key}"`),
       )
       .join("")}</div>
     <div id="inc-work">${work()}</div>`;
  }
  function reconciliation() {
    const c = data.cash;
    const received = c.patient_cents + c.insurance_cents,
      returned = c.refund_cents + c.return_cents;
    const moved = c.applied_cents - c.released_cents;
    const lines = [
      ["Opening credit", c.opening_cents],
      ["Receipts", received],
      ["Refunds", returned],
      ["Net applied", moved],
      ["Closing credit", c.closing_cents],
    ];
    return `<section class="inc-control"><div class="inc-top"><span><strong>Practice cash reconciliation</strong> · <span class="inc-dates">${c.from} – ${c.through}</span></span><span class="${c.difference_cents ? "inc-alert" : ""}">${c.difference_cents ? `${money(c.difference_cents)} difference` : "Balanced"}</span></div><div class="inc-equation">${lines.map(([label, n], i) => `<div><span>${["", "+", "−", "−", "="][i]}</span><div><small>${label}</small><b>${money(n)}</b></div></div>`).join("")}</div>
   <details><summary>How this balances</summary><p>The practice total covers every payment from the opening date through the cutoff. Filters below only affect report rows. Family transfers move existing credit. Write-offs and opening credits are excluded from cash.</p>${table(["Patient receipts", "Insurance receipts", "Patient refunds", "Payer returns", "Applied", "Reversed"], [row([c.patient_cents, c.insurance_cents, c.refund_cents, c.return_cents, c.applied_cents, c.released_cents].map(money))])}</details></section>`;
  }
  action("inc-view", (next) => {
    if (next === view) return;
    view = next;
    q = {};
    page = 0;
    $("#inc-body").innerHTML = show(data);
  });
  const viewRows = () =>
    view === "pool" ? data.pool : view === "open" ? data.outstanding : data.items;
  const list = () => viewRows().filter((r) => model.matches(r, q));
  function work() {
    const all = viewRows(),
      incomes = view === "providers",
      moneyRows = view !== "open",
      applied = view !== "pool";
    const offices = new Map(all.filter((r) => r.site_id).map((r) => [String(r.site_id), r.site]));
    const providers = [...new Set(all.map((r) => r.provider).filter(Boolean))].sort();
    return `<div class="inc-tools">${field("term", "Search rows", "search", q.term || "", 'placeholder="Patient, code or #ID" autocomplete="off"')}
   ${applied ? select("provider", "Treating provider", [["", "All providers"], ["-", unassigned], ...providers.map((p) => ["+" + p, p])], q.provider) : ""}
   ${incomes ? select("group", "Group by", Object.entries(groups), group) : ""}
   ${b("More filters", "inc-filters", "secondary", 'aria-controls="inc-extra" aria-expanded="false"')}${b("Clear filters", "inc-clear")}
   <div id="inc-extra" hidden>   ${applied ? select("site", "Service location", [["", "All locations"], ["none", unassigned], ...offices], q.site) : ""}
   ${
     moneyRows
       ? select(
           "payer",
           "Payment source",
           [
             ["", "All sources"],
             ["patient", "Patient"],
             ["insurance", "Insurance"],
           ],
           q.payer,
         )
       : ""
   }
   ${applied ? select("kind", "Charge type", [["", "All charges"], ...Object.entries(classes)], q.kind) : ""}
   ${incomes ? select("flag", "Show only", [["", "All movements"], ["advance", "Paid before service"], ["family", "Transferred credit"], ["diff", "Payment provider differs"], ...(data.basis === "allocation" ? [["reverse", "Reversals"]] : [])], q.flag) : ""}
</div></div>
   <div id="inc-results">${results()}</div>`;
  }
  function filterLabels() {
    return ["site", "payer", "kind", "flag"]
      .filter((k) => q[k])
      .map((k) => {
        const el = document.querySelector('.inc-tools [name="' + k + '"]');
        return el?.selectedOptions[0]?.textContent || "";
      });
  }
  action("inc-filters", () => {
    const extra = $("#inc-extra");
    extra.hidden = !extra.hidden;
    $("#inc-work [data-work=inc-filters]").setAttribute("aria-expanded", String(!extra.hidden));
  });
  action("inc-detail", (i) => {
    const item = model.group(list(), group)[+i];
    if (!item) return;
    q.drill = { key: item.key, label: item.label, dimension: group };
    page = 0;
    update();
  });
  action("inc-back", () => {
    delete q.drill;
    page = 0;
    update();
  });
  function update() {
    if ($("#inc-results")) $("#inc-results").innerHTML = results();
  }
  function filter(e) {
    const t = e.target;
    if (!t.closest(".inc-tools") || !t.name) return;
    if (t.name === "group") {
      group = t.value;
      delete q.drill;
    } else q[t.name] = t.value;
    page = 0;
    update();
  }
  document.addEventListener("input", (e) => {
    if (e.target.name === "term") filter(e);
  });
  document.addEventListener("change", (e) => {
    if (e.target.name !== "term") filter(e);
  });
  action("inc-clear", () => {
    q = {};
    page = 0;
    $("#inc-work").innerHTML = work();
  });
  const title = () =>
    view === "providers"
      ? `${basis[data.basis]} · ${data.from} – ${data.through} · Cutoff ${data.as_of}`
      : `${titles[view]} as of ${data.as_of}`;
  function description() {
    if (view === "pool")
      return "Unallocated payment dollars still held on each chart at the cutoff. A transfer retains its source receipt.";
    if (view === "open")
      return "Outstanding positive charges after all active allocations, including noncash credits. No unapplied balance has been subtracted.";
    if (data.basis === "allocation")
      return "Applications add to income on the allocation date. Reversals subtract on their effective date. Each movement uses the charge’s recorded provider and location.";
    return (
      "Only allocations active at the cutoff are shown. The period selects the " +
      {
        service: "service date on the charge.",
        receipt: "original receipt date, including transferred credits.",
        deposit: "active bank deposit date. Undeposited receipts are omitted.",
      }[data.basis]
    );
  }
  function rollup(rows, printing = false) {
    const t = model.totals(rows),
      series = model.group(rows, group),
      max = series.reduce((m, x) => Math.max(m, Math.abs(x.net)), 1);
    return (
      summary([
        ["Applied", money(t.applied), `${t.count} movement${t.count === 1 ? "" : "s"}`],
        ["Reversed", money(t.reversed), "Released to credit"],
        [
          "Net applied",
          money(t.net),
          `${t.receipts} original receipt${t.receipts === 1 ? "" : "s"}`,
        ],
        ["Unassigned", money(t.unassigned), "No charge provider"],
      ]) +
      table(
        [
          groups[group],
          "Patient",
          "Insurance",
          "Net applied",
          "Of which advance",
          "Of which transferred",
        ],
        series.map((x, i) =>
          row([
            printing || q.drill
              ? esc(x.label)
              : b(x.label, "inc-detail:" + i, "secondary inc-drill"),
            money(x.patients),
            money(x.insurance),
            amount(x.net) +
              (printing
                ? ""
                : '<meter aria-hidden="true" class="inc-meter ' +
                  (x.net < 0 ? "negative" : "") +
                  '" min="0" max="' +
                  max +
                  '" value="' +
                  Math.abs(x.net) +
                  '"></meter>'),
            money(x.advance),
            money(x.transfers),
          ]),
        ),
      ) +
      `<p class="inc-hint">Advances are receipts dated before service. Transfers may include advances. ${money(t.other)} of the total was applied to charges outside linked procedures.</p>`
    );
  }
  const small = (v) => `<small>${esc(v)}</small>`;
  const amount = (n) =>
    n < 0 ? `<strong class="inc-alert">${money(n)}</strong>` : `<strong>${money(n)}</strong>`;
  const service = (r) =>
    `#${r.charge_id} · ${esc(r.code || classes[r.category])}${small(r.service_date)}`;
  const provider = (r) => esc(r.provider || unassigned) + small(r.site || "No location");
  const personLabel = (r, printing) =>
    printing
      ? `${esc(r.patient)} #${r.patient_id}`
      : b(`${r.patient} #${r.patient_id}`, `jump:Account:${r.patient_id}:Ledger & insurance`);
  const receipt = (r) =>
    `#${r.receipt_id} · ${esc(r.payer === "insurance" ? "Insurance" : "Patient")}${small(`${r.receipt_date} · ${r.method || "No method"}`)}${r.transferred ? small(`From ${r.source} · Credit #${r.credit_id}`) : ""}${r.claim_id ? small(`Claim #${r.claim_id}`) : ""}`;
  function entries(rows, printing = false) {
    if (view === "pool")
      return table(
        ["Credit holder", "Original payment", "Receipt provider", "Deposited", "Remaining"],
        rows.map((r) =>
          row([
            personLabel(r, printing),
            receipt(r),
            esc(r.receipt_provider || unassigned),
            esc(r.deposit_date || "—"),
            amount(r.remaining_cents),
          ]),
        ),
      );
    if (view === "open")
      return table(
        ["Patient", "Charge", "Provider / location", "Age", "Original", "Open"],
        rows.map((r) =>
          row([
            personLabel(r, printing),
            service(r),
            provider(r),
            r.age_days + " days",
            money(r.amount_cents),
            amount(r.open_cents),
          ]),
        ),
      );
    return table(
      ["Movement", "Patient", "Charge", "Provider / location", "Payment", "Amount"],
      rows.map((r) =>
        row([
          `${r.movement_date}${small(`${r.amount_cents < 0 ? "Reversed" : "Applied"} #${r.allocation_id}`)}`,
          personLabel(r, printing),
          service(r),
          provider(r),
          receipt(r),
          amount(r.amount_cents),
        ]),
      ),
    );
  }
  function results() {
    const rows = list();
    const size = 25,
      from = page * size;
    const labels = filterLabels();
    const selectors =
      (q.drill ? b("All groups · " + q.drill.label, "inc-back") : "") +
      (labels.length ? '<p class="inc-hint">' + esc(labels.join(" · ")) + "</p>" : "");
    if (!rows.length)
      return selectors + notice(`${title()}. No matching entries. ${description()}`);
    return (
      selectors +
      `<div class="inc-top"><strong>${esc(title())}</strong>${actions(b("Print report", "inc-print"), b("Export rows", "inc-csv"))}</div>
      <details class="inc-help"><summary>About this view</summary><p class="inc-hint">${esc(description())}</p></details>${view === "providers" ? rollup(rows) : `<h3>${money(total(rows, view === "pool" ? "remaining_cents" : "open_cents"))} · ${rows.length} entries</h3>`}
      <div class="inc-top"><strong>${from + 1}–${Math.min(rows.length, from + size)} of ${rows.length}</strong>${actions(from ? b("Previous", "inc-page:-1") : "", from + size < rows.length ? b("Next", "inc-page:1") : "")}</div>
      ${entries(rows.slice(from, from + size))}`
    );
  }
  action("inc-page", (d) => {
    page = Math.max(0, page + Number(d));
    update();
  });
  action("inc-print", () => {
    const rows = list();
    paper(
      "Income allocation",
      `<article class="inc-paper"><h2>${esc(title())}</h2><p>${esc(description())}</p><p>${Object.values(q).some(Boolean) ? "Filtered selection · " : ""}${rows.length} rows</p>${view === "providers" ? rollup(rows, true) : ""}${entries(rows, true)}</article>`,
    );
  });
  action("inc-csv", async () => {
    const rows = list();
    const fields = [
      "patient_id",
      "patient",
      ...(view !== "pool"
        ? [
            "provider",
            "site_id",
            "site",
            "charge_id",
            "service_date",
            "procedure_id",
            "code",
            "category",
            "amount_cents",
          ]
        : []),
      ...(view !== "open"
        ? [
            "receipt_id",
            "credit_id",
            "source_id",
            "source",
            "payer",
            "method",
            "claim_id",
            "receipt_date",
            "deposit_date",
            "receipt_provider",
            "receipt_site",
            "transferred",
          ]
        : []),
      ...(view === "providers"
        ? ["allocation_id", "movement_date", "applied_date", "active_at_cutoff", "advance"]
        : view === "pool"
          ? ["remaining_cents"]
          : ["age_days", "open_cents"]),
    ];
    await download(
      `income-${view}-${data.as_of}`,
      [
        ["basis", "start", "end", "cutoff", ...fields],
        ...rows.map((r) => [
          view === "providers" ? data.basis : view,
          view === "providers" ? data.from : "",
          view === "providers" ? data.through : "",
          data.as_of,
          ...fields.map((k) => r[k] ?? ""),
        ]),
      ],
      "csv",
    );
  });
})();

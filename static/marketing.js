"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    role,
    select,
    actions,
    dialog,
    requestId,
    confirm,
    cents,
    summary,
    notice,
    note,
    remote,
    paper,
    download,
    records,
    byId,
  } = workspace;
  const title = "Campaign results",
    cost = "acquisition_costs",
    budget = "acquisition_budgets",
    model = marketingModel;
  const channels = {
    search: "Paid search",
    social: "Social",
    mail: "Mail",
    event: "Event",
    agency: "Agency",
    print: "Print",
    other: "Other",
  };
  const status = {
    waiting: "No tracked visit",
    booked: "Booked",
    seen: "Seen",
    duplicate: "Repeat inquiry",
    prior: "Prior care",
    outside: "Outside window",
    unregistered: "Not registered",
  };
  const pct = (v) => (v === null ? "—" : (100 * v).toFixed(1) + "%");
  const currency = (v) => (v == null ? "—" : money(Math.round(v)));
  const times = (v) => (v == null ? "—" : v.toFixed(2) + "×");
  const sInfo = () => window.enamelSources;
  const publicSource = (r) => ["community", "campaign", "other"].includes(r.kind);
  const sourceList = () => sInfo().latest().filter(publicSource).filter(sInfo().usable);
  const sortSource = (list) => list.sort((a, b) => a[1].localeCompare(b[1]));
  let focus = null,
    data,
    period,
    filters,
    mode;
  function reset() {
    mode = "report";
    focus = null;
    data = null;
    period = { from: localDate().slice(0, 7) + "-01", through: localDate(), days: 90 };
    filters = { source: "", kind: "", group: "source" };
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  function sourceField(version) {
    return select(
      "source_version_id",
      "Campaign or public source",
      [
        ["", "Select a source"],
        ...sortSource(sourceList().map((r) => [r.id, `${r.name} · #${sInfo().root(r)}`])),
      ],
      version || "",
      "required",
    );
  }
  const reference = (r) => r.expense_id || r.id;
  function editor(old, plan = false) {
    const req = requestId();
    if (!sourceList().length)
      throw Error("Add a campaign, community or other source under Referral sources first.");
    const version = sourceList().find((r) => sInfo().root(r) === old?.source_id)?.id;
    const fixed = plan && old;
    dialog(
      plan
        ? old
          ? "Revise monthly budget"
          : "Set monthly budget"
        : old
          ? "Correct expense"
          : "Record expense",
      note(
        "Use fictional amounts and references without patient information. These figures are for reporting and do not post to the ledger.",
      ) +
        (fixed ? note(`${old.source_name} · ${old.month.slice(0, 7)}`) : sourceField(version)) +
        (plan
          ? fixed
            ? ""
            : field("month", "Budget month", "month", period.through.slice(0, 7), "required")
          : field(
              "day",
              "Expense date",
              "date",
              old?.day || period.through,
              `required max="${localDate()}"`,
            ) +
            select("channel", "Channel", Object.entries(channels), old?.channel || "search") +
            field(
              "reference",
              "Expense reference",
              "text",
              old?.reference || "",
              "maxlength=120 required",
            )) +
        field(
          "amount",
          plan ? "Monthly budget ($)" : "Expense amount ($)",
          "text",
          old ? (old.amount_cents / 100).toFixed(2) : "",
          "inputmode=decimal required",
        ) +
        field("note", old ? "Reason for change" : "Evidence or note", "textarea", "", "required") +
        confirm("I checked the source, period and amount."),
      (d) =>
        api("marketing/record", {
          action: plan ? "budget" : old ? "correct" : "create",
          source_version_id: fixed ? version : +d.source_version_id,
          ...(plan
            ? { month: fixed ? old.month : d.month + "-01" }
            : { channel: d.channel, day: d.day, reference: d.reference }),
          amount_cents: cents(d.amount, 1000000000),
          note: d.note,
          last_id: old?.id || null,
          confirm: !!d.confirm,
          request_id: req,
        }),
      plan ? "Save budget" : old ? "Save correction" : "Record cost",
      true,
    );
  }
  action("mk-expense", (id) => editor(id ? byId(cost, id) : null));
  action("mk-plan", (id) => editor(id ? byId(budget, id) : null, true));
  action("mk-void", (id) => {
    const r = byId(cost, id),
      req = requestId();
    dialog(
      "Void expense",
      note(`${r.source_name} · ${r.reference} · ${r.day} · ${currency(r.amount_cents)}`) +
        field("note", "Reason to void", "textarea", "", "required") +
        confirm("Remove this expense from campaign results and retain the record."),
      (d) =>
        api("marketing/record", {
          action: "void",
          last_id: r.id,
          request_id: req,
          confirm: !!d.confirm,
          note: d.note,
        }),
      "Void expense",
    );
  });
  function log() {
    const costs = records(cost).slice().reverse(),
      plans = records(budget).slice().reverse();
    const replaced = new Set([...costs, ...plans].map((r) => r.supersedes).filter(Boolean));
    return (
      panel(
        "Expense history",
        costs.length
          ? table(
              ["Date", "Source", "Reference", "Reported", "History", "Change"],
              costs.map((r) =>
                row([
                  esc(r.day),
                  esc(r.source_name),
                  `${esc(r.reference)}<small>${channels[r.channel]}</small>`,
                  currency(r.amount_cents),
                  `<b>${r.void ? "Void" : replaced.has(r.id) ? "Replaced" : "Active"} · #${reference(r)}</b><small>Entry #${r.id} · ${esc(r.recorded_by.name)} · ${esc(new Date(r.created_at).toLocaleString())}</small><span>${esc(r.note)}</span>`,
                  r.void || replaced.has(r.id)
                    ? ""
                    : actions(b("Correct", "mk-expense:" + r.id), b("Void", "mk-void:" + r.id)),
                ]),
              ),
            )
          : notice(
              "Use Record expense for each dated item. A source can have a reviewed zero amount.",
            ),
      ) +
      panel(
        "Monthly budget history",
        plans.length
          ? table(
              ["Month", "Source", "Amount", "Details", "Change"],
              plans.map((r) =>
                row([
                  r.month.slice(0, 7),
                  esc(r.source_name),
                  currency(r.amount_cents),
                  `${esc(r.recorded_by.name)} · #${r.id}<small>${esc(r.note)}</small>`,
                  replaced.has(r.id) ? "Replaced" : b("Revise budget", "mk-plan:" + r.id),
                ]),
              ),
            )
          : notice("Enter an optional monthly target for each source."),
      )
    );
  }
  const names = [
    "Source",
    "Month",
    "Inquiries",
    "Contacted",
    "Distinct registrations",
    "Prior care",
    "Repeat inquiries",
    "Booked",
    "Seen",
    "Seen / leads",
    "Seen / booked",
    "Expenses",
    "Budget",
    "Per inquiry",
    "Per booking",
    "Per seen",
    "Completed fees",
    "Applied receipts",
    "Receipts less expense",
    "Fees / spend",
    "Receipts / spend",
  ];
  function values(r) {
    return [
      r.source.name + (r.source.id ? " #" + r.source.id : ""),
      r.month || "All",
      r.inquiries,
      r.contacted,
      r.registered,
      r.prior,
      r.duplicate,
      r.booked,
      r.seen,
      pct(r.conversion),
      pct(r.showRate),
      currency(r.hasSpend ? r.spent : null),
      currency(r.hasPlan ? r.budget : null),
      currency(r.perContact),
      currency(r.perBooking),
      currency(r.perVisit),
      currency(r.gross),
      currency(r.received),
      currency(r.netReceipts),
      times(r.productionMultiple),
      times(r.collectionMultiple),
    ];
  }
  const dual = (large, small = "") =>
    `<strong>${esc(large)}</strong>${small !== "" ? `<small>${esc(small)}</small>` : ""}`;
  const range = () => `${period.from} – ${period.through} · ${period.days} days from inquiry`;
  const scope = (r) =>
    `${r.source.name}${r.source.id ? ` · #${r.source.id}` : ""}${r.month ? " · " + r.month : ""}`;
  const defs = `The earliest registered inquiry for each chart receives credit across all dates. Prior completed visits or services exclude a chart. Booked includes tracked visits in the window that are scheduled, arrived, seated or complete. Seen requires completion. Fees start at the tracked attended visit. Applied receipts include patient and insurer credits against those fees through today. Later payments and reversals can change the figures.`;
  function info(r) {
    const all = r.totals;
    return (
      summary([
        [
          "Inquiries",
          String(all.inquiries),
          `${all.registered} distinct ${all.registered === 1 ? "registration" : "registrations"}`,
        ],
        ["Booked → seen", `${all.booked} → ${all.seen}`, `${pct(all.conversion)} seen per inquiry`],
        [
          "Recorded spend",
          currency(all.hasSpend ? all.spent : null),
          all.hasPlan ? `${currency(all.budget)} in monthly budgets` : "No budgets entered",
        ],
        [
          "Cost per seen patient",
          currency(all.perVisit),
          all.collectionMultiple === null
            ? "Applied receipts " + currency(all.received)
            : `${times(all.collectionMultiple)} receipts / spend`,
        ],
      ]) +
      (r.unknown
        ? `<p class="mk-warning">${r.unknown} source and month ${r.unknown === 1 ? "combination has" : "combinations have"} inquiries without recorded costs. Combined costs per patient and return multiples are unavailable.</p>`
        : "") +
      `<p class="mk-explain">${all.observation === 1 ? "1 inquiry is still within its" : all.observation + " inquiries are still within their"} observation window. Budgets cover full calendar months.</p>`
    );
  }
  function list(rows, print = false) {
    if (!rows.length) return notice("No inquiries, expenses or budgets in this selection.");
    return table(
      [
        "Source",
        "Inquiries",
        "Seen",
        "Spend",
        "Cost per seen",
        "Fees",
        "Applied receipts",
        ...(print ? [] : ["Review"]),
      ],
      rows.map((r, i) =>
        row([
          dual(
            r.source.name,
            `${r.source.id ? "#" + r.source.id : "No source"}${r.month ? " · " + r.month : ""}`,
          ),
          dual(r.inquiries, `${r.booked} booked`),
          dual(r.seen, `${pct(r.conversion)} seen`) +
            (r.inquiries
              ? `<progress aria-label="Inquiries resulting in a completed visit" max="${r.inquiries}" value="${r.seen}"></progress>`
              : ""),
          dual(
            currency(r.hasSpend ? r.spent : null),
            r.hasPlan ? `Plan ${currency(r.budget)}` : "",
          ),
          dual(currency(r.perVisit), r.unknown ? "Missing cost" : ""),
          dual(currency(r.gross), times(r.productionMultiple)),
          dual(currency(r.received), times(r.collectionMultiple)),
          ...(print ? [] : [b("Details", "mk-open:" + i)]),
        ]),
      ),
    );
  }
  function content(r) {
    const chart = workspace.facts({
      Inquiries: r.inquiries,
      "Spoke with staff": r.contacted,
      "Distinct registrations": r.registered,
      "Earlier care": r.prior,
      "Repeat inquiries": r.duplicate,
      Booked: r.booked,
      "Booking rate": pct(r.scheduledRate),
      Seen: r.seen,
      "Seen / booked": pct(r.showRate),
      "Monthly budgets": currency(r.hasPlan ? r.budget : null),
      Expenses: currency(r.hasSpend ? r.spent : null),
      "Cost per inquiry": currency(r.perContact),
      "Cost per booking": currency(r.perBooking),
      "Cost per seen patient": currency(r.perVisit),
      "Completed fees": currency(r.gross),
      "Applied receipts": currency(r.received),
      "Receipts less expense": currency(r.netReceipts),
      "Receipts / spend": times(r.collectionMultiple),
    });
    const detail = r.leads.length
      ? table(
          [
            "Inquiry",
            "Channel",
            "Outcome",
            "Visit",
            "Completed fees",
            "Applied receipts",
            "Review",
          ],
          r.leads.map((x) =>
            row([
              dual("#" + x.id, x.received_on),
              esc(window.enamelProspects.channels[x.channel] || x.channel),
              dual(status[x.status], x.through ? "Through " + x.through : ""),
              esc(x.visit_day || "—"),
              currency(x.services.reduce((a, l) => a + l.gross_cents, 0)),
              currency(x.services.reduce((a, l) => a + l.patient_cents + l.insurer_cents, 0)),
              b("Open inquiry", "mk-inquiry:" + x.id),
            ]),
          ),
        )
      : notice("No inquiries in this selection.");
    const expense = r.costs.length
      ? table(
          ["Date", "Reference", "Channel", "Expense"],
          r.costs.map((x) =>
            row([x.day, esc(x.reference), channels[x.channel], currency(x.amount_cents)]),
          ),
        )
      : notice("No dated expenses in this selection.");
    return (
      panel(esc(scope(r)), `<div class="body">${chart}</div>`, b("All results", "mk-back")) +
      panel("Inquiry outcomes", detail) +
      panel("Expenses", expense)
    );
  }
  function result() {
    const report = model.aggregate(data, filters);
    const sel = focus && report.rows.find((r) => r.id === focus);
    return `<div id="mk-report">${
      sel
        ? content(sel)
        : info(report) +
          panel(
            "Acquisition by source",
            list(report.rows),
            actions(b("Print", "mk-print"), b("CSV", "mk-csv")),
          )
    }
   <details class="mk-help"><summary>How counts and costs work</summary><p>${esc(range())}. ${esc(defs)}</p><p>Record zero only for a verified free source. A missing cost stays unknown. Cost references are unique within each campaign. Compare updated reports after correcting a cost or inquiry. Receipts less expense excludes operating and treatment costs and does not measure profit.</p></details></div>`;
  }
  const fields = () =>
    [...document.querySelectorAll("#mk-query [name]")].reduce(
      (o, e) => ({ ...o, [e.name]: e.value }),
      {},
    );
  function query() {
    const list = sInfo()
      .latest()
      .map((r) => [
        sInfo().root(r),
        r.kind === "patient"
          ? "Patient referral · #" + sInfo().root(r)
          : r.name + " · #" + sInfo().root(r),
      ]);
    return `<div class="rcm-filters" id="mk-query">${field("from", "Inquiries and costs from", "date", period.from, `max="${localDate()}"`)}${field("through", "Through", "date", period.through, `max="${localDate()}"`)}
   ${select(
     "days",
     "From first contact",
     [30, 60, 90, 180, 365].map((n) => [n, n + " days"]),
     period.days,
   )}
   ${select("source", "Referral source", [["", "All sources"], ["0", "Unattributed"], ...sortSource(list)], filters.source)}
   ${select("kind", "Source type", [["", "All types"], ...Object.entries(sInfo().kinds), ["none", "Unattributed"]], filters.kind)}
   ${select(
     "group",
     "Group by",
     [
       ["source", "Source"],
       ["month", "Source and month"],
     ],
     filters.group,
   )}
   ${actions(b("Run report", "mk-run", ""), b("Reset", "mk-reset"))}</div>`;
  }
  function draw() {
    data = null;
    focus = null;
    return `<div class="mk">${toolbar(title, mode === "report" ? "First contacts, visits and applied receipts through today." : "Administrative costs and revisions · No ledger entries", actions(b(mode === "report" ? "Expense history" : "View results", "mk-mode"), b("Referral sources", "mk-directory"), b("Set budget", "mk-plan"), b("Record expense", "mk-expense", "")))}
   ${
     mode === "report"
       ? `<details class="mk-options" ${window.innerWidth > 700 ? "open" : ""}><summary>${esc(range())} · Filters</summary>${query()}</details>` +
         remote(
           "marketing/results",
           (r) => {
             data = r;
             return result();
           },
           period,
         )
       : log()
   }</div>`;
  }
  section("Reports", "Practice reports", title, draw, () => role("admin"));
  action("mk-directory", () => workspace.go("Patients", "Referral sources"));
  action("mk-mode", () => {
    mode = mode === "report" ? "log" : "report";
    render();
  });
  action("mk-run", () => {
    const q = fields();
    if (
      !q.from ||
      !q.through ||
      q.from > q.through ||
      q.through > localDate() ||
      Date.parse(q.through) - Date.parse(q.from) > 731 * 86400000
    )
      throw Error("Select a period up to two years ending no later than today.");
    period = { from: q.from, through: q.through, days: Number(q.days) };
    filters = { group: q.group, kind: q.kind, source: q.source };
    render();
  });
  action("mk-reset", () => {
    reset();
    render();
  });
  function currentRows() {
    const q = fields();
    if (
      !data ||
      q.from !== period.from ||
      q.through !== period.through ||
      +q.days !== period.days ||
      q.group !== filters.group ||
      filters.kind !== q.kind ||
      filters.source !== q.source
    )
      throw Error("Run the report with your current filters first.");
    return model.aggregate(data, filters);
  }
  action("mk-open", (i) => {
    focus = currentRows().rows[+i].id;
    $("#mk-report").outerHTML = result();
  });
  action("mk-back", () => {
    focus = null;
    $("#mk-report").outerHTML = result();
  });
  action("mk-inquiry", (id) => window.enamelProspects.open(id));
  action("mk-print", () => {
    const r = currentRows();
    paper(
      title,
      `<article class="mk"><h1>${title}</h1><p>${esc(range())} · Through ${esc(data.today)}</p>${info(r)}${list(r.rows, true)}<p>${esc(defs)}</p></article>`,
    );
  });
  action("mk-csv", () =>
    download(
      "campaign-results",
      [
        ["From", "Through", "Window (days)", "Calculated", ...names],
        ...currentRows().rows.map((r) => [
          period.from,
          period.through,
          period.days,
          data.today,
          ...values(r),
        ]),
      ],
      "csv",
    ),
  );
})();

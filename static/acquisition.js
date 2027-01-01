"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    actions,
    role,
    select,
    remote,
    summary,
    notice,
    download,
    paper,
    go,
  } = workspace;
  const model = window.enamelAcquisition,
    title = "Referral analysis";
  const bases = {
    services: "Completed services",
    first: "First completed care",
    referrals: "Referral date",
  };
  const groups = {
    source: "Source",
    kind: "Source type",
    provider: "Provider",
    site: "Office",
    month: "Month",
  };
  const definitions = {
    services:
      "Procedures completed during the period. A source counts from its recorded referral date. Earlier services appear under No source.",
    first:
      "Patients whose first completed procedure at this practice falls in the period. Production includes their completed services in the period, using the source in place by the first day of care.",
    referrals:
      "Patients referred in the period, including those without treatment. Production includes work from referral through the cutoff. First care counts patients first treated on or after referral.",
  };
  const init = () => ({
    basis: "services",
    from: localDate().slice(0, 7) + "-01",
    through: localDate(),
    as_of: localDate(),
  });
  const clean = () => ({
    group: "source",
    source: "",
    kind: "",
    provider: "",
    site: "",
    search: "",
  });
  let query = null,
    filters = clean(),
    data = null,
    details = null;
  window.addEventListener("enamel-logout", () => {
    query = null;
    filters = clean();
    data = null;
    details = null;
  });
  const access = () => role("admin", "billing", "read_only");
  const range = () =>
    `${bases[query.basis]} · ${query.from} – ${query.through} · Cutoff ${query.as_of}`;
  const scope = () =>
    Object.entries(filters)
      .filter(([k, v]) => v && k !== "group")
      .map(([k, v]) => `${groups[k] || "Search"} · ${v}`)
      .join(" / ");
  const result = () => model.result(data, filters);
  function inputs() {
    const dates = [
      ["from", "From"],
      ["through", "Through"],
      ["as_of", "Account cutoff"],
    ]
      .map(([k, label]) => field(k, label, "date", query[k], `required max="${localDate()}"`))
      .join("");
    return `<div id="acquisition-query" class="rcm-filters">${select("basis", "Report by", Object.entries(bases), query.basis)}${dates}${b("Run report", "acq-run", "")}</div>`;
  }
  function filterBar(all) {
    const choices = (k) => [...new Set(all.map((r) => r[k]))].sort((a, b) => a.localeCompare(b));
    return `<div id="acquisition-filters" class="rcm-filters">
      ${select("group", "Group by", Object.entries(groups), filters.group)}${["kind", "source", "provider", "site"].map((k) => select(k, groups[k], [["", "All"], ...choices(k)], filters[k])).join("")}
      ${field("search", "Patient, source or code", "search", filters.search)}${actions(b("Apply filters", "acq-filter"), b("Clear filters", "acq-clear"))}</div>`;
  }
  const sub = (s) => `<small class="acq-muted">${esc(s)}</small>`;
  const heading = () => [
    groups[filters.group],
    "Patients",
    "Treated",
    "First care",
    "Gross",
    "Applied",
    "Other credits",
    "Open",
  ];
  const values = (t) => [
    t.people,
    t.treated,
    t.fresh,
    money(t.gross_cents),
    money(t.paid_cents),
    money(t.other_cents),
    money(t.open_cents),
  ];
  function figures(t) {
    return summary([
      ["Patients", t.people, `${t.treated} treated · ${t.fresh} first care`],
      [
        "Production",
        money(t.gross_cents),
        `${t.items} ${t.items === 1 ? "service" : "services"} · ${money(t.mean_cents)} per treated patient`,
      ],
      [
        "Applied payments",
        money(t.paid_cents),
        `${money(t.patient_cents)} patient · ${money(t.insurer_cents)} insurance`,
      ],
      ["Open on services", money(t.open_cents), `${money(t.other_cents)} other credits applied`],
    ]);
  }
  function displayGroups(r, print = false) {
    const top = r.groups.reduce((high, g) => Math.max(high, g.summary.gross_cents), 1);
    return table(
      heading(),
      r.groups
        .map((g, index) =>
          row([
            print
              ? esc(g.label)
              : `<div class="acq-group">${b(g.label, `acq-drill:${index}`)}<meter min="0" max="${top}" value="${g.summary.gross_cents}" aria-label="Production for ${esc(g.label)}"></meter></div>`,
            ...values(g.summary),
          ]),
        )
        .concat([
          row([
            "<strong>Combined</strong>",
            ...values(r.total).map((v) => `<strong>${esc(v)}</strong>`),
          ]),
        ]),
    );
  }
  const detailHeader = [
    "Patient",
    "Source",
    "Service",
    "Provider",
    "Gross",
    "Applied",
    "Other credits",
    "Open",
  ];
  function detailRows(lines, print = false) {
    return table(
      detailHeader,
      lines.map((r) =>
        row([
          (print ? esc(r.person) : b(r.person, `acq-chart:${r.patient_id}`)) +
            sub(r.first ? `First care · ${r.first}` : "No first visit"),
          esc(r.source) + sub(r.referred || "—"),
          r.procedure ? esc(`${r.date} · ${r.code}`) + sub(`#${r.procedure}`) : "No care",
          r.procedure ? esc(r.provider) + sub(r.site) : "—",
          money(r.gross_cents),
          money(r.paid_cents) +
            (r.paid_cents
              ? sub(`${money(r.patient_cents)} patient · ${money(r.insurer_cents)} insurance`)
              : ""),
          money(r.other_cents),
          money(r.open_cents),
        ]),
      ),
    );
  }
  const help =
    "First care includes zero-fee procedures. Payments count only when allocated to these charges at the cutoff. Other credits include applied adjustments. Patient counts can overlap across groups. Combined totals count each patient once. The latest corrected source history is used.";
  function currentResult() {
    const r = result();
    if (details === null) return { lines: r.rows, total: r.total, label: "All matching services" };
    const group = r.groups[details];
    if (!group) throw Error("The report changed. Choose a group again.");
    return { lines: group.items, total: group.summary, label: group.label };
  }
  function view() {
    const r = result();
    const selected = currentResult();
    const tools = actions(
      details !== null ? b("All groups", "acq-back") : "",
      details === null ? b("Export groups", "acq-summary") : "",
      b("Export detail", "acq-detail"),
      b("Print report", "acq-print"),
    );
    return `<div id="acquisition-results">
      <div class="work-note"><strong>${esc(range())}</strong><p>${esc(definitions[query.basis])}</p></div>
      ${filterBar(r.all)}
      ${selected.lines.length ? figures(selected.total) + panel(details !== null ? esc(selected.label) : `By ${groups[filters.group].toLowerCase()} · ${r.groups.length}`, details !== null ? detailRows(selected.lines) : displayGroups(r), tools) : notice("No matching records. Check your dates and filters.")}
      ${notice(help)}</div>`;
  }
  function draw() {
    query ??= init();
    details = null;
    data = null;
    return `<div class="acq-host">${toolbar(title, "Trace completed care to the source of each patient’s first inquiry.", b("Referral sources", "acq-sources"))}
    ${inputs()}${remote(
      "income/referrals",
      (r) => {
        data = r;
        filters = clean();
        return view();
      },
      query,
    )}</div>`;
  }
  section("Reports", "Practice reports", title, draw, access);
  function fields(id) {
    return Object.fromEntries(
      [...document.querySelectorAll(`#${id} [name]`)].map((x) => [x.name, x.value.trim()]),
    );
  }
  function refresh() {
    const target = $("#acquisition-results");
    if (target && data) target.outerHTML = view();
  }
  action("acq-run", () => {
    const q = fields("acquisition-query");
    if (
      !q.from ||
      !q.through ||
      !q.as_of ||
      q.from > q.through ||
      q.through > q.as_of ||
      q.as_of > localDate()
    )
      throw Error("Use a date range ending by the cutoff. The cutoff cannot be in the future.");
    query = q;
    render();
  });
  action("acq-filter", () => {
    details = null;
    filters = fields("acquisition-filters");
    refresh();
  });
  action("acq-clear", () => {
    details = null;
    filters = clean();
    refresh();
  });
  action("acq-drill", (i) => {
    details = +i;
    refresh();
  });
  action("acq-back", () => {
    details = null;
    refresh();
  });
  action("acq-chart", (pid) => go("Patients", "Referral sources", +pid));
  action("acq-sources", () => go("Patients", "Referral sources"));
  action("acq-print", () => {
    const selected = currentResult();
    paper(
      title,
      `<article><h2>${esc(title)}</h2><p>${esc(range())}</p><p>${esc(scope())}</p><p>${esc(definitions[query.basis])}</p><h3>${esc(details === null ? "Grouped by " + groups[filters.group] : selected.label)}</h3>
      <div class="acq-paper">${details === null ? displayGroups(result(), true) : detailRows(selected.lines, true)}</div>
      <p>${selected.total.people} patients · Gross ${money(selected.total.gross_cents)} · Applied ${money(selected.total.paid_cents)} · Other credits ${money(selected.total.other_cents)} · Open ${money(selected.total.open_cents)}</p>
      <small>${esc(help)}</small></article>`,
    );
  });
  const context = () => [
    ["Report", range()],
    ["Filters", scope() || "All"],
    ["Method", definitions[query.basis]],
    [],
  ];
  action("acq-summary", () => {
    const r = result();
    const toRow = (label, s) => [
      label,
      s.people,
      s.treated,
      s.fresh,
      s.items,
      s.gross_cents,
      s.patient_cents,
      s.insurer_cents,
      s.other_cents,
      s.open_cents,
    ];
    return download(
      "referral-analysis",
      [
        ...context(),
        [
          groups[filters.group],
          "Patients",
          "Treated",
          "First care",
          "Services",
          "Gross cents",
          "Patient cents",
          "Insurance cents",
          "Other credits cents",
          "Open cents",
        ],
        ...r.groups.map((g) => toRow(g.label, g.summary)),
        toRow("Combined", r.total),
      ],
      "csv",
    );
  });
  action("acq-detail", () => {
    const { lines, label } = currentResult();
    return download(
      "referral-services",
      [
        ...context(),
        ["Selection", label],
        [
          "Patient",
          "Source",
          "Type",
          "Source version",
          "Referred on",
          "First care",
          "Service day",
          "Procedure",
          "Charge",
          "Code",
          "Provider",
          "Office",
          "Gross cents",
          "Patient cents",
          "Insurance cents",
          "Other credits cents",
          "Open cents",
        ],
        ...lines.map((r) => [
          r.person,
          r.source,
          r.kind,
          r.version,
          r.referred,
          r.first,
          r.date,
          r.procedure,
          r.charge,
          r.code,
          r.provider,
          r.site,
          r.gross_cents,
          r.patient_cents,
          r.insurer_cents,
          r.other_cents,
          r.open_cents,
        ]),
      ],
      "csv",
    );
  });
})();

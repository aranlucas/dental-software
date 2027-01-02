"use strict";
(() => {
  const {
    section,
    button: b,
    action,
    actions,
    dialog,
    note,
    notice,
    select,
    check,
    confirm,
    requestId,
    role,
    paper,
    download,
    summary,
    facts,
  } = workspace;
  const M = enamelMetrics,
    R = enamelRegions,
    office = window.enamelOffice;
  const read = () => role("admin", "billing", "read_only"),
    admin = () => role("admin");
  const title = "Office comparison";
  const series = () => state.report_regions || [],
    sites = () => state.office_sites || [],
    regions = () => R.active(series());
  const periods = [
    ["today", "Today"],
    ["week", "Week to date"],
    ["month", "Month to date"],
    ["previous", "Last month"],
    ["quarter", "Quarter to date"],
    ["year", "Year to date"],
    ["next", "Next 30 days"],
    ["custom", "Custom dates"],
  ];
  const columns = {
    finance: ["production", "collections", "collectionRate", "perVisit", "forecast"],
    visits: ["completed", "patients", "first", "scheduled", "pending", "broken", "cancelled"],
    chairs: ["open", "used", "available", "utilization", "outside", "perHour"],
    targets: [
      "production",
      "productionGoal",
      "collections",
      "collectionsGoal",
      "completed",
      "visitsGoal",
    ],
  };
  let filter = null,
    result = null,
    expanded = null,
    serial = 0;
  const defaults = () => {
    const [from, to] = M.dates(localDate(), "month");
    return {
      from,
      to,
      period: "month",
      compare: "prior",
      region: 0,
      provider: "",
      metric: "production",
      page: "finance",
      low: false,
      ids: null,
    };
  };
  const reset = () => {
    filter = result = expanded = null;
    serial++;
  };
  window.addEventListener("enamel-logout", reset);
  const nameOf = (key) => R.measures[key][0];
  function display(key, n, difference = false) {
    if (!Number.isFinite(n)) return "—";
    const t = R.measures[key][1],
      sign = difference && n > 0 ? "+" : "";
    return (
      sign +
      (t === "money"
        ? money(n)
        : t === "percent"
          ? n.toFixed(1) + (difference ? " pp" : "%")
          : t === "hours"
            ? (n / 3600).toFixed(2) + "h"
            : n.toLocaleString())
    );
  }
  const active = () => regions().find((v) => v.id === filter.region);
  const scopeName = () =>
    active()?.name ||
    (filter.ids?.length === 1
      ? "1 office selected"
      : filter.ids
        ? `${filter.ids.length} offices selected`
        : "All offices");
  const label = () =>
    `${scopeName()} · ${filter.provider || "All providers"} · ${filter.from} – ${filter.to}`;
  function filters() {
    const providers = Array.from(
      new Set(
        [
          ...(state.providers || []).map((r) => r.name),
          ...state.appointments.map((r) => r.provider),
          ...state.ledger.map((r) => r.provider),
        ].filter(Boolean),
      ),
    ).sort();
    const choices = regions().map((r) => [r.id, r.name]);
    if (filter.ids && !filter.region) choices.push(["custom", "Custom selection"]);
    const metrics = Object.keys(R.measures)
      .filter((key) => !filter.provider || !columns.chairs.includes(key))
      .map((k) => [k, nameOf(k)]);
    return `<div id="region-options" class="panel"><div class="rcm-filters">
    ${select("rg_period", "Date range", periods, filter.period)}
    ${field("rg_from", "Compare from", "date", filter.from, "required")}
    ${field("rg_to", "Compare through", "date", filter.to, "required")}
    ${select(
      "rg_compare",
      "Comparison",
      [
        ["prior", "Previous period"],
        ["year", "Same dates last year"],
        ["off", "None"],
      ],
      filter.compare,
    )}
    ${select("rg_offices", "Reporting region", [[0, "All offices"], ...choices], filter.region || (filter.ids ? "custom" : 0))}
    ${select("rg_provider", "Provider filter", [["", "All providers"], ...providers], filter.provider)}
    ${select("rg_measure", "Rank offices by", metrics, filter.metric)}
    ${b(filter.low ? "Lowest first" : "Highest first", "region-order")}${b("Choose offices", "region-choose")}
    ${admin() && sites().length ? b("New region", "region-new") : ""}
    ${admin() && active() ? b("Edit region", "region-edit") + b("Archive region", "region-end") : ""}</div></div>`;
  }
  function pick(list, legend, unassigned) {
    return `<fieldset class="wide rg-offices"><legend>${esc(legend)}</legend>${[...sites(), ...(unassigned ? [{ id: 0, name: "Unassigned", active: true }] : [])].map((s) => check(`rgOffice${s.id}`, s.name + (s.active ? "" : " · Archived"), list.includes(s.id) ? "checked" : "")).join("")}</fieldset>`;
  }
  action("region-choose", () => {
    const options = [...sites().map((s) => s.id), 0];
    dialog(
      "Choose offices",
      note(
        "Compare this selection, including historical locations as needed. Each selected office contributes once.",
      ) + pick(filter.ids || options, "Include in report", true),
      (d) => {
        const ids = options.filter((id) => d[`rgOffice${id}`]);
        if (!ids.length) throw Error("Choose at least one office.");
        filter = { ...filter, region: 0, ids };
        expanded = null;
        render();
        return { skipReload: true };
      },
      "Compare selected",
      true,
    );
  });
  function edit(item, archive = false) {
    const options = sites().map((s) => ({ id: s.id, revision: s.revision })),
      key = requestId();
    dialog(
      archive
        ? "Archive reporting region"
        : item
          ? "Edit reporting region"
          : "New reporting region",
      (archive
        ? note(
            `Archive ${item.name}? The membership history and original office records stay available.`,
          )
        : field("name", "Region name", "text", item?.name || "", "required maxlength=80") +
          pick(item?.offices.map((s) => s.id) || filter.ids || [], "Member offices", false) +
          note(
            "This shared reporting selection applies to both date ranges, including earlier visits. It does not restrict access.",
          )) + confirm("I reviewed the location selection and reporting scope."),
      async (d) => {
        const offices = archive ? null : options.filter((s) => d[`rgOffice${s.id}`]);
        const epoch = window.enamelSessionEpoch;
        const row = await api("insights/regions", {
          name: archive ? item.name : d.name,
          offices,
          active: !archive,
          previous_id: item?.id ?? null,
          request_id: key,
          confirm: !!d.confirm,
        });
        if (epoch === window.enamelSessionEpoch && filter) {
          filter.region = archive ? 0 : row.id;
          filter.ids = archive ? null : offices.map((o) => o.id);
          expanded = null;
        }
      },
      archive ? "Archive selection" : "Save region",
      true,
    );
  }
  action("region-new", () => edit(null));
  action("region-edit", () => edit(active()));
  action("region-end", () => edit(active(), true));
  const nonregional = (k) => columns.chairs.includes(k);
  function setMeasures() {
    if (filter.provider && nonregional(filter.metric)) filter.metric = "production";
    if (filter.provider && filter.page === "chairs") filter.page = "visits";
  }
  document.addEventListener("change", (event) => {
    const el = event.target;
    if (!el.closest("#region-options")) return;
    const key = el.name.slice(3),
      value = el.value;
    if (key === "period") {
      filter.period = value;
      if (value !== "custom") [filter.from, filter.to] = M.dates(localDate(), value);
    } else if (["from", "to"].includes(key)) {
      filter.period = "custom";
      filter[key] = value;
    } else if (key === "offices") {
      if (value === "custom") return;
      filter.region = Number(value);
      filter.ids = active()?.offices.map((s) => s.id) || null;
    } else if (key === "measure") {
      filter.metric = value;
      filter.page = Object.keys(columns).find((k) => columns[k].includes(value)) || "finance";
    } else filter[key] = value;
    expanded = null;
    setMeasures();
    render();
  });
  action("region-order", () => {
    filter.low = !filter.low;
    render();
  });
  action("region-page", (key) => {
    filter.page = key;
    render();
  });
  action("region-detail", (id) => {
    expanded = expanded === Number(id) ? null : Number(id);
    paint();
    $("#rg-detail")?.scrollIntoView({ block: "start" });
  });
  action("region-reset", () => {
    reset();
    render();
  });
  const grouped = () => R.order(result.rows, filter.metric, filter.low);
  function ranks() {
    const items = grouped(),
      k = filter.metric;
    const scale = items.reduce(
      (n, s) => Math.max(n, Math.abs(s.now.total[k] || 0), Math.abs(s.prior?.total[k] || 0)),
      1,
    );
    const bar = (value, key) =>
      Number.isFinite(value)
        ? `<span class="rg-line ${key}"><span class="${value < 0 ? "negative" : ""}" style="width:${(100 * Math.abs(value)) / scale}%"></span></span>`
        : "";
    return panel(
      `Compare · ${esc(nameOf(k))}`,
      `<div class="body rg-ranks"><div class="rg-legend"><span>${esc(result.span.join(" – "))}</span>${result.previous ? `<span>${esc(result.previous.join(" – "))}</span>` : ""}</div>
      ${items
        .map((o) => {
          const current = o.now.total[k],
            prior = o.prior?.total[k],
            delta = R.delta(current, prior);
          return `<div class="rg-item">${b(o.name, `region-detail:${o.id}`, "secondary", `aria-pressed="${expanded === o.id}"`)}<div class="rg-bars" aria-hidden="true">${bar(current, "current")}${bar(prior, "previous")}</div><div class="rg-amount"><b>${esc(display(k, current))}</b>${o.prior ? `<small>Was ${esc(display(k, prior))} · ${esc(display(k, delta, true))}</small>` : ""}</div></div>`;
        })
        .join("")}</div>`,
    );
  }
  const tableRows = () => {
    const keys = columns[filter.page];
    const cell = (o, k) => {
      const v = o.now.total[k],
        prev = o.prior?.total[k];
      return `<b>${esc(display(k, v))}</b>${o.prior ? `<small class="stock-sub">${esc(display(k, R.delta(v, prev), true))}</small>` : ""}`;
    };
    return table(
      ["Office", ...keys.map(nameOf)],
      [
        ...grouped(),
        {
          name: "Group total",
          now: { total: result.total },
          prior: result.prior ? { total: result.prior } : null,
        },
      ].map((o) =>
        row([
          `<b>${esc(o.name)}</b>` +
            (o.active === false ? `<small class="stock-sub">Archived</small>` : ""),
          ...keys.map((k) => cell(o, k)),
        ]),
      ),
    );
  };
  function detail() {
    const office = result.rows.find((o) => o.id === expanded);
    if (!office) return "";
    const selected = office.now;
    const periods = M.series(filter.from, filter.to, "month", selected.facts);
    const t = selected.total;
    return `<section id="rg-detail">${panel(
      esc(office.name) + " · Office detail",
      `<div class="body">${facts({
        "Gross charges": money(t.charges),
        "Signed adjustments": money(t.adjustments),
        "Patient payments": money(t.patientPaid),
        "Insurance payments": money(t.payerPaid),
        Refunds: money(t.refunds),
        "Distinct patients seen": t.patients,
        "Months without goals": selected.goal.missing.join(", ") || "None",
      })}</div>` +
        table(
          ["Dates", "Production", "Collections", "Completed", "First visits", "Open visits"],
          periods.map((g) =>
            row([
              g.from + " – " + g.to,
              money(g.total.production),
              money(g.total.collections),
              g.total.completed,
              g.total.first,
              g.total.scheduled,
            ]),
          ),
        ),
      b("Close detail", "region-detail:" + office.id),
    )}
    ${panel(
      "Provider activity",
      table(
        [
          "Posted or primary provider",
          "Production",
          "Collections",
          "Completed",
          "Open visits",
          "Booked fees",
        ],
        M.groups(selected.facts, (r) => r.provider).map((g) =>
          row([
            esc(g.value || "Unassigned"),
            money(g.total.production),
            money(g.total.collections),
            g.total.completed,
            g.total.scheduled,
            money(g.total.forecast),
          ]),
        ),
      ),
    )}
    ${
      !filter.provider && selected.occupancy.length
        ? panel(
            "Chair use",
            table(
              ["Room", "Published", "Used", "Unused", "Outside", "Utilization"],
              M.groups(selected.occupancy, (r) => r.room).map((g) => {
                const sum = (key) => g.rows.reduce((s, r) => s + r[key], 0),
                  open = sum("open"),
                  used = sum("used");
                return row([
                  esc(g.value),
                  display("open", open),
                  display("used", used),
                  display("available", open - used),
                  display("outside", sum("outside")),
                  display("utilization", open ? (used / open) * 100 : null),
                ]);
              }),
            ),
          )
        : ""
    }</section>`;
  }
  const explain = () => `<details class="work-details"><summary>How the office totals work</summary>
 <p>Production uses charges and signed adjustments. Collections use receipts less refunds. Both use recorded service dates and locations. Opening balances are excluded. Provider filters use the posted provider for money and the primary provider for visits. An unassigned payment stays unassigned.</p>
 <p>First visits use the first completed visit in the practice. Patients seen counts a person once per office, then once across the group. Booked fees are unposted estimates. A fee contributes once. Ratios use the group totals. A dash indicates a missing denominator or unavailable metric. Changes to percentages are shown in percentage points.</p>
 <p>Chair use counts occupied time inside published hours after closures, blocks and holds. It includes all providers and only appears for the full provider selection. Hours outside those windows stay separate. A negative amount has a red bar showing its magnitude.</p>
 <p>Targets use office goals for the selected provider scope. Partial months are prorated. A group target requires each applicable office to have a goal in the range. The practice-wide goal stays separate. Each date range uses the offices in the selected region today.</p></details>`;
  function paint() {
    const box = $("#region-result");
    if (!box || !result) return;
    const t = result.total;
    const tabs = [
      ["finance", "Financial"],
      ["visits", "Visits"],
      ...(!filter.provider ? [["chairs", "Chair use"]] : []),
      ["targets", "Targets"],
    ];
    box.innerHTML =
      summary([
        ["Net production", money(t.production), scopeName()],
        [
          "Net collections",
          money(t.collections),
          display("collectionRate", t.collectionRate) + " of production",
        ],
        ["Patients seen", t.patients, `${t.completed} completed visits`],
        filter.provider
          ? ["First visits", t.first, filter.provider]
          : [
              "Chair utilization",
              display("utilization", t.utilization),
              display("available", t.available) + " unfilled",
            ],
      ]) +
      ranks() +
      detail() +
      panel(
        "Office totals",
        tableRows(),
        actions(
          ...tabs.map(([k, title]) =>
            b(
              title,
              "region-page:" + k,
              filter.page === k ? "" : "secondary",
              `aria-pressed="${filter.page === k}"`,
            ),
          ),
        ),
      ) +
      actions(b("Print comparison", "region-print"), b("Export office totals", "region-csv")) +
      explain();
  }
  async function capacity(range, token) {
    const reply = await api(`insights/capacity?from=${range[0]}&to=${range[1]}`, undefined, "GET");
    if (reply.workspace_token !== token)
      throw Error("Practice data changed. Refresh before comparing office totals.");
    return reply.rows;
  }
  function draw() {
    if (!filter) filter = defaults();
    if (filter.period !== "custom") [filter.from, filter.to] = M.dates(localDate(), filter.period);
    const retired = !!filter.region && !active();
    const snapshot = state,
      epoch = window.enamelSessionEpoch,
      id = ++serial;
    const q = { ...filter };
    result = null;
    queueMicrotask(async () => {
      const box = $("#region-result");
      if (!box || serial !== id) return;
      const valid = () =>
        box.isConnected &&
        serial === id &&
        epoch === window.enamelSessionEpoch &&
        read() &&
        snapshot === state;
      try {
        if (retired)
          throw Error("This region has changed. Select a current region or reset the comparison.");
        M.check(q.from, q.to);
        const prior = M.prior(q.from, q.to, q.compare);
        if (prior) M.check(...prior);
        const capacityData = q.provider
          ? []
          : await Promise.all(
              [[q.from, q.to], ...(prior ? [prior] : [])].map((range) =>
                capacity(range, state.workspace_token),
              ),
            );
        if (!valid()) return;
        result = R.comparison(snapshot, q, capacityData, office.location, office.roomSite);
        paint();
      } catch (e) {
        if (valid()) box.innerHTML = notice(e.message);
      }
    });
    return `<section id="region-work">${toolbar(title, "Choose a measure, then select an office to review its months, providers and rooms.", actions(b("Reset comparison", "region-reset"), b("Refresh", "refresh")))}
      ${filters()}<div id="region-result" aria-live="polite">${notice("Matching room schedules with recorded activity…")}</div>
      ${
        series().length
          ? `<details class="work-details"><summary>Reporting region history</summary>${table(
              ["Name", "Version", "Saved by", "Offices at that time"],
              series()
                .slice()
                .reverse()
                .map((r) =>
                  row([
                    esc(r.name),
                    `#${r.id} · ${!r.active ? "Archived" : regions().some((a) => a.id === r.id) ? "Current" : "Earlier"}`,
                    esc(r.recorded_by?.name),
                    esc(r.offices.map((o) => o.name).join(", ")),
                  ]),
                ),
            )}</details>`
          : ""
      }</section>`;
  }
  section("Reports", "Practice reports", title, draw, read);
  async function current(signed, epoch) {
    const v = await api("access/activity", { active: false, workspace_token: signed });
    if (
      v.workspace_changed ||
      epoch !== window.enamelSessionEpoch ||
      signed !== state.workspace_token ||
      !read()
    )
      throw Error("Practice data changed. Refresh before saving office totals.");
  }
  async function prepared(fn) {
    const report = result,
      key = serial,
      token = state.workspace_token,
      epoch = window.enamelSessionEpoch;
    const verify = () => current(token, epoch);
    await verify();
    if (!report || key !== serial || report !== result || !$("#region-result")) return;
    return fn(verify);
  }
  action("region-print", () =>
    prepared((verify) => {
      const metric = filter.metric;
      paper(
        title,
        `<article><h2>Office comparison · ${esc(nameOf(metric))}</h2><p>${esc(label())}</p>${result.previous ? `<p>Compared with ${esc(result.previous.join(" – "))}. Differences are shown below the current totals.</p>` : ""}
    ${table(
      ["Office", nameOf(metric), "Previous", "Difference"],
      grouped().map((o) =>
        row([
          esc(o.name),
          display(metric, o.now.total[metric]),
          display(metric, o.prior?.total[metric]),
          display(metric, R.delta(o.now.total[metric], o.prior?.total[metric]), true),
        ]),
      ),
    )}
     ${tableRows()}<p>Distinct patients and percentages are recalculated for the group. A dash means unavailable. Monetary values in USD.</p></article>`,
        "",
        verify,
      );
    }),
  );
  action("region-csv", () =>
    prepared(() => {
      const keys = Object.keys(R.measures).filter((k) => !filter.provider || !nonregional(k));
      const labels = keys.map(
        (k) =>
          `${nameOf(k)}${R.measures[k][1] === "percent" ? " (%)" : R.measures[k][1] === "money" ? " (USD)" : ""}`,
      );
      const lines = [
        [
          "Region filter",
          "Provider filter",
          "Period",
          "Start",
          "End",
          "Office ID",
          "Office",
          ...labels,
        ],
      ];
      for (const o of [
        ...grouped(),
        {
          id: "",
          name: "Group total",
          now: { total: result.total },
          prior: result.prior ? { total: result.prior } : null,
        },
      ]) {
        for (const [kind, period, group] of [
          ["Current", result.span, o.now],
          ["Earlier", result.previous, o.prior],
        ]) {
          if (!group) continue;
          lines.push([
            scopeName(),
            filter.provider || "All providers",
            kind,
            ...period,
            o.id,
            o.name,
            ...keys.map((k) => R.exportValue(k, group.total[k])),
          ]);
        }
      }
      return download(`office-comparison-${filter.from}`, lines, "csv");
    }),
  );
})();

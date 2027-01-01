"use strict";
(() => {
  const {
    action,
    section,
    role,
    records: rows,
    byId: get,
    button: b,
    actions,
    summary,
    notice,
    download,
    note,
    dialog,
    select,
    go,
    remote,
    paper,
    facts,
    confirm,
    cents,
  } = workspace;
  const office = window.enamelOffice,
    M = enamelMetrics;
  const finance = () => role("admin", "billing", "read_only"),
    clinical = () => role("admin", "clinician", "read_only");
  const dateInput = (name, title, value) =>
    field(name, title, "date", value, 'required min="1900-01-01" max="9998-12-31"');
  const siteInput = (value, field = "site_id") =>
    select(
      field,
      "Office",
      [
        ["", "All locations"],
        [0, "Unassigned"],
        ...rows("office_sites").map((s) => [s.id, s.name]),
      ],
      value ?? "",
    );
  const unique = (items) => [...new Set(items.filter(Boolean))].sort();
  const providers = () =>
    unique([
      ...rows("providers").map((v) => v.name),
      ...rows("appointments").map((v) => v.provider),
      ...rows("ledger").map((v) => v.provider),
    ]);
  const label = (provider, id) =>
    [provider || "All providers", id === null ? "All locations" : office.siteName(id)].join(" · ");
  const providerInput = (selected) =>
    select("provider", "Provider", [["", "All providers"], ...providers()], selected);
  const siteId = (v) => (v === "" ? null : +v);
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
  const metrics = {
    production: "Net production",
    collections: "Net collections",
    completed: "Completed visits",
    first: "First visits",
    scheduled: "Open visits",
    forecast: "Booked fees",
    broken: "Broken visits",
    cancelled: "Cancellations",
  };
  const numeric = (k, v) =>
    ["production", "collections", "forecast"].includes(k) ? money(v) : Number(v).toLocaleString();
  const dateRange = (f, t) => (f === t ? f : `${f} – ${t}`);
  const range = (key = "month") => {
    const [from, to] = M.dates(localDate(), key);
    return { range: key, from, to };
  };
  const defaults = () => ({
    ...range(),
    provider: "",
    site_id: null,
    metric: "production",
    grouping: "auto",
    compare: "prior",
  });
  let scope = defaults(),
    drill = null,
    offset = 0,
    shown = "";
  function reset() {
    drill = null;
    offset = 0;
    shown = "";
  }
  function next(s) {
    scope = s;
    reset();
    render();
  }
  const chartReport = () => M.performance(state, scope, office.location);
  const saveable = () => role("admin", "billing");
  const shortcuts = () =>
    rows("report_views")
      .map(
        (r) =>
          `<span class="ins-shortcut">${b(r.name, "ins-shortcut:" + r.id, "secondary", `aria-pressed="${shown === r.name}"`)}${saveable() ? b("×", "ins-archive:" + r.id, "secondary", `aria-label="Remove ${esc(r.name)}"`) : ""}</span>`,
      )
      .join("");
  function filters() {
    return `<div class="panel ins-options"><div class="rcm-filters" id="ins-filters">${select("range", "Reporting period", periods, scope.range)}${dateInput("from", "From date", scope.from)}${dateInput("to", "Through date", scope.to)}${providerInput(scope.provider)}${siteInput(scope.site_id)}${select(
      "compare",
      "Compare with",
      [
        ["prior", "Prior period"],
        ["year", "Previous year"],
        ["off", "No comparison"],
      ],
      scope.compare,
    )}${b("Run report", "ins-run", "")}</div>${rows("report_views").length ? `<div class="rcm-commands"><span class="muted">My reports</span>${shortcuts()}</div>` : ""}</div>`;
  }
  document.addEventListener("change", ({ target }) => {
    if (!target.closest("#ins-filters")) return;
    if (["from", "to"].includes(target.name)) $("#ins-filters [name=range]").value = "custom";
    if (target.name === "range" && target.value !== "custom") {
      const values = range(target.value);
      for (const name of ["from", "to"]) $(`#ins-filters [name=${name}]`).value = values[name];
    }
  });
  function draft() {
    const fields = Object.fromEntries(
      [...document.querySelectorAll("#ins-filters [name]")].map((input) => [
        input.name,
        input.value,
      ]),
    );
    if (fields.range !== "custom") Object.assign(fields, range(fields.range));
    M.check(fields.from, fields.to);
    return { ...scope, ...fields, site_id: siteId(fields.site_id) };
  }
  action("ins-run", () => next(draft()));
  action("ins-shortcut", (id) => {
    const v = get("report_views", id);
    reset();
    shown = v.name;
    scope = {
      ...v.scope,
      ...(v.range === "custom" ? { from: v.from, to: v.to, range: v.range } : range(v.range)),
      compare: v.compare,
      metric: v.metric,
      grouping: v.grouping,
    };
    render();
  });
  action("ins-save", () => {
    const q = draft(),
      period = periods.find((p) => p[0] === q.range)[1];
    scope = q;
    reset();
    render();
    dialog(
      "Save personal report",
      field("name", "Report name", "text", "", 'required maxlength="100"') +
        note(
          `${label(q.provider, q.site_id)} · ${metrics[q.metric]} · ${period}. Relative periods roll forward automatically. A custom date range stays fixed.`,
        ),
      (d) => api("insights/views", { ...q, name: d.name }),
      "Save report",
    );
  });
  action("ins-archive", (id) => {
    const v = get("report_views", id);
    dialog(
      "Remove shortcut",
      confirm(`Remove “${v.name}” from my reports? The underlying data stays unchanged.`),
      () => api("insights/archive", { id: +id }),
      "Remove shortcut",
    );
  });
  function kpis(r) {
    return `<div class="ins-numbers">${Object.entries(metrics)
      .map(([k, title]) => {
        const cur = r.total[k],
          prev = r.previous?.[k],
          change = cur - prev;
        const after = r.previous
          ? `<span>${change > 0 ? "+" : ""}${esc(numeric(k, change))} vs ${esc(numeric(k, prev))}</span>`
          : "";
        return `<button type="button" data-work="ins-metric:${k}" aria-pressed="${scope.metric === k}" aria-label="${esc(title)}"><span>${esc(title)}</span><b>${esc(numeric(k, cur))}</b>${after}</button>`;
      })
      .join("")}</div>`;
  }
  action("ins-metric", (k) => next({ ...scope, metric: k }));
  const cap = (n, lo, hi) => Math.max(lo, Math.min(hi, n));
  function chart(r, print = false) {
    const k = scope.metric,
      values = r.series.map((i) => i.total[k]);
    let maximum = Math.max(0, ...values),
      minimum = Math.min(0, ...values);
    if (!maximum && !minimum) maximum = 1;
    const extent = maximum - minimum,
      bottom = (100 * -minimum) / extent;
    const length = r.series.length;
    const title = metrics[k] + " over time";
    const cols = r.series
      .map((p, i) => {
        const value = values[i],
          height = (Math.abs(value) * 100) / extent;
        const caption = dateRange(p.from, p.to) + " · " + numeric(k, value),
          pos = value < 0 ? bottom - height : bottom;
        const width = length <= 14 ? 47 : 24;
        return `<button type="button" class="ins-column" title="${esc(caption)}" aria-label="${esc(caption)}" data-work="ins-drill:${i}" aria-pressed="${drill?.series === i}" style="min-width:${width}px"><span class="ins-track"><span style="bottom:${cap(pos, 0, 100)}%;height:${height}%" class="ins-bar ${value < 0 ? "negative" : ""} ${!value ? "ins-zero" : ""}"></span></span><small>${length <= 14 || i === length - 1 || (length - i > 2 && i % Math.ceil(length / 12) === 0) ? esc(new Date(p.from + "T12:00").toLocaleDateString([], { month: "short", day: "numeric" })) : ""}</small></button>`;
      })
      .join("");
    const text = `${dateRange(scope.from, scope.to)} · ${label(scope.provider, scope.site_id)}`;
    const comparison = r.range ? ` · Compared with ${dateRange(...r.range)}` : "";
    return panel(
      esc(title),
      `<div class="body ins-chart"><div class="ins-caption">${esc(text + comparison)}</div>${print && length > 20 ? "" : `<div class="ins-plot"><div class="ins-y"><span>${esc(numeric(k, maximum))}</span><span>${esc(numeric(k, minimum))}</span></div><div class="ins-scroll"><div class="ins-bars" style="--baseline:${bottom}%">${cols}</div></div></div>`}${print ? "" : `<div class="ins-caption">Choose a bar to inspect its source rows.${values.every((n) => !n) ? " No recorded values for this measure." : ""}</div>`}</div>`,
      print
        ? ""
        : actions(
            select(
              "grouping",
              "Group by",
              [
                ["auto", "Automatic"],
                ["day", "Day"],
                ["week", "Week"],
                ["month", "Month"],
              ],
              scope.grouping,
              'id="ins-grain"',
            ),
            b("Source rows", "ins-drill:all"),
          ),
    );
  }
  document.addEventListener("change", ({ target }) => {
    if (target.id === "ins-grain") next({ ...scope, grouping: target.value });
  });
  function hits(f, k) {
    if (k === "production") return ["charge", "adjustment"].includes(f.kind);
    if (k === "collections") return ["payment", "refund"].includes(f.kind);
    return f[k] !== undefined && f[k] !== 0;
  }
  function drillItems(r) {
    if (!drill) return [];
    let set = r.items;
    if (drill.series !== null) set = r.series[drill.series]?.rows || [];
    if (drill.group) set = set.filter((v) => v[drill.group] === drill.value);
    return set.filter((f) => hits(f, scope.metric));
  }
  const patientLabel = (id) => patient(id)?.name || "Unknown patient";
  function sourceRows(r) {
    const lines = drillItems(r),
      k = scope.metric;
    const value = M.sum(lines)[k];
    const title =
      drill.series !== null
        ? dateRange(r.series[drill.series].from, r.series[drill.series].to)
        : drill.group === "site"
          ? office.siteName(drill.value)
          : drill.group
            ? drill.value || "Unassigned"
            : "All";
    const prev = offset > 0 ? b("Previous rows", "ins-skip:-1") : "",
      more = offset + 30 < lines.length ? b("Next rows", "ins-skip:1") : "";
    return `<div id="ins-detail">${panel(
      `${esc(title)} · ${esc(numeric(k, value))}`,
      `<div class="rcm-commands">${esc(metrics[k])} · ${lines.length} source rows ${prev}${more}</div>` +
        table(
          ["Date", "Patient", "Entry", "Provider and office", esc(metrics[k]), ""],
          lines
            .slice(offset, offset + 30)
            .map((f) =>
              row([
                esc(f.date),
                esc(patientLabel(f.patient)),
                `<b>${esc(f.kind)} #${f.id}</b><small>${esc(f.reason)}</small>`,
                `${esc(f.provider || "Unassigned")}<small>${esc(office.siteName(f.site))}${f.basis ? " · " + esc(f.basis) : ""}</small>`,
                esc(numeric(k, f[k])),
                b(f.source === "visit" ? "Schedule" : "Account", `ins-source:${f.source}:${f.id}`),
              ]),
            ),
        ),
      actions(b("Export source rows", "ins-export:source"), b("Hide rows", "ins-hide")),
    )}</div>`;
  }
  action("ins-source", (source, id) => {
    const item = get(source === "visit" ? "appointments" : "ledger", id);
    if (source === "visit") {
      day = item.start.slice(0, 10);
      scheduleProvider = "";
      scheduleRoom = "";
      scheduleMode = "day";
      office.clearScope();
      go("Schedule", "", item.patient_id);
    } else go("Account", "", item.patient_id);
  });
  function showDrill(data) {
    drill = data;
    offset = 0;
    render();
    $("#ins-detail")?.scrollIntoView({ block: "start" });
  }
  action("ins-drill", (val) => showDrill({ series: val === "all" ? null : +val }));
  action("ins-skip", (direction) => {
    offset += 30 * +direction;
    render();
    $("#ins-detail")?.scrollIntoView({ block: "start" });
  });
  action("ins-hide", () => {
    drill = null;
    render();
  });
  const heads = [
    "Production",
    "Collections",
    "Completed",
    "First visits",
    "Open visits",
    "Booked fees",
    "Broken",
    "Cancelled",
  ];
  const numbers = (t) => Object.keys(metrics).map((k) => numeric(k, t[k]));
  function crossTab(report, key) {
    const list = M.groups(report.items, (f) => f[key]);
    return panel(
      key === "provider" ? "By provider" : "By office",
      table(
        [key === "provider" ? "Provider" : "Office", ...heads],
        list.map((group, i) =>
          row([
            b(
              key === "site" ? office.siteName(group.value) : group.value || "Unassigned",
              `ins-group:${key}:${i}`,
            ),
            ...numbers(group.total).map(esc),
          ]),
        ),
      ),
    );
  }
  action("ins-group", (key, index) => {
    const group = M.groups(chartReport().items, (f) => f[key])[+index];
    showDrill({ series: null, group: key, value: group.value });
  });
  function goalPanel(r) {
    const g = r.goals,
      days = M.days(scope.from, scope.to),
      when =
        g.days < days
          ? `${g.days} of ${days} days have matching targets. Missing ${g.missing.join(", ")}.`
          : "Monthly targets are prorated by calendar days in the report.";
    const scores = ["production", "collections", "completed"]
      .map((k) => {
        const n = g[k],
          v = r.total[k],
          pct = n ? Math.round((v * 100) / n) : null;
        return `<div class="ins-goal"><strong>${esc(metrics[k])}</strong><span>${esc(numeric(k, v))} / ${n ? esc(numeric(k, n)) : "No target"}</span><progress max="100" value="${cap(pct || 0, 0, 100)}" aria-label="${esc(metrics[k])} toward target"></progress><b>${pct === null ? "—" : pct + "%"}</b></div>`;
      })
      .join("");
    return panel(
      "Progress toward goals",
      `<div class="body">${scores}<div class="ins-caption">${esc(when)}${g.missing.length ? " Zero targets appear as unset." : ""} ${esc(label(scope.provider, scope.site_id))}</div></div>`,
      b("Monthly goals", "ins-goals"),
    );
  }
  function scorePage() {
    queueMicrotask(() => {
      const scroll = $("#content .ins-scroll");
      if (!scroll) return;
      const selected = scroll.querySelector('[aria-pressed="true"]');
      scroll.scrollLeft = selected
        ? selected.offsetLeft - scroll.clientWidth / 2
        : scroll.scrollWidth;
    });
    const report = chartReport();
    const s = report.total;
    return (
      toolbar(
        "Practice performance",
        "Select a measure to update the chart. Use Source rows to inspect the selected measure.",
        actions(
          saveable() ? b("Save report", "ins-save") : "",
          b("CSV", "ins-export:series"),
          b("Print report", "ins-print"),
          b("Refresh", "refresh"),
        ),
      ) +
      filters() +
      kpis(report) +
      chart(report) +
      (drill ? sourceRows(report) : "") +
      goalPanel(report) +
      panel(
        "Collection detail",
        `<div class="body">${facts({ "Gross charges": money(s.charges), "Signed adjustments": money(s.adjustments), "Patient payments": money(s.patientPaid), "Insurance payments": money(s.payerPaid), Refunds: money(s.refunds), "Collections / production": s.production > 0 ? `${((100 * s.collections) / s.production).toFixed(1)}%` : "—", "Pending confirmation": s.unconfirmed, "Booked hours": (s.minutes / 60).toFixed(1) })}</div><details class="work-details"><summary>How this report counts work</summary>
 <p>Net production adds charges and signed adjustments. Collections subtract refunds from patient and payer payments. Entries use the service date, provider and office captured at posting. An unassigned payment stays unassigned.</p>
 <p>Actual visits use their start date, primary provider and room. The first completed visit for a patient counts once across the practice. Open visits exclude completed, broken and cancelled visits. Booked fees count linked, uncompleted planned and accepted procedures at most once on the earliest open appointment. This is a planning estimate.</p>
 <p>The preceding period has the same length. The previous year comparison matches calendar dates, using February 28 when the previous year lacked February 29.</p></details>`,
      ) +
      crossTab(report, "provider") +
      crossTab(report, "site")
    );
  }
  section("Reports", "Practice reports", "Performance", scorePage, finance);
  action("ins-print", () => {
    const r = chartReport();
    paper(
      "Practice performance",
      `<article><h2>Practice performance</h2>${chart(r, true)}${table(
        ["Measure", "Period", ...(r.previous ? ["Comparison"] : [])],
        Object.keys(metrics).map((k) =>
          row([
            esc(metrics[k]),
            esc(numeric(k, r.total[k])),
            ...(r.previous ? [esc(numeric(k, r.previous[k]))] : []),
          ]),
        ),
      )}<h3>Trend detail</h3>${table(
        ["Start", "Through", esc(metrics[scope.metric])],
        r.series.map((i) =>
          row([esc(i.from), esc(i.to), esc(numeric(scope.metric, i.total[scope.metric]))]),
        ),
      )}</article>`,
    );
  });
  action("ins-export", (what) => {
    const r = chartReport();
    if (what === "source")
      return download(
        "report-source",
        [
          [
            "Period date",
            "Patient ID",
            "Patient name",
            "Source",
            "ID",
            "Kind",
            "Description",
            "Provider",
            "Office",
            "Attribution",
            metrics[scope.metric],
          ],
          ...drillItems(r).map((f) => [
            f.date,
            f.patient,
            patientLabel(f.patient),
            f.source,
            f.id,
            f.kind,
            f.reason,
            f.provider,
            office.siteName(f.site),
            f.basis,
            f[scope.metric],
          ]),
        ],
        "csv",
      );
    return download(
      "practice-performance",
      [
        [
          "Start",
          "Through",
          "Provider",
          "Office",
          ...Object.entries(metrics).map(
            ([k, name]) =>
              name + (["forecast", "production", "collections"].includes(k) ? " (cents)" : ""),
          ),
        ],
        ...r.series.map((i) => [
          i.from,
          i.to,
          scope.provider || "All",
          scope.site_id === null ? "All" : office.siteName(scope.site_id),
          ...Object.keys(metrics).map((k) => i.total[k]),
        ]),
      ],
      "csv",
    );
  });
  let goalFilter = null;
  const applicable = () =>
    rows("performance_goals").filter((g) => g.month === goalFilter.month && M.same(g, goalFilter));
  function goalPage() {
    const q = (goalFilter ??= {
      month: scope.to.slice(0, 7) + "-01",
      provider: scope.provider,
      site_id: scope.site_id,
    });
    const versions = applicable();
    const list = rows("performance_goals").filter((g) => g.month === q.month);
    const lastSites = new Map(list.map((g) => [JSON.stringify(g.scope), g]));
    return (
      toolbar(
        "Monthly goals",
        "Choose an exact provider and location scope. A new version preserves the previous values.",
        actions(
          b("View performance", "ins-performance"),
          role("admin") ? b(versions.length ? "Revise goal" : "Set goal", "ins-goal", "") : "",
        ),
      ) +
      `<div id="ins-goals" class="panel"><div class="rcm-filters">${field("month", "Goal month", "month", q.month.slice(0, 7), 'required min="1900-01" max="9998-12"')}${providerInput(q.provider)}${siteInput(q.site_id)}${b("Apply filters", "ins-goal-filter")}</div></div>` +
      panel(
        `History · ${esc(q.month.slice(0, 7))} · ${esc(label(q.provider, q.site_id))}`,
        versions.length
          ? table(
              ["Revision", "Production", "Collections", "Completed", "Recorded by", "Note"],
              versions
                .toReversed()
                .map((v, i) =>
                  row([
                    esc(versions.length - i),
                    money(v.production_cents),
                    money(v.collections_cents),
                    esc(v.completed),
                    esc(v.recorded_by?.name) + `<small>${esc(date(v.created_at))}</small>`,
                    esc(v.note),
                  ]),
                ),
            )
          : notice("No target has been set for this month and scope."),
      ) +
      panel(
        "All targets for the month",
        table(
          ["Provider and office", "Production", "Collections", "Completed", ""],
          [...lastSites.values()].map((g) =>
            row([
              esc(label(g.scope.provider, g.scope.site_id)),
              money(g.production_cents),
              money(g.collections_cents),
              esc(g.completed),
              b("View history", `ins-goal-pick:${g.id}`),
            ]),
          ),
        ),
      )
    );
  }
  action("ins-goals", () => {
    goalFilter = {
      month: scope.to.slice(0, 7) + "-01",
      provider: scope.provider,
      site_id: scope.site_id,
    };
    go("Reports", "Goals");
  });
  section("Reports", "Practice reports", "Goals", goalPage, finance);
  function goalDraft() {
    const val = (name) => $(`#ins-goals [name=${name}]`).value;
    const month = val("month") + "-01";
    M.check(month, month);
    return { month, provider: val("provider"), site_id: siteId(val("site_id")) };
  }
  action("ins-performance", () => {
    const q = goalDraft();
    scope = {
      ...scope,
      from: q.month,
      to: M.add(M.shift(q.month, 1), -1),
      range: "custom",
      provider: q.provider,
      site_id: q.site_id,
    };
    reset();
    go("Reports", "Performance");
  });
  action("ins-goal-filter", () => {
    goalFilter = goalDraft();
    render();
  });
  action("ins-goal-pick", (id) => {
    goalFilter = { ...goalFilter, ...get("performance_goals", id).scope };
    render();
  });
  action("ins-goal", () => {
    const q = (goalFilter = goalDraft());
    render();
    const prior = applicable().at(-1);
    const amount = (k, title) =>
      field(
        k,
        title,
        "number",
        ((prior?.[k] || 0) / 100).toFixed(2),
        'required step=".01" min="0" max="100000000"',
      );
    dialog(
      prior ? "Revise monthly target" : "Set monthly target",
      note(
        `${q.month.slice(0, 7)} · ${label(q.provider, q.site_id)}. Set a target to zero to leave it unset.`,
      ) +
        amount("production_cents", "Production target ($)") +
        amount("collections_cents", "Collection target ($)") +
        field(
          "completed",
          "Completed visit target",
          "number",
          prior?.completed || 0,
          'min="0" max="1000000" required',
        ) +
        field(
          "note",
          prior ? "Reason for revision" : "Note",
          "textarea",
          "",
          prior ? "required" : "",
        ),
      (d) =>
        api("insights/goals", {
          ...q,
          production_cents: cents(d.production_cents, 10000000000),
          collections_cents: cents(d.collections_cents, 10000000000),
          completed: +d.completed,
          note: d.note,
          last_id: prior?.id ?? null,
        }),
      "Save target",
    );
  });
  let view = null,
    listing = null,
    gapPage = 0;
  const time = (s) => {
    const m = Math.floor(s / 60);
    return `${Math.floor(m / 60)}h ${m % 60}m`;
  };
  const util = (rec) => (rec.open ? `${((rec.used * 100) / rec.open).toFixed(1)}%` : "—");
  const capDefaults = () => ({
    from: localDate(),
    to: M.add(localDate(), 6),
    site_id: null,
    minimum: 30,
    room: "",
  });
  function capPage() {
    const q = (view ??= capDefaults());
    const rooms = unique([
      ...rows("operatories").map((s) => s.name),
      ...["appointments", "recurring_schedules", "schedules"].flatMap((k) =>
        rows(k).map((v) => v.operatory),
      ),
    ]);
    listing = null;
    return (
      toolbar(
        "Chair utilization",
        "Room time in published working windows. Provider time, room assignments and booking restrictions are checked when a visit is saved.",
        actions(b("Refresh", "refresh"), b("Print", "print")),
      ) +
      `<div class="panel"><div class="rcm-filters" id="ins-capacity">${dateInput("from", "First day", q.from)}${dateInput("to", "Last day", q.to)}${siteInput(q.site_id)}${select("room", "Room", [["", "Every chair"], ...rooms], q.room)}${select(
        "min",
        "Minimum gap",
        [5, 15, 30, 45, 60, 90, 120].map((n) => [n, n + " minutes"]),
        q.minimum,
      )}${b("Check capacity", "ins-cap", "")}</div></div>` +
      remote(`insights/capacity?from=${q.from}&to=${q.to}`, (data) => {
        listing = capacityRows(data.rows, q);
        return capacityTable();
      })
    );
  }
  section("Reports", "Practice reports", "Chair capacity", capPage);
  function capacityRows(items, q) {
    const filtered = items.filter(
      (i) =>
        (!q.room || q.room === i.room) &&
        (q.site_id === null || (office.roomSite(i.room, i.day) || 0) === q.site_id),
    );
    const total = (items) =>
      items.reduce(
        (a, item) => {
          for (const k of ["used", "open", "blocked", "booked", "outside"]) a[k] += item[k];
          return a;
        },
        { open: 0, used: 0, blocked: 0, booked: 0, outside: 0 },
      );
    const by = new Map(),
      gaps = [];
    for (const i of filtered) {
      const site = office.roomSite(i.room, i.day),
        key = JSON.stringify([site, i.room]);
      if (!by.has(key)) by.set(key, { room: i.room, site, rows: [] });
      by.get(key).rows.push(i);
      for (const gap of i.openings)
        if (gap.seconds >= q.minimum * 60) gaps.push({ ...gap, room: i.room, site });
    }
    gaps.sort((a, b) => a.from.localeCompare(b.from) || a.room.localeCompare(b.room));
    return {
      total: total(filtered),
      rooms: [...by.values()].map((r) => ({ ...r, ...total(r.rows) })),
      gaps,
    };
  }
  function capacityTable() {
    const { total: t, rooms, gaps } = listing;
    return (
      summary([
        ["Utilization", util(t), "Used / working time"],
        ["Working time", time(t.open), `${time(t.blocked)} blocked`],
        ["Booked inside", time(t.used), `${time(t.outside)} outside hours`],
        ["Available", time(t.open - t.used), `${gaps.length} gaps ≥ ${view.minimum} min`],
      ]) +
      panel(
        "Room detail",
        table(
          ["Chair", "Office", "Working", "Booked inside", "Outside", "Free", "Utilization"],
          rooms.map((r) =>
            row([
              esc(r.room),
              esc(office.siteName(r.site)),
              time(r.open),
              time(r.used),
              time(r.outside),
              time(r.open - r.used),
              util(r),
            ]),
          ),
        ),
      ) +
      `<div class="ins-caption">Overlapping shifts in one room count once. Published time excludes blockouts in that room. An empty chair may still need a provider. Hours outside published windows are shown separately.</div>` +
      panel(
        "Open chair time",
        gaps.length
          ? `<div id="ins-gaps">${gapTable()}</div>`
          : notice(
              "No matching free time. Check working hours in Manage or shorten the minimum gap.",
            ),
        b("Download gaps", "ins-gaps-csv"),
      )
    );
  }
  function gapTable() {
    const { gaps } = listing;
    gapPage = cap(gapPage, 0, Math.floor((gaps.length - 1) / 30));
    const n = gapPage * 30;
    return (
      `<div class="rcm-commands">${n + 1}–${Math.min(n + 30, gaps.length)} of ${gaps.length}${n ? b("Earlier", "ins-page:-1") : ""}${n + 30 < gaps.length ? b("Later", "ins-page:1") : ""}</div>` +
      table(
        ["Date", "Chair", "Start", "End", "Length", ""],
        gaps
          .slice(n, n + 30)
          .map((g, i) =>
            row([
              esc(g.from.slice(0, 10)),
              `${esc(g.room)}<small>${esc(office.siteName(g.site))}</small>`,
              esc(g.from.slice(11, 16)),
              g.to.slice(0, 10) !== g.from.slice(0, 10) ? "24:00" : esc(g.to.slice(11, 16)),
              time(g.seconds),
              role("admin", "clinician", "receptionist") &&
              g.to > localDate() + "T00:00" &&
              current()
                ? b("Draft visit", `ins-gap:${i + n}`)
                : "",
            ]),
          ),
      )
    );
  }
  action("ins-page", (delta) => {
    gapPage += +delta;
    $("#ins-gaps").innerHTML = gapTable();
  });
  action("ins-cap", () => {
    const val = (name) => $(`#ins-capacity [name=${name}]`).value;
    const from = val("from"),
      to = val("to");
    M.check(from, to);
    view = { from, to, room: val("room"), site_id: siteId(val("site_id")), minimum: +val("min") };
    gapPage = 0;
    render();
  });
  action("ins-gaps-csv", () =>
    download(
      "chair-openings",
      [
        ["Chair", "Office", "From", "To", "Seconds"],
        ...listing.gaps.map((g) => [g.room, office.siteName(g.site), g.from, g.to, g.seconds]),
      ],
      "csv",
    ),
  );
  action("ins-gap", async (index) => {
    const gap = listing?.gaps[+index];
    if (!gap || !current()) throw Error("Select an opening again.");
    const start = Math.ceil(Date.parse(gap.from + "Z") / 300000) * 300000;
    const end = start + view.minimum * 60000;
    if (end > Date.parse(gap.to + "Z"))
      throw Error(
        "This opening cannot fit a five-minute-aligned start. Choose a shorter duration.",
      );
    const room = rows("operatories").find((o) => o.name === gap.room);
    if (room?.active === false) throw Error("This room is archived.");
    await act("appointment");
    if (!$("#dialog").open) return;
    for (const [k, v] of Object.entries({
      start: new Date(start).toISOString().slice(0, 16),
      end: new Date(end).toISOString().slice(0, 16),
      operatory: gap.room,
      provider:
        room?.provider ||
        rows("schedules").find(
          (s) =>
            s.operatory === gap.room &&
            s.kind === "working" &&
            s.start <= gap.from &&
            s.end >= gap.from,
        )?.provider,
    })) {
      const el = $(`#fields [name=${k}]`);
      if (el && v) {
        el.value = v;
        el.dispatchEvent(new Event("change", { bubbles: true }));
      }
    }
    renderProviderTimeEditor();
    initializeProcedureTimingForm();
    $("#fields [name=reason]").focus();
  });
  let recallFilterState = null,
    treatmentPage = 0;
  const caseDefaults = () => ({
    from: M.add(localDate(), -89),
    to: localDate(),
    status: "all",
    q: "",
    minimum: 0,
    days: 0,
  });
  const localDay = (t) => {
    if (!t) return "";
    const d = new Date(t);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  function plans() {
    const f = (recallFilterState ??= caseDefaults());
    const { open, decisions } = M.treatment(state, localDay);
    const now = localDate(),
      matches = (v) =>
        [v.name, v.code, v.description, patientLabel(v.patient_id)]
          .join(" ")
          .toLowerCase()
          .includes(f.q.toLowerCase());
    const work = open
      .filter(
        (v) =>
          matches(v) &&
          v.fee_cents >= f.minimum &&
          M.days(v.date, now) > f.days &&
          (f.status === "all" || v.status === f.status || v.link === f.status),
      )
      .sort((a, b) => a.date.localeCompare(b.date) || b.fee_cents - a.fee_cents);
    const cohort = M.period(decisions, f.from, f.to),
      accepted = cohort.filter((c) => c.status === "accepted"),
      declined = cohort.filter((c) => c.status === "declined"),
      denom = accepted.length + declined.length;
    const due = decisions
      .filter((c) => ["presented", "deferred"].includes(c.status) && c.follow_up <= now)
      .sort((a, b) => a.follow_up.localeCompare(b.follow_up));
    return { f, work, due, cohort, accepted, declined, denom };
  }
  function followUp() {
    const { f, work, due, cohort, accepted, declined, denom } = plans(),
      n = 30;
    const amount = work.reduce((a, p) => a + p.fee_cents, 0);
    const start = n * Math.min(treatmentPage, Math.max(0, Math.ceil(work.length / n) - 1));
    const contact = (pid) =>
      role("admin", "clinician") ? b("Log contact", `contact:${pid}:0:treatment`) : "";
    const rowCase = (c) =>
      row([
        esc(c.date),
        person(patient(c.patient_id)),
        esc(c.name),
        badge(c.status) + (c.accepted ? `<small>${esc(money(c.accepted))}</small>` : ""),
        esc(["presented", "deferred"].includes(c.status) ? c.follow_up : c.decided || "—"),
        actions(b("Open case", `jump:Treatment:${c.patient_id}:Cases`), contact(c.patient_id)),
      ]);
    const head = ["Presented", "Patient", "Case", "Decision", "Follow-up or decision", ""];
    return (
      toolbar(
        "Treatment follow-up",
        "Review unbooked services and follow up on proposed care.",
        actions(b("Export worklist", "ins-plans"), b("Refresh", "refresh")),
      ) +
      summary([
        ["Unscheduled", work.length, "After filters"],
        ["Potential fees", money(amount), "Unbooked procedures"],
        ["Overdue or due", due.length, "Open case follow-ups"],
        [
          "Acceptance",
          denom ? `${Math.round((accepted.length * 100) / denom)}%` : "—",
          `${accepted.length} accepted · ${declined.length} declined`,
        ],
      ]) +
      panel(
        "Unscheduled treatment",
        `<div class="rcm-filters" id="ins-work">${field("q", "Patient, code or service", "search", f.q)}${select(
          "status",
          "Treatment filter",
          [
            ["all", "All open"],
            ["accepted", "Accepted"],
            ["planned", "Planned"],
            ["free", "Ready to book"],
            ["queue", "In queue"],
            ["recall", "In recall"],
          ],
          f.status,
        )}${field("minimum", "Minimum fee ($)", "number", f.minimum / 100, 'min="0" step="0.01"')}${field("days", "Days since creation", "number", f.days, 'min="0" max="36500"')}${b("Filter worklist", "ins-work", "")}</div>` +
          table(
            ["Patient", "Service", "Created", "Fee", "Status", ""],
            work
              .slice(start, start + n)
              .map((v) =>
                row([
                  person(patient(v.patient_id)),
                  `<b>${esc(v.code)}</b><small>${esc(v.description)}</small>`,
                  esc(v.date),
                  money(v.fee_cents),
                  badge(v.status) + (v.link !== "free" ? `<small>In ${esc(v.link)}</small>` : ""),
                  actions(
                    b("Treatment", `jump:Treatment:${v.patient_id}:`),
                    v.link === "free" && role("admin", "clinician")
                      ? b("Book visit", `ins-book:${v.id}`)
                      : "",
                    contact(v.patient_id),
                  ),
                ]),
              ),
          ) +
          `<div class="rcm-commands">${work.length ? `${start + 1}–${Math.min(work.length, start + n)} of ${work.length}` : ""}${start ? b("Earlier treatments", "ins-work-page:-1") : ""}${start + n < work.length ? b("More treatments", "ins-work-page:1") : ""}</div>`,
      ) +
      (due.length ? panel("Cases due for follow-up", table(head, due.map(rowCase))) : "") +
      panel(
        "Case acceptance",
        `<div class="rcm-filters" id="ins-cases">${dateInput("from", "Presented from", f.from)}${dateInput("to", "Presented through", f.to)}${b("Update cases", "ins-cases")}${b("Export cases", "ins-decisions")}</div><div class="body">${facts({ "Cases presented": cohort.length, "Final decisions": denom, "Accepted fees": money(accepted.reduce((total, c) => total + c.accepted, 0)), "Awaiting decision": cohort.filter((c) => ["presented", "deferred"].includes(c.status)).length })}<p class="muted">Acceptance counts accepted cases divided by accepted plus declined for the selected presentation dates, using the latest decisions. Fees include only the chosen option. The worklist and overdue cases are current across all dates.</p></div>` +
          table(head, cohort.toReversed().map(rowCase)),
      )
    );
  }
  section("Reports", "Practice reports", "Treatment follow-up", followUp, clinical);
  action("ins-work", () => {
    const val = (k) => $(`#ins-work [name=${k}]`).value;
    const days = Number(val("days"));
    if (!Number.isInteger(days) || days < 0 || days > 36500)
      throw Error("Choose a whole number of days.");
    recallFilterState = {
      ...recallFilterState,
      q: val("q").trim(),
      status: val("status"),
      minimum: cents(val("minimum") || "0"),
      days,
    };
    treatmentPage = 0;
    render();
  });
  action("ins-work-page", (change) => {
    treatmentPage = Math.max(0, treatmentPage + +change);
    render();
  });
  action("ins-cases", () => {
    const from = $("#ins-cases [name=from]").value,
      to = $("#ins-cases [name=to]").value;
    M.check(from, to);
    recallFilterState = { ...recallFilterState, from, to };
    render();
  });
  action("ins-plans", () =>
    download(
      "treatment-opportunities",
      [
        [
          "Patient ID",
          "Name",
          "Created",
          "Procedure ID",
          "Code",
          "Description",
          "Fee cents",
          "Status",
          "Link",
        ],
        ...plans().work.map((v) => [
          v.patient_id,
          patientLabel(v.patient_id),
          v.date,
          v.id,
          v.code,
          v.description,
          v.fee_cents,
          v.status,
          v.link,
        ]),
      ],
      "csv",
    ),
  );
  action("ins-decisions", () =>
    download(
      "treatment-decisions",
      [
        [
          "Patient ID",
          "Name",
          "Presented",
          "Case ID",
          "Case",
          "Decision",
          "Acceptance cents",
          "Decision date",
        ],
        ...plans().cohort.map((v) => [
          v.patient_id,
          patientLabel(v.patient_id),
          v.date,
          v.id,
          v.name,
          v.status,
          v.accepted,
          ["declined", "accepted"].includes(v.status) ? v.decided : "",
        ]),
      ],
      "csv",
    ),
  );
  action("ins-book", async (id) => {
    const p = plans().work.find((p) => p.id === +id && p.link === "free");
    if (!p || !role("admin", "clinician")) throw Error("Select a current treatment item.");
    day = localDate();
    office.clearScope();
    scheduleProvider = "";
    scheduleRoom = "";
    scheduleMode = "day";
    go("Schedule", "", p.patient_id);
    await act("appointment");
    const target = $("#appointment-procedures");
    if (!target || !$("#dialog").open) return;
    target.innerHTML = appointmentProcedures(patientId, [p.id]);
    $("#fields [name=reason]").value = p.description;
    await procedureTimingSelectionChanged();
  });
  window.addEventListener("enamel-logout", () => {
    scope = defaults();
    goalFilter = null;
    view = null;
    listing = null;
    gapPage = 0;
    recallFilterState = null;
    treatmentPage = 0;
    reset();
  });
})();

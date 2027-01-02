"use strict";
(() => {
  const {
    section,
    button: b,
    actions,
    action,
    select,
    remote,
    role,
    summary,
    paper,
    download,
    notice,
    records: recordsOf,
  } = workspace;
  const office = window.enamelOffice,
    M = enamelMetrics;
  const allowMoney = () => role("admin", "read_only", "billing");
  const canCheck = () => role("admin", "read_only", "clinician", "receptionist") && !!current();
  const title = "Provider workload";
  const modes = { coverage: "Coverage", activity: "Visit time", production: "Production" };
  const fields = {
    published: "Published",
    blocked: "Blocked",
    open: "Available",
    booked: "Booked",
    used: "In hours",
    outside: "Outside hours",
    treating: "Treating",
    visiting: "Visiting",
    completed: "Completed",
    held: "On hold",
    free: "Unfilled",
    overlap: "Overlap",
    broken: "Broken visits",
  };
  const amounts = {
    production: "Net production",
    hourly: "Per available hour",
    bookedHourly: "Per booked hour",
    unfilledValue: "Unfilled time estimate",
    brokenValue: "Broken time estimate",
  };
  const levels = {
    coverage: ["open", "used", "held", "free", "utilization"],
    activity: ["treating", "visiting", "completed", "broken", "outside", "overlap"],
    production: ["production", "hourly", "bookedHourly", "unfilledValue", "brokenValue"],
  };
  const label = (k) => fields[k] || amounts[k] || "Utilization";
  const name = "provider-load";
  const dayPeriod = () => ({
    from: localDate(),
    to: dayOffset(localDate(), 6),
    provider: "",
    site_id: null,
    minimum: 30,
    mode: "coverage",
    group: "provider",
    sort: "free",
  });
  let query = null,
    listing = null,
    gapRows = null,
    page = 0,
    selectedRows = null;
  function reset() {
    query = listing = gapRows = selectedRows = null;
    page = 0;
  }
  window.addEventListener("enamel-logout", reset);
  const hours = (n) =>
    `${Math.floor(n / 3600)}h ${String(Math.floor((n % 3600) / 60)).padStart(2, "0")}m${n % 60 ? ` ${n % 60}s` : ""}`;
  const format = (k, value) =>
    !Number.isFinite(value)
      ? "—"
      : k === "utilization"
        ? value.toFixed(1) + "%"
        : amounts[k]
          ? money(value)
          : hours(value);
  const fresh = () => listing && listing.workspace_token === state.workspace_token;
  const scope = () =>
    `${query.from} – ${query.to} · ${query.provider || "All providers"} · ${query.site_id === null ? "All offices" : office.siteName(query.site_id)}`;
  const empty = () => ({
    ...Object.fromEntries(Object.keys(fields).map((k) => [k, 0])),
    production: 0,
  });
  function add(target, row) {
    for (const k of [...Object.keys(fields), "production"]) {
      const next = target[k] + (row[k] || 0);
      if (!Number.isSafeInteger(next)) throw Error("Shorten the report range.");
      target[k] = next;
    }
  }
  function derived(row) {
    const estimate = (seconds, divisor) =>
      divisor > 0 ? Math.round((row.production * seconds) / divisor) : null;
    return {
      ...row,
      utilization: row.open ? (row.used / row.open) * 100 : null,
      hourly: estimate(3600, row.open),
      bookedHourly: estimate(3600, row.booked),
      unfilledValue: estimate(row.free, row.open),
      brokenValue: estimate(row.broken, row.open),
    };
  }
  function controls() {
    const q = query;
    const providers = [
      ...new Set(
        [
          ...(listing?.rows || []).map((r) => r.provider),
          ...recordsOf("providers").map((r) => r.name),
          ...recordsOf("schedules").map((r) => r.provider),
          ...recordsOf("recurring_schedules").map((r) => r.provider),
          ...recordsOf("appointments").flatMap((a) => [a.provider, a.secondary_provider]),
          ...(allowMoney() ? recordsOf("ledger").map((r) => r.provider) : []),
          q.provider,
        ].filter(Boolean),
      ),
    ].sort();
    return `<div class="panel"><div id="provider-load-controls" class="rcm-filters">
    ${field("from", "Workload from", "date", q.from, "required")}
    ${field("to", "Workload through", "date", q.to, "required")}
    ${select("site_id", "Workload office", [["", "All offices"], [0, "Unassigned"], ...recordsOf("office_sites").map((s) => [s.id, s.name + (s.active ? "" : " · Archived")])], q.site_id ?? "")}
    ${select("provider", "Provider name", [["", "All providers"], ...providers], q.provider)}
    ${select(
      "group",
      "Group time by",
      [
        ["provider", "Provider"],
        ["day", "Provider and day"],
      ],
      q.group,
    )}
    ${select(
      "minimum",
      "Minimum opening",
      [5, 10, 15, 20, 30, 45, 60, 90, 120].map((n) => [n, n + " minutes"]),
      q.minimum,
    )}
    ${select(
      "sort",
      "Order by",
      [
        ["free", "Most unfilled"],
        ["utilization", "Highest utilization"],
        ["booked", "Most booked"],
        ["broken", "Most broken time"],
        ["outside", "Most outside hours"],
        ["provider", "Provider name"],
      ],
      q.sort,
    )}
    </div></div>`;
  }
  function compute() {
    const selected = listing.rows.filter((r) => !query.provider || r.provider === query.provider);
    const groups = new Map(),
      sum = empty();
    function group(provider, day, values) {
      const key = JSON.stringify([provider, query.group === "day" ? day : ""]);
      if (!groups.has(key))
        groups.set(key, { provider, day: query.group === "day" ? day : "", ...empty() });
      add(groups.get(key), values);
      add(sum, values);
    }
    for (const r of selected) group(r.provider, r.day, r.seconds);
    let unassigned = 0;
    if (allowMoney()) {
      for (const r of M.filtered(
        M.period(
          M.sources({ ledger: state.ledger }, () => 0),
          query.from,
          query.to,
        ),
        query,
      )) {
        if (!r.production) continue;
        if (!r.provider) {
          unassigned += r.production;
          continue;
        }
        group(r.provider, r.date, { production: r.production });
      }
    }
    const gaps = selected
      .flatMap((r) => r.gaps.map((g) => ({ ...g, provider: r.provider, day: r.day })))
      .filter((g) => g.seconds >= query.minimum * 60)
      .sort((a, b) => a.from.localeCompare(b.from) || a.provider.localeCompare(b.provider));
    const sorted = [...groups.values()].map(derived).sort((a, b) => {
      const k = query.sort;
      if (k !== "provider" && a[k] !== b[k]) return (b[k] ?? -1) - (a[k] ?? -1);
      return a.provider.localeCompare(b.provider) || a.day.localeCompare(b.day);
    });
    return { groups: sorted, gaps, sum: derived(sum), unassigned };
  }
  function totals(rows, aggregate) {
    const keys = levels[query.mode];
    return table(
      ["Provider", ...keys.map(label)],
      [...rows, { ...aggregate, provider: "Selected totals" }].map((o) =>
        row([
          `<b>${esc(o.provider)}</b>${o.day ? `<small class="stock-sub">${esc(o.day)}</small>` : ""}`,
          ...keys.map((k) => esc(format(k, o[k]))),
        ]),
      ),
    );
  }
  function gaps() {
    const first = page * 20;
    const buttons = actions(
      first ? b("Earlier gaps", "provider-gaps:-1") : "",
      first + 20 < gapRows.length ? b("Later gaps", "provider-gaps:1") : "",
    );
    return panel(
      `Unfilled provider time · ${gapRows.length}`,
      notice(
        "A free provider may still need a chair or travel time. Check openings for the selected patient before scheduling.",
      ) +
        (gapRows.length
          ? table(
              ["Provider", "Date", "From", "Through", "Duration", "Availability"],
              gapRows
                .slice(first, first + 20)
                .map((g, i) =>
                  row([
                    esc(g.provider),
                    esc(g.day),
                    esc(g.from.slice(11, 16)),
                    g.to.slice(0, 10) === g.day ? esc(g.to.slice(11, 16)) : "Midnight",
                    hours(g.seconds),
                    canCheck() && g.day >= localDate() && Date.parse(g.to) > Date.now()
                      ? b("Check openings", `provider-check:${i + first}`)
                      : "—",
                  ]),
                ),
            )
          : notice("No matching unfilled intervals in this range.")),
      buttons,
    );
  }
  const explain = `<details class="work-details"><summary>How provider time is counted</summary>
 <p>Published hours combine overlapping working windows for the same provider. A provider block applies across chairs. An occupied room or room closure need not remove the provider’s other scheduled rooms. Available hours exclude provider blocks and periods when every scheduled chair is blocked or closed.</p>
 <p>Each five-minute segment marked for the treating or visiting provider counts toward their time. A blank pattern uses the whole visit. Hygiene appointments use the treating pattern for the hygienist. Occupied time counts once per provider. Overlaps are shown separately and treating time takes priority. A completed appointment contributes to booked time.</p>
 <p>Utilization is booked time inside available hours divided by available hours. Holds and unfilled time are shown separately. Broken time is the union of original provider segments for broken appointments. Cancelled appointments are omitted.</p>
 </details>`;
  function renderBody(model) {
    if (model.workspace_token !== state.workspace_token)
      return notice("Schedule information changed. Refresh to review the current hours.");
    listing = model;
    const report = compute(),
      s = report.sum;
    selectedRows = report;
    gapRows = report.gaps;
    queueMicrotask(() => {
      const wrap = $("#provider-load-controls");
      if (wrap && listing === model) wrap.parentElement.outerHTML = controls();
    });
    return (
      summary([
        ["Available", hours(s.open), `${hours(s.blocked)} blocked`],
        ["Booked", hours(s.booked), `${hours(s.outside)} outside hours`],
        ["Utilization", format("utilization", s.utilization), `${hours(s.used)} in hours`],
        ["Unfilled", hours(s.free), `${hours(s.held)} on hold`],
      ]) +
      panel(
        "Provider totals",
        totals(report.groups, s),
        actions(
          ...Object.entries(modes)
            .filter(([k]) => allowMoney() || k !== "production")
            .map(([k, title]) =>
              b(
                title,
                "provider-mode:" + k,
                query.mode === k ? "" : "secondary",
                `aria-pressed="${query.mode === k}"`,
              ),
            ),
        ),
      ) +
      (query.mode === "production"
        ? notice(
            `Production follows the posted provider and service date. ${money(report.unassigned)} without a provider is excluded from this selection. Estimates apply each row’s production per available hour to its unfilled and broken time. The total uses the group rate. These figures do not measure actual lost revenue.`,
          )
        : "") +
      actions(
        b("Print workload", "provider-print"),
        b("Export workload", "provider-csv"),
        b("Export free times", "provider-free"),
      ) +
      explain +
      `<div id="provider-gaps">${gaps()}</div>`
    );
  }
  function view() {
    query ??= dayPeriod();
    const q = query;
    selectedRows = gapRows = null;
    const head = toolbar(
      title,
      "Review time reserved for each provider across chairs, including shared visits.",
      actions(
        b("Today", "provider-range:today"),
        b("Next seven days", "provider-range:next"),
        b("Refresh", "refresh"),
      ),
    );
    try {
      M.check(q.from, q.to);
    } catch (e) {
      return head + controls() + notice(e.message);
    }
    return `<div id="provider-report">${head + controls() + remote(`insights/providers?from=${q.from}&to=${q.to}${q.site_id !== null ? "&site_id=" + q.site_id : ""}`, renderBody)}</div>`;
  }
  section("Reports", "Practice reports", title, view);
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (!el.closest("#provider-load-controls")) return;
    if (el.name === "site_id") query.site_id = el.value === "" ? null : Number(el.value);
    else if (el.name === "minimum") query.minimum = Number(el.value);
    else query[el.name] = el.value;
    page = 0;
    render();
  });
  action("provider-range", (mode) => {
    query.from = localDate();
    query.to = dayOffset(query.from, mode === "today" ? 0 : 6);
    page = 0;
    render();
  });
  action("provider-mode", (mode) => {
    if (mode === "production" && !allowMoney())
      throw Error("Financial reports require billing access.");
    query.mode = mode;
    page = 0;
    render();
  });
  action("provider-gaps", (delta) => {
    const target = page + Number(delta);
    if (target < 0 || target * 20 >= gapRows.length) return;
    page = target;
    $("#provider-gaps").innerHTML = gaps();
  });
  action("provider-check", (i) => {
    if (!canCheck() || !gapRows || !fresh()) throw Error("Refresh and select an available time.");
    const gap = gapRows[Number(i)];
    if (!gap || gap.day < localDate()) throw Error("Choose an upcoming gap.");
    const start = new Date(Math.ceil(Date.parse(gap.from + "Z") / 300000) * 300000)
      .toISOString()
      .slice(0, 16);
    if (Date.parse(start + "Z") + query.minimum * 60000 > Date.parse(gap.to + "Z"))
      throw Error("Try a shorter duration to fit the next five-minute start.");
    return window.enamelOpeningSearch.look(
      gap.provider,
      gap.day,
      query.site_id,
      start.slice(11),
      gap.to.slice(0, 10) === gap.day ? gap.to.slice(11, 16) : "",
      query.minimum,
    );
  });
  async function ready(callback) {
    const report = selectedRows,
      epoch = window.enamelSessionEpoch,
      token = listing?.workspace_token;
    const verify = async () => {
      if (
        !token ||
        epoch !== window.enamelSessionEpoch ||
        !fresh() ||
        (await api("access/activity", { active: false, workspace_token: token })).workspace_changed
      )
        throw Error("Refresh the workload before exporting or printing.");
    };
    await verify();
    if (
      epoch === window.enamelSessionEpoch &&
      report &&
      report === selectedRows &&
      $("#provider-report")
    )
      return callback(report, verify);
  }
  action("provider-print", () =>
    ready((r, verify) =>
      paper(
        title,
        `<article><h2>Provider workload · ${esc(modes[query.mode])}</h2><p>${esc(scope())}</p>${totals(r.groups, r.sum)}<p>Time is the union of this provider’s working or occupied intervals. Provider openings require a separate chair and availability check.</p>${query.mode === "production" ? "<p>Unfilled and broken time values are illustrations at the period’s hourly rate.</p>" : ""}</article>`,
        "",
        verify,
      ),
    ),
  );
  action("provider-csv", () =>
    ready((r) => {
      const labels = Object.keys(fields),
        financial = allowMoney() && query.mode === "production" ? Object.keys(amounts) : [];
      return download(
        `${name}-${query.from}`,
        [
          [
            "From",
            "Through",
            "Office",
            "Provider",
            "Day",
            ...labels.map((k) => fields[k] + " seconds"),
            "Utilization %",
            ...financial.map((k) => amounts[k] + " USD"),
          ],
          ...r.groups.map((o) => [
            query.from,
            query.to,
            query.site_id === null ? "All offices" : office.siteName(query.site_id),
            o.provider,
            o.day,
            ...labels.map((k) => o[k]),
            o.utilization?.toFixed(2) ?? "",
            ...financial.map((k) => (o[k] === null ? "" : o[k] / 100)),
          ]),
        ],
        "csv",
      );
    }),
  );
  action("provider-free", () =>
    ready((r) =>
      download(
        `${name}-gaps-${query.from}`,
        [
          ["Office", "Provider", "Start", "End", "Seconds"],
          ...r.gaps.map((g) => [
            query.site_id === null ? "All offices" : office.siteName(query.site_id),
            g.provider,
            g.from,
            g.to,
            g.seconds,
          ]),
        ],
        "csv",
      ),
    ),
  );
})();

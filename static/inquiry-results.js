"use strict";
(() => {
  const {
    section,
    role,
    button: b,
    action,
    select,
    actions,
    check,
    summary,
    notice,
    download,
    paper,
    go,
  } = workspace;
  const model = inquiryResults,
    inq = window.enamelProspects,
    title = "Inquiry results";
  const groups = {
    channel: "Channel",
    source: "Referral source",
    office: "Requested office",
    owner: "Current owner",
    original: "First owner",
    rule: "Routing rule",
    month: "Month received",
  };
  const buckets = {
    open: "Open inquiry",
    unbooked: "Needs first visit",
    booked: "Upcoming or in progress",
    completed: "Completed visit",
    closed: "Closed",
    duplicate: "Marked duplicate",
  };
  const responses = {
    met: "On target",
    late: "Answered late",
    overdue: "Past target",
    pending: "Within target window",
    recorded: "Logged without target",
    waiting: "Open without target",
    none: "No response logged before closure or registration",
  };
  const defaults = () => ({
    from: dayOffset(localDate(), -29),
    through: localDate(),
    group: "channel",
    channel: "",
    source: "",
    site: "",
    owner: "",
    stage: "",
    response: "",
    duplicates: false,
  });
  let filter = null,
    focus = "",
    selectedPage = 0;
  const percent = (value) => (value == null ? "—" : (100 * value).toFixed(1) + "%");
  const time = (n) =>
    n == null
      ? "—"
      : n < 1
        ? "<1 min"
        : n < 60
          ? `${+n.toFixed(1)} min`
          : `${Math.floor(n / 60)} h ${Math.floor(n % 60)} min`;
  const options = (items, key) =>
    [
      ...new Map(
        items.map((item) => {
          const { name, key: k } = model.group(item, key, inq.channels);
          return [k, k === "none" ? name : `${name} · #${k}`];
        }),
      ).entries(),
    ].sort((a, b) => a[1].localeCompare(b[1]));
  const name = (g) =>
    ["source", "owner", "original", "office"].includes(filter.group) && g.key !== "none"
      ? `${g.name} · #${g.key}`
      : g.name;
  function controls(items) {
    const f = filter;
    return `<div id="lead-options" class="rcm-filters">${field("from", "Received from", "date", f.from, "required")}${field("through", "Received through", "date", f.through, `max="${localDate()}" required`)}
   ${select("group", "Group by", Object.entries(groups), f.group)}
   ${select("channel", "Channel", [["", "All channels"], ...Object.entries(inq.channels)], f.channel)}
   ${select("site", "Office", [["", "All offices"], ...options(items, "office")], f.site)}
   ${select("source", "Source", [["", "All sources"], ...options(items, "source")], f.source)}
   ${select("owner", "Current owner", [["", "All owners"], ...options(items, "owner")], f.owner)}
   ${select("stage", "Progress", [["", "All stages"], ...Object.entries(buckets)], f.stage)}
   ${select("response", "First response", [["", "All responses"], ...Object.entries(responses)], f.response)}
   ${check("duplicates", "Include marked duplicates", f.duplicates ? "checked" : "")}${actions(b("Apply filters", "results-apply"), b("Reset", "results-reset"))}</div>`;
  }
  const definitions =
    "An inquiry counts once. Registered includes existing charts. Booked includes scheduled, active and completed linked visits. Completed requires completed status. Completion rate uses all included inquiries. Cancellations and scheduled visits past their end need review.";
  const responseNote =
    "First response runs from entry in Enamel to the first logged attempt or conversation, including nights and weekends. Target rate uses only responses with a target. Open requests past target and registrations without a logged response appear separately.";
  function stats(t) {
    const parts = [
      ["Inquiries", t.count, "In the selected period"],
      [
        "Registered",
        t.registered,
        `${t.newCharts} new · ${t.charts} distinct ${t.charts === 1 ? "chart" : "charts"}`,
      ],
      ["Booked", t.linked, `${t.recovered} after a cancellation or miss`],
      ["Completed", t.attended, `${percent(t.rate)} of inquiries`],
    ];
    return (
      summary(parts) +
      summary([
        ["Median first response", time(t.median), `${t.logged} with a response`],
        ["On target", percent(t.targetRate), `${t.met} of ${t.measured} measured`],
        ["Past target", t.overdue, `${t.pending} within target`],
        ["Needs first visit", t.nowUnbooked, `${t.missed} cancelled or missed`],
      ])
    );
  }
  function comparison(data, print = false) {
    if (!data.groups.length)
      return `<div class="body">${notice("No inquiries match the selected dates and filters.")}</div>`;
    return table(
      [
        groups[filter.group],
        "Inquiries",
        "Registered",
        "Booked",
        "Completed",
        "Completion",
        "Median reply",
        "On target",
      ],
      data.groups.map((g) => {
        const t = g.total;
        return row([
          print ? esc(name(g)) : b(name(g), `results-focus:${encodeURIComponent(g.key)}`),
          t.count,
          t.registered,
          t.linked,
          t.attended,
          `<div class="lead-track">${percent(t.rate)}<meter min="0" max="1" value="${t.rate}" aria-label="Completed visit rate"></meter></div>`,
          time(t.median),
          `${percent(t.targetRate)}<small class="inq-extra">${t.met} of ${t.measured}</small>`,
        ]);
      }),
    );
  }
  function detail(data) {
    const chosen = data.groups.find((x) => x.key === focus);
    const items = chosen?.items || data.entries;
    const n = 25;
    const page = Math.min(selectedPage, Math.max(0, Math.ceil(items.length / n) - 1));
    const buttons = actions(
      chosen ? b("All groups", "results-all") : "",
      page > 0 ? b("Previous", "results-page:" + (page - 1)) : "",
      items.length > (page + 1) * n ? b("Next", "results-page:" + (page + 1)) : "",
    );
    const body = items.slice(n * page, n * (page + 1)).map((r) => {
      const q = r.inquiry,
        contact = q.details.contact;
      const info = (text) => `<small class="inq-extra">${esc(text || "")}</small>`;
      return row([
        `<b>${esc(contact.name)}</b>${info(`Inquiry #${q.id} · ${q.received_on}`)}`,
        esc(inq.channels[q.channel]) + info(q.details.source?.name),
        esc(model.group(r, "owner").name),
        `${esc(responses[model.metric(r)])}${info(time(r.response.minutes))}`,
        `${esc(buckets[model.bucket(r)])}${info(r.reg ? (r.reg.created_chart ? "New chart" : "Existing chart") : `${inq.stages[q.status]} · ${q.next_on || inq.outcomes[q.events.at(-1)?.outcome] || ""}`)}`,
        `${r.reg ? esc(firstVisitsModel.stages[r.stage]) : "—"}${info(r.visit?.start.replace("T", " "))}`,
        actions(
          b("Inquiry", `welcome-open:${q.id}`),
          r.reg ? b("First visit", `first-review:${r.reg.id}`) : "",
        ),
      ]);
    });
    return items.length
      ? panel(
          `${chosen ? esc(name(chosen)) : "All groups"} · ${n * page + 1}–${n * page + body.length} of ${items.length}`,
          table(
            ["Inquiry", "Source", "Owner", "First response", "Progress", "Visit", "Review"],
            body,
          ),
          buttons,
        )
      : "";
  }
  const detailsLine = (data) =>
    [
      `${filter.from} through ${filter.through} · ${groups[filter.group]}`,
      filter.channel ? inq.channels[filter.channel] : "",
      filter.owner ? `Owner ${filter.owner}` : "",
      filter.site ? `Office ${filter.site}` : "",
      filter.source ? `Source ${filter.source}` : "",
      buckets[filter.stage],
      responses[filter.response],
      `${data.duplicates} marked duplicates in period ${filter.duplicates ? "included" : "excluded"}`,
    ]
      .filter(Boolean)
      .join(" · ");
  const lookup = () => model.report(firstVisitsModel.list(state), filter, inq.channels);
  function draw() {
    filter ??= defaults();
    const all = firstVisitsModel.list(state),
      r = model.report(all, filter, inq.channels);
    const buttons = r.entries.length
      ? actions(
          b("Refresh", "refresh"),
          b("Summary CSV", "results-csv"),
          b("Print summary", "results-print"),
        )
      : b("Refresh", "refresh");
    return `<div class="inq-host lead-results">${toolbar(title, "Group inquiries by the date received and follow current visit outcomes.", buttons)}
    ${controls(all)}${stats(r.total)}
    ${panel(
      "From first contact to completed visit",
      `<div class="body"><p>${esc(detailsLine(r))}</p><p>${esc(definitions)}</p><p>${esc(responseNote)}</p>
    ${notice(`${r.total.contacts} with a conversation · ${r.total.open} open inquiries · ${r.total.unrecorded} closed or registered without a logged response`)}</div>${comparison(r)}`,
    )}
    <div id="lead-drill">${detail(r)}</div></div>`;
  }
  section("Reports", "Practice reports", title, draw, () => role("admin", "receptionist"));
  action("results-open", () => go("Reports", title));
  action("results-apply", () => {
    const next = {};
    for (const key of Object.keys(filter)) {
      const el = $(`#lead-options [name=${key}]`);
      next[key] = el.type === "checkbox" ? el.checked : el.value;
    }
    if (!next.from || !next.through || next.from > next.through || next.through > localDate())
      throw Error("Select a valid range ending today or earlier.");
    if (next.stage === "duplicate") next.duplicates = true;
    filter = next;
    selectedPage = 0;
    focus = "";
    render();
  });
  action("results-reset", () => {
    filter = null;
    focus = "";
    selectedPage = 0;
    render();
  });
  const at = () => {
    render();
    $("#lead-drill")?.scrollIntoView({ block: "start" });
  };
  action("results-focus", (i) => {
    focus = decodeURIComponent(i);
    selectedPage = 0;
    at();
  });
  action("results-page", (i) => {
    selectedPage = +i;
    at();
  });
  action("results-all", () => {
    focus = "";
    selectedPage = 0;
    at();
  });
  action("results-print", () => {
    const r = lookup();
    paper(
      "Inquiry results",
      `<article class="lead-results"><h1>${title}</h1><p>${esc(detailsLine(r))}</p>${stats(r.total)}${comparison(r, true)}<p>${esc(definitions)}</p><p>${esc(responseNote)}</p></article>`,
    );
  });
  action("results-csv", () => {
    const report = lookup();
    const cols = [
      "Inquiries",
      "Registered",
      "New charts",
      "Distinct charts",
      "Currently booked incl completed",
      "Completed visits",
      "Completion rate",
      "Registered awaiting visit",
      "Cancelled or missed",
      "Recovered bookings",
      "Logged responses",
      "Conversations",
      "Median response minutes",
      "Responses on target",
      "Measured responses",
      "Open past target",
      "No response before closure or registration",
    ];
    function values(name, t) {
      return [
        detailsLine(report),
        name,
        t.count,
        t.registered,
        t.newCharts,
        t.charts,
        t.linked,
        t.attended,
        percent(t.rate),
        t.nowUnbooked,
        t.missed,
        t.recovered,
        t.logged,
        t.contacts,
        t.median === null ? "" : +t.median.toFixed(2),
        t.met,
        t.measured,
        t.overdue,
        t.unrecorded,
      ];
    }
    download(
      "inquiry-results",
      [
        ["Filters", groups[filter.group], ...cols],
        ...report.groups.map((g) => values(name(g), g.total)),
        values("All", report.total),
      ],
      "csv",
    );
  });
  window.addEventListener("enamel-logout", () => {
    filter = null;
    focus = "";
    selectedPage = 0;
  });
})();

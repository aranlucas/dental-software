"use strict";
(() => {
  const {
    section,
    role,
    action,
    button: b,
    actions,
    records,
    byId: get,
    go,
    summary,
    notice,
    select,
    download,
    paper,
    remote,
  } = workspace;
  const title = "Message results",
    editor = window.enamelCampaignEditor,
    channels = window.enamelCampaigns.names;
  const groups = {
    run: "Campaign",
    channel: "Channel",
    source: "Campaign source",
    month: "Approval month",
  };
  const status = {
    posted: "Posted to portal",
    exported: "Outside result due",
    delivered: "Reported delivered",
    failed: "Reported failed",
    not_sent: "Not sent",
    scheduled: "Scheduled",
    waiting: "Awaiting review",
    expired: "Expired",
    cancelled: "Cancelled",
    skipped: "Skipped",
  };
  const methods =
    "Count one recipient per approved list. The booking rate uses portal posts and reported outside deliveries. A booking goes to the latest preceding message across all campaigns, before filters. Outside timing starts when staff record success. These counts show activity after a message and cannot establish its cause.";
  const explanation =
    "Only newly created active visits within the chosen number of days count. Imported visits, earlier bookings, cancellations and missed visits are excluded. Fees come from services completed in those visits. Applied payments include patient and insurance receipts through today, less reversed allocations. Portal reads and replies require activity on the same conversation.";
  let query, report, focus, active, limit;
  const reset = () => {
    query = {
      from: dayOffset(localDate(), -29),
      through: localDate(),
      days: 30,
      run: "",
      source: "",
      site: "",
      channel: "",
      purpose: "",
      group: "run",
    };
    report = null;
    focus = null;
    active = "";
    limit = 50;
  };
  const period = () => `${query.from} – ${query.through} · ${query.days} days to book`;
  const pct = (r) => (r === null ? "—" : (100 * r).toFixed(1).replace(/\.0$/, "") + "%");
  const dateText = (s) => new Date(s).toLocaleString();
  const pair = (a, sub) => `<strong>${esc(a)}</strong><small>${esc(sub)}</small>`;
  function filters() {
    const runs = records("campaign_runs")
      .slice()
      .reverse()
      .map((r) => {
        const d = get("campaign_drafts", r.draft_id);
        return [r.id, `#${r.id} · ${editor.campaignName(d)}`];
      });
    const sources = window.enamelSources
      .latest()
      .filter((s) => s.kind === "campaign")
      .map((s) => [window.enamelSources.root(s), s.name]);
    return `<details class="mk-options" ${window.innerWidth > 700 ? "open" : ""}><summary>${esc(period())} · Filters</summary>
      <div class="rcm-filters" id="eng-filters">${field("from", "Approved from", "date", query.from, `max="${localDate()}"`)}
      ${field("through", "Through", "date", query.through, `max="${localDate()}"`)}
      ${select(
        "days",
        "Booking window",
        [7, 14, 30, 60, 90].map((n) => [n, n + " days"]),
        query.days,
      )}
      ${select("run", "Approved campaign", [["", "All campaigns"], ...runs], query.run)}
      ${select("source", "Campaign source", [["", "All sources"], ["0", "No linked source"], ...sources], query.source)}
      ${select("site", "Target office", [["", "All audiences"], ["all", "No office filter"], [0, "Unassigned"], ...records("office_sites").map((s) => [s.id, s.name])], query.site)}
      ${select("channel", "Channel", [["", "All channels"], ...Object.entries(channels)], query.channel)}
      ${select("purpose", "Purpose", [["", "All purposes"], ...Object.entries(editor.purposes)], query.purpose)}
      ${select("group", "Group by", Object.entries(groups), query.group)}
      ${actions(b("Update results", "eng-apply", ""), b("Reset", "eng-reset"))}</div></details>`;
  }
  const label = (g) => {
    const r = g.items[0];
    if (query.group === "run") return `${r.title} · v${r.version} · #${r.run_id}`;
    if (query.group === "source")
      return r.source ? `${r.source} · #${r.source_id}` : "No linked source";
    return channels[g.key] || g.key;
  };
  const count = (n, noun, plural = noun + "s") => `${n} ${n === 1 ? noun : plural}`;
  function overview(t) {
    return summary([
      [
        "Posted or delivered",
        `${t.reached} / ${t.approved}`,
        `${count(t.charts, "distinct patient")} approved`,
      ],
      [
        "Portal reads",
        pct(t.readRate),
        `${t.read} read · ${count(t.reply, "conversation")} with replies`,
      ],
      [
        "Booked after message",
        pct(t.conversion),
        `${count(t.bookedCharts, "patient")} · ${count(t.visits, "booking")}`,
      ],
      [
        "Completed fees",
        money(t.fees),
        `${money(t.applied)} applied · ${count(t.attended, "visit")}`,
      ],
    ]);
  }
  function comparison(print = false) {
    return table(
      [
        groups[query.group],
        "Posted or delivered",
        "Portal activity",
        "Booked",
        "Visits",
        "Fees",
        ...(print ? [] : [""]),
      ],
      report.groups.map((g, i) =>
        row([
          pair(
            label(g),
            query.group === "run" ? `Approved ${g.items[0].date}` : `${count(g.charts, "patient")}`,
          ),
          pair(
            `${g.reached} of ${g.approved}`,
            `${g.pending} pending outside · ${g.failed} failed`,
          ),
          pair(`${g.read} read · ${g.reply} replied`, `${count(g.posted, "post")}`),
          pair(pct(g.conversion), `${g.booked} of ${count(g.reached, "message")}`),
          pair(g.visits, `${g.attended} completed`),
          pair(money(g.fees), `${money(g.applied)} applied`),
          ...(print ? [] : [b("Details", "eng-view:" + i)]),
        ]),
      ),
    );
  }
  function breakdown(g) {
    return `<div class="eng-stats">${[
      ["Portal reads", `${g.read} of ${g.posted}`, pct(g.readRate)],
      ["Portal replies", `${g.reply} of ${g.posted}`, pct(g.replyRate)],
      [
        "Outside success",
        `${g.delivered} of ${g.delivered + g.failed} reported`,
        pct(g.outsideRate),
      ],
      ["Booked patients", `${g.bookedCharts} of ${g.charts} approved`, g.seenCharts + " attended"],
    ]
      .map(
        ([label, num, value]) =>
          `<div><small>${esc(label)}</small><strong>${esc(value)}</strong><small>${esc(num)}</small></div>`,
      )
      .join("")}</div>`;
  }
  function byGroup() {
    const t = report.all;
    return `${overview(t)}${panel("Results by " + groups[query.group].toLowerCase(), comparison(), actions(b("Preview totals", "eng-print"), b("Export totals", "eng-csv")))}
      <p class="mk-explain">${esc(`${t.open} booking windows still open · ${t.waiting} awaiting release · ${t.withdrawn} skipped, expired or stopped · ${t.pending} outside results due`)}</p>`;
  }
  const checks = {
    all: ["All recipients", () => true],
    unread: ["Portal unread", (r) => r.stage === "posted" && !r.seen],
    replied: ["Portal replies", (r) => r.reply],
    outside: ["Outside results due", (r) => r.stage === "exported"],
    failed: ["Failed delivery", (r) => r.stage === "failed"],
    booked: ["New booking", (r) => r.visits.length],
    attended: ["Attended", (r) => r.visits.some((v) => v.completed)],
    unbooked: ["No new booking", (r) => campaignMetrics.reached(r) && !r.visits.length],
    open: ["Window open", (r) => r.open],
  };
  function detail(g) {
    const chosen = active || "all";
    const items = g.items.filter(checks[chosen][1]);
    const rows = items.slice(0, limit).map((r) => {
      const name = get("patients", r.patient_id)?.name || "Unavailable";
      const activity = [
        r.seen ? `Read ${dateText(r.seen)}` : "",
        r.reply ? `${count(r.replies, "reply", "replies")} · First ${dateText(r.reply)}` : "",
      ]
        .filter(Boolean)
        .map((s) => `<small>${esc(s)}</small>`)
        .join("");
      const visits = r.visits
        .map(
          (
            v,
          ) => `<div class="eng-visit">${pair(v.start.replace("T", " · "), `Booked ${dateText(v.booked_at)}`)}
         <small>${v.completed ? `${count(v.services, "service")} · ${money(v.fees_cents)} fees · ${money(v.applied_cents)} applied` : "Upcoming or in progress"}</small>
         ${b("Visit #" + v.appointment_id, `eng-visit:${v.appointment_id}:${r.patient_id}`)}</div>`,
        )
        .join("");
      return row([
        pair(name, `Chart #${r.patient_id}`) + b("Chart", "eng-chart:" + r.patient_id),
        pair(r.title, `#${r.run_id} · ${channels[r.channel]}`) +
          b("Delivery", "eng-run:" + r.run_id),
        pair(status[r.stage], r.event_at ? dateText(r.event_at) : "") + activity,
        pair(
          r.window_ends ? (r.open ? "Open" : "Closed") : "—",
          r.window_ends ? `Until ${dateText(r.window_ends)}` : "",
        ),
        visits || (r.window_ends ? "No new bookings" : "—"),
      ]);
    });
    return `${toolbar(esc(label(g)), `${g.approved} approved · ${g.open} booking windows open`, b("Back to totals", "eng-back"))}${breakdown(g)}
      ${panel(
        "Recipient activity",
        `${rows.length ? table(["Patient", "Campaign", "Delivery", "Window", "Appointments"], rows) : notice("No matching recipients.")}${items.length > limit ? `<div class="body">${b("Show next 50", "eng-more")}</div>` : ""}`,
        `${select(
          "eng-activity",
          "Show",
          Object.entries(checks).map(([key, [label]]) => [key, label]),
          chosen,
          'id="eng-activity"',
        )}`,
      )}`;
  }
  function content() {
    let view;
    if (!report.rows.length)
      view = notice(
        "No approvals match these filters. Change the approval dates or choose another campaign.",
      );
    else view = focus === null ? byGroup() : detail(report.groups[focus]);
    return `<div id="eng-results">${view}<details class="mk-help"><summary>How message results work</summary><p>${esc(methods)}</p><p>${esc(explanation)}</p><p>Outside success compares reported deliveries to deliveries plus failed attempts. A pending worksheet is excluded until staff enter its outcome. The office filter refers to the audience selection.</p></details></div>`;
  }
  function show() {
    report = null;
    focus = null;
    active = "";
    limit = 50;
    if (!query) reset();
    const { from, through, days } = query;
    return `<div class="mk eng">${toolbar(title, "Portal and outside messages · Booking activity after delivery", actions(b("Patient campaigns", "eng-campaigns"), b("Acquisition costs", "eng-costs")))}${filters()}
       ${remote(
         "marketing/engagement",
         (data) => {
           report = { ...campaignMetrics.aggregate(data.rows, query), asOf: data.as_of };
           return content();
         },
         { from, through, days },
       )}</div>`;
  }
  function refresh() {
    $("#eng-results").outerHTML = content();
  }
  section("Reports", "Practice reports", title, show, () => role("admin"));
  action("eng-costs", () => go("Reports", "Campaign results"));
  action("eng-campaigns", () => editor.list());
  action("eng-open", (id) => {
    reset();
    if (id) {
      const run = get("campaign_runs", id);
      const at = new Date(run.created_at).toLocaleDateString("sv-SE");
      query.run = String(run.id);
      query.from = at;
      query.through = at;
    }
    go("Reports", title);
  });
  action("eng-apply", () => {
    const next = Object.fromEntries(
      [...document.querySelectorAll("#eng-filters [name]")].map((x) => [x.name, x.value]),
    );
    if (
      !next.from ||
      !next.through ||
      next.through > localDate() ||
      next.from > next.through ||
      next.through > dayOffset(next.from, 365)
    )
      throw Error("Choose up to 366 dates in order, ending by today.");
    query = { ...next, days: Number(next.days) };
    render();
  });
  action("eng-reset", () => {
    reset();
    render();
  });
  action("eng-view", (index) => {
    focus = Number(index);
    active = "";
    limit = 50;
    refresh();
  });
  action("eng-more", () => {
    limit += 50;
    refresh();
  });
  action("eng-back", () => {
    focus = null;
    refresh();
  });
  action("eng-visit", (id, pid) => window.enamelCalendar.openVisit(+id, +pid));
  action("eng-chart", (pid) => go("Patients", "Overview", +pid));
  action("eng-run", (id) => editor.showRun(id));
  document.addEventListener("change", (e) => {
    if (e.target.id === "eng-activity") {
      active = e.target.value;
      limit = 50;
      refresh();
      $("#eng-activity")?.focus();
    }
  });
  const context = () =>
    [
      query.run && "Campaign #" + query.run,
      channels[query.channel],
      editor.purposes[query.purpose],
      query.site &&
        (query.site === "all"
          ? "No office filter"
          : query.site === "0"
            ? "Unassigned"
            : "Office #" + query.site),
      query.source && "Source #" + query.source,
    ]
      .filter(Boolean)
      .join(" · ");
  action("eng-print", () =>
    paper(
      title,
      `<article class="mk"><h1>${title}</h1>
     <p>${esc(period())} · ${esc(dateText(report.asOf))}</p><p>${esc(context())}</p>
     ${overview(report.all)}${comparison(true)}<p>${esc(methods)}</p><p>${esc(explanation)}</p></article>`,
    ),
  );
  action("eng-csv", () =>
    download(
      "message-results",
      [
        [
          "Approved from",
          "Through",
          "Days",
          "Calculated",
          "Campaign filter",
          "Source filter",
          "Purpose filter",
          "Office filter",
          "Channel filter",
          "Group",
          "Group ID",
          "Approved",
          "Patients",
          "Portal posts",
          "Portal reads",
          "Threads with replies",
          "Replies",
          "Outside deliveries",
          "Outside failures",
          "Pending outside",
          "Awaiting release",
          "Stopped or expired",
          "Posted or delivered",
          "Booking windows open",
          "Messages with bookings",
          "Booking rate",
          "Patients booking",
          "Active bookings",
          "Visits completed",
          "Patients seen",
          "Gross cents",
          "Applied cents",
        ],
        ...report.groups.map((g) => [
          query.from,
          query.through,
          query.days,
          report.asOf,
          query.run,
          query.source,
          query.purpose,
          query.site,
          query.channel,
          query.group,
          g.key,
          g.approved,
          g.charts,
          g.posted,
          g.read,
          g.reply,
          g.replies,
          g.delivered,
          g.failed,
          g.pending,
          g.waiting,
          g.withdrawn,
          g.reached,
          g.open,
          g.booked,
          pct(g.conversion),
          g.bookedCharts,
          g.visits,
          g.attended,
          g.seenCharts,
          g.fees,
          g.applied,
        ]),
      ],
      "csv",
    ),
  );
  window.addEventListener("enamel-logout", () => {
    query = null;
    report = null;
    focus = null;
  });
})();

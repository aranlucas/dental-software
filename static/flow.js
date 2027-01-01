"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    actions,
    select,
    summary,
    action,
    records: rows,
    notice,
    paper,
    download,
  } = workspace;
  const M = checkoutReport,
    office = window.enamelOffice,
    financial = () => role("admin", "billing", "read_only");
  const labels = {
    phone: "Phone",
    email: "Email",
    visit: "Return visit",
    recare: "Recall booking",
  };
  const options = {
    pending: "Pending",
    existing: "Already covered",
    resolved: "Resolved at checkout",
    unknown: "No result",
    follow_up: "Follow-up task",
    declined: "Declined",
    unneeded: "Not needed",
    elsewhere: "Handled elsewhere",
    unresolved: "Still missing",
  };
  const stage = {
    checkout: "At checkout",
    closed: "Checked out",
    ready: "Ready",
    reopened: "Reopened",
  };
  const groupTypes = {
    day: "Date",
    provider: "Provider",
    room: "Room",
    site: "Office",
    owner: "Checkout staff",
  };
  const views = {
    all: "All completed visits",
    open: "Incomplete checkout",
    closed: "Checked out",
    exception: "Gaps at departure",
    follow: "Open follow-up tasks",
    long: "Over wait target",
    reopened: "Ever reopened",
  };
  const outcomes = { ...M.paymentOutcomes, unreviewed: "No review recorded" };
  const durationLabels = {
    wait: "Arrival to seating",
    chair: "Seating to completion",
    checkout: "Desk start to finish",
    total: "Arrival to dismissal",
  };
  const format = (n) => (Number.isFinite(n) ? `${Math.round(n * 10) / 10} min` : "—");
  const pct = (n) => (n === null ? "—" : `${Math.round(n * 1000) / 10}%`);
  const stamp = (t) => (t ? new Date(t).toLocaleString() : "");
  const initial = () => ({
    from: dayOffset(localDate(), -29),
    to: localDate(),
    site: "",
    provider: "",
    ownerId: "",
    room: "",
    group: "day",
    view: "all",
    limit: 15,
    review: "",
  });
  let criteria = null,
    page = 0,
    drill = null;
  const size = 30;
  window.addEventListener("enamel-logout", () => {
    criteria = null;
    page = 0;
    drill = null;
  });
  const list = () =>
    M.index({
      appointments: rows("appointments"),
      events: rows("visit_checkouts"),
      reviews: financial() ? rows("checkout_reviews") : null,
      patients: rows("patients"),
      tasks: rows("tasks"),
      site: office.location,
    });
  function report() {
    const all = list(),
      scope = M.select(all, criteria);
    const groups = M.groups(scope, criteria.group, criteria.limit);
    const data =
      drill === null
        ? scope
        : scope.filter(
            (x) => String(x[criteria.group === "owner" ? "ownerId" : criteria.group]) === drill,
          );
    return { all, data, groups, stats: M.aggregate(data, criteria.limit) };
  }
  const choice = (id, title, items, empty) =>
    select(id, title, empty ? [["", empty], ...items] : items, criteria[id]);
  function filters(all) {
    const members = [...new Map(all.map((v) => [v.ownerId, v.owner || "Unassigned"])).entries()];
    const unique = (key) => [...new Set(all.map((v) => v[key]))].sort();
    return `<div class="fl-controls" id="fl-controls">
     ${field("from", "Visits from", "date", criteria.from, "required")}${field("to", "Through", "date", criteria.to, "required")}
     ${choice(
       "site",
       "Office",
       unique("site").map((id) => [id, office.siteName(id)]),
       "All offices",
     )}
     ${choice("provider", "Provider", unique("provider"), "All providers")}
     ${choice("room", "Room", unique("room"), "All rooms")}
     ${choice("ownerId", "Checkout staff", members, "All staff")}
     ${choice("view", "Visit status", Object.entries(views))}
     ${financial() ? choice("review", "Account outcome", Object.entries(outcomes), "All outcomes") : ""}
     ${field("limit", "Wait target (min)", "number", criteria.limit, "required min=1 max=720 step=1")}
     ${choice("group", "Group by", Object.entries(groupTypes))}
     ${actions(b("Reset", "fl-reset"), b("Apply filters", "fl-apply", ""))}</div>`;
  }
  function main(stats) {
    const checks = M.steps.map((k) => {
      const s = stats.steps[k];
      return row([
        esc(labels[k]),
        s.existing,
        s.required,
        s.resolved,
        `<b>${pct(s.rate)}</b>`,
        s.incomplete,
        s.follow,
      ]);
    });
    const times = Object.entries(durationLabels).map(([k, title]) => {
      const s = stats.times[k];
      return row([title, s.count, format(s.median), format(s.p90)]);
    });
    return (
      summary([
        ["Checkout rate", pct(stats.rate), `${stats.closed} of ${stats.total} visits`],
        ["Open handoffs", stats.total - stats.closed, `${stats.reopened} ever reopened`],
        [
          "Median wait",
          format(stats.times.wait.median),
          `${stats.times.wait.over} over ${criteria.limit} min`,
        ],
        ["Open tasks", stats.open, "From checkout follow-up"],
      ]) +
      panel(
        "What changed at the desk",
        table(
          [
            "Item",
            "Already covered",
            "Missing at start",
            "Resolved",
            "Resolution rate",
            "Gaps at exit",
            "Follow-ups",
          ],
          checks,
        ) +
          `<div class="fl-tip">Closed visits only. Rates use gaps present at the first desk handoff in the current cycle. A newly missing detail counts at exit. A follow-up task keeps that gap visible.</div>`,
      ) +
      `<div class="fl-pair">${panel("Time in practice", table(["Interval", "Visits", "Median", "90th percentile"], times) + `<div class="fl-tip">Only valid start and end times count. Wait means arrival to seating.</div>`)}
      ${financial() ? panel("Account reviews", `<div class="body fl-review"><strong>${stats.reviewed} of ${stats.total}</strong><p>Completed visits with a recorded review.</p><p class="muted">The last recorded outcome is shown for each appointment. Check the live queue for later account changes. Payments may cover several visits.</p></div>`) : ""}</div>`
    );
  }
  const groupName = (group) =>
    criteria.group === "site" ? office.siteName(Number(group.id)) : group.name;
  function comparisons(groups, interactive = true) {
    if (!groups.length) return "";
    const body = groups.map((g, i) => {
      const s = g.summary,
        rate = pct(s.rate);
      return row([
        interactive
          ? b(groupName(g), `fl-group:${i}`, String(g.id) === drill ? "" : "secondary")
          : esc(groupName(g)),
        s.total,
        s.closed,
        `<div class="fl-rate"><meter min="0" max="1" value="${s.rate ?? 0}" aria-label="${esc(groupName(g))} checkout rate">${rate}</meter><b>${rate}</b></div>`,
        format(s.times.wait.median),
        s.times.wait.over,
        s.open,
        ...(financial() ? [s.reviewed] : []),
      ]);
    });
    return panel(
      `Compare by ${groupTypes[criteria.group].toLowerCase()}`,
      table(
        [
          groupTypes[criteria.group],
          "Visits",
          "Checked out",
          "Rate",
          "Median wait",
          "Long waits",
          "Open tasks",
          ...(financial() ? ["Reviews"] : []),
        ],
        body,
      ),
      drill !== null && interactive ? b("All groups", "fl-group") : "",
    );
  }
  const reasons = (v) =>
    M.steps
      .filter(
        (k) => v.endChecks[k] === false || v.result[k] === "resolved" || v.result[k] === "pending",
      )
      .map((k) => `${labels[k]} · ${options[v.result[k]]}`);
  function details(data) {
    const count = data.length;
    page = Math.min(page, Math.max(0, Math.ceil(count / size) - 1));
    const start = page * size;
    const items = data.slice(start, start + size).map((v) =>
      row([
        `<b>${esc(v.name)}</b><small>${esc(v.start.slice(0, 16).replace("T", " "))} · #${v.id}</small><small>${esc([v.provider, v.room].join(" · "))}</small>`,
        `${stage[v.stage]}<small>${esc(v.owner)}</small>`,
        (reasons(v)
          .map((s) => `<p>${esc(s)}</p>`)
          .join("") || "—") + (v.open ? `<small>${v.open} open tasks</small>` : ""),
        format(v.wait),
        ...(financial() ? [`${outcomes[v.review]}<small>${esc(v.reviewer)}</small>`] : []),
        b("View visit", `dp-view:${v.id}`),
      ]),
    );
    return panel(
      `Visits · ${start + 1}–${start + items.length} of ${count}`,
      table(
        ["Visit", "Handoff", "Results", "Wait", ...(financial() ? ["Account"] : []), "Open"],
        items,
      ),
      actions(
        start > 0 ? b("Previous", "fl-page:-1") : "",
        start + size < count ? b("Next", "fl-page:1") : "",
      ),
    );
  }
  function scopeText(groups) {
    const named = groups.find((g) => String(g.id) === drill);
    const staff =
      criteria.ownerId !== ""
        ? rows("team").find((u) => u.id === +criteria.ownerId)?.name ||
          (+criteria.ownerId === 0 ? "Unassigned" : `Staff #${criteria.ownerId}`)
        : "";
    return [
      criteria.from + " – " + criteria.to,
      views[criteria.view],
      named && groupName(named),
      criteria.site !== "" && office.siteName(+criteria.site),
      criteria.room,
      criteria.provider,
      staff,
      financial() && outcomes[criteria.review],
    ]
      .filter(Boolean)
      .join(" · ");
  }
  function draw() {
    criteria ??= initial();
    const { all, data, groups, stats } = report();
    return `<div class="fl-page">${toolbar("Checkout report", "Completed appointments and the most recent checkout cycle.", actions(b("Refresh", "refresh"), data.length ? b("Print summary", "fl-print") : "", data.length ? b("Export visits", "fl-export", "") : ""))}
      ${filters(all)}<div class="fl-scope">${esc(scopeText(groups))}${drill !== null ? b("Clear group", "fl-group") : ""}</div>
      ${data.length ? main(stats) : notice("No completed visits match the applied filters.")}
      ${comparisons(groups)}${data.length ? details(data) : ""}</div>`;
  }
  section("Reports", "Practice reports", "Checkout report", draw);

  document.addEventListener("input", (e) => {
    if (!e.target.closest?.("#fl-controls")) return;
    const banner = $(".fl-scope");
    if (!banner || banner.hasAttribute("data-dirty")) return;
    banner.setAttribute("data-dirty", "");
    banner.textContent = "Apply your filter changes before opening or exporting results.";
    for (const btn of document.querySelectorAll(".fl-page button[data-work]")) {
      if (!btn.closest("#fl-controls") && btn.dataset.work !== "refresh") btn.disabled = true;
    }
  });
  action("fl-reset", () => {
    criteria = initial();
    drill = null;
    page = 0;
    render();
  });
  action("fl-group", (index) => {
    drill = index === undefined ? null : String(report().groups[Number(index)].id);
    page = 0;
    render();
  });
  action("fl-apply", () => {
    const next = initial();
    for (const field of $("#fl-controls").querySelectorAll("input,select")) {
      if (!field.reportValidity()) return;
      next[field.name] = field.type === "number" ? Number(field.value) : field.value;
    }
    if (next.from > next.to) throw Error("Choose an end date on or after the start.");
    criteria = next;
    page = 0;
    drill = null;
    render();
  });
  action("fl-page", (n) => {
    page = Math.max(0, page + Number(n));
    render();
    $(".fl-page .panel:last-child")?.scrollIntoView({ block: "start" });
  });
  action("fl-print", () => {
    const { groups, stats } = report();
    paper(
      "Checkout report",
      `<article class="fl-paper"><h2>Checkout report</h2><p>${esc(scopeText(groups))}</p>${main(stats)}${drill === null ? comparisons(groups, false) : ""}<p>Fictional practice · Summary excludes patient names.</p></article>`,
    );
  });
  action("fl-export", async () => {
    const { data } = report();
    const head = [
      "Visit",
      "Date",
      "Time",
      "Patient ID",
      "Patient",
      "Office",
      "Provider",
      "Room",
      "Stage",
      "Checkout staff",
      "Finished",
      "Ever reopened",
      ...M.steps.map((k) => labels[k]),
      "Open tasks",
      "All tasks",
      ...Object.values(durationLabels).map((d) => d + " (min)"),
      ...(financial() ? ["Recorded account outcome", "Reviewer", "Review date"] : []),
    ];
    const lines = data.map((v) => [
      v.id,
      v.day,
      v.start.slice(11, 16),
      v.pid,
      v.name,
      office.siteName(v.site),
      v.provider,
      v.room,
      stage[v.stage],
      v.owner,
      stamp(v.finishedAt),
      v.reopened ? "Yes" : "No",
      ...M.steps.map((k) => options[v.result[k]]),
      v.open,
      v.tasks,
      ...Object.keys(durationLabels).map((k) => (v[k] === null ? "" : Math.round(v[k] * 10) / 10)),
      ...(financial() ? [outcomes[v.review], v.reviewer, stamp(v.reviewedAt)] : []),
    ]);
    await download(`checkout-${criteria.from}-${criteria.to}`, [head, ...lines], "csv");
  });
})();

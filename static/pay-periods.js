"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    confirm,
    actions,
    requestId,
    notice,
    note,
    select,
    dialog,
    check,
    paper,
    summary,
    download,
    remote,
  } = workspace;
  const admin = () => role("admin");
  const base = "workforce/periods/";
  const cycles = {
    weekly: "Weekly",
    biweekly: "Every two weeks",
    twice_monthly: "Twice a month",
    monthly: "Monthly",
    single: "One period with specific dates",
  };
  const statuses = {
    submitted: "Needs approval",
    ready: "Ready to submit",
    returned: "Returned",
    reopened: "Reopened",
    resolve: "Open items",
    missing: "No entry for schedule",
    other_dates: "Other card dates",
    upcoming: "In progress or future",
    approved: "Approved",
    empty: "No activity",
  };
  const range = (p) => `${p.from} – ${p.to}`;
  const periodLabel = (p) => `${range(p)} · Pay ${p.pay_date}`;
  const activeMatch = (m) => m.pay_calendar.find((p) => p.from === m.from && p.to === m.to);
  const clock = (seconds) =>
    `${Math.floor(seconds / 3600)}h ${String(Math.floor(seconds / 60) % 60).padStart(2, "0")}m${seconds % 60 ? ` ${seconds % 60}s` : ""}`;
  let data = null,
    current = null,
    status = "",
    draft = null,
    review = null,
    req = null;
  const clear = () => {
    data = current = review = draft = req = null;
    status = "";
  };
  window.addEventListener("enamel-logout", clear);
  const selectPeriod = (name, label, list, choice, free = false) =>
    select(
      name,
      label,
      [...(free ? [["", "Custom date range"]] : []), ...list.map((p) => [p.from, periodLabel(p)])],
      choice?.from || "",
    );
  function switcher(m) {
    if (!m.pay_calendar?.length) return "";
    const match = activeMatch(m),
      index = m.pay_calendar.indexOf(match);
    return `<div class="rcm-filters wf-filters pay-switcher">${selectPeriod("published_period", "Published pay period", m.pay_calendar, match, true)}${index > 0 ? b("Previous period", "pay-skip:-1") : ""}${index >= 0 && index + 1 < m.pay_calendar.length ? b("Next period", "pay-skip:1") : ""}${match ? `<span>Planned pay date <b>${esc(match.pay_date)}</b></span>` : ""}${admin() ? b("Team progress", "pay-board") : ""}</div>`;
  }
  window.enamelPayPeriods = { switcher, match: activeMatch };
  action("pay-board", () => {
    const from = document.querySelector('[name="published_period"]')?.value;
    current = from ? { from } : null;
    status = "";
    review = draft = null;
    workspace.go("Manage", "Pay periods");
  });
  const filtered = () => data.team.filter((p) => !status || p.status === status);
  function teamTable(list, print = false) {
    if (!list.length) return notice("No team member matches this status.");
    return table(
      ["Team member", "Time card", "Scheduled", "Paid work", "Paid leave", "Review"],
      list.map((p) =>
        row([
          `<b>${esc(p.name)}</b>${p.active ? "" : "<small class='stock-sub'>Inactive</small>"}`,
          `<b>${esc(statuses[p.status])}</b>${p.pending || p.open ? `<small class="stock-sub">${p.pending} pending · ${p.open} open</small>` : ""}${p.cards
            .filter((c) => !c.match)
            .map((c) => `<small class="stock-sub">${esc(range(c))} · ${esc(c.status)}</small>`)
            .join("")}`,
          clock(p.scheduled_seconds),
          clock(p.work_seconds),
          clock(p.leave_seconds),
          print
            ? clock(p.work_seconds + p.leave_seconds)
            : actions(
                b("Open card", `pay-open:${p.staff_id}`),
                ...p.cards
                  .filter((c) => !c.match)
                  .map((c) => b(`Review #${c.id}`, `pay-open:${p.staff_id}:${c.id}`)),
              ),
        ]),
      ),
    );
  }
  function board(m) {
    data = m;
    const p = m.selected;
    current = p;
    if (!p)
      return notice(
        "Publish the first set of dates to show the team calendar. Existing cards can still be reviewed in Time cards.",
      );
    const list = filtered(),
      count = (key) => m.team.filter((r) => r.status === key).length;
    const total = m.team.reduce((n, p) => n + p.work_seconds + p.leave_seconds, 0);
    return `<section id="pay-board">
      <div class="rcm-filters wf-filters pay-switcher">${selectPeriod("pay_period", "Pay period", m.periods, p)}${select("pay_status", "Card status", [["", "All statuses"], ...Object.entries(statuses).map(([k, l]) => [k, `${l} (${count(k)})`])], status)}${b("Print progress", "pay-print")}${b("Export progress", "pay-export")}</div>
      ${summary([
        [
          "Planned pay date",
          p.pay_date,
          cycles[p.cycle] + (p.adjusted ? " · Adjusted for weekend" : ""),
        ],
        ["Paid time", clock(total), "Work and leave · all staff"],
        ["Awaiting approval", count("submitted"), `${count("approved")} approved`],
        [
          "Needs attention",
          count("missing") +
            count("resolve") +
            count("other_dates") +
            count("returned") +
            count("reopened"),
          "Open, missing, overlapping or unlocked",
        ],
      ])}
      ${panel(`Team progress · ${esc(range(p))}`, teamTable(list), b("Withdraw dates", "pay-remove"))}
      <details class="work-details"><summary>Published calendar · ${m.periods.length}</summary>
      ${dateRows(m.periods, true)}</details></section>`;
  }
  function dateRows(dates, jump = false) {
    return table(
      ["From", "Through", "Planned pay", "Frequency", jump ? "Review" : "Weekend"],
      dates.map((p) =>
        row([
          p.from,
          p.to,
          `<b>${esc(p.pay_date)}</b>`,
          esc(cycles[p.cycle]),
          jump ? b("Select period", `pay-select:${p.from}`) : p.adjusted ? "Adjusted" : "—",
        ]),
      ),
    );
  }
  function history() {
    return data.history.length
      ? `<details class="work-details"><summary>Calendar history · ${data.history.length}</summary>${table(
          ["Recorded", "Administrator", "Change", "Dates", "Reason"],
          data.history.map((event) =>
            row([
              esc(event.created_at?.slice(0, 16).replace("T", " ")),
              esc(event.who),
              esc(`${event.action} ${event.dates}`),
              esc(range(event)),
              esc(event.reason),
            ]),
          ),
        )}</details>`
      : "";
  }
  function show() {
    const ticket = current?.series_id ? current : null,
      from = current?.from;
    return (
      toolbar(
        "Pay periods",
        "Plan dates and review individual time cards. No payments are sent.",
        actions(b("Refresh calendar", "pay-refresh"), b("Add periods", "pay-add", "")),
      ) +
      remote(
        base + "team",
        (m) => {
          if (
            !ticket &&
            from &&
            m.periods.some((p) => p.from === from) &&
            m.selected?.from !== from
          ) {
            current = m.periods.find((p) => p.from === from);
            queueMicrotask(render);
            return notice("Opening selected period…");
          }
          return board(m) + history();
        },
        { period: ticket },
      ) +
      preview()
    );
  }
  section("Manage", "Practice setup", "Pay periods", show, admin);
  action("pay-open", (staff, id) => {
    const p = data.team.find((r) => r.staff_id === Number(staff));
    const span = id ? p.cards.find((c) => c.id === Number(id)) : data.selected;
    window.enamelWorkCard.open(span.from, span.to, staff);
  });
  function jump(from) {
    current = data.periods.find((p) => p.from === from) || null;
    status = "";
    review = draft = null;
    render();
  }
  action("pay-select", jump);
  action("pay-refresh", () => {
    clear();
    render();
  });
  document.addEventListener("change", (e) => {
    if (e.target.name === "pay_period") jump(e.target.value);
    if (e.target.name === "pay_status") {
      status = e.target.value;
      render();
    }
    if (["pay_cycle", "pay_weekday"].includes(e.target.name)) toggleSplit();
  });
  action("pay-print", () => {
    paper(
      "Time card progress",
      `<article><h2>Time card progress</h2><p>${esc(periodLabel(data.selected))} · ${esc(statuses[status] || "All statuses")}</p>${teamTable(filtered(), true)}<p>Review column shows paid work plus leave. Planned dates only.</p></article>`,
    );
  });
  action("pay-export", () =>
    download(
      "pay-coverage-" + data.selected.from,
      [
        [
          "From",
          "To",
          "Planned pay date",
          "Staff ID",
          "Staff",
          "Status",
          "Scheduled seconds",
          "Paid work seconds",
          "Paid leave seconds",
          "Open",
          "Pending",
          "Submitted or approved cards",
        ],
        ...filtered().map((p) => [
          data.selected.from,
          data.selected.to,
          data.selected.pay_date,
          p.staff_id,
          p.name,
          statuses[p.status],
          p.scheduled_seconds,
          p.work_seconds,
          p.leave_seconds,
          p.open,
          p.pending,
          p.cards.map((c) => `#${c.id} ${range(c)}`).join(", "),
        ]),
      ],
      "csv",
    ),
  );
  function toggleSplit() {
    const cycle = $("#dialog [name=pay_cycle]")?.value;
    if (!cycle) return;
    const single = cycle === "single",
      weekday = $("#dialog [name=pay_weekday]").value;
    for (const [key, show] of Object.entries({
      split_day: cycle === "twice_monthly",
      pay_last: single,
      pay_exact: single,
      pay_weekday: !single,
      period_count: !single,
      pay_delay: !single && !weekday,
      weekend: !single && !weekday,
    })) {
      const el = $("#dialog [name=" + key + "]");
      el.disabled = !show;
      el.parentElement.style.display = show ? "" : "none";
    }
  }
  async function compute(body) {
    const epoch = window.enamelSessionEpoch,
      form = $("#dialog [name=pay_cycle], #dialog [name=withdraw_choice]");
    const d = await api(base + "review", body);
    if (epoch !== window.enamelSessionEpoch || !form?.isConnected || !$("#dialog").open)
      return { skipReload: true };
    review = d;
    draft = body;
    req = requestId();
    render();
    document.getElementById("pay-review")?.scrollIntoView({ block: "start" });
    return { skipReload: true };
  }
  action("pay-add", () => {
    const start = data?.periods.at(-1)?.to;
    const prior = draft?.operation === "publish" ? draft : null;
    dialog(
      "Generate pay periods",
      field(
        "first_day",
        "First day",
        "date",
        prior?.from || (start ? dayOffset(start, 1) : localDate()),
        "required",
      ) +
        select("pay_cycle", "Frequency", Object.entries(cycles), prior?.cycle || "biweekly") +
        field("pay_last", "Through", "date", prior?.to || "", "required") +
        field("pay_exact", "Planned pay date", "date", prior?.pay_date || "", "required") +
        field(
          "split_day",
          "Last day of first half",
          "number",
          prior?.split_day || 15,
          "required min=1 max=27 step=1",
        ) +
        field(
          "period_count",
          "Number of periods",
          "number",
          prior?.count ?? 2,
          "required min=1 max=53 step=1",
        ) +
        select(
          "pay_weekday",
          "Pay timing",
          [
            ["", "Days after each period"],
            ...["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].map(
              (name, i) => [i + 1, "First " + name + " after period end"],
            ),
          ],
          prior?.pay_weekday || "",
        ) +
        field(
          "pay_delay",
          "Days after period end",
          "number",
          prior?.after ?? 5,
          "required min=0 max=45 step=1",
        ) +
        select(
          "weekend",
          "Weekend pay date",
          [
            ["keep", "Keep date"],
            ["previous", "Previous Friday"],
            ["next", "Following Monday"],
          ],
          prior?.weekend || "next",
        ) +
        note(
          "Monthly periods start on the first. Twice-monthly periods can also start just after the split day. Check holidays separately.",
        ),
      (d) =>
        compute(
          d.pay_cycle === "single"
            ? {
                operation: "publish",
                cycle: "single",
                from: d.first_day,
                to: d.pay_last,
                pay_date: d.pay_exact,
              }
            : {
                operation: "publish",
                from: d.first_day,
                cycle: d.pay_cycle,
                count: Number(d.period_count),
                after: Number(d.pay_delay || 0),
                weekend: d.weekend || "keep",
                pay_weekday: Number(d.pay_weekday) || null,
                split_day: d.pay_cycle === "twice_monthly" ? Number(d.split_day) : null,
              },
        ),
      "Review dates",
      true,
    );
    toggleSplit();
  });
  action("pay-remove", () => {
    const p = data.selected;
    dialog(
      "Withdraw unused periods",
      note(
        `${periodLabel(p)}. This removes dates from the picker. Existing card records and approvals stay in place.`,
      ) +
        select(
          "withdraw_choice",
          "Withdraw",
          [
            ["one", "Only this period"],
            ["later", "This and later periods in this series"],
          ],
          "one",
        ),
      (d) =>
        compute({
          operation: "withdraw",
          series_id: p.series_id,
          number: p.number,
          remaining: d.withdraw_choice === "later",
        }),
      "Review withdrawal",
    );
  });
  function preview() {
    if (!review) return "";
    const withdrawing = review.operation === "withdraw";
    const cardRows = [...review.matching, ...review.overlaps];
    return `<div id="pay-review">${panel(
      `Review ${withdrawing ? "withdrawal" : "dates"} · ${review.dates.length} periods`,
      (review.blocked
        ? notice(
            "A submitted or approved card prevents withdrawal. Review the listed cards before selecting dates again.",
          )
        : "") +
        (review.overlaps.length
          ? notice(
              "Some submitted or approved cards cover different dates. These dates remain locked and may prevent full-period submission.",
            )
          : "") +
        dateRows(review.dates) +
        (cardRows.length
          ? table(
              ["Existing card", "From", "Through", "Status", "Dates"],
              cardRows.map((c) =>
                row([
                  `#${c.id}`,
                  c.from,
                  c.to,
                  esc(c.status),
                  review.overlaps.includes(c) ? "Overlap" : "Match",
                ]),
              ),
            )
          : "") +
        actions(
          !withdrawing ? b("Edit dates", "pay-add") : "",
          b("Discard review", "pay-forget"),
          review.blocked
            ? ""
            : b(withdrawing ? "Confirm withdrawal" : "Confirm calendar", "pay-sign", ""),
        ),
    )}</div>`;
  }
  action("pay-forget", () => {
    draft = review = null;
    render();
  });
  action("pay-sign", () => {
    const d = draft,
      view = review,
      key = req,
      retire = view.operation === "withdraw";
    dialog(
      retire ? "Withdraw pay periods" : "Publish pay periods",
      note(
        `${view.dates[0].from} through ${view.dates.at(-1).to} · ${view.dates.length} periods. This does not change existing cards.`,
      ) +
        field("reason", "Administrator note", "textarea", "", "required maxlength=500") +
        (view.overlaps.length
          ? `<div class="wide">${check("overlap", "I reviewed cards with different boundaries.", "required")}</div>`
          : "") +
        confirm("I reviewed every period and planned pay date."),
      async (form) => {
        const epoch = window.enamelSessionEpoch;
        const result = await api(base + "publish", {
          draft: d,
          stamp: view.stamp,
          request_id: key,
          reason: form.reason,
          confirm: !!form.confirm,
          acknowledge_cards: !!form.overlap,
        });
        if (epoch === window.enamelSessionEpoch && review === view) {
          clear();
          current = retire ? null : { ...result.dates[0], series_id: result.id };
        }
      },
      retire ? "Withdraw periods" : "Publish calendar",
    );
  });
})();

"use strict";
(() => {
  const {
    section,
    role,
    action,
    actions,
    button: b,
    remote,
    select,
    requestId,
    confirm,
    note,
    notice,
    facts,
    cents,
    dialog,
  } = workspace;
  const admin = () => role("admin"),
    path = "workforce/rules";
  const weekdays = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
  const hm = (x) =>
    `${String(Math.floor(x / 60)).padStart(2, "0")}:${String(x % 60).padStart(2, "0")}`;
  const time = (n) =>
    `${Math.floor(n / 3600)}h ${String(Math.floor(n / 60) % 60).padStart(2, "0")}m ${String(n % 60).padStart(2, "0")}s`;
  const rate = (key, label, n) =>
    field(key, label, "number", (n / 100).toFixed(2), "min=0 max=1000000 step=0.01 required");
  const count = (key, label, n, max) =>
    field(key, label, "number", n, `min=0 max=${max} step=1 required`);
  const empty = () => ({
    rate_cents: 0,
    overtime_cents: 0,
    daily_minutes: 0,
    weekly_minutes: 0,
    week_start: 1,
    early_minutes: 0,
    late_minutes: 1440,
    differential_cents: 0,
    weekend_cents: 0,
  });
  let data = null;
  window.addEventListener("enamel-logout", () => (data = null));
  const recent = (id) => data.history.find((r) => r.staff_id === Number(id));
  const description = (r) =>
    [
      r.daily_minutes ? `${r.daily_minutes} min/day` : "",
      r.weekly_minutes ? `${r.weekly_minutes} min/week from ${weekdays[r.week_start - 1]}` : "",
    ]
      .filter(Boolean)
      .join(" · ");
  const times = (r) =>
    [
      r.early_minutes ? `Before ${hm(r.early_minutes)}` : "",
      r.late_minutes < 1440 ? `From ${hm(r.late_minutes)}` : "",
    ]
      .filter(Boolean)
      .join(" · ");
  const rates = (r) =>
    facts({
      "Hourly base": money(r.rate_cents),
      Overtime: r.overtime_cents ? `${money(r.overtime_cents)} · ${description(r)}` : "Off",
      Weekend: r.weekend_cents ? money(r.weekend_cents) : "Off",
      "Early or late": r.differential_cents
        ? `${money(r.differential_cents)} · ${times(r)}`
        : "Off",
    });
  const list = () => {
    const individuals = [{ id: 0, name: "Practice default" }, ...data.staff];
    const people = individuals;
    for (const entry of data.history) {
      if (recent(entry.staff_id)?.active && !individuals.some((p) => p.id === entry.staff_id))
        people.push({ name: entry.name, id: entry.staff_id, inactive: true });
    }
    return people;
  };
  function draw(d) {
    data = d;
    const fallback = recent(0);
    return (
      panel(
        "Active rates",
        table(
          ["Applies to", "Base per hour", "Daily or weekly", "Early or late", "Weekend", "Rule"],
          list().map((p) => {
            const rule = recent(p.id),
              r = rule?.active ? rule.rates : fallback?.active ? fallback.rates : null;
            const cell = (text, details = "") =>
              `<b>${esc(text)}</b>${details ? `<small class="stock-sub">${esc(details)}</small>` : ""}`;
            return row([
              cell(
                p.name,
                p.inactive
                  ? "Inactive"
                  : rule?.active
                    ? `Rule #${rule.id}`
                    : r
                      ? "Practice default"
                      : "No preset",
              ),
              r ? money(r.rate_cents) : "—",
              r?.overtime_cents ? cell(money(r.overtime_cents), description(r)) : "—",
              r?.differential_cents ? cell(money(r.differential_cents), times(r)) : "—",
              r?.weekend_cents ? money(r.weekend_cents) : "—",
              actions(
                !p.inactive
                  ? b(
                      rule?.active ? "Edit rates" : p.id ? "Set personal rates" : "Set default",
                      `time-rule:${p.id}`,
                    )
                  : "",
                rule?.active ? b("Retire", `time-off-rate:${p.id}`) : "",
              ),
            ]);
          }),
        ),
      ) +
      notice(
        "Personal rates replace the entire practice default. Each paid second uses the highest eligible hourly rate. Paid breaks count as work. Approved leave always uses the base rate.",
      ) +
      (d.history.length
        ? panel(
            "Rule history",
            d.history
              .map(
                (item) =>
                  `<details class="work-details"><summary>#${item.id} · ${esc(item.name)} · ${item.active ? "Saved" : "Retired"} · ${esc(item.created_at?.slice(0, 10))}</summary>${item.active ? rates(item.rates) : ""}${facts({ Administrator: item.recorded_by?.name, Reason: item.reason })}</details>`,
              )
              .join(""),
          )
        : "")
    );
  }
  section(
    "Manage",
    "Practice setup",
    "Time rules",
    () =>
      toolbar(
        "Time rules",
        "Estimate fictional hours and gross pay when reviewing a submitted card. Changes apply to new reviews.",
        b("Review time cards", "time-cards"),
      ) + remote(path, draw, {}),
    admin,
  );
  action("time-cards", () => workspace.go("Manage", "Time cards"));
  function editor(id, retire) {
    const p = list().find((m) => m.id === Number(id)),
      last = recent(id),
      base = recent(0),
      r = last?.active ? last.rates : base?.active ? base.rates : empty(),
      key = requestId();
    dialog(
      `${retire ? "Retire" : "Time rule"} · ${p.name}`,
      (retire
        ? note(
            p.id && base?.active
              ? "Future reviews will use the practice default. Existing approvals keep their saved amounts."
              : "Future reviews without a preset can use manual rates. Existing approvals keep their saved amounts.",
          )
        : note(
            "Enter full hourly rates in dollars. Set daily and weekly limits to zero to turn off overtime. A blank time disables that part of the early or late rate.",
          ) +
          rate("base", "Base per hour ($)", r.rate_cents) +
          rate("overtime", "Overtime per hour ($)", r.overtime_cents) +
          count("daily", "Overtime after minutes per day", r.daily_minutes, 1440) +
          count("weekly", "Overtime after minutes per week", r.weekly_minutes, 10080) +
          select(
            "week",
            "Workweek starts",
            weekdays.map((s, i) => [i + 1, s]),
            r.week_start,
          ) +
          rate("weekend", "Weekend per hour ($)", r.weekend_cents) +
          field("early", "Before this time", "time", r.early_minutes ? hm(r.early_minutes) : "") +
          field("late", "From this time", "time", r.late_minutes < 1440 ? hm(r.late_minutes) : "") +
          rate("diff", "Early or late per hour ($)", r.differential_cents) +
          note(
            "Clock-in assigns the workday and workweek. Weekend and time-of-day rates follow the local clock. Rates never stack.",
          )) +
        field("reason", "Reason for change", "textarea", "", "required maxlength=500") +
        confirm("I reviewed the scope and effect on future estimates."),
      (d) => {
        const mins = (v, n) => (v ? Number(v.slice(0, 2)) * 60 + Number(v.slice(3, 5)) : n);
        return api(path + "/set", {
          staff_id: p.id,
          previous_id: last?.id ?? null,
          active: !retire,
          request_id: key,
          confirm: !!d.confirm,
          reason: d.reason,
          rates: retire
            ? null
            : {
                rate_cents: cents(d.base),
                overtime_cents: cents(d.overtime),
                daily_minutes: Number(d.daily),
                weekly_minutes: Number(d.weekly),
                week_start: Number(d.week),
                weekend_cents: cents(d.weekend),
                early_minutes: mins(d.early, 0),
                late_minutes: mins(d.late, 1440),
                differential_cents: cents(d.diff),
              },
        });
      },
      retire ? "Retire rule" : "Save time rule",
      true,
    );
  }
  action("time-rule", (id) => editor(id, false));
  action("time-off-rate", (id) => editor(id, true));
  function breakdown(q) {
    const v = q.amounts;
    return `<div class="wide" class="time-breakdown">${facts({ "Estimated gross": money(q.estimated_cents), "Time rule": `#${q.rule_id} · ${q.scope}`, "Regular work": time(v.ordinary_seconds), "Paid leave": time(v.paid_leave_seconds), Overtime: time(v.overtime_seconds), Weekend: time(v.weekend_seconds), "Early or late": time(v.differential_seconds), "Daily threshold reached": time(v.qualifying_daily_seconds), "Weekly threshold reached": time(v.qualifying_weekly_seconds), "Multiple categories": time(v.multiple_seconds) })}
     ${rates(q.rates)}
     ${
       q.days.length
         ? table(
             ["Workday", "Regular", "Overtime", "Early / late", "Weekend", "Week to date"],
             q.days.map((d) =>
               row([
                 esc(d.day),
                 time(d.amounts.ordinary_seconds),
                 time(d.amounts.overtime_seconds),
                 time(d.amounts.differential_seconds),
                 time(d.amounts.weekend_seconds),
                 time(d.week_work_seconds),
               ]),
             ),
           )
         : ""
     }
     ${notice("Daily and weekly eligibility can overlap. Only the highest hourly rate applies. Equal rates use overtime, weekend, early or late, then base. The estimate is rounded once for the whole card.")}</div>`;
  }
  function result(item) {
    const q = item?.estimate;
    return q?.rule_id
      ? `<details class="work-details"><summary>Rule #${q.rule_id} · ${esc(money(q.estimated_cents))} estimated gross</summary>${breakdown(q)}</details>`
      : "";
  }
  const formAction = (r) => b("Estimate with rule", `wf-rates:${r.id}`);
  function details(item, q) {
    return (
      (item.from > q.workweek_from
        ? note(
            `The first workweek includes ${time(q.prior_work_seconds)} from ${q.workweek_from} up to this card. Approving also protects those earlier workdays until this card is reopened.`,
          )
        : "") + breakdown(q)
    );
  }
  async function estimate(r) {
    const epoch = window.enamelSessionEpoch;
    const button = document.querySelector(`[data-work="wf-rates:${r.id}"]`);
    const q = await api(path + "/preview", { id: r.id, revision: r.revision });
    if (
      epoch !== window.enamelSessionEpoch ||
      !admin() ||
      $("#dialog").open ||
      !button?.isConnected
    )
      return;
    dialog(
      `Review estimate · ${r.name}`,
      note(`Card #${r.id} · ${r.from} through ${r.to}. This is a fictional gross estimate only.`) +
        details(r, q) +
        field("note", "Decision note", "textarea", "", "required") +
        confirm("I reviewed the active rates, hours, prior work and estimated gross."),
      (d) =>
        api(`workforce/periods/${r.id}/review`, {
          revision: r.revision,
          status: "approved",
          rule_stamp: q.stamp,
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Approve estimated time card",
      true,
    );
  }
  window.enamelTimeRules = {
    result,
    formAction,
    estimate,
    printed: (p) => (p.estimate?.rule_id ? details(p, p.estimate) : ""),
  };
})();

"use strict";
(() => {
  const {
    role,
    section,
    remote,
    button: b,
    actions,
    summary,
    go,
    action,
    select,
    notice,
    paper,
    download,
  } = workspace;
  const name = "Treatment results",
    base = "reports/treatment-results",
    model = treatmentResults;
  const labels = {
    connected: "Reached",
    callback: "Callback requested",
    considering: "Considering options",
    left_message: "Left message",
    no_answer: "No answer",
    declined: "Declined contact",
    snooze: "Deferred",
    phone: "Phone",
    email: "Email",
    letter: "Letter",
    text: "Text",
  };
  const title = { day: "Day", channel: "Method", staff: "Staff", outcome: "Outcome" };
  const plural = (n, word) => n + " " + word + (n === 1 ? "" : "s");
  const rate = (n) => (n == null ? "—" : (n * 100).toFixed(1) + "%");
  const group = (r) =>
    filters.group === "staff" || !filters.group ? r.label : labels[r.label] || r.label;
  let data,
    period,
    filters = {},
    edited = false;
  const defaults = () => ({
    from: dayOffset(localDate(), -29),
    through: localDate(),
    window: "14",
  });
  const path = () => base + "?" + new URLSearchParams(period);
  const note =
    "Each service is matched once, to its last recorded attempt before an active booking within the chosen window. A later booking does not establish cause. Cancelled visits drop out. Fees reflect current service amounts before discounts or collections.";
  function grouped(report, print = false) {
    const columns = [
      title[filters.group || "staff"],
      "Attempts",
      "Reached",
      "Patients booked",
      "Booked fees",
      "Completed",
      "Per attempt",
      "Deferred",
    ];
    const values = (r) => [
      r.attempts,
      r.contacts,
      r.scheduled,
      money(r.fees),
      money(r.completed),
      r.perAttempt == null ? "—" : money(r.perAttempt),
      r.deferred,
    ];
    const peak = Math.max(1, ...report.rows.map((x) => x.fees));
    return table(columns, [
      ...report.rows.map((r) =>
        row([
          `<b>${esc(group(r))}</b>${!print && r.fees ? `<small><progress max="${peak}" value="${r.fees}" aria-label="${esc(group(r))} booked fees relative to the largest group"></progress></small>` : ""}`,
          ...values(r),
        ]),
      ),
      row(["<b>Total</b>", ...values(report.totals)]),
    ]);
  }
  function results() {
    const report = model.report(data, filters),
      t = report.totals;
    return (
      summary([
        [
          "Recorded attempts",
          t.attempts,
          `${t.contacts} reached · ${rate(t.contactRate)} of attempts`,
        ],
        [
          "Patients booked",
          t.scheduled,
          `${rate(t.bookedRate)} of ${plural(t.patients, "patient")}`,
        ],
        [
          "Booked fees",
          money(t.fees),
          `${plural(t.bookings, "visit")} · ${plural(t.lines, "service")}`,
        ],
        ["Completed fees", money(t.completed), `${t.completedCount} of the booked services`],
      ]) +
      panel(
        "Booking outcomes",
        report.rows.length
          ? grouped(report) +
              notice(
                "Totals count each patient and visit once across all groups. Deferrals are internal reviews. Contact-only filters omit them.",
              )
          : notice("No treatment outreach is recorded for these filters."),
        report.rows.length
          ? actions(b("Print results", "tr-print"), b("Export totals", "tr-csv"))
          : "",
      ) +
      (t.attempts
        ? panel(
            "Recorded attempts",
            `<div class="body">${[...report.attempts]
              .reverse()
              .map((x) => {
                const fees = x.bookings.reduce((s, l) => s + l.fee_cents, 0);
                return `<details class="work-details"><summary>${esc(x.date)} · ${esc(x.name)} · ${esc(labels[x.outcome] || x.outcome)} · ${x.bookings.length ? money(fees) : "No matched booking"}</summary>
 <p>${esc(x.staff)} · ${esc(labels[x.channel])} · ${x.reached ? "Reached" : "Attempted"}</p>
 ${
   x.bookings.length
     ? table(
         ["Service", "Visit", "Booked", "Days later", "Appointment", "Fee", "Status"],
         x.bookings.map((y) =>
           row([
             "#" + y.procedure_id,
             "#" + y.appointment_id,
             esc(y.booked),
             y.days,
             esc(y.visit),
             money(y.fee_cents),
             y.completed ? "Completed" : "Scheduled",
           ]),
         ),
       )
     : ""
 }
 ${actions(b("Review attempts", "tc-open:" + x.patient_id), b("Patient overview", "tr-chart:" + x.patient_id))}
 </details>`;
              })
              .join("")}</div>`,
          )
        : "")
    );
  }
  function draw(d) {
    data = d;
    edited = false;
    const periodInput = `${field("from", "Attempted from", "date", period.from, `required max="${d.today}"`)}${field("through", "Through", "date", period.through, `required max="${d.today}"`)}${field("window", "Booking window (days)", "number", period.window, 'min="1" max="90" required')}`;
    const owners = [...new Map([...d.attempts, ...d.deferrals].map((a) => [a.staff_id, a.staff]))];
    const menu = (k, label, all, values) => {
      const value = filters[k] || "";
      if (value && !values.some(([id]) => String(id) === value))
        values = [...values, [value, labels[value] || "Staff #" + value]];
      return select(k, label, [["", all], ...values], value);
    };
    const values = (k) =>
      [...new Set(data.attempts.map((a) => a[k]))].map((value) => [value, labels[value] || value]);
    return `<div id="tr-page">${toolbar(name, `Recorded attempts · ${d.from} – ${d.through} · ${d.window}-day booking window`, actions(b("Open outreach", "tr-work"), b("Refresh results", "tr-refresh")))}
 <form id="tr-query" class="rcm-filters">${periodInput}${menu("staff", "Recorded by", "All staff", owners)}${menu("channel", "Method", "All methods", values("channel"))}
 ${menu("action", "Outcome", "All outcomes", values("outcome"))}${menu(
   "booked",
   "Bookings",
   "Include all",
   [
     ["yes", "Booked"],
     ["no", "No match"],
   ],
 )}
 ${select("group", "Group results by", Object.entries(title), filters.group || "staff")}
 <div class="actions">${b("Clear", "tr-clear")}<button type="submit">Run report</button></div></form>
 <p role="status" id="tr-warning"></p><div id="tr-body">${notice(note)}${results()}</div></div>`;
  }
  section(
    "Reports",
    "Practice reports",
    name,
    () => {
      period ??= defaults();
      data = null;
      return remote(path(), draw);
    },
    () => role("admin", "billing", "read_only"),
  );
  window.addEventListener("enamel-logout", () => {
    period = null;
    data = null;
    filters = {};
  });
  action("tr-chart", (id) => go("Patients", "Overview", +id));
  action("tr-refresh", () => go("Reports", name));
  action("tr-work", () => go("Inbox", "Treatment outreach"));
  action("tr-clear", () => {
    period = defaults();
    filters = {};
    go("Reports", name);
  });
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#tr-query")) return;
    edited = true;
    $("#tr-body").inert = true;
    $("#tr-warning").textContent = "Run the report to apply your filters.";
  });
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "tr-query") return;
    e.preventDefault();
    const { from, through, window, ...values } = Object.fromEntries(new FormData(e.target));
    if (from > through || through > dayOffset(from, 365)) {
      $("#tr-warning").textContent = "Use a chronological range of at most 366 days.";
      return;
    }
    filters = { ...values };
    period = { from, through, window };
    go("Reports", name);
  });
  async function verified() {
    const active = $("#tr-page"),
      epoch = window.enamelSessionEpoch,
      before = data;
    if (edited || !active || !before) throw Error("Apply all filters before exporting.");
    const current = await api(path(), undefined, "GET");
    if (!active.isConnected || epoch !== window.enamelSessionEpoch || before !== data || edited)
      return;
    if (JSON.stringify(current) !== JSON.stringify(before))
      throw Error("Outreach or appointments changed. Refresh and review the results first.");
    return model.report(current, filters);
  }
  action("tr-print", async () => {
    const r = await verified();
    if (!r) return;
    const t = r.totals;
    paper(
      "Treatment results",
      `<article class="tr-sheet"><h2>Booking outcomes</h2><p>Attempts from ${data.from} through ${data.through} · ${data.window} days to book · Filtered totals</p>
 ${grouped(r, true)}<p>${plural(t.reached, "patient")} reached · ${plural(t.scheduled, "patient")} booked · ${money(t.fees)} in booked fees</p><p>${esc(note)}</p></article>`,
    );
  });
  action("tr-csv", async () => {
    const r = await verified();
    if (!r) return;
    const usd = (v) => (v == null ? "" : (v / 100).toFixed(2));
    await download(
      `treatment-results-${data.from}-${data.through}`,
      [
        [
          title[filters.group || "staff"],
          "From",
          "Through",
          "Days",
          "Attempts",
          "Reached",
          "Patients",
          "Patients reached",
          "Patients booked",
          "Visits",
          "Services",
          "Booked fees",
          "Completed fees",
          "Per attempt",
          "Deferrals",
        ],
        ...[...r.rows, { ...r.totals, label: "Total" }].map((x) => [
          group(x),
          data.from,
          data.through,
          data.window,
          x.attempts,
          x.contacts,
          x.patients,
          x.reached,
          x.scheduled,
          x.bookings,
          x.lines,
          usd(x.fees),
          usd(x.completed),
          usd(x.perAttempt),
          x.deferred,
        ]),
      ],
      "csv",
    );
  });
})();

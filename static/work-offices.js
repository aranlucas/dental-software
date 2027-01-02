"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    role,
    actions,
    remote,
    paper,
    download,
    notice,
    select,
    summary,
    records: rows,
    byId: get,
  } = workspace;
  const admin = () => role("admin");
  const people = () => rows("office_sites");
  const options = () =>
    people()
      .filter((s) => s.active)
      .map((s) => [s.id, `${s.code} · ${s.name}`]);
  const name = (r) => r?.workplace?.name || "Unassigned";
  const location = (r) => [r.workplace?.name, r.location].filter(Boolean).join(" · ");
  function input(row = null, own = true) {
    const current = row?.workplace;
    const active = options();
    if (!active.length && !current) return "";
    const prior = current ? [["keep", `Keep recorded office · ${current.name}`]] : [];
    const chosen = row
      ? current
        ? "keep"
        : ""
      : own
        ? window.enamelOfficePicker?.selected() || ""
        : "";
    return select("workplace", "Work office", [...prior, ["", "Unassigned"], ...active], chosen);
  }
  function choice(data, row) {
    if (data.workplace === undefined || (data.workplace === "keep" && row?.workplace)) return {};
    if (!data.workplace) return { workplace: null };
    const s = get("office_sites", data.workplace);
    if (!s?.active) throw Error("Refresh and choose an active office.");
    return { workplace: { id: s.id, revision: s.revision } };
  }
  window.enamelWorkOffices = { name, location, input, choice };
  const monday = () =>
    dayOffset(localDate(), -((new Date(localDate() + "T12:00").getDay() + 6) % 7));
  const initial = () => ({
    from: monday(),
    to: dayOffset(monday(), 6),
    office: "",
    staff: "",
    level: "person",
    outstanding: false,
  });
  let filter = null,
    data = null;
  window.addEventListener("enamel-logout", () => {
    filter = null;
    data = null;
  });
  const format = (seconds) =>
    `${seconds < 0 ? "−" : ""}${Math.floor(Math.abs(seconds) / 3600)}h ${String(Math.floor(Math.abs(seconds) / 60) % 60).padStart(2, "0")}m ${String(Math.abs(seconds) % 60).padStart(2, "0")}s`;
  const columns = [
    ["scheduled_seconds", "Scheduled"],
    ["work_seconds", "Paid work"],
    ["difference_seconds", "Work − schedule"],
    ["paid_break_seconds", "Paid break"],
    ["unpaid_seconds", "Unpaid break"],
    ["leave_seconds", "Paid leave"],
    ["paid_seconds", "Total paid time"],
    ["approved_seconds", "Approved"],
    ["unapproved_seconds", "Awaiting approval"],
    ["open_entries", "Open entries"],
    ["closed_entries", "Closed entries"],
    ["scheduled_shifts", "Scheduled shifts"],
  ];
  const empty = () => Object.fromEntries(columns.map(([k]) => [k, 0]));
  const add = (target, row) => {
    for (const [k] of columns) target[k] += row[k];
  };
  function summarize() {
    const totals = empty(),
      groups = new Map();
    for (const r of data.rows) {
      if (
        (filter.staff && +filter.staff !== r.staff_id) ||
        (filter.office && +filter.office !== r.site_id) ||
        (filter.outstanding && !(r.unapproved_seconds || r.open_entries))
      )
        continue;
      const key = [
        r.site_id,
        filter.level === "office" ? 0 : r.staff_id,
        filter.level === "day" ? r.day : "",
      ].join("/");
      if (!groups.has(key))
        groups.set(key, {
          ...r,
          ...empty(),
          name: filter.level === "office" ? "All staff" : r.name,
          day: filter.level === "day" ? r.day : "",
        });
      add(groups.get(key), r);
      add(totals, r);
    }
    return { rows: [...groups.values()], totals };
  }
  const heading = (r) =>
    `<strong>${esc(r.office)}</strong><small class="stock-sub">${esc(r.name)} ${esc(r.day)}</small>`;
  function reportTable(report) {
    return table(
      [
        "Office & staff",
        "Scheduled",
        "Paid work",
        "Paid leave",
        "Paid total",
        "Approved",
        "Awaiting approval",
      ],
      report.rows.map((r) =>
        row([
          heading(r),
          format(r.scheduled_seconds),
          `${format(r.work_seconds)}<small class="stock-sub">Difference ${format(r.difference_seconds)}</small>`,
          format(r.leave_seconds),
          format(r.paid_seconds),
          format(r.approved_seconds),
          `${format(r.unapproved_seconds)}${r.open_entries ? `<small class="stock-sub">${r.open_entries} open</small>` : ""}`,
        ]),
      ),
    );
  }
  const hint =
    "Each shift counts on its start date at its recorded office. Paid work includes paid breaks. Approved leave counts by calendar day. Open shifts contribute no hours until closed. Approval refers to the current time card. No rates or earnings are included.";
  function view() {
    const report = summarize(),
      t = report.totals;
    const staff = [...new Map(data.rows.map((r) => [r.staff_id, r.name]))].sort((a, b) =>
      a[1].localeCompare(b[1]),
    );
    if (filter.staff && !staff.some(([k]) => k === +filter.staff)) {
      filter.staff = "";
      return view();
    }
    return (
      `<div class="rcm-filters wf-filters">
      ${select("labor-office", "Office filter", [["", "All offices"], [0, "Unassigned"], ...people().map((r) => [r.id, r.name])], filter.office)}
      ${select("labor-staff", "Staff filter", [["", "All staff"], ...staff], filter.staff)}
      ${select(
        "labor-level",
        "Group hours by",
        [
          ["office", "Office"],
          ["person", "Office and staff"],
          ["day", "Office, staff and day"],
        ],
        filter.level,
      )}
      ${workspace.check("labor-due", "Only days with open or unapproved time", filter.outstanding ? "checked" : "")}
    </div>` +
      summary([
        ["Scheduled", format(t.scheduled_seconds), `${t.scheduled_shifts} shifts`],
        ["Paid work", format(t.work_seconds), format(t.paid_break_seconds) + " paid breaks"],
        ["Approved time", format(t.approved_seconds), "Includes approved card leave"],
        [
          "Awaiting approval",
          format(t.unapproved_seconds),
          `${t.open_entries} open entries excluded`,
        ],
      ]) +
      panel(
        `Hours · ${data.from} – ${data.to}`,
        report.rows.length
          ? reportTable(report)
          : `<div class="body">${notice("No shifts, work or leave match these filters.")}</div>`,
        report.rows.length
          ? actions(
              b("Print hours by office", "labor-print"),
              b("Export office hours", "labor-export"),
            )
          : "",
      ) +
      panel(
        "Time categories",
        `<div class="body">${notice(hint)}${workspace.facts({ "Paid leave": format(t.leave_seconds), "Unpaid breaks": format(t.unpaid_seconds), "Paid work minus scheduled": format(t.difference_seconds), "Total paid time": format(t.paid_seconds) })}</div>`,
      )
    );
  }
  function draw() {
    filter ??= initial();
    data = null;
    return `<div id="office-labor">${toolbar("Hours by office", "Compare staff schedules with recorded work and approved time cards.", actions(b("Current week", "labor-week"), b("Refresh", "refresh")))}
      <div class="rcm-filters wf-filters">${field("labor-from", "Report from", "date", filter.from, "required")}${field("labor-to", "Report through", "date", filter.to, "required")}</div>
      <div id="labor-result">${remote(
        "workforce/offices",
        (result) => {
          data = result;
          return view();
        },
        { from: filter.from, to: filter.to },
      )}</div></div>`;
  }
  section("Manage", "Practice setup", "Hours by office", draw, admin);
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (!el.closest("#office-labor")) return;
    const k = el.name.slice(6);
    if (k === "from" || k === "to") {
      if (!el.reportValidity()) return;
      filter[k] = el.value;
      if (k === "from" && (filter.to < filter.from || filter.to > dayOffset(filter.from, 92)))
        filter.to = dayOffset(filter.from, 6);
      render();
      return;
    }
    if (!data) return;
    if (k === "due") filter.outstanding = el.checked;
    else if (["staff", "office", "level"].includes(k)) filter[k] = el.value;
    else return;
    $("#labor-result").innerHTML = view();
  });
  const context = () =>
    `${data.from} – ${data.to} · ${filter.office ? get("office_sites", filter.office)?.name || "Unassigned" : "All offices"} · ${filter.staff ? data.rows.find((r) => r.staff_id === +filter.staff)?.name : "All staff"}${filter.outstanding ? " · Open or unapproved time only" : ""}`;
  action("labor-week", () => {
    filter = initial();
    render();
  });
  action("labor-print", () => {
    if (!admin() || !data) return;
    const report = summarize();
    paper(
      "Hours by office",
      `<article><h2>Hours by office</h2><p>${esc(context())}</p>${reportTable(report)}<p>Total paid time · ${format(report.totals.paid_seconds)}</p><p>${esc(hint)}</p></article>`,
    );
  });
  action("labor-export", () => {
    if (!admin() || !data) return;
    const report = summarize();
    return download(
      `office-hours-${data.from}-${data.to}`,
      [
        [
          "Report from",
          "Through",
          "Office ID",
          "Office",
          "Staff ID",
          "Employee",
          "Day",
          ...columns.map(([k, l]) => l + (k.endsWith("_seconds") ? " (seconds)" : "")),
        ],
        ...report.rows.map((r) => [
          data.from,
          data.to,
          r.site_id,
          r.office,
          filter.level === "office" ? "" : r.staff_id,
          r.name,
          r.day,
          ...columns.map(([k]) => r[k]),
        ]),
      ],
      "csv",
    );
  });
})();

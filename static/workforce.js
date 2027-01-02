"use strict";
(() => {
  const {
    role,
    section,
    action,
    dialog,
    button: b,
    check,
    confirm,
    note,
    notice,
    actions,
    summary,
    select,
    facts,
    events,
    requestId,
    paper,
    download,
    remote,
    cents,
  } = workspace;
  const sites = window.enamelWorkOffices;
  const admin = () => role("admin"),
    writer = () => !role("read_only"),
    self = () => window.enamelStaff.id;
  const monday = () =>
    dayOffset(localDate(), -((new Date(localDate() + "T12:00").getDay() + 6) % 7));
  const format = (n) =>
    `${Math.floor(n / 3600)}h ${String(Math.floor(n / 60) % 60).padStart(2, "0")}m`;
  const minute = (n) => `${format(n)} ${String(n % 60).padStart(2, "0")}s`;
  const dayTime = (s) => (s ? s.slice(0, 16).replace("T", " ") : "Open");
  const at = (s) => (s ? s.slice(11, 16) : "—");
  const local = (s) => (s ? s.slice(0, 19) : "");
  const waiting = (r) => r.status === "requested";
  const name = (kind, id) => model[kind].find((s) => s.id === Number(id));

  const short = (title, sub) => `<b>${esc(title)}</b><small class="stock-sub">${esc(sub)}</small>`;
  const minutes = (key, label, value) =>
    field(key, label, "number", value, "required min=0 step=1");
  const msg = (v) => v.replaceAll("_", " ");
  const choiceStaff = (current, onlyActive = false) =>
    select(
      "team_member",
      "Team member",
      model.people
        .filter((a) => !onlyActive || !a.inactive)
        .map((s) => [s.id, s.name + (s.inactive ? " · inactive" : "")]),
      current,
    );

  let from = monday(),
    to = localDate(),
    member = 0,
    rosterStart = monday(),
    model = null,
    editorId = 0;
  window.addEventListener("enamel-logout", () => {
    model = null;
    from = rosterStart = monday();
    to = localDate();
    member = editorId = 0;
  });
  function page(mode, draw) {
    const roster = mode === "roster";
    const a = roster ? rosterStart : from,
      z = roster ? dayOffset(a, 6) : to,
      staff = mode === "card" && admin() && member ? member : self();
    const head = roster
      ? toolbar(
          "Coverage schedule",
          "Weekly staff assignments. Provider availability and appointment booking remain in scheduling setup.",
          b("Refresh", "refresh"),
        )
      : mode === "card"
        ? toolbar(
            "Time cards",
            "The date of clock-in determines the period. Review paid breaks and leave before submission.",
            b("Refresh", "refresh"),
          )
        : toolbar(
            "Time clock",
            "Time comes from the practice computer. Each punch records the signed-in staff member.",
            b("Refresh", "refresh"),
          );
    const controls = roster
      ? `<div class="rcm-filters wf-filters">${b("Previous week", "wf-week:-7")}${field("wf_start", "Week starting", "date", a, "required")}${b("Next week", "wf-week:7")}${b("This week", "wf-week:0")}</div>`
      : `<div class="rcm-filters wf-filters">${field("wf_from", "Period start", "date", a, "required")}${field("wf_to", "Period end", "date", z, "required")}${b("This week", "wf-range:week")}${b("Last week", "wf-range:last")}${b("This month", "wf-range:month")}</div>`;
    return (
      head +
      controls +
      remote(`workforce/view?from=${a}&to=${z}&staff_id=${staff}`, (m) => {
        model = m;
        return (roster ? "" : window.enamelPayPeriods.switcher(m)) + draw(m);
      })
    );
  }
  function clockPanel(data) {
    const c = data.current,
      breakNow = c?.status === "on_break";
    const paused = breakNow ? c.breaks.at(-1) : null;
    const controls = !writer()
      ? ""
      : !c
        ? b("Clock in", "wf-punch:in", "")
        : breakNow
          ? b("End break", "wf-punch:resume", "")
          : b("Start break", "wf-punch:break") + b("Clock out", "wf-punch:out", "");
    const who = data.attendance
      .map((item) => {
        const p = name("people", item.id);
        return `<span class="wf-staff"><i class="${item.status === "working" ? "present" : "away"}"></i>${esc(p?.name || "Former staff")} · ${esc(msg(item.status))}${item.workplace ? " · " + esc(item.workplace.name) : ""}</span>`;
      })
      .join("");
    return (
      `<div class="wf-clock"><div><small>${esc(window.enamelStaff.display_name)}</small><strong>${c ? (breakNow ? (paused.paid ? "On paid break" : "On unpaid break") : "Clocked in") : "Clocked out"}</strong><p>${c ? `Started ${esc(dayTime(c.start))} · ${esc(sites.name(c))}` + (breakNow ? ` · Break since ${esc(at(paused.start))}` : "") : "No shift in progress"}</p></div>${actions(controls)}</div>` +
      panel(
        "On duty",
        `<div class="wf-presence">${who || "<span>No active shifts.</span>"}</div>`,
      ) +
      stats(data.summary) +
      entryPanel(data) +
      requests(data, true)
    );
  }
  function stats(s) {
    return summary([
      ["Working time", format(s.work_seconds), "Includes paid breaks"],
      ["Breaks", format(s.break_seconds), `${format(s.unpaid_seconds)} unpaid`],
      ["Paid leave", format(s.paid_leave_seconds), "Approved only"],
      [
        "Paid time",
        format(s.paid_seconds),
        `${s.entries.length} closed ${s.entries.length === 1 ? "shift" : "shifts"}`,
      ],
    ]);
  }
  function breaksHtml(list) {
    return (
      list
        .map(
          (r) =>
            `<div class="wf-pause">${esc(at(r.start))} – ${esc(at(r.end))} · ${r.paid ? "Paid" : "Unpaid"}</div>`,
        )
        .join("") || "—"
    );
  }
  function entryPanel(m) {
    return panel(
      `Time entries · ${esc(m.name)}`,
      m.entries.length
        ? table(
            ["In", "Out", "Breaks", "Paid time", "Review"],
            m.entries
              .slice()
              .reverse()
              .map((r) =>
                row([
                  short(dayTime(r.start), msg(r.status) + " · " + sites.name(r)),
                  esc(r.status === "void" ? "—" : dayTime(r.end)),
                  breaksHtml(r.breaks),
                  r.status === "closed" ? minute(r.paid_seconds) : "—",
                  actions(
                    b("Details", `wf-detail:${r.id}`),
                    r.status !== "void" && writer() && !locked(r.day) && !pending(r.id)
                      ? b("Correct", `wf-edit:${r.id}`) + b("Void", `wf-void:${r.id}`)
                      : "",
                  ),
                ]),
              ),
          )
        : notice("No time entries for this person and date range."),
      writer() ? b("Add missed shift", "wf-edit") : "",
    );
  }
  function locked(day) {
    return model.periods.some(
      (p) =>
        p.staff_id === model.staff_id &&
        ["submitted", "approved"].includes(p.status) &&
        p.from <= day &&
        p.to >= day,
    );
  }
  const pending = (id) => model.changes.some((c) => c.entry_id === id && waiting(c));
  function requests(m, mine = false) {
    const changes = m.changes
      .filter((r) => !mine || r.staff_id === self())
      .slice()
      .reverse();
    const leave = m.leave
      .filter((r) => !mine || r.staff_id === self())
      .slice()
      .reverse();
    return (
      panel(
        "Corrections",
        changes.length
          ? changes
              .map(
                (r) =>
                  `<details class="work-details"><summary>${esc(r.name)} · ${esc(r.day)} · ${esc(r.kind)} ${badge(r.status)}</summary>${correctionDetails(r)}${requestActions(r, "change")}${events(r)}</details>`,
              )
              .join("")
          : notice("No correction requests. Pending requests are shown across all dates."),
      ) +
      panel(
        "Time off",
        leave.length
          ? leave
              .map(
                (r) =>
                  `<details class="work-details"><summary>${esc(r.name)} · ${esc(r.from)} – ${esc(r.to)} · ${esc(r.category)} ${badge(r.status)}</summary>${leaveDetails(r)}${requestActions(r, "leave")}${events(r)}</details>`,
              )
              .join("")
          : notice("No leave requests. Pending requests are shown across all dates."),
        writer() ? b("Request time off", "wf-leave") : "",
      )
    );
  }
  const leaveDetails = (r) =>
    facts({
      Reason: r.reason,
      Office: sites.name(r),
      "Minutes paid per day": r.paid_minutes_per_day,
      "Request by": r.recorded_by?.name,
    });
  function correctionDetails(c) {
    const span = (label, r) =>
      r
        ? `<div class="work-option"><h4>${label}</h4><p>${esc(sites.name(r))}</p><p>${esc(dayTime(r.start))} → ${esc(dayTime(r.end))}</p>${breaksHtml(r.breaks)}<p>Paid time · ${Number.isInteger(r.paid_seconds) ? minute(r.paid_seconds) : "Open"}</p></div>`
        : "";
    return (
      `<div class="work-options">${span("Recorded", c.prior)}${span("Requested", c.proposed)}</div>` +
      facts({ Reason: c.reason, "Request by": c.recorded_by?.name })
    );
  }
  function requestActions(r, kind) {
    return actions(
      waiting(r) && admin()
        ? b("Approve", `wf-review:${kind}:${r.id}:approved`, "") +
            b("Decline", `wf-review:${kind}:${r.id}:declined`)
        : "",
      admin() && kind === "leave" && r.status === "approved"
        ? b("Cancel time off", `wf-review:${kind}:${r.id}:cancelled`)
        : "",
      waiting(r) && r.staff_id === self() && writer()
        ? b("Withdraw", `wf-review:${kind}:${r.id}:withdrawn`)
        : "",
    );
  }
  for (const [tabName, base] of [
    ["Manage", "Practice setup"],
    ["Inbox", "Team tasks"],
  ])
    section(tabName, base, "Time clock", () => page("clock", clockPanel));
  action("wf-punch", (action) => {
    const active = model.current,
      request_id = requestId();
    const title = { in: "Clock in", break: "Start break", resume: "End break", out: "Clock out" }[
      action
    ];
    dialog(
      title,
      note(`${window.enamelStaff.display_name} · Clock actions use the time of confirmation.`) +
        (action === "in"
          ? sites.input()
          : note(`Clocked in at ${sites.name(active)}. Clock out before changing offices.`)) +
        (action === "break"
          ? select("type", "Break type", [
              ["unpaid", "Unpaid"],
              ["paid", "Paid"],
            ])
          : "") +
        field("note", "Punch note", "textarea"),
      (d) =>
        api("workforce/clock", {
          request_id,
          action,
          note: d.note,
          entry_id: active?.id ?? null,
          revision: active?.revision ?? null,
          ...(action === "in" ? sites.choice(d) : {}),
          ...(action === "break" ? { paid: d.type === "paid" } : {}),
        }),
      "Confirm " + title.toLowerCase(),
    );
  });
  action("wf-detail", (id) => {
    const r = name("entries", id);
    paper(
      "Time record",
      `<article><h2>${esc(r.name)} · ${esc(r.day)}</h2>${facts({ Office: sites.name(r), Start: dayTime(r.start), End: dayTime(r.end), Status: msg(r.status), Note: r.note, "Recorded paid time": r.status === "closed" ? minute(r.paid_seconds) : null })}<h3>Breaks</h3>${breaksHtml(r.breaks)}<h3>History</h3>${events(r) || notice("No further actions.")}${model.changes
        .filter((c) => c.entry_id === r.id || c.result_entry_id === r.id)
        .map((c) => correctionDetails(c) + events(c))
        .join("")}</article>`,
    );
  });
  action("wf-void", (id) => {
    const r = name("entries", id),
      request_id = requestId();
    dialog(
      "Request void",
      note(
        `Remove ${dayTime(r.start)} from totals after approval. The original will remain on the time card.`,
      ) + field("reason", "Reason", "textarea", "", "required"),
      (d) =>
        api("workforce/corrections", {
          request_id,
          kind: "void",
          entry_id: r.id,
          revision: r.revision,
          staff_id: r.staff_id,
          reason: d.reason,
        }),
      "Request void",
    );
  });
  function interval(key, label, value = "") {
    return field(key, label, "datetime-local", value, "required step=1");
  }
  function appendBreak(r = {}) {
    const i = ++editorId;
    $("#wf-breaks").insertAdjacentHTML(
      "beforeend",
      `<div class="wf-break" data-break="${i}">${interval(`begin_${i}`, "Break start", local(r.start))}${interval(`finish_${i}`, "Break end", local(r.end))}${check(`paid_${i}`, "Paid", r.paid ? "checked" : "")}${b("Remove", `wf-drop-break:${i}`)}</div>`,
    );
  }
  action("wf-add-break", () => appendBreak());
  action("wf-drop-break", (i) => $(`[data-break="${i}"]`).remove());
  action("wf-edit", (id) => {
    const row = id ? name("entries", id) : null,
      staff_id = model.staff_id,
      request_id = requestId();
    const prior = dayOffset(localDate(), -1);
    const day = from <= prior && prior <= to ? prior : from;
    const start = local(row?.start) || day + "T08:00",
      end = local(row?.end) || (row ? local(model.now) : day + "T17:00");
    editorId = 0;
    dialog(
      row ? "Request time correction" : "Add missed shift",
      note(
        `${model.name} · Enter local times and all breaks in order. An administrator reviews this before totals change.`,
      ) +
        sites.input(row, staff_id === self()) +
        interval("start", "Start time", start) +
        interval("end", "End time", end) +
        `<div class="wide" id="wf-breaks"></div><div class="wide">${b("Add break", "wf-add-break")}</div>` +
        field("reason", "Reason for correction", "textarea", "", "required"),
      (d) =>
        api("workforce/corrections", {
          staff_id,
          request_id,
          entry_id: row?.id ?? null,
          revision: row?.revision ?? null,
          ...sites.choice(d, row),
          kind: row ? "correct" : "add",
          reason: d.reason,
          start: d.start,
          end: d.end,
          breaks: [...document.querySelectorAll("#wf-breaks [data-break]")].map((el) => {
            const key = el.dataset.break;
            return { start: d["begin_" + key], end: d["finish_" + key], paid: !!d["paid_" + key] };
          }),
        }),
      "Send for review",
      true,
    );
    for (const r of row?.breaks || []) appendBreak(r);
  });
  action("wf-leave", () => {
    const request_id = requestId();
    dialog(
      "Request time off",
      note(
        "Enter paid minutes for each selected calendar day, including weekends. Enter zero for unpaid time off. Keep medical details out of the reason.",
      ) +
        (admin() ? choiceStaff(model.staff_id, true) : "") +
        sites.input(null, !admin() || model.staff_id === self()) +
        select("category", "Type", [
          "vacation",
          "personal",
          "sick",
          "holiday",
          "training",
          "other",
        ]) +
        field("from", "First day", "date", localDate(), "required") +
        field("to", "Last day", "date", localDate(), "required") +
        minutes("paid", "Paid minutes per day", 0) +
        field("reason", "Request reason", "textarea", "", "required"),
      (d) =>
        api("workforce/leave", {
          staff_id: Number(d.team_member) || self(),
          request_id,
          from: d.from,
          to: d.to,
          category: d.category,
          ...sites.choice(d),
          paid_minutes_per_day: Number(d.paid),
          reason: d.reason,
        }),
      "Request leave",
    );
  });
  action("wf-review", (kind, id, status) => {
    const r = name(kind === "change" ? "changes" : "leave", id),
      withdraw = status === "withdrawn";
    const label = {
      approved: "Approve request",
      cancelled: "Cancel time off",
      withdrawn: "Withdraw request",
      declined: "Decline request",
    }[status];
    dialog(
      `${label} · ${r.name}`,
      `<div class="wide">${kind === "change" ? correctionDetails(r) : facts({ From: r.from, Through: r.to }) + leaveDetails(r)}</div>` +
        field("note", "Review note", "textarea", "", "required"),
      (d) =>
        withdraw
          ? api("workforce/withdraw", { kind, id: r.id, revision: r.revision, note: d.note })
          : api(`workforce/${kind === "change" ? "corrections" : "leave"}/${id}/review`, {
              status,
              revision: r.revision,
              note: d.note,
            }),
      label,
      true,
    );
  });
  function rosterPage(m) {
    const shifts = m.shifts.filter((s) => s.status === "scheduled");
    const days = Array.from({ length: 7 }, (_, n) => dayOffset(m.from, n));
    const dates = days
      .map(
        (d) =>
          `<div class="wf-day ${d === localDate() ? "today" : ""}"><h4>${esc(new Date(d + "T12:00").toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" }))}</h4>${
            shifts
              .filter((s) => s.day === d)
              .map(
                (s) =>
                  `<div class="wf-shift ${s.staff_id === self() ? "mine" : ""}"><b>${esc(s.name)}</b><span>${at(s.start)}–${at(s.end)}${s.start.slice(0, 10) !== s.end.slice(0, 10) ? " +1d" : ""}</span><small>${esc(s.job)} · ${esc(sites.location(s))}</small>${admin() ? b("Cancel", `wf-cancel:${s.id}`) : ""}</div>`,
              )
              .join("") || '<p class="muted">No shifts</p>'
          }${admin() ? b("Add", `shift-add:${d}`) : ""}</div>`,
      )
      .join("");
    const personal = shifts.filter((s) => s.staff_id === self());
    return (
      panel(
        "Staff coverage",
        `<div class="wf-grid">${dates}</div>`,
        actions(
          b("Print roster", "wf-print-roster"),
          admin() ? b("Schedule a shift", "shift-add", "") : "",
        ),
      ) +
      panel("My scheduled shifts", rosterRows(personal)) +
      (admin()
        ? panel(
            "Cancelled assignments",
            m.shifts
              .filter((s) => s.status === "cancelled")
              .map(
                (s) =>
                  `<details class="work-details"><summary>${esc(s.name)} · ${dayTime(s.start)}–${at(s.end)} · ${esc(s.job)}</summary>${events(s)}</details>`,
              )
              .join("") || notice("No cancellations for this week."),
          )
        : "")
    );
  }
  function rosterRows(list) {
    return list.length
      ? table(
          ["Staff member", "Start", "Finish", "Duration", "Assignment", "Location"],
          list.map((s) =>
            row([
              esc(s.name),
              dayTime(s.start),
              dayTime(s.end),
              format(s.duration_seconds),
              esc(s.job),
              esc(sites.location(s)),
            ]),
          ),
        )
      : notice("No assignments in this week.");
  }
  section("Manage", "Practice setup", "Staff schedule", () => page("roster", rosterPage));
  action("wf-print-roster", () =>
    paper(
      "Staff schedule",
      `<article><h2>Staff schedule · ${esc(model.from)} – ${esc(model.to)}</h2>${rosterRows(model.shifts.filter((s) => s.status === "scheduled"))}</article>`,
    ),
  );
  action("shift-add", (value) => {
    const date =
        value ||
        (rosterStart <= localDate() && dayOffset(rosterStart, 6) >= localDate()
          ? localDate()
          : rosterStart),
      key = requestId();
    dialog(
      "Schedule a shift",
      choiceStaff(self(), true) +
        field("job", "Assignment", "text", "", "required maxlength=120") +
        interval("start", "Shift start", date + "T08:00") +
        interval("end", "Shift end", date + "T17:00") +
        sites.input() +
        field("location", "Location", "text", "Main floor", "required maxlength=120") +
        field(
          "repeats",
          "Weeks including this shift",
          "number",
          1,
          "required min=1 max=26 step=1",
        ) +
        note(
          "Each weekly assignment appears on the team schedule. Any overlap or approved time off stops the series.",
        ),
      (d) =>
        api("workforce/shifts", {
          request_id: key,
          staff_id: Number(d.team_member),
          job: d.job,
          start: d.start,
          end: d.end,
          location: d.location,
          ...sites.choice(d),
          repeats: Number(d.repeats),
        }),
      "Save shift",
    );
  });
  action("wf-cancel", (id) => {
    const s = name("shifts", id);
    dialog(
      `Cancel shift · ${s.name}`,
      note(`${dayTime(s.start)} – ${dayTime(s.end)} · ${s.job}`) +
        select("scope", "Cancel", [
          ["one", "This shift only"],
          ["remaining", "This and all later shifts in this series"],
        ]) +
        field("reason", "Cancellation note", "textarea", "", "required"),
      (d) =>
        api(`workforce/shifts/${id}/cancel`, {
          revision: s.revision,
          reason: d.reason,
          remaining: d.scope === "remaining",
        }),
      "Cancel assignment",
    );
  });
  function timeSummary(s) {
    return (
      stats(s) +
      table(
        ["Day", "Start", "Finish", "Breaks", "Paid time"],
        s.entries.map((r) =>
          row([
            short(r.day, sites.name(r)),
            at(r.start),
            dayTime(r.end),
            breaksHtml(r.breaks),
            minute(r.paid_seconds),
          ]),
        ),
      ) +
      (s.leave.length
        ? table(
            ["Time off", "From", "To", "Paid time"],
            s.leave.map((l) =>
              row([
                short(l.category, sites.name(l)),
                esc(l.from),
                esc(l.to),
                minute(l.paid_seconds),
              ]),
            ),
          )
        : "")
    );
  }
  const cardFacts = (p) =>
    facts({
      "Planned pay date": p.pay_period?.pay_date,
      Submitted: p.recorded_by?.name,
      "Staff note": p.note,
      "Base rate": p.estimate ? money(p.estimate.rate_cents) : null,
      "Premium rate":
        p.estimate?.premium_rate_cents != null ? money(p.estimate.premium_rate_cents) : null,
      "Premium minutes": p.estimate?.premium_minutes,
      "Estimated gross": p.estimate ? money(p.estimate.estimated_cents) : null,
    });
  function history(list) {
    return list.length
      ? list
          .map(
            (
              p,
            ) => `<details class="work-details"><summary>${esc(p.name)} · ${esc(p.from)} – ${esc(p.to)} · ${minute(p.snapshot.paid_seconds)} ${badge(p.status)}</summary>
       ${cardFacts(p)}${window.enamelTimeRules.result(p)}${timeSummary(p.snapshot)}${actions(b("Print card", `wf-print:${p.id}`), admin() && p.status === "submitted" ? b("Approve card", `wf-decide:${p.id}:approved`, "") + window.enamelTimeRules.formAction(p) + b("Return card", `wf-decide:${p.id}:returned`) : "", admin() && p.status === "approved" ? b("Reopen card", `wf-decide:${p.id}:reopened`) : "")}${events(p)}</details>`,
          )
          .join("")
      : notice("No time cards overlap these dates.");
  }
  const approved = () =>
    model.periods.filter(
      (p) => p.status === "approved" && p.from >= model.from && p.to <= model.to,
    );
  function cards(m) {
    const s = m.summary;
    const blocked = m.periods.find(
      (p) =>
        p.staff_id === m.staff_id &&
        ["submitted", "approved"].includes(p.status) &&
        p.from <= m.to &&
        p.to >= m.from,
    );
    const reason = blocked
      ? `Overlaps ${blocked.status} card ${blocked.from} – ${blocked.to}.`
      : s.pending.length || s.open.length
        ? "Resolve leave requests, open shifts and corrections before submission."
        : m.to > localDate()
          ? "The period includes a future date."
          : !s.entries.length && !s.leave.length
            ? "Choose a period with work or approved time off."
            : "";
    return (
      (admin()
        ? `<div class="wf-reviewer">${choiceStaff(m.staff_id)}<div>${short(m.name, `${m.from} – ${m.to}`)}</div></div>`
        : "") +
      stats(s) +
      panel(
        "Period review",
        notice(
          reason ||
            "Submitting freezes these entries and any leave in this period. A submitted day cannot receive new punches.",
        ),
        actions(
          b("Print review", "wf-print"),
          !reason && writer() ? b("Submit card", "wf-submit", "") : "",
        ),
      ) +
      entryPanel(m) +
      panel(
        admin() ? "Time cards for the team" : "My time cards",
        history(m.periods.slice().reverse()),
        admin() && approved().length ? b("Export approved cards", "wf-export") : "",
      ) +
      (admin()
        ? panel(
            "Scheduled and recorded hours",
            table(
              ["Team member", "Scheduled", "Closed shifts", "Difference", ""],
              m.totals.map((t) =>
                row([
                  esc(t.name),
                  format(t.scheduled_seconds),
                  format(t.paid_seconds),
                  `${t.paid_seconds < t.scheduled_seconds ? "−" : ""}${format(Math.abs(t.paid_seconds - t.scheduled_seconds))}`,
                  b("Review", `wf-member:${t.id}`),
                ]),
              ),
            ) +
              notice(
                "Actual hours exclude unpaid breaks and leave. The approved card export includes only full cards contained within the selected period.",
              ),
          )
        : "") +
      requests(m)
    );
  }
  section("Manage", "Practice setup", "Time cards", () => page("card", cards));

  window.enamelWorkCard = {
    open(start, end, id) {
      if (!admin()) return;
      member = Number(id);
      from = start;
      to = end;
      workspace.go("Manage", "Time cards");
    },
  };
  action("pay-skip", (direction) => {
    const list = model?.pay_calendar || [];
    const selected = list.findIndex((v) => v.from === model.from && v.to === model.to);
    const item = list[selected + Number(direction)];
    if (selected < 0 || !item) throw Error("Choose another published pay period.");
    from = item.from;
    to = item.to;
    render();
  });
  document.addEventListener("change", (e) => {
    if (e.target.name !== "published_period") return;
    const chosen = model?.pay_calendar.find((v) => v.from === e.target.value);
    if (!chosen) return;
    from = chosen.from;
    to = chosen.to;
    render();
  });
  action("wf-member", (id) => {
    member = Number(id);
    render();
    window.scrollTo(0, 0);
  });
  action("wf-submit", () => {
    const m = model,
      key = requestId();
    dialog(
      `Submit card · ${m.name}`,
      (window.enamelPayPeriods.match(m)
        ? note(`Planned pay date · ${window.enamelPayPeriods.match(m).pay_date}`)
        : "") +
        `<div class="wide">${timeSummary(m.summary)}</div>` +
        field("note", "Submission note", "textarea") +
        confirm(
          `I reviewed ${m.from} through ${m.to}. I understand that submission locks the entire period.`,
        ),
      (d) =>
        api("workforce/submit", {
          request_id: key,
          staff_id: m.staff_id,
          from: m.from,
          to: m.to,
          snapshot: m.summary,
          pay_period: window.enamelPayPeriods.match(m),
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Submit for approval",
      true,
    );
  });
  action("wf-rates", (id) => window.enamelTimeRules.estimate(name("periods", id)));
  action("wf-decide", (id, status) => {
    const r = name("periods", id),
      ok = status === "approved",
      label = {
        approved: "Approve time card",
        returned: "Return for review",
        reopened: "Reopen period",
      }[status];
    dialog(
      label,
      note(`${r.name} · ${r.from} – ${r.to} · Paid time ${minute(r.snapshot.paid_seconds)}.`) +
        (ok
          ? field("rate", "Base hourly rate ($)", "number", "0", "step=0.01 min=0 required") +
            minutes("premium", "Premium work minutes", 0) +
            field("higher", "Premium hourly rate ($)", "number", 0, "required min=0 step=0.01") +
            `<strong id="wf-estimate" role="status"></strong>` +
            note(
              "Enter rates to estimate gross pay, or leave them at zero for hours only. Premium minutes replace regular working minutes. Leave uses the base rate. No deductions, payroll rules or transfers are applied.",
            )
          : "") +
        field("note", "Decision note", "textarea", "", "required") +
        (ok ? confirm("I checked the hours and optional rates.") : ""),
      (d) =>
        api(`workforce/periods/${id}/review`, {
          status,
          revision: r.revision,
          note: d.note,
          ...(ok
            ? {
                confirm: !!d.confirm,
                rate_cents: cents(d.rate),
                premium_minutes: Number(d.premium),
                premium_rate_cents: cents(d.higher),
              }
            : {}),
        }),
      label,
      true,
    );
    if (ok) {
      function update() {
        const d = new FormData($("#form")),
          premium = Number(d.get("premium")) * 60;
        const estimate =
          ((r.snapshot.paid_seconds - premium) * Math.round(Number(d.get("rate")) * 100) +
            premium * Math.round(Number(d.get("higher")) * 100)) /
          3600;
        $("#wf-estimate").textContent =
          premium > r.snapshot.work_seconds
            ? "Check premium time"
            : `Estimated gross · ${money(Math.round(estimate))}`;
      }
      for (const i of document.querySelectorAll("#fields input[type=number]"))
        i.addEventListener("input", update);
      update();
    }
  });
  action("wf-export", () =>
    download(
      `time-${model.from}-${model.to}`,
      [
        [
          "Card",
          "Staff ID",
          "Name",
          "Start",
          "End",
          "Worked seconds",
          "Unpaid break seconds",
          "Paid leave seconds",
          "Total paid seconds",
          "Premium minutes",
          "Hourly USD",
          "Premium USD",
          "Estimated gross USD",
          "Approver",
          "Rule ID",
          "Overtime seconds",
          "Weekend seconds",
          "Differential seconds",
          "Overtime hourly USD",
          "Weekend hourly USD",
          "Differential hourly USD",
          "Planned pay date",
        ],
        ...approved().map((p) => [
          p.id,
          p.staff_id,
          p.name,
          p.from,
          p.to,
          p.snapshot.work_seconds,
          p.snapshot.unpaid_seconds,
          p.snapshot.paid_leave_seconds,
          p.snapshot.paid_seconds,
          p.estimate.premium_minutes ?? "",
          p.estimate.rate_cents / 100,
          p.estimate.rule_id ? "" : p.estimate.premium_rate_cents / 100,
          p.estimate.estimated_cents / 100,
          p.events.at(-1)?.recorded_by?.name,
          p.estimate.rule_id ?? "",
          p.estimate.amounts?.overtime_seconds ?? "",
          p.estimate.amounts?.weekend_seconds ?? "",
          p.estimate.amounts?.differential_seconds ?? "",
          p.estimate.rates ? p.estimate.rates.overtime_cents / 100 : "",
          p.estimate.rates ? p.estimate.rates.weekend_cents / 100 : "",
          p.estimate.rates ? p.estimate.rates.differential_cents / 100 : "",
          p.pay_period?.pay_date ?? "",
        ]),
      ],
      "csv",
    ),
  );
  action("wf-print", (id) => {
    const item = id ? name("periods", id) : null,
      s = item?.snapshot || model.summary;
    paper(
      "Time card",
      `<article><small>Fictional practice · Time card · ${esc(item?.status || "Review")}</small><h2>${esc(item?.name || model.name)}</h2><p>${esc(s.from)} – ${esc(s.to)}</p>${timeSummary(s)}${item ? cardFacts(item) + window.enamelTimeRules.printed(item) + events(item) : ""}</article>`,
    );
  });
  action("wf-week", (n) => {
    rosterStart = Number(n) ? dayOffset(rosterStart, Number(n)) : monday();
    render();
  });
  action("wf-range", (kind) => {
    from =
      kind === "month"
        ? localDate().slice(0, 7) + "-01"
        : kind === "last"
          ? dayOffset(monday(), -7)
          : monday();
    to = kind === "last" ? dayOffset(monday(), -1) : localDate();
    render();
  });
  document.addEventListener("change", (e) => {
    const input = e.target;
    if (!input.closest("#content")) return;
    if (input.name === "wf_start") rosterStart = input.value || monday();
    else if (input.name === "wf_from") from = input.value || monday();
    else if (input.name === "wf_to") to = input.value || localDate();
    else if (input.name === "team_member" && input.closest(".wf-reviewer"))
      member = Number(input.value);
    else return;
    render();
  });
})();

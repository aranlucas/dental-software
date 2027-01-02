"use strict";
(() => {
  const { role, section, addTab, button: b, action, dialog, select, notice, facts } = workspace;
  const writable = () => role("admin", "clinician", "receptionist", "billing");
  const financial = () => role("admin", "billing", "read_only");

  const rows = (key) => state[key] || [];
  const staffOptions = () => [
    ["", "Unassigned"],
    ...rows("team").map((s) => [s.id, `${s.name} · ${s.role.replace("_", " ")}`]),
  ];
  const taskById = (id) => rows("tasks").find((t) => t.id === Number(id));
  const patientList = (id, optional = false) => window.enamelChartPicker.large()
    ? window.enamelChartPicker.field({selected:id,empty:optional?"Practice task":""})
    : select(
      "patient_id",
      "Patient",
      [
        ...(optional ? [["", "Practice task"]] : []),
        ...rows("patients").map((p) => [p.id, `${p.name} · #${p.id}`]),
      ],
      id,
    );
  const href = (name, pid, label = name, segment = "") =>
    b(label, `jump:${name}:${pid}:${segment}`);
  const isWaiting = (a) =>
    a.arrived_at && !a.seated_at && !a.dismissed_at && a.status !== "completed";
  const pending = (a) => !["completed", "cancelled", "broken"].includes(a.status);
  const active = (a) => !["cancelled", "broken"].includes(a.status);
  const due = (t, when = localDate()) => t.status === "open" && t.due_date && t.due_date <= when;
  const sum = (items, key) => items.reduce((total, i) => total + (i[key] || 0), 0);
  const nameOf = (id) => patient(id)?.name || "Unknown patient";
  let taskScope = "open",
    ownTasks = false,
    contactScope = "all",
    search = "",
    outreachDays = 7;
  const when = (t) =>
    t.due_date
      ? `<span class="${t.due_date < localDate() && t.status === "open" ? "team-overdue" : ""}">${esc(t.due_date)}</span>`
      : "No date";
  const taskActions = (t) =>
    [
      t.preparation &&
      pending(
        rows("appointments").find((v) => v.id === t.preparation.appointment_id) || {
          status: "cancelled",
        },
      )
        ? b("Prepare visit", "vp-view:" + t.preparation.appointment_id)
        : "",
      window.enamelThreadLink?.(t) || "",
      t.treatment_outreach ? b("Review attempts", "tc-open:" + t.patient_id) : "",
      t.patient_id ? href("Chart", t.patient_id, "Chart") : "",
      writable()
        ? b("Edit", `task-edit:${t.id}`) +
          btn(t.status === "done" ? "Reopen" : "Complete", `task:${t.id}`, "secondary")
        : "",
    ].join("");
  function taskRows(items) {
    return table(
      ["Task", "Owner", "Due", "Status", ""],
      items.map((t) =>
        row([
          `<b>${esc(t.title)}</b><small>${esc(t.patient_id ? nameOf(t.patient_id) : "Practice")}${t.priority === "urgent" ? " · Urgent" : ""}</small>` +
            (window.enamelTaskLists?.meta(t)||"") +
            (t.details || t.events?.length
              ? `<details class="team-history"><summary>History</summary><p>${esc(t.details)}</p>${(t.events || []).map((e) => `<div class="work-event"><small>${esc(date(e.recorded_at))} · ${esc(e.recorded_by?.name || "Staff")} · ${esc(e.status)}</small><p>${esc(e.note)}</p>${e.before ? facts(Object.fromEntries(Object.entries(e.before).map(([key, value]) => [`Prior ${key.replace("_", " ")}`, value?.name || value?.start || value || "—"]))) : ""}</div>`).join("")}</details>`
              : ""),
          esc(t.assignee?.name || "Unassigned"),
          when(t),
          badge(t.status),
          `<div class="actions">${taskActions(t)}</div>`,
        ]),
      ),
    );
  }
  function taskBoard() {
    const tasks = rows("tasks")
      .filter((t) => !ownTasks || t.assignee?.id === window.enamelStaff.id)
      .filter(
        (t) =>
          taskScope === "all" ||
          (taskScope === "due"
            ? due(t)
            : taskScope === "urgent"
              ? t.status === "open" && t.priority === "urgent"
              : t.status === taskScope),
      )
      .filter((t) =>
        [t.title, t.details, t.assignee?.name, patient(t.patient_id)?.name]
          .join(" ")
          .toLowerCase()
          .includes(search.toLowerCase()),
      )
      .sort(
        (a, b) =>
          Number(b.priority === "urgent") - Number(a.priority === "urgent") ||
          (a.due_date || "z").localeCompare(b.due_date || "z") ||
          b.id - a.id,
      );
    return (
      toolbar(
        "Team tasks",
        "Assign work, track callbacks and record handoffs.",
        b("Refresh", "refresh") + b("Daily work","wd-reset") + (window.enamelTaskLists?.jump()||"") + (writable() ? b("New task", "task-edit", "") : ""),
      ) +
      `<div class="team-filters">${select(
        "task_scope",
        "Show",
        [
          ["open", "Open"],
          ["due", "Due or overdue"],
          ["urgent", "Urgent"],
          ["done", "Completed"],
          ["all", "All tasks"],
        ],
        taskScope,
      )}
     <label>Search tasks<input type="search" id="team-search" placeholder="Patient, owner or task" value="${esc(search)}"></label><label class="work-check"><input type="checkbox" name="my_tasks" ${ownTasks ? "checked" : ""}>Assigned to me</label></div>` +
      panel(
        `${tasks.length} ${tasks.length === 1 ? "task" : "tasks"}`,
        tasks.length ? taskRows(tasks) : notice("No tasks match these filters."),
      )
    );
  }
  addTab("Inbox", '<path d="M3 14 6 5h12l3 9v5H3zM3 14h6l1.5 2h3l1.5-2h6"/>', taskBoard);
  action("task-edit", (id, pid, listId) => {
    if (!writable()) return;
    const t = taskById(id) || {};
    const assigned = t.assignee;
    const people = staffOptions();
    if (assigned && !people.some(([id]) => id === assigned.id))
      people.push([assigned.id, `${assigned.name} · Inactive`]);
    dialog(
      id ? "Edit team task" : "New team task",
      field("title", "Task", "text", t.title || "", "required maxlength=500") +
        (id
          ? `<div><b>${esc(t.patient_id ? nameOf(t.patient_id) : "Practice")}</b><p class="muted">Created ${esc(date(t.created_at))}</p></div>`
          : patientList(pid || "", true)) +
        select("assignee_id", "Assign to", people, assigned?.id || "") +
        field("due_date", "Due date", "date", id ? t.due_date : localDate()) +
        select("priority", "Priority", ["normal", "urgent"], t.priority || "normal") +
        select("status", "Task status", ["open", "done"], t.status || "open") +
        (window.enamelTaskLists?.ext.hint?.(t)||"") +
        (window.enamelTaskLists?.fields(t,pid,listId)||"") +
        field("details", "Details", "textarea", t.details || "") +
        (id ? field("comment", "Add a handoff note", "textarea") : "") +
        '<p class="wide muted">All staff can see team tasks. Keep clinical information in the chart.</p>',
      (d) =>
        api(
          id ? `tasks/${t.id}` : "tasks",
          {
            ...(window.enamelTaskLists?.collect(t,d)||d),
            assignee_id: Number(d.assignee_id) || null,
            ...(id ? { revision: t.revision || 0 } : { patient_id: Number(d.patient_id) || null }),
          },
          id ? "PUT" : "POST",
        ),
      "Save task",
      true,
    );
  });

  function contactRows(items) {
    return table(
      ["When", "Patient", "Contact", "Details", "Follow-up"],
      items.map((c) =>
        row([
          `${esc(date(c.created_at))}<small>${esc(c.recorded_by?.name)}</small>`,
          `${esc(nameOf(c.patient_id))}<small>${c.appointment_id ? `Visit #${c.appointment_id}` : ""}</small>`,
          `${esc(c.direction)} · ${esc(c.channel.replace("_", " "))}<small>${esc(c.outcome)}</small>`,
          `<b>${esc(c.subject)}</b>${c.recipient ? `<small>${esc(c.recipient.name)} · ${esc(c.recipient.relationship)} · ${esc(c.recipient.purpose)}</small>` : ""}<p class="team-body">${esc(c.body)}</p>${c.confirmation ? badge(c.confirmation) : ""}`,
          c.task_id
            ? (writable()
                ? b(`Task #${c.task_id}`, `task-edit:${c.task_id}`)
                : `Task #${c.task_id}`) + `<small>${esc(taskById(c.task_id)?.status)}</small>`
            : "—",
        ]),
      ),
    );
  }
  function contactLog(patientOnly = false) {
    if (patientOnly && !current()) return notice("Choose a patient to see contacts.");
    const personal = patientOnly || contactScope === "patient";
    const items = (personal ? related("communications") : [...rows("communications")]).reverse();
    const actions = writable() && current() ? b("Log contact", `contact:${patientId}`, "") : "";
    const confirmations = personal ? related("confirmation_events").reverse() : [];
    return (
      toolbar(
        "Contact log",
        personal ? esc(current()?.name) : "All patients · Staff-recorded contacts",
        (!patientOnly
          ? select(
              "contact_scope",
              "Show contacts",
              [
                ["all", "All patients"],
                ["patient", "Current patient"],
              ],
              contactScope,
            )
          : "") + actions,
      ) +
      panel(
        "Patient communications",
        items.length ? contactRows(items) : notice("No administrative contact entries yet."),
      ) +
      (confirmations.length
        ? panel(
            "Appointment confirmations",
            table(
              ["When", "Visit", "Channel", "Outcome", "Note"],
              confirmations.map((c) =>
                row([
                  esc(date(c.created_at)),
                  esc(date(c.appointment_start)),
                  esc(c.channel),
                  badge(c.confirmation),
                  esc(c.note),
                ]),
              ),
            ),
          )
        : "")
    );
  }
  section("Inbox", "Team tasks", "Contact log", () => contactLog());
  section("Chart", "Chart & history", "Contacts", () => contactLog(true));
  const channelOptions = [
    ["phone", "Phone"],
    ["email", "Email"],
    ["text", "Text"],
    ["in_person", "In person"],
    ["letter", "Letter"],
    ["other", "Other"],
  ];
  action("contact", (pid, visitId, source, representative) => {
    if (!writable()) return;
    const p = patient(pid);
    if (!p) throw Error("Choose a patient first.");
    const visits = rows("appointments")
      .filter((a) => a.patient_id === p.id && pending(a))
      .sort((a, b) => a.start.localeCompare(b.start));
    const visit = visits.find((a) => a.id === Number(visitId));

    const recipient =
      representative &&
      rows("patient_contacts").find(
        (r) => r.id === Number(representative) && r.patient_id === p.id,
      );
    if (representative && !recipient) throw Error("Choose a current contact.");
    const purposes = recipient
      ? recipient.permissions.filter((k) => ["scheduling", "billing", "emergency"].includes(k))
      : [];
    const contactCard = recipient
      ? `<div class="wide work-note"><b>${esc(recipient.name)}</b> · ${esc(recipient.relationship)}<br>${esc(recipient.phone)} · ${esc(recipient.email || "No email")}</div>` +
        select("purpose", "Contact purpose", purposes)
      : null;
    const subject = visit
      ? "Appointment reminder"
      : source === "recall"
        ? "Recall follow-up"
        : source === "treatment"
          ? "Treatment follow-up"
          : "";
    dialog(
      `Log contact · ${p.name}`,
      (contactCard ||
        `<div class="wide work-note">${esc(p.mobile_phone || p.phone || "No phone")} · ${esc(p.email || "No email")} · Text consent ${esc(p.consent_text || "unknown")} · Preferred ${esc(p.contact_preference || "not recorded")}</div>`) +
        select(
          "channel",
          "Channel",
          recipient
            ? channelOptions.filter(([c]) => c !== "text" && (c !== "email" || recipient.email))
            : channelOptions,
          "phone",
        ) +
        select("direction", "Direction", ["outbound", "inbound"]) +
        field("subject", "Subject", "text", subject, "required maxlength=500") +
        select("outcome", "Contact outcome", [
          "connected",
          "message left",
          "no answer",
          "received",
          "follow up",
          "declined",
        ]) +
        select(
          "appointment_id",
          "Related visit",
          [
            ["", "None"],
            ...visits.map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.reason}`]),
          ],
          visit?.id || "",
        ) +
        (attendanceRole()
          ? select("confirmation", "Update confirmation", [
              ["", "Leave unchanged"],
              ["contacted", "Contacted"],
              ["confirmed", "Confirmed"],
              ["declined", "Declined"],
            ])
          : "") +
        field("body", "Contact notes", "textarea", "", "required maxlength=5000") +
        field("follow_up", "Callback date (optional)", "date") +
        select("assignee_id", "Callback owner", staffOptions()) +
        '<p class="wide muted">Save an administrative contact visible to all staff. No email or text is sent. A callback date creates a team task.</p>',
      (d) => {
        const a = visits.find((v) => v.id === Number(d.appointment_id));
        return api("team/contacts", {
          ...d,
          ...(recipient ? { contact_id: recipient.id } : {}),
          patient_id: p.id,
          appointment_id: a?.id ?? null,
          assignee_id: Number(d.assignee_id) || null,
          confirmation: d.confirmation || null,
          confirmation_revision: a?.confirmation_revision || 0,
          expected_start: a?.start ?? null,
        });
      },
      "Save contact",
      true,
    );
  });

  function outreach() {
    const through = dayOffset(localDate(), outreachDays);
    const visits = rows("appointments").filter(
      (a) =>
        pending(a) &&
        a.start.slice(0, 10) >= localDate() &&
        a.start.slice(0, 10) <= through &&
        a.confirmation !== "confirmed",
    );
    const held = new Set();
    for (const event of rows("return_events")) {
      for (const id of event.recall_ids) {
        if (["stopped", "limit"].includes(event.status) || event.next_day > localDate())
          held.add(id);
        else held.delete(id);
      }
    }
    const recalls = rows("recalls").filter(
      (r) => r.status === "due" && r.due_date <= through && !held.has(r.id) && !role("billing"),
    );
    const contacts = new Map(rows("communications").map((c) => [c.patient_id, c]));
    const items = [
      ...visits.map((a) => ({
        pid: a.patient_id,
        visit: a.id,
        due: a.start,
        reason: `Visit · ${a.confirmation || "unconfirmed"}`,
      })),
      ...recalls.map((r) => ({
        pid: r.patient_id,
        due: r.due_date,
        recall: r.id,
        reason: `Recall · ${r.kind}`,
      })),
    ].sort((a, b) => a.due.localeCompare(b.due));
    return (
      toolbar(
        "Outreach",
        "Upcoming visits needing confirmation and due recalls through " + esc(through),
        select(
          "outreach_days",
          "Look ahead",
          [
            [0, "Today"],
            [3, "3 days"],
            [7, "7 days"],
            [30, "30 days"],
          ],
          outreachDays,
        ),
      ) +
      panel(
        `${items.length} contacts to review`,
        items.length
          ? table(
              ["When", "Patient", "Reason", "Last contact", ""],
              items.map((i) => {
                const p = patient(i.pid),
                  last = contacts.get(i.pid);
                return row([
                  esc(i.due.replace("T", " ")),
                  `<b>${esc(p?.name)}</b><small>${esc(p?.mobile_phone || p?.phone || p?.email || "No contact on file")}</small>`,
                  esc(i.reason),
                  last ? `${esc(last.outcome)}<small>${esc(date(last.created_at))}</small>` : "—",
                  `<div class="actions">${i.recall ? b("Review return", `rt-locate:${i.pid}`) : writable() ? b("Log contact", `contact:${i.pid}:${i.visit}:appointment`) : ""}${href("Chart", i.pid, "History", "Contacts")}</div>`,
                ]);
              }),
            )
          : notice("No outstanding confirmations or recalls in this window."),
      )
    );
  }
  section("Inbox", "Team tasks", "Outreach", outreach);
  document.addEventListener("change", (e) => {
    if (e.target.name === "task_scope") taskScope = e.target.value;
    else if (e.target.name === "my_tasks") ownTasks = e.target.checked;
    else if (e.target.name === "contact_scope") contactScope = e.target.value;
    else if (e.target.name === "outreach_days") outreachDays = Number(e.target.value);
    else return;
    render();
  });
  document.addEventListener("input", (e) => {
    if (e.target.id !== "team-search") return;
    search = e.target.value;
    const caret = e.target.selectionStart;
    render();
    $("#team-search").focus();
    $("#team-search").setSelectionRange(caret, caret);
  });
  window.addEventListener("enamel-logout", () => {
    taskScope = "open";
    ownTasks = false;
    contactScope = "all";
    search = "";
    outreachDays = 7;
  });
  function days() {
    return `${b("← Previous", "work-day:-1")}${b("Today", "work-day:0")}${b("Next →", "work-day:1")}<input type="date" id="schedule-navigation-date" aria-label="Schedule anchor date" value="${esc(day)}">${b("Refresh", "refresh")}${b("Print", "print")}`;
  }
  action("work-day", (n) => {
    day = Number(n) ? dayOffset(day, Number(n)) : localDate();
    render();
  });
  const staffCanBook = () => role("admin", "clinician", "receptionist");
  const daily = () =>
    rows("appointments")
      .filter((a) => a.start.slice(0, 10) === day && (window.enamelOffice?.matches(a) ?? true))
      .sort((a, b) => a.start.localeCompare(b.start));
  const tasksForToday = () =>
    rows("tasks")
      .filter((t) => due(t, day))
      .sort((a, b) => a.due_date.localeCompare(b.due_date));
  const nextAttendance = (a) =>
    !a.arrived_at ? ["Arrive", "arrive"] : !a.seated_at ? ["Seat", "seat"] : ["Dismiss", "dismiss"];
  function dailyHuddle() {
    const all = daily(),
      visits = all.filter(active),
      upcoming = visits.filter(pending),
      tasks = tasksForToday();
    const claims = rows("claims").filter((c) => ["draft", "ready", "submitted"].includes(c.status));
    const unscheduled = rows("appointment_queue").filter((q) =>
      ["planned", "unscheduled"].includes(q.status),
    );
    const referrals = rows("referrals").filter(
      (r) => !["closed", "cancelled", "declined"].includes(r.status) && r.due_date <= day,
    );
    const lab = rows("lab_cases").filter(
      (r) =>
        (["draft", "sent"].includes(r.status) && r.due_date <= day) ||
        (r.slip_id &&
          !labTrackModel.closed(r) &&
          ((r.check_on && r.check_on <= day) ||
            (r.status === "received" && !labTrackModel.ready(r)))),
    );
    const cases = rows("treatment_cases").filter(
      (c) => ["presented", "deferred"].includes(c.status) && c.follow_up <= day,
    );
    const recalls = rows("recalls").filter((r) => r.status === "due" && r.due_date <= day);
    const entries = rows("ledger").filter((l) => l.service_date === day);
    const collected = -sum(
      entries.filter((l) => ["payment", "refund"].includes(l.kind)),
      "amount_cents",
    );
    const production = sum(
      entries.filter((l) => ["charge", "adjustment"].includes(l.kind)),
      "amount_cents",
    );
    const taskBar = `<div class="actions">${b("All tasks", "jump:Inbox:0")}${writable() ? b("New task", "task-edit", "") : ""}</div>`;
    const dueWork = [
      ...recalls.map((r) => [
        r.due_date,
        r.patient_id,
        `Recall · ${r.kind}`,
        staffCanBook()
          ? btn("Schedule", `recall-schedule:${r.id}`, "secondary")
          : href("Chart", r.patient_id),
      ]),
      ...lab.map((l) => [
        l.check_on && l.check_on <= day ? l.check_on : l.due_date,
        l.patient_id,
        `Lab · ${l.description}`,
        l.slip_id ? b("Open case", "lw-open:" + l.id) : href("Chart", l.patient_id, "Chart"),
      ]),
      ...referrals.map((r) => [
        r.due_date,
        r.patient_id,
        `Referral · ${r.contact}`,
        b("Referrals", "consult-open:" + r.id),
      ]),
      ...cases.map((c) => [
        c.follow_up,
        c.patient_id,
        `Treatment · ${c.name}`,
        href("Treatment", c.patient_id, "Cases", "Cases"),
      ]),
    ].sort(([a], [b]) => a.localeCompare(b));
    const measures = [
      [
        "Patients",
        new Set(visits.map((a) => a.patient_id)).size,
        `${visits.length} visits · ${all.length - visits.length} cancelled or broken`,
      ],
      [
        "Awaiting confirmation",
        upcoming.filter((a) => a.confirmation !== "confirmed").length,
        `${visits.filter(isWaiting).length} in waiting room`,
      ],
      ["Follow-ups", dueWork.length, `${tasks.length} team tasks due separately`],
      ["Unscheduled", unscheduled.length, "Pending queue · all dates"],
    ];
    const patientFlags = (a) => {
      const id = a.patient_id,
        flags = [];
      if (patient(id)?.medical_alerts || window.enamelMedical?.alerts(id).length)
        flags.push("Medical alert");
      if (window.enamelMedical?.due(id, day)) flags.push("Health check due");
      if (window.enamelPeople?.flags(id, "Schedule", day).length) flags.push("Office alert");
      if (rows("patient_forms").some((f) => f.patient_id === id && f.status === "draft"))
        flags.push("Forms pending");
      if (window.enamelInstrumentTrace?.flag(id)) flags.push("Pack review due");
      const labStatus = window.enamelLabTracking?.flag(a);
      if (labStatus) flags.push(labStatus);
      else if (lab.some((l) => l.patient_id === id)) flags.push("Lab due");
      if (cases.some((c) => c.patient_id === id)) flags.push("Case review");
      if (recalls.some((r) => r.patient_id === id)) flags.push("Recall due");
      if (tasks.some((t) => t.patient_id === id)) flags.push("Task due");
      return flags.map(badge).join(" ") || "—";
    };
    return (
      toolbar(
        "Daily huddle",
        new Date(day + "T12:00").toLocaleDateString([], { dateStyle: "full" }),
        days(),
      ) +
      `<div class="team-metrics">${measures.map(([label, value, hint]) => stat(label, value, hint)).join("")}</div>` +
      panel(
        "Visit readiness",
        visits.length
          ? table(
              ["Time", "Patient", "Visit", "Progress", "Review", "Next step"],
              visits.map((a) => {
                const [label, action] = nextAttendance(a);
                return row([
                  esc(a.start.slice(11, 16)),
                  `${person(patient(a.patient_id))}<small>${esc(a.reason)}</small>`,
                  `${esc(a.provider)}<small>${esc(a.operatory)}</small>`,
                  `${badge(a.status === "completed" ? "completed" : attendanceState(a))}<small>${esc(a.confirmation || "unconfirmed")}</small>`,
                  patientFlags(a),
                  `<div class="actions">${href("Chart", a.patient_id)}${window.enamelCalls?.button(a) || ""}${window.enamelVirtualVisits?.button(a)||""}${pending(a) ? b("Prepare", "vp-view:" + a.id) : ""}${a.seated_at || a.status === "completed" ? b("Check out", "dp-view:" + a.id) : ""}${staffCanBook() && pending(a) && !a.dismissed_at ? btn(label, `attendance-${action}:${a.id}`, "secondary") : ""}${writable() && pending(a) ? b("Contact", `contact:${a.patient_id}:${a.id}`) : ""}</div>`,
                ]);
              }),
            )
          : notice("No active visits on this date."),
        b("Open schedule", "jump:Schedule:0"),
      ) +
      (financial()
        ? `<div class="cards">${stat("Net production", money(production), "Posted charges plus adjustments")}${stat("Net collections", money(collected), "Payments less refunds")}${stat("Open claims", claims.length, "Pending across all service dates")}</div>`
        : "") +
      panel(
        "Due and overdue",
        dueWork.length
          ? table(
              ["Due", "Patient", "Work", ""],
              dueWork.map(([date, id, reason, action]) =>
                row([esc(date), esc(nameOf(id)), esc(reason), action]),
              ),
            )
          : notice("No follow-ups due by this date."),
      ) +
      panel(
        "Team callbacks and tasks",
        tasks.length ? taskRows(tasks) : notice("No due tasks."),
        taskBar,
      )
    );
  }
  section("Schedule", "Appointments", "Daily huddle", dailyHuddle);
  section(
    "Schedule",
    "Appointments",
    "Waiting room",
    () =>
      toolbar("Waiting room", "Arrival, seating and dismissal for the selected date.", days()) +
      attendancePanel(),
  );
  section("Schedule", "Appointments", "Chair view", () => window.enamelCalendar.draw());
})();

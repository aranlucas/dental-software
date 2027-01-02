"use strict";
(() => {
  const {
    action,
    records: rows,
    byId: get,
    role,
    go,
    dialog,
    select,
    notice,
    button: b,
    actions,
    note,
    confirm,
    requestId,
    check,
    facts,
  } = workspace;
  const { ext, listMenu, listLink, byList, scopeLabel } = window.enamelTaskLists;
  const canEdit = () => role("admin", "receptionist", "billing", "clinician");
  const days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
  const patterns = {
    once: "One time",
    daily: "Days",
    weekly: "Weeks",
    monthly: "Months on the same date",
    month_end: "Months on the last day",
    ordinal: "Months on the same weekday and week number",
    last_weekday: "Months on the last occurrence of this weekday",
    yearly: "Years",
  };
  const weekday = (d) => (new Date(`${d}T12:00`).getDay() + 6) % 7;

  function label(r) {
    if (r.pattern === "once") return "One time";
    const unit = { daily: "day", weekly: "week", yearly: "year" }[r.pattern] || "month";
    const interval = r.every === 1 ? `Every ${unit}` : `Every ${r.every} ${unit}s`;
    const first = new Date(r.first + "T12:00");
    const name = days[weekday(r.first)];
    const detail = {
      weekly: r.weekdays.map((n) => days[n - 1]).join(", "),
      monthly: `Day ${first.getDate()}`,
      month_end: "Last day",
      ordinal: `${["First", "Second", "Third", "Fourth"][Math.floor((first.getDate() - 1) / 7)]} ${name}`,
      last_weekday: `Last ${name}`,
    }[r.pattern];
    return interval + (detail ? " · " + detail : "");
  }
  const schedule = (f) => ({
    pattern: f.pattern.value,
    every: f.pattern.value === "once" ? 1 : Number(f.every.value),
    first: f.first.value,
    time: f.time.value,
    until: f.pattern.value === "once" ? "" : f.until.value,
    weekdays:
      f.pattern.value === "weekly"
        ? days.map((_, i) => i + 1).filter((n) => f["weekday_" + n].checked)
        : [],
  });
  const actor = () => window.enamelStaff.id;
  const currentTask = (r) => get("tasks", r.task_id);
  const ordered = (r) =>
    rows("tasks")
      .filter((t) => t.routine_id === r.id)
      .sort((a, b) => b.occurrence - a.occurrence);
  const allowed = (r) =>
    canEdit() &&
    r.status === "active" &&
    (role("admin") || r.recorded_by.id === actor() || currentTask(r)?.assignee?.id === actor());
  const open = (key) => {
    active = true;
    chosen = Number(key) || null;
    go("Inbox", "Task lists");
  };
  let active = false,
    chosen = null;
  ext.nav = () => b("Routines", "tr-show");
  ext.reset = () => {
    active = false;
    chosen = null;
  };
  window.addEventListener("enamel-logout", ext.reset);
  ext.buttons = (t) => (t.routine_id ? b("Routine", "tr-show:" + t.routine_id) : "");
  ext.stamp = (t) =>
    t.routine_id
      ? `<small>Routine #${t.routine_id} · ${t.occurrence} · ${esc(t.due_time)}</small>`
      : "";
  ext.hint = (t) =>
    t.routine_id
      ? note(
          `Routine #${t.routine_id} · Scheduled ${t.scheduled_date} at ${t.due_time}. Changing the due date affects this occurrence alone. The latest title, details, priority, list and owner carry into the next task. Handoff comments and visit links stay here.`,
        )
      : "";
  ext.draw = () => (active ? routinePage() : "");
  action("tr-show", (id) => open(id));
  action("tr-back", () => {
    ext.reset();
    go("Inbox", "Task lists");
  });
  function routineRow(r) {
    const t = currentTask(r);
    const context = t?.patient_id
      ? patient(t.patient_id)?.name
      : r.patient_id
        ? patient(r.patient_id)?.name
        : "Practice";
    return row([
      `<b>${esc(t?.title || r.title)}</b><small>#${r.id} · ${esc(context)} · ${esc(r.status)}</small>`,
      `${esc(label(r.schedule))}<small>${esc(r.schedule.first)} at ${esc(r.schedule.time)}${r.schedule.until ? " through " + esc(r.schedule.until) : ""}</small>`,
      `${esc(t?.assignee?.name || "—")}<small>${esc(t ? scopeLabel(t.task_list_id) : "")}</small>`,
      t
        ? `${esc(t.due_date || "No date")} · ${esc(t.status)}<small>Occurrence ${t.occurrence}</small>`
        : `${r.occurrence} created`,
      actions(
        b("History", "tr-show:" + r.id),
        t && canEdit() ? b("Edit task", "task-edit:" + t.id) : "",
        allowed(r) ? b("Stop routine", "tr-stop:" + r.id) : "",
      ),
    ]);
  }
  function history(r) {
    const list = ordered(r);
    const stopped = r.events.find((e) => e.status === "stopped");
    return panel(
      `Routine #${r.id} · ${esc(r.title)}`,
      `<div class="body">${facts({ "Set up by": r.recorded_by.name, Start: r.schedule.first, Repeat: label(r.schedule), "End date": r.schedule.until, Stopped: stopped?.reason, "Stopped by": stopped?.recorded_by?.name })}</div>` +
        table(
          ["Task", "Planned date", "Due date", "Owner", "Status", ""],
          list.map((t) =>
            row([
              `#${t.id} · ${esc(t.title)}<small>Occurrence ${t.occurrence}</small>`,
              `${esc(t.scheduled_date)} · ${esc(t.due_time)}`,
              esc(t.due_date || "—"),
              esc(t.assignee?.name || "Unassigned"),
              esc(t.status),
              canEdit() ? b("Edit occurrence", "task-edit:" + t.id) : "",
            ]),
          ),
        ),
      b("Close history", "tr-show"),
    );
  }
  function routinePage() {
    const all = rows("task_routines")
      .slice()
      .sort((x, y) => Number(y.status === "active") - Number(x.status === "active") || y.id - x.id);
    const which = all.find((r) => r.id === chosen);
    return (
      toolbar(
        "Office routines",
        "A completed task releases the next occurrence on its original schedule.",
        actions(
          b("Back to task lists", "tr-back"),
          canEdit() ? b("New routine", "tr-new", "") : "",
        ),
      ) +
      (which ? history(which) : "") +
      panel(
        "Scheduled tasks",
        all.length
          ? table(["Routine", "Repeat", "Owner", "Current task", ""], all.map(routineRow))
          : notice("Create a shared reminder to repeat office work."),
      ) +
      notice(
        "Upcoming tasks are visible before the due date. No background service or external notification is used.",
      )
    );
  }
  action("tr-stop", (id) => {
    const r = get("task_routines", id);
    if (!r || !allowed(r)) return;
    const t = currentTask(r);
    dialog(
      "Stop routine",
      note(`Stop future occurrences of ${t.title}. The current task #${t.id} stays open.`) +
        field("reason", "Reason", "text", "", "required maxlength=500") +
        confirm("Stop the routine and keep its history."),
      (d) =>
        api("tasklists/stop", {
          id: r.id,
          revision: r.revision,
          task_id: t.id,
          task_revision: t.revision,
          reason: d.reason,
          confirm: true,
        }),
      "Stop future tasks",
    );
  });
  action("tr-new", () => {
    if (!canEdit()) return;
    const people = rows("team").filter((s) => s.role !== "read_only");
    const req = requestId();
    const start = localDate();
    let verified = null;
    dialog(
      "New office routine",
      field("title", "Task name", "text", "", "required maxlength=500") +
        select(
          "owner",
          "Task owner",
          [["", "Unassigned"], ...people.map((r) => [r.id, r.name])],
          actor(),
        ) +
        listMenu("list", "Task list") +
        select("priority", "Priority", ["normal", "urgent"], "normal") +
        (window.enamelChartPicker.large()
          ? window.enamelChartPicker.field({selected:"",title:"Task for",scope:"active",empty:"Practice"})
          : select("patient_id", "Task for", [
          ["", "Practice"],
          ...rows("patients")
            .filter((p) => p.status === "active")
            .map((p) => [p.id, p.name + " · #" + p.id]),
        ])) +
        field("details", "Task details", "textarea", "", "maxlength=2000") +
        note(
          "Future tasks use the latest title, details, owner, list and priority. All team members can see them. Keep clinical information in the chart.",
        ) +
        `<fieldset id="tr-schedule" class="wide"><legend>Calendar</legend>` +
        field("first", "First due date", "date", start, "required") +
        field("time", "Local due time", "time", "09:00", "required") +
        select("pattern", "Repeat", Object.entries(patterns), "weekly") +
        field("every", "Every", "number", 1, "min=1 max=365 step=1 required") +
        field("until", "End on (optional)", "date", "") +
        `<div class="wide" id="tr-days">${days.map((w, i) => check("weekday_" + (i + 1), w, weekday(start) === i ? "checked" : "")).join("")}</div></fieldset>` +
        `<div class="wide">${b("Preview dates", "tr-preview")}<div aria-live="polite" id="tr-dates"></div></div>` +
        confirm("I reviewed the dates and the shared task details."),
      async (d) => {
        const rule = schedule($("#form").elements);
        if (!verified || verified.key !== JSON.stringify(rule))
          throw Error("Preview the current dates before saving.");
        const p = patient(d.patient_id);
        await api("tasklists/start", {
          title: d.title,
          details: d.details,
          patient_id: p?.id || null,
          identity: p ? { name: p.name, dob: p.dob ?? null } : null,
          priority: d.priority,
          assignee_id: Number(d.owner) || null,
          task_list: listLink(byList(d.list)),
          schedule: rule,
          dates: verified.dates,
          confirm: true,
          request_id: req,
        });
      },
      "Create routine",
      true,
    );
    const f = $("#form").elements;
    function refresh() {
      verified = null;
      $("#tr-dates").innerHTML = "";
      f.confirm.checked = false;
      $("#tr-days").hidden = f.pattern.value !== "weekly";
      for (const i of [f.every, f.until]) {
        i.disabled = f.pattern.value === "once";
        i.closest("label").hidden = i.disabled;
      }
    }
    $("#tr-schedule").addEventListener("input", refresh);
    refresh();
    const preview = $("#tr-dates");
    previewDates = async () => {
      const body = schedule(f);
      const key = JSON.stringify(body);
      const dates = await api("tasklists/dates", body);
      if (!preview.isConnected || JSON.stringify(schedule(f)) !== key) return;
      verified = { dates, key };
      preview.innerHTML = `<p><b>${esc(label(body))} · ${esc(body.time)}</b> · Up to 12 dates</p><div class="tr-dates">${dates.map((day) => `<span>${days[weekday(day)].slice(0, 3)} ${esc(day)}</span>`).join("")}</div>`;
      $("#form-error").textContent = "";
    };
  });
  let previewDates = null;
  action("tr-preview", () => previewDates?.());
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) previewDates = null;
  });
})();

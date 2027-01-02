"use strict";
(() => {
  const {
    section,
    action,
    actions,
    select,
    facts,
    button: b,
    go,
    summary,
    notice,
    records: rows,
    byId: get,
    note,
    dialog,
    confirm,
    requestId,
    paper,
    role,
  } = workspace;
  const { read, write, extensions, active, open, stages } = window.enamelEndo;
  const title = "Endodontic reviews";
  const outcomes = {
    healed: "Healed",
    healing: "Healing",
    persistent: "Persistent findings",
    uncertain: "Uncertain",
    unassessed: "Outcome not assessed",
    other: "Other",
  };
  const priority = { routine: "Routine", priority: "Priority" };
  function editor(old, c) {
    const r = old?.review || {};
    return (
      note(
        `Case opened ${c.started_on}. Describe the observations from this review. The outcome is entered by the clinician.`,
      ) +
      field("period", "Review interval", "text", r.period, 'maxlength="100"') +
      select("priority", "Follow-up priority", Object.entries(priority), r.priority || c.priority) +
      field("symptoms", "Reported symptoms", "textarea", r.symptoms, 'required maxlength="2000"') +
      field(
        "examination",
        "Examination findings",
        "textarea",
        r.examination,
        'required maxlength="2000"',
      ) +
      field("imaging", "Imaging findings", "textarea", r.imaging, 'maxlength="2000"') +
      field("restoration", "Restoration status", "text", r.restoration, 'maxlength="2000"') +
      select(
        "outcome",
        "Observed outcome",
        [["", "Choose outcome"], ...Object.entries(outcomes)],
        r.outcome,
        "required",
      ) +
      field(
        "findings",
        "Assessment of outcome",
        "textarea",
        r.findings,
        'required maxlength="2500"',
      ) +
      field(
        "report_note",
        "Optional note for the referring office",
        "textarea",
        r.report_note,
        'maxlength="2000"',
      ) +
      note("Nothing is sent. Use the referral packet to review information for a referring office.")
    );
  }
  function collect(d) {
    return {
      review: Object.fromEntries(
        [
          "period",
          "priority",
          "symptoms",
          "examination",
          "imaging",
          "restoration",
          "outcome",
          "findings",
          "report_note",
        ].map((k) => [k, d[k]]),
      ),
    };
  }
  const log = (c) => rows("endo_followups").filter((r) => r.case_id === c.id);
  const statusLabels = {
    book: "No booking linked",
    moved: "Check moved visit",
    missed: "Rebook",
    pending: "Record outcome",
    booked: "Booked",
    today: "Visit today",
    later: "Booked after target",
    inactive: "Inactive chart",
  };
  function status(c) {
    const edits = log(c);
    const linked = edits.findLast((r) => r.event_id === c.current_event_id && r.action !== "task");
    const link = linked?.action === "link" ? linked : null;
    const visit = get("appointments", link?.appointment_id);
    const v = visit?.patient_id === c.patient_id ? visit : null;
    const when = v?.start.slice(0, 10);
    const task = edits.map((r) => get("tasks", r.task_id)).find((r) => r?.status === "open");
    const today = localDate();
    const p = patient(c.patient_id);
    let key = "book";
    if (p?.status !== "active") key = "inactive";
    else if (link) {
      if (!v || ["broken", "cancelled"].includes(v.status)) key = "missed";
      else if (v.start !== link.start || v.provider !== link.provider) key = "moved";
      else if (v.status === "completed") key = "pending";
      else if (when < today) key = "missed";
      else if (when === today) key = "today";
      else if (c.next_date && when > c.next_date) key = "later";
      else key = "booked";
    }
    return {
      c,
      p,
      v,
      key,
      link,
      task,
      due: c.next_date && c.next_date <= today,
      late: c.next_date && c.next_date < today,
    };
  }
  function setup(form, c, old) {
    if (old) return;
    const { key, v } = status(c);
    if (v && ["pending", "today"].includes(key) && v.start.slice(0, 10) <= localDate()) {
      form.elements.appointment_id.value = String(v.id);
      form.elements.service_date.value = v.start.slice(0, 10);
      form.querySelector(".endo-attribution").open = true;
    }
  }
  const description = (v) => `${v.start.replace("T", " ")} · ${v.provider} · ${v.status}`;
  function currentReview(c) {
    const outcome = active(c).findLast((e) => e.review);
    const { key, v, task, link } = status(c);
    if (!outcome && !task && !link && !log(c).length) return "";
    return `<div class="endo-brief endo-recall">${facts({ "Latest outcome": outcome && `${outcomes[outcome.review.outcome]} · ${outcome.service_date}`, "Review priority": open(c) && outcome ? priority[c.priority] : "", Appointment: open(c) && link ? `${statusLabels[key]}${v ? " · " + description(v) : ""}` : "", "Scheduling task": task && `#${task.id} · ${task.assignee?.name || "Unassigned"} · ${task.due_date}` })}
 ${
   log(c).length
     ? `<details class="work-details"><summary>Review scheduling history</summary>${log(c)
         .toReversed()
         .map(
           (r) =>
             `<p>${esc(r.action === "link" ? `Linked visit #${r.appointment_id} · ${description(r)}` : r.action === "task" ? `Scheduling task #${r.task_id} due ${r.due_date}` : `Unlinked #${r.appointment_id} · ${r.reason}`)}<br><small>Plan entry #${r.event_id} · ${esc(r.recorded_by.name)} · ${esc(new Date(r.created_at).toLocaleString())}</small></p>`,
         )
         .join("")}</details>`
     : ""
 }</div>`;
  }
  let filters = { view: "all", provider: "", date: "", priority: "", term: "" };
  window.addEventListener(
    "enamel-logout",
    () => (filters = { view: "all", provider: "", date: "", priority: "", term: "" }),
  );
  const modes = {
    all: "All open cases",
    due: "Due through today",
    overdue: "Overdue",
    no_date: "No target date",
    unbooked: "Unbooked or rebook",
    attention: "Check visit",
    pending: "Record outcome",
    tasks: "Open scheduling task",
  };
  const match = (r) => {
    switch (filters.view) {
      case "due":
        return r.due;
      case "overdue":
        return r.late;
      case "no_date":
        return !r.c.next_date;
      case "unbooked":
        return ["book", "missed"].includes(r.key);
      case "attention":
        return ["moved", "later", "today"].includes(r.key);
      case "pending":
        return r.key === "pending";
      case "tasks":
        return !!r.task;
      default:
        return true;
    }
  };
  function reviewList() {
    const term = filters.term.trim().toLowerCase();
    return rows("endo_cases")
      .filter(open)
      .map(status)
      .filter(
        (r) =>
          match(r) &&
          (!filters.provider || r.c.provider === filters.provider) &&
          (!filters.priority || r.c.priority === filters.priority) &&
          (!filters.date || (r.c.next_date && r.c.next_date <= filters.date)) &&
          (!term || `${r.p?.name} #${r.c.tooth}`.toLowerCase().includes(term)),
      )
      .sort(
        (a, b) =>
          Number(b.c.priority === "priority") - Number(a.c.priority === "priority") ||
          (a.c.next_date || "9999").localeCompare(b.c.next_date || "9999") ||
          a.c.id - b.c.id,
      );
  }
  function results(data, print = false) {
    return table(
      ["Patient", "Review", "Visit", "Scheduling task", ...(print ? [] : ["Actions"])],
      data.map(({ p, c, key, v, task, link }) => {
        const allow = role("admin", "clinician") && key !== "inactive";
        const controls = actions(
          b("Open case", `endo-open:${p.id}:${c.id}`),
          allow ? b(link ? "Change link" : "Link visit", `endo-follow:${c.id}:link`) : "",
          allow && link ? b("Unlink", `endo-follow:${c.id}:unlink`) : "",
          allow && ["book", "missed"].includes(key) ? b("Schedule", `endo-book:${c.id}`) : "",
          allow && !task ? b("Assign task", `endo-follow:${c.id}:task`) : "",
        );
        return row([
          `<strong>${esc(p.name)}</strong><br>Tooth #${esc(c.tooth)} · ${esc(stages[c.stage])}`,
          `<strong>${esc(c.next_date || "No date")}</strong><br>${esc(priority[c.priority] || "Routine")} · ${esc(c.provider)}`,
          `<strong>${esc(statusLabels[key])}</strong>${v ? `<br>${esc(description(v))}` : ""}`,
          task
            ? `#${task.id} · ${esc(task.assignee?.name || "Unassigned")}<br>${esc(task.due_date)}`
            : "—",
          ...(print ? [] : [controls]),
        ]);
      }),
    );
  }
  function draw() {
    const data = reviewList();
    const providers = [
      ...new Set(
        rows("endo_cases")
          .filter(open)
          .map((c) => c.provider),
      ),
    ].sort();
    if (filters.provider && !providers.includes(filters.provider)) {
      filters.provider = "";
      return draw();
    }
    return (
      toolbar(
        title,
        "Open cases across the practice · A booking stays linked to its signed plan.",
        data.length ? b("Print review list", "endo-queue-print") : "",
      ) +
      `<div class="rcm-filters" id="endo-filter">${select("view", "Show", Object.entries(modes), filters.view)}${select("provider", "Review provider", [["", "All providers"], ...providers], filters.provider)}${select("priority", "Priority", [["", "Any priority"], ...Object.entries(priority)], filters.priority)}${field("date", "Target through", "date", filters.date)}${field("term", "Name or tooth", "search", filters.term)}${actions(b("Apply filters", "endo-queue-filter", ""), b("Reset", "endo-queue-filter:clear"))}</div>` +
      summary([
        ["Open", data.length, "Matching cases"],
        ["Overdue", data.filter((r) => r.late).length, "Past review date"],
        [
          "Priority",
          data.filter((r) => r.c.priority === "priority").length,
          "Flagged by clinician",
        ],
        ["Outcome due", data.filter((r) => r.key === "pending").length, "Linked visit completed"],
      ]) +
      panel("Return visits", data.length ? results(data) : notice("No open cases match this view."))
    );
  }
  window.enamelWorkday?.source(
    "endo",
    title,
    "Clinical",
    () =>
      rows("endo_cases")
        .filter(open)
        .map((c) => ({
          id: c.id,
          pid: c.patient_id,
          label: `Tooth #${c.tooth} · ${stages[c.stage]}`,
          due: c.next_date,
          priority: c.priority,
          action: `endo-open:${c.patient_id}:${c.id}`,
        })),
    read,
  );
  section("Inbox", "Team tasks", title, draw, read);
  action("endo-queue-filter", (clear) => {
    for (const el of document.querySelectorAll("#endo-filter [name]"))
      filters[el.name] = clear ? (el.name === "view" ? "all" : "") : el.value;
    render();
  });
  action("endo-queue", () => go("Inbox", title));
  action("endo-queue-print", () =>
    paper(
      title,
      `<article><h2>${title}</h2><p>Staff copy · ${esc(localDate())} · ${esc(modes[filters.view])}</p>${results(reviewList(), true)}</article>`,
    ),
  );
  action("endo-book", async (id) => {
    const c = get("endo_cases", id);
    if (!c || !open(c) || !role("admin", "clinician")) return;
    day = c.next_date > localDate() ? c.next_date : localDate();
    go("Schedule", "Appointments", c.patient_id);
    await act("appointment");
    if ($("#dialog").open && $("#fields [name=reason]"))
      $("#fields [name=reason]").value = "Follow-up review";
  });
  action("endo-follow", (id, operation) => {
    const c = get("endo_cases", id);
    if (!c || !open(c)) return;
    if (patientId !== c.patient_id) go("Inbox", title, c.patient_id);
    if (!write()) return;
    const base = {
      patient_id: c.patient_id,
      case_id: c.id,
      revision: c.revision,
      event_id: c.current_event_id,
      last_id: log(c).at(-1)?.id || null,
      action: operation,
      request_id: requestId(),
    };
    const heading = note(
      `${current().name} · Tooth #${c.tooth} · Plan #${c.current_event_id} · Review ${c.next_date || "date not set"}`,
    );
    const send = (d, q) => api("endo/followup", { ...base, ...q, confirm: !!d.confirm });
    if (operation === "task") {
      dialog(
        "Assign a follow-up visit",
        heading +
          note(
            "The shared task says “Coordinate a follow-up visit”. It includes the patient, priority, assignee and due date. The task stays open until staff close it in Team tasks.",
          ) +
          select("assignee", "Task owner", [
            ["", "Unassigned"],
            ...rows("team").map((r) => [r.id, `${r.name} · ${r.role}`]),
          ]) +
          field(
            "due_date",
            "Task due date",
            "date",
            c.next_date > localDate() ? c.next_date : localDate(),
            "required",
          ) +
          confirm("Create this scheduling task in the shared inbox."),
        (d) => send(d, { assignee_id: Number(d.assignee) || null, due_date: d.due_date }),
        "Create task",
      );
      return;
    }
    if (operation === "unlink") {
      dialog(
        "Unlink review visit",
        heading +
          field("reason", "Reason for unlinking", "textarea", "", 'required maxlength="1000"') +
          confirm("Remove the link and leave the appointment in the schedule."),
        (d) => send(d, { reason: d.reason }),
        "Remove link",
      );
      return;
    }
    const eligible = related("appointments")
      .filter(
        (v) =>
          v.start.slice(0, 10) > c.service_date &&
          (v.start.slice(0, 10) >= localDate() || v.status === "completed") &&
          !["cancelled", "broken"].includes(v.status),
      )
      .sort((a, b) => a.start.localeCompare(b.start));
    if (!eligible.length)
      throw Error(
        "Choose Schedule to book a review after this case entry, then return to link the visit.",
      );
    dialog(
      "Link review appointment",
      heading +
        select(
          "visit",
          "Review appointment",
          [["", "Choose a visit"], ...eligible.map((v) => [v.id, description(v)])],
          "",
          "required",
        ) +
        confirm("Use this appointment to track the review. Leave the signed plan unchanged."),
      (d) => {
        const v = eligible.find((v) => v.id === Number(d.visit));
        return send(d, {
          appointment_id: v.id,
          start: v.start,
          provider: v.provider,
          status: v.status,
        });
      },
      "Link appointment",
    );
  });
  extensions.review = {
    label: "Review",
    button: "Record review",
    defaultStage: "monitor",
    stages: ["planned", "monitor", "referred", "closed"],
    editor,
    collect,
    setup,
    details: (e) =>
      `<p>${esc(e.endo_details)}</p>${facts({ Outcome: outcomes[e.review.outcome], Assessment: e.review.findings, Priority: priority[e.review.priority] })}`,
    summary: currentReview,
    nav: () => b("Review list", "endo-queue"),
  };
})();

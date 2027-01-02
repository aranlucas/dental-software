"use strict";
(() => {
  const {
    section,
    role,
    records,
    byId,
    action,
    button: b,
    summary,
    select,
    notice,
    actions,
    dialog,
    requestId,
    go,
    confirm,
    remote,
  } = workspace;
  const title = "Visit preparation",
    areas = { desk: "Front desk", care: "Clinical", account: "Billing", coverage: "Coverage" };
  const status = {
    pending: "To review",
    assigned: "Assigned",
    changed: "Recheck",
    review: "Reviewed",
    exception: "Exception",
    reopen: "Reopened",
    assign: "Assigned",
  };
  const done = (s) => ["review", "exception"].includes(s.status);
  const warning = (s) => s.warning && !done(s);
  const calendarDue = (s) => !done(s) && s.due_on && s.due_on <= localDate();
  const due = (s) => s.task?.status === "open" && s.task?.due_date <= localDate();
  const waiting = (x) => x.steps.filter((s) => !done(s));
  const filters = [
    ["all", "All visits"],
    ["unresolved", "Needs review"],
    ["warning", "Open warnings"],
    ["mine", "Assigned to me"],
    ["due", "Follow-up due"],
    ["manual", "Checklist step due"],
    ["changed", "Recheck"],
    ["exception", "Exceptions"],
    ["done", "Reviewed"],
  ];
  let displayed = [];
  let focus = 0,
    provider = "",
    filter = "all",
    board = null;
  function reset() {
    focus = 0;
    provider = "";
    filter = "all";
    board = null;
    displayed = [];
  }
  window.addEventListener("enamel-logout", reset);
  function match(x) {
    const items = waiting(x);
    return {
      all: true,
      unresolved: items.length > 0,
      warning: items.some(warning),
      changed: items.some((s) => s.status === "changed"),
      mine: items.some(
        (s) => s.task?.status === "open" && s.task.assignee?.id === window.enamelStaff.id,
      ),
      due: items.some(due),
      manual: items.some(calendarDue),
      exception: x.steps.some((s) => s.status === "exception"),
      done: !items.length,
    }[filter];
  }
  function count(rows, pred) {
    return rows.filter(pred).length;
  }
  function times(v) {
    return `${v.start.slice(11, 16)} – ${v.end.slice(11, 16)}`;
  }
  function visit(x) {
    const total = x.steps.length,
      remaining = waiting(x).length,
      alerts = count(x.steps, warning);
    const label = alerts ? `${alerts} flagged` : !remaining ? "Reviewed" : "Review";
    return `<button type="button" class="vp-visit" data-work="vp-open:${x.id}" aria-pressed="${x.id === focus}"><span><time>${esc(x.start.slice(11, 16))}</time><span class="vp-flag ${alerts ? "warn" : ""}">${label}</span></span>
   <b>${esc(x.name)}</b><small>${esc(x.provider)} · ${esc(x.operatory)}</small>
   <span class="vp-progress"><progress aria-label="Reviewed" value="${total - remaining}" max="${total}"></progress>${total - remaining} of ${total}</span></button>`;
  }
  function controls(v, s) {
    const change = (label, type, style = "secondary") =>
      b(label, `vp-command:${v.id}:${s.key}:${type}`, style);
    let route = "";
    switch (s.key) {
      case "services":
        route = b("Appointment", `vp-calendar:${v.id}`);
        break;
      case "contact":
        route = b("Patient overview", `jump:Patients:${v.patient_id}:Overview`);
        break;
      case "confirmation":
        if (role("admin", "clinician", "receptionist"))
          route = b("Contact", `contact:${v.patient_id}:${v.id}`);
        break;
      case "consents":
        route = b("View consents", "jump:Forms:" + v.patient_id + ":Consents");
        break;
      case "forms":
        route = b("Forms due", `vp-forms:${v.id}`);
        break;
      case "history":
        route = b("Medical lists", `jump:Chart:${v.patient_id}:Medical lists`);
        break;
      case "lab":
        route = b("Lab cases", `jump:Chart:${v.patient_id}:Lab cases`);
        break;
      case "balance":
        route = b("Account", `jump:Account:${v.patient_id}:Ledger & insurance`);
        break;
      case "coverage":
        route = b("Eligibility", `vp-coverage:${v.id}`);
        break;
    }
    if (!s.can_review) return route ? actions(route) : "";
    if (done(s)) return actions(route, change("Reopen", "reopen"));
    return actions(
      route,
      change(s.task?.status === "open" ? "Edit assignment" : "Assign", "assign"),
      s.warning ? change("Document exception", "exception") : change("Mark reviewed", "review", ""),
    );
  }
  function renderStep(v, s) {
    const task = s.task,
      events = s.history;
    const color = s.warning ? "warn" : s.status === "review" ? "checked" : "";
    return `<article class="vp-row ${color}" data-vp-step="${esc(s.key)}">
    <div class="vp-row-title"><h4>${esc(s.label)}</h4><span class="vp-flag ${color}">${esc(status[s.status])}</span></div>
    <p>${s.warning ? '<b class="vp-warn">Flagged · </b>' : ""}${esc(s.observation)}</p>
    ${s.due_on ? `<div class="vp-assignment">${calendarDue(s) ? "Due now" : "Review by"} · ${esc(s.due_on)}</div>` : ""}
    ${task?.status === "open" ? `<div class="vp-assignment">${esc(task.assignee?.name || "Unassigned")} · ${task.priority === "urgent" ? "Urgent · " : ""}${due(s) ? "Due now" : "Due"} ${esc(task.due_date)}</div>` : ""}
    ${s.status === "changed" ? notice("This item changed since its last review.") : ""}
    ${controls(v, s)}
    ${
      events.length
        ? `<details class="vp-log"><summary>${events.length} ${events.length === 1 ? "update" : "updates"} · ${esc(events.at(-1).name)}</summary>${events
            .slice()
            .reverse()
            .map(
              (e) => `<div><b>${esc(status[e.status])} · ${esc(e.name)}</b>
    <small>${esc(date(e.at))} · Visit ${esc(date(e.start))}</small>
    <p>${esc(e.observation)}</p>${e.status === "assign" ? `<small>${esc(e.assignee?.name || "Unassigned")} · ${esc(e.due_date)}</small>` : ""}
    ${e.note ? `<p>${esc(e.note)}</p>` : ""}</div>`,
            )
            .join("")}</details>`
        : ""
    }</article>`;
  }
  function detail(x) {
    if (!x) return notice("Select a visit to review the preparation checklist.");
    const grouped = Object.keys(areas)
      .map((area) => {
        const steps = x.steps.filter((s) => s.area === area);
        if (!steps.length) return "";
        return `<section class="vp-group"><h3>${areas[area]} <small>${steps.filter(done).length} of ${steps.length}</small></h3>
     ${steps.map((s) => renderStep(x, s)).join("")}</section>`;
      })
      .join("");
    return `<div id="vp-detail"><div class="vp-head"><div><small>${esc(times(x))} · ${esc(x.provider)} · ${esc(x.operatory)}</small>
   <h2>${esc(x.name)}</h2><small>Visit #${x.id}${x.visit_type ? ` · ${esc(x.visit_type)}` : ""}</small></div>
   ${actions(b("Open visit", `vp-calendar:${x.id}`), b("Open tasks", `jump:Inbox:${x.patient_id}:Team tasks`))}</div>${x.other_tasks.length ? notice("Open tasks from earlier checklist items still need a team review. Task numbers " + x.other_tasks.join(", ")) : ""}${grouped}
   <p class="vp-tail">Checks reflect the records available to your role. A review does not sign a form, approve care, confirm eligibility or change the patient’s balance.</p></div>`;
  }
  function renderBoard(next) {
    board = next;
    const visits = board.rows.filter(
      (v) => window.enamelOffice?.matches(byId("appointments", v.id) || v) ?? true,
    );
    const providers = Array.from(new Set(visits.map((v) => v.provider).filter(Boolean))).sort();
    if (!providers.includes(provider)) provider = "";
    const subset = visits.filter((v) => !provider || v.provider === provider),
      visible = subset.filter(match);
    displayed = visible;
    const selected =
      visible.find((x) => x.id === focus && x.patient_id === patientId) ||
      visible.find((x) => x.patient_id === patientId);
    focus = selected?.id || 0;
    const checks = subset.flatMap((x) => x.steps);
    return `<div id="vp-board">
     ${summary([
       ["Visits", subset.length, "Active on this date"],
       ["Flagged", count(checks, warning), "Open items"],
       ["Due", count(checks, due), "Assigned follow-ups"],
       ["Reviewed", count(subset, (x) => !waiting(x).length), "Includes exceptions"],
     ])}
     <div id="vp-filters" class="rcm-filters">${select("vp_show", "Show preparation", filters, filter)}${select("vp_provider", "Provider", [["", "All providers"], ...providers], provider)}</div>
     <div class="vp-grid"><div id="vp-list" role="group" aria-label="Preparation visits">${visible.map(visit).join("") || notice("No visits match the current filters.")}</div>${detail(selected)}</div></div>`;
  }
  function draw() {
    board = null;
    return `<div class="vp-page">${toolbar(
      title,
      "Review upcoming visits and assign open items. Refresh for updates from other staff.",
      actions(
        role("admin", "read_only")
          ? b("Checklist setup", `jump:Manage:${patientId}:Visit checklists`)
          : "",
        b("Routing slips", "vp-slips"),
        b("Today", "work-day:0"),
        `<input type="date" id="vp-day" aria-label="Preparation date" value="${esc(day)}">`,
        b("Refresh", "refresh"),
      ),
    )}
   ${remote(`preparation/day?day=${encodeURIComponent(day)}`, renderBoard)}</div>`;
  }
  section("Schedule", "Appointments", title, draw);
  function repaint() {
    if ($("#vp-board") && board) $("#vp-board").outerHTML = renderBoard(board);
  }
  function selected(id) {
    const x = board?.rows.find((v) => v.id === +id && v.patient_id === patientId);
    if (!x || x.id !== focus || board.day !== day)
      throw Error("Refresh and select the visit again.");
    return x;
  }
  action("vp-open", (id) => {
    const x = board?.rows.find((v) => v.id === +id);
    if (!x || !patient(x.patient_id)) throw Error("Refresh and select the visit again.");
    focus = x.id;
    if (patientId !== x.patient_id) {
      go("Schedule", title, x.patient_id);
      return;
    }
    repaint();
    $(`[data-work="vp-open:${focus}"]`)?.focus({ preventScroll: true });
    if (window.innerWidth < 1000) $("#vp-detail")?.scrollIntoView({ block: "start" });
  });
  action("vp-slips", () => {
    if (!board || board.day !== day || !$("#vp-board")) throw Error("Refresh the visit list.");
    window.enamelRouteSlips.open(displayed, focus);
  });
  action("vp-view", (id) => {
    const v = byId("appointments", id);
    if (!v || ["completed", "cancelled", "broken"].includes(v.status))
      throw Error("This visit is no longer awaiting preparation.");
    if (!window.enamelOffice.matches(v)) window.enamelOffice.clearScope();
    reset();
    focus = v.id;
    day = v.start.slice(0, 10);
    go("Schedule", title, v.patient_id);
  });
  action("vp-forms", (id) => {
    const x = selected(id);
    window.enamelVisitForms(x.patient_id, day);
  });
  action("vp-coverage", (id) => {
    const x = selected(id);
    window.enamelVisitInsurance(x.patient_id, day);
  });
  action("vp-calendar", (id) => {
    const x = selected(id);
    window.enamelCalendar.openVisit(x.id, x.patient_id);
  });
  $("#patient-select").addEventListener(
    "change",
    () => {
      if ($("#vp-board")) {
        focus = 0;
        filter = "all";
        provider = "";
      }
    },
    true,
  );
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (el.id === "vp-day" && el.value) {
      day = el.value;
      focus = 0;
      render();
      return;
    }
    if (!el.closest("#vp-filters")) return;
    if (el.name === "vp_show") filter = el.value;
    if (el.name === "vp_provider") provider = el.value;
    repaint();
    $(`[name=${el.name}]`)?.focus();
  });
  action("vp-command", (id, key, type) => {
    const x = selected(id),
      s = x.steps.find((s) => s.key === key);
    if (!s?.can_review) throw Error("Review the selected item and your role.");
    const req = requestId(),
      task = s.task,
      assign = type === "assign";
    const staff = records("team").filter(
      (p) =>
        p.role === "admin" ||
        {
          care: ["clinician"],
          desk: ["receptionist"],
          coverage: ["billing", "receptionist"],
          account: ["billing"],
        }[s.area]?.includes(p.role),
    );
    const future = day >= localDate(),
      when =
        task?.status === "open" && task.due_date <= day
          ? task.due_date
          : future
            ? s.due_on && s.due_on > localDate()
              ? s.due_on
              : localDate()
            : day;
    const confirmText = {
      review: "Mark this item reviewed.",
      assign: "Save the assignment for this visit.",
      exception: "Record this exception and keep the warning visible.",
      reopen: "Return this item for review.",
    };
    const caption = {
      review: "Save review",
      assign: "Save assignment",
      exception: "Record exception",
      reopen: "Reopen item",
    };
    dialog(
      s.label,
      `<div class="wide vp-confirm"><b>${esc(x.name)} · ${esc(x.start.replace("T", " "))}</b>
    <p>${esc(s.observation)}</p>
    ${notice(assign ? "The team task shows the visit number and department. Check the due date before assigning." : task?.status === "open" ? "Saving this decision completes the linked preparation task." : "This records a staff review only.")}</div>` +
        (assign
          ? select(
              "assignee",
              "Staff owner",
              [["", "Unassigned"], ...staff.map((p) => [p.id, `${p.name} · ${p.role}`])],
              task?.assignee?.id || "",
            ) +
            field("due", "Due date", "date", when, `max="${esc(day)}" required`) +
            select(
              "priority",
              "Task priority",
              [
                ["normal", "Normal"],
                ["urgent", "Urgent"],
              ],
              task?.priority || "normal",
            )
          : "") +
        field(
          "reason",
          ["exception", "reopen"].includes(type) ? "Reason" : "Review note",
          "textarea",
          "",
          `maxlength=1000 ${["exception", "reopen"].includes(type) ? "required" : ""}`,
        ) +
        confirm(confirmText[type]),
      (d) =>
        api("preparation/update", {
          request_id: req,
          patient_id: x.patient_id,
          appointment_id: x.id,
          day: x.start.slice(0, 10),
          key: s.key,
          digest: s.digest,
          action: type,
          note: d.reason,
          confirm: !!d.confirm,
          ...(assign
            ? { assignee_id: +d.assignee || null, due_date: d.due, priority: d.priority }
            : {}),
        }),
      caption[type],
    );
  });
})();

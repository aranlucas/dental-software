"use strict";
(() => {
  const {
    section,
    role,
    records,
    action,
    actions,
    summary,
    select,
    notice,
    button: b,
    dialog,
    confirm,
    requestId,
    go,
  } = workspace;
  const title = "Conversations";
  const write = () => role("admin", "billing", "clinician", "receptionist");
  const { groups, body, tools } = window.enamelMailbox;
  let folder = "open",
    query = "",
    selected = null;
  const names = { archive: "Archived", reopen: "Reopened", route: "Routed", note: "Internal note" };
  const folders = [
    ["open", "Open"],
    ["unread", "Unread by me"],
    ["waiting", "Patient replied"],
    ["unassigned", "Unassigned"],
    ["mine", "Assigned to me"],
    ["due", "Due or overdue"],
    ["urgent", "Urgent"],
    ["archived", "Archived"],
    ["all", "All conversations"],
  ];
  const owner = (t) => t.task?.assignee?.name || "Unassigned";
  const due = (t) => t.task?.status === "open" && t.task.due_date && t.task.due_date <= localDate();
  const urgent = (t) => t.task?.status === "open" && t.task.priority === "urgent";
  function all() {
    const m = groups(records("communications"));
    const index = new Map(m.map((t) => [t.id, t]));
    const tasks = new Map(records("tasks").map((t) => [t.id, t]));
    for (const t of m) t.history = [];
    for (const e of records("mail_routes")) {
      const t = index.get(e.thread_id);
      if (t && t.patient_id === e.patient_id) t.history.push(e);
    }
    for (const t of m) {
      t.previous = t.history.at(-1);
      const route = t.history.findLast((e) => e.action !== "note");
      const linked = t.incoming?.task_id || t.previous?.task_id;
      const task = tasks.get(linked);
      if (task?.patient_id === t.patient_id) t.task = task;
      t.archived =
        route?.action === "archive" && route.message_id === t.last.id && t.task?.status !== "open";
      t.waiting = t.last.direction === "inbound";
      t.mine = t.task?.assignee?.id === window.enamelStaff.id;
      t.patient = patient(t.patient_id)?.name || "Unknown patient";
    }
    return m.sort((a, b) => Number(urgent(b)) - Number(urgent(a)) || b.last.id - a.last.id);
  }
  function matches(t) {
    const state = {
      open: !t.archived,
      archived: t.archived,
      unread: t.unread,
      waiting: !t.archived && t.waiting,
      mine: !t.archived && t.mine,
      urgent: urgent(t),
      due: due(t),
      unassigned: !t.archived && t.waiting && !t.task?.assignee,
      all: true,
    };
    if (!state[folder]) return false;
    const q = query.trim().toLowerCase();
    return (
      !q ||
      [
        t.subject,
        t.patient,
        owner(t),
        ...t.items.map((i) => i.body),
        ...t.history.map((e) => e.note),
      ].some((s) => s?.toLowerCase().includes(q))
    );
  }
  function card(t) {
    const short = t.last.body.replace(/\s+/g, " ");
    return `<button class="conversation-card" data-work="cv-open:${t.id}" aria-pressed="${t.id === selected && t.patient_id === patientId}">
    <span class="cv-meta">${esc(t.patient)} ${t.unread ? '<span class="mb-unread">Unread</span>' : ""}</span>
    <b>${esc(t.subject)}</b><span>${t.waiting ? "" : "Office · "}${esc(short)}</span>
    <small>${esc(date(t.last.created_at))} · ${esc(t.archived ? "Archived" : owner(t))}${urgent(t) ? " · Urgent" : ""}</small></button>`;
  }
  function timeline(t) {
    if (!t.history.length) return "";
    return `<div class="cv-history"><h4>Internal handoff</h4>${t.history
      .slice()
      .reverse()
      .map(
        (
          e,
        ) => `<article><strong>${names[e.action]}</strong> · ${esc(e.recorded_by.name)} <small>${esc(date(e.created_at))}</small>
   ${e.action === "route" ? `<small>${esc(e.assignee?.name || "Unassigned")} · ${esc(e.priority)} · ${esc(e.due_date)}</small>` : ""}
   ${e.note ? `<p>${esc(e.note)}</p>` : ""}</article>`,
      )
      .join("")}</div>`;
  }
  function thread(t) {
    const task = t.task;
    const label = t.archived ? "Archived" : t.waiting ? "Patient replied" : "Office replied";
    return `<div class="cv-thread" data-cv-current="${t.id}"><div class="cv-head"><div><small>Chart #${t.patient_id} · ${label}</small><h3>${esc(t.patient)}</h3></div>${b("Patient portal", "cv-chart:" + t.id)}</div>
    ${body(t, true)}${tools(t)}
    <div class="cv-internal"><div><h4>Team follow-up</h4><small>Staff only · Internal notes and task assignments stay out of the portal.</small></div>
    ${task ? `<p>Task #${task.id} · ${esc(owner(t))} · ${esc(task.status)}${task.status === "open" ? ` · ${esc(task.priority)} · ${esc(task.due_date || "No due date")}` : ""}</p>` : ""}
    ${write() ? actions(!t.archived ? b("Assign follow-up", `cv-change:${t.id}:route`) : "", b("Add internal note", `cv-change:${t.id}:note`), t.archived ? b("Reopen conversation", `cv-change:${t.id}:reopen`) : b("Archive conversation", `cv-change:${t.id}:archive`)) : ""}
    ${timeline(t)}</div></div>`;
  }
  function list() {
    const items = all().filter(matches);
    const t = items.find((x) => x.id === selected && x.patient_id === patientId);
    return `<div class="cv-nav"><div class="cv-count">${items.length} ${items.length === 1 ? "conversation" : "conversations"}</div>
    <div id="conversation-cards">${items.length ? items.map(card).join("") : notice("No conversations match this view.")}</div></div>
    <div class="cv-reading">${t ? thread(t) : notice("Select a conversation to review its messages and team follow-up.")}</div>`;
  }
  function draw() {
    const items = all().filter((t) => !t.archived);
    return `<div id="cv-inbox">${toolbar(title, "Local portal · Practice inbox", actions(b("Refresh", "refresh"), b("Current patient portal", "cv-chart")))}
    ${summary([
      ["Open", items.length, "All patients"],
      ["Unread", items.filter((t) => t.unread).length, "Your open conversations"],
      ["Patient replied", items.filter((t) => t.waiting).length, "Last message from patient"],
      ["Due", items.filter(due).length, "Open tasks due or overdue"],
    ])}
    <div class="rcm-filters">${select("cv_folder", "Conversation view", folders, folder)}${field("cv_search", "Search conversations", "search", query, 'placeholder="Patient, subject, messages or owner" autocomplete=off maxlength=160')}</div>
    <div id="cv-grid">${list()}</div></div>`;
  }
  section("Inbox", "Team tasks", title, draw);
  function clear() {
    folder = "open";
    query = "";
    selected = null;
  }
  window.addEventListener("enamel-logout", clear);
  action("conversations-all", () => {
    clear();
    go("Inbox", title);
  });
  action("cv-chart", (id) => {
    const item = id && all().find((x) => x.id === +id);
    go("Patients", "Patient portal", item?.patient_id || patientId);
  });
  action("cv-open", (id, mode) => {
    const t = all().find((x) => x.id === +id);
    if (!t) throw Error("Refresh the conversation list.");
    if (mode === "task") {
      clear();
      folder = "all";
    }
    const top = $("#conversation-cards")?.scrollTop || 0;
    selected = t.id;
    go("Inbox", title, t.patient_id);
    if ($("#conversation-cards")) $("#conversation-cards").scrollTop = top;
    const pane = $(".cv-reading");
    if (pane && window.innerWidth < 1000) pane.scrollIntoView({ block: "start" });
  });
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#cv-inbox .rcm-filters")) return;
    folder = $("[name=cv_folder]").value;
    query = $("[name=cv_search]").value;
    $("#cv-grid").innerHTML = list();
  });
  action("cv-change", (id, kind) => {
    const t = all().find((e) => e.id === +id && e.patient_id === patientId);
    if (!t || t.id !== selected)
      throw Error("Review the conversation for the current patient first.");
    const req = requestId(),
      routing = kind === "route";
    const task = t.task;
    const staff = records("team").filter((s) => s.role !== "read_only");
    const captions = {
      route: "Assign follow-up",
      note: "Add internal note",
      archive: "Archive conversation",
      reopen: "Reopen conversation",
    };
    const hints = {
      route: "Update the team task and its owner. This message stays in the practice inbox.",
      note: "Keep this note with the conversation for staff. It stays out of the patient portal.",
      archive:
        "Complete any open conversation task. Replies from the patient return this conversation to the inbox.",
      reopen: "Return this conversation to the inbox and open its follow-up for today.",
    };
    dialog(
      captions[kind],
      `<div class="wide"><b>${esc(t.patient)} · ${esc(t.subject)}</b>${notice(hints[kind])}</div>` +
        (routing
          ? select(
              "assignee",
              "Assign to",
              [["", "Unassigned"], ...staff.map((s) => [s.id, `${s.name} · ${s.role}`])],
              task?.assignee?.id || "",
            ) +
            select(
              "priority",
              "Priority",
              [
                ["normal", "Normal"],
                ["urgent", "Urgent"],
              ],
              task?.priority || "normal",
            ) +
            field("due", "Due date", "date", task?.due_date || localDate(), "required")
          : "") +
        field(
          "note",
          "Internal note",
          "textarea",
          "",
          `maxlength=1500 ${kind === "note" ? "required" : ""}`,
        ) +
        confirm("Save this update for the team."),
      (d) =>
        api("mailbox/route", {
          patient_id: t.patient_id,
          latest_id: t.last.id,
          task_revision: task?.revision ?? null,
          previous_id: t.previous?.id ?? null,
          note: d.note,
          action: kind,
          request_id: req,
          confirm: !!d.confirm,
          ...(routing
            ? { assignee_id: +d.assignee || null, due_date: d.due, priority: d.priority }
            : {}),
        }),
      kind === "route"
        ? "Save assignment"
        : kind === "note"
          ? "Save internal note"
          : kind === "archive"
            ? "Archive and close"
            : "Reopen task",
    );
  });
  window.enamelThreadLink = (task) => {
    const m = records("communications").find(
      (x) =>
        x.channel === "portal" &&
        x.direction === "inbound" &&
        x.task_id === task.id &&
        x.patient_id === task.patient_id,
    );
    const id =
      m?.thread_id ||
      m?.id ||
      records("mail_routes").find((r) => r.task_id === task.id && r.patient_id === task.patient_id)
        ?.thread_id;
    return id ? b("Open conversation", `cv-open:${id}:task`) : "";
  };
})();

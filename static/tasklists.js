"use strict";
(() => {
  const {
    action,
    section,
    go,
    records: rows,
    byId: get,
    button: b,
    dialog,
    role,
    facts,
    note,
    notice,
    select,
    actions,
    requestId,
    confirm,
    paper,
  } = workspace;
  const title = "Task lists";
  const admin = () => role("admin");
  const writable = () => role("admin", "clinician", "billing", "receptionist");
  const me = () => window.enamelStaff.id;
  const inbox = () => state.task_inbox || { seen: {}, subscriptions: [], watching: [] };
  const lists = () => rows("task_lists");
  const byList = (id) => get("task_lists", id);
  const byTask = (id) => get("tasks", id);
  function chain(list) {
    const result = [];
    while (list && result.length < 4) {
      result.push(list);
      list = byList(list.parent_id);
    }
    return result;
  }
  const pathLabel = (x) =>
    chain(x)
      .reverse()
      .map((r) => r.name)
      .join(" › ");
  const listLink = (r) => (r ? { id: r.id, path: chain(r).map((x) => [x.id, x.revision]) } : null);
  const available = (except) =>
    lists()
      .filter((r) => r.status === "active" && !chain(r).some((a) => a.id === except))
      .sort((x, y) => pathLabel(x).localeCompare(pathLabel(y)));
  const watches = (t) => inbox().watching.includes(t.id);
  const subscribed = (id) => inbox().subscriptions.includes(id);
  const personal = (t) => watches(t) || subscribed(t.task_list_id) || t.assignee?.id === me();
  const unread = (t) => inbox().seen[t.id] !== (t.revision || 0);
  const reference = (t) => ({ id: t.id, revision: t.revision || 0 });
  const flag = (t) => (personal(t) && unread(t) ? `<span class="tl-dot">Unread</span>` : "");
  const scopeLabel = (id) => (id ? pathLabel(byList(id)) || "Retired list" : "No list");
  function listMenu(name, caption, selected, except) {
    const opts = [
      ["", except ? "Top level" : "No list"],
      ...available(except).map((r) => [r.id, pathLabel(r)]),
    ];
    if (selected && !opts.some(([id]) => id === Number(selected)))
      opts.push([selected, scopeLabel(selected) + " · Archived"]);
    return select(name, caption, opts, selected || "");
  }
  const visitName = (v) => `#${v.id} · ${v.start.replace("T", " ")} · ${v.provider} · ${v.status}`;
  const validVisit = (v) => v && !["broken", "cancelled"].includes(v.status);
  const visitRef = ({ id, start, provider, status }) => ({ id, start, provider, status });
  function visitInfo(t) {
    const v = t.appointment;
    if (!v) return null;
    const visit = get("appointments", v.id);
    if (!visit || visit.patient_id !== t.patient_id)
      return { label: "Visit no longer linked to this patient", changed: true };
    return {
      id: visit.id,
      label: visitName(visit),
      changed: ["start", "provider", "status"].some((k) => v[k] !== visit[k]),
    };
  }
  function visitMenu(t, pid) {
    if (t.preparation) return note(`Linked preparation visit #${t.preparation.appointment_id}`);
    if (!Number(pid)) return "";
    const options = rows("appointments")
      .filter((v) => v.patient_id === Number(pid) && validVisit(v))
      .sort((x, y) => y.start.localeCompare(x.start));
    const saved = t.appointment;
    const old = saved ? visitInfo(t) : null;
    const choices = [["", "No visit"], ...options.map((v) => [v.id, visitName(v)])];
    if (old?.changed) choices.unshift(["prior", "Keep prior link · " + visitName(saved)]);
    return (
      select("task_visit", "Appointment", choices, old?.changed ? "prior" : saved?.id || "") +
      (old?.changed
        ? notice("The appointment has changed. Re-select the current visit to update the link.")
        : "")
    );
  }
  function fields(t, pid, key) {
    return (
      listMenu("task_list", "Task list", t.task_list_id || key) +
      `<div id="tl-visit">${visitMenu(t, t.patient_id || pid)}</div>`
    );
  }
  document.addEventListener("change", (e) => {
    if (e.target.name === "patient_id" && $("#dialog[open] #tl-visit"))
      $("#tl-visit").innerHTML = visitMenu({}, e.target.value);
  });
  function collect(t, d) {
    const result = { ...d };
    const { task_visit: id, task_list: key } = d;
    delete result.task_visit;
    delete result.task_list;
    if (key !== undefined && Number(key) !== (t.task_list_id || 0))
      result.task_list = key ? listLink(byList(key)) : null;
    if (id !== undefined && id !== "prior") {
      const v = id ? get("appointments", id) : null;
      if (id && !v) throw Error("Review the appointment link.");
      if (v || t.appointment) result.appointment = v ? visitRef(v) : null;
    }
    return result;
  }
  function meta(t, includeVisit = true) {
    const list = byList(t.task_list_id);
    const visit = includeVisit ? visitInfo(t) : null;
    return `${flag(t)}${ext.stamp?.(t) || ""}${list ? `<small>${esc(pathLabel(list))}${list.status === "archived" ? " · Archived" : ""}</small>` : ""}${visit ? `<small>${visit.changed ? "Visit changed · " : ""}${esc(visit.label)}</small>` : ""}`;
  }
  const markRequest = (op, params) =>
    api("tasklists/mark", {
      action: op,
      previous_id: inbox().previous_id ?? null,
      ...params,
      request_id: requestId(),
      confirm: true,
    });
  let filters, checked, pageIndex;
  function reset() {
    filters = {
      view: "mine",
      list: "all",
      status: "open",
      person: "",
      search: "",
      after: "",
      through: "",
      basis: "due",
      patient: "",
    };
    checked = new Map();
    pageIndex = 0;
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  const ext = {};
  const countLabel = (x, n) => `${n} ${x}${n === 1 ? "" : "s"}`;
  const views = [
    ["mine", "My inbox"],
    ["unread", "Unread in my inbox"],
    ["watch", "Watching"],
    ["assigned", "Assigned to me"],
    ["all", "All tasks"],
  ];
  function items() {
    const term = filters.search.toLowerCase().trim();
    return rows("tasks")
      .filter((t) => {
        if (
          (filters.view === "mine" && !personal(t)) ||
          (filters.view === "unread" && (!personal(t) || !unread(t))) ||
          (filters.view === "watch" && !watches(t)) ||
          (filters.view === "assigned" && t.assignee?.id !== me())
        )
          return false;
        if (
          filters.list !== "all" &&
          (filters.list === "none" ? !!t.task_list_id : t.task_list_id !== Number(filters.list))
        )
          return false;
        if (filters.person && filters.person !== String(t.assignee?.id || "none")) return false;
        if (filters.patient === "selected" && t.patient_id !== patientId) return false;
        if (
          filters.status === "due"
            ? t.status !== "open" || !t.due_date || t.due_date > localDate()
            : filters.status && filters.status !== t.status
        )
          return false;
        const day = filters.basis === "visit" ? t.appointment?.start.slice(0, 10) : t.due_date;
        if (filters.basis === "visit" && !day) return false;
        if (
          (filters.after || filters.through) &&
          (!day ||
            (filters.after && day < filters.after) ||
            (filters.through && day > filters.through))
        )
          return false;
        return (
          !term ||
          [
            t.title,
            t.details,
            patient(t.patient_id)?.name,
            t.assignee?.name,
            scopeLabel(t.task_list_id),
            ...(t.events || []).map((e) => e.note),
          ]
            .join(" ")
            .toLowerCase()
            .includes(term)
        );
      })
      .sort(
        (a, z) =>
          Number(z.priority === "urgent") - Number(a.priority === "urgent") ||
          (a.due_date || "z").localeCompare(z.due_date || "z") ||
          z.id - a.id,
      );
  }
  const watchedCount = (f) => rows("tasks").filter((t) => t.status === "open" && f(t)).length;
  const jump = () => b("My task inbox", "tl-go");
  function viewMenu() {
    const counts = {
      mine: watchedCount(personal),
      unread: watchedCount((t) => personal(t) && unread(t)),
      assigned: watchedCount((t) => t.assignee?.id === me()),
      watch: watchedCount(watches),
      all: watchedCount(() => true),
    };
    return `<section class="tl-views" aria-label="Saved task filters">${views.map(([id, label]) => b(`${label} · ${counts[id]}`, "tl-view:" + id, "secondary", `aria-pressed="${filters.view === id}"`)).join("")}</section>`;
  }
  action("tl-go", () => {
    ext.reset?.();
    reset();
    directory = false;
    go("Inbox", title);
  });
  action("tl-view", (view) => {
    reset();
    filters.view = view;
    go("Inbox", title);
  });
  action("tl-list", (key) => {
    reset();
    directory = false;
    filters.view = "all";
    filters.list = key;
    go("Inbox", title);
  });
  action("tl-visit", (id) => {
    const t = byTask(id);
    const v = visitInfo(t);
    if (v?.id) window.enamelCalendar.openVisit(v.id, t.patient_id);
  });
  function open(t) {
    const v = visitInfo(t);
    return actions(
      writable() ? b("Edit", `task-edit:${t.id}`) : "",
      v?.id ? b("View visit", "tl-visit:" + t.id) : "",
      t.patient_id ? b("Overview", `jump:Patients:${t.patient_id}:Overview`) : "",
      writable()
        ? b(watches(t) ? "Unwatch" : "Watch", `tl-mark:${watches(t) ? "unwatch" : "watch"}:${t.id}`)
        : "",
      writable()
        ? b(
            unread(t) ? "Mark read" : "Mark unread",
            `tl-mark:${unread(t) ? "read" : "unread"}:${t.id}`,
          )
        : "",
      ext.buttons?.(t) || "",
    );
  }
  const pageSize = 25;
  const here = (t) => checked.get(t.id) === (t.revision || 0);
  function display(items, printing = false) {
    if (!items.length)
      return notice(
        "No tasks match. Choose All tasks to browse the practice or use Manage lists to subscribe.",
      );
    return table(
      [
        ...(printing || !writable() ? [] : ["Select"]),
        "Task",
        "Owner",
        "Due",
        "Visit",
        ...(printing ? [] : ["Actions"]),
      ],
      items.map((t) => {
        const info = visitInfo(t);
        const v = info ? `${info.changed ? "Changed · " : ""}${esc(info.label)}` : "—";
        return row([
          ...(printing || !writable()
            ? []
            : [
                `<input type="checkbox" aria-label="Select task #${t.id}" data-tl-item="${t.id}" ${here(t) ? "checked" : ""}>`,
              ]),
          `<b>${esc(t.title)}</b><small>${esc(patient(t.patient_id)?.name || "Practice")} · #${t.id}</small>${printing ? `<small>${esc(scopeLabel(t.task_list_id))}</small>` : meta(t, false)}
       ${printing ? "" : `<details><summary>Details</summary><p>${esc(t.details)}</p>${(t.events || []).map((e) => `<div class="work-event"><small>${esc(e.recorded_by?.name)} · ${esc(new Date(e.recorded_at).toLocaleString())}</small><p>${esc(e.note)}</p></div>`).join("")}</details>`}`,
          `${esc(t.assignee?.name || "Unassigned")}<br>${esc(t.priority || "normal")}`,
          `<span class="${t.status === "open" && t.due_date && t.due_date < localDate() ? "team-overdue" : ""}">${esc(t.due_date || "No date")}</span><br>${esc(t.status)}`,
          v,
          ...(printing ? [] : [open(t)]),
        ]);
      }),
    );
  }
  const bulk = () =>
    !writable() || !checked.size
      ? ""
      : actions(
          ...(checked.size
            ? [
                b(`Clear ${checked.size} selected`, "tl-select:clear"),
                b("Mark selected read", "tl-mark:read"),
                b("Move selected", "tl-move"),
              ]
            : []),
        );
  function results() {
    const data = items();
    const pages = Math.ceil(data.length / pageSize);
    pageIndex = Math.max(0, Math.min(pages - 1, pageIndex));
    return panel(
      `${countLabel("task", data.length)}${pages > 1 ? ` · Page ${pageIndex + 1} of ${pages}` : ""}`,
      `<div class="tl-bulk" id="tl-bulk">${bulk()}</div>${display(data.slice(pageIndex * pageSize, pageIndex * pageSize + pageSize))}`,
      actions(
        pageIndex ? b("Previous", "tl-page:prev") : "",
        pageIndex + 1 < pages ? b("Next", "tl-page:next") : "",
        data.length && writable() ? b("Select page", "tl-select:page") : "",
        data.length ? b("Print tasks", "tl-paper") : "",
      ),
    );
  }
  const staff = () => [
    ["", "Everyone"],
    ["none", "Unassigned"],
    ...rows("team").map((u) => [u.id, u.name]),
  ];
  function draw() {
    if (directory) return directoryView();
    const sub = ext.draw?.();
    if (sub) return sub;
    for (const id of checked.keys()) if (!byTask(id) || !here(byTask(id))) checked.delete(id);
    const opts = lists().map((r) => [
      r.id,
      pathLabel(r) + (r.status === "archived" ? " · Archived" : ""),
    ]);
    return (
      toolbar(
        title,
        "Assignments, watched tasks and the lists you follow.",
        actions(
          b("Refresh", "refresh"),
          b("Manage lists", "tl-directory"),
          ext.nav?.() || "",
          writable() ? b("New task", `task-edit:::${Number(filters.list) || ""}`, "") : "",
        ),
      ) +
      viewMenu() +
      `<div id="tl-filter" class="rcm-filters">
      ${field("search", "Search tasks", "search", filters.search, 'placeholder="Patient, list or handoff"')}
      ${select("list", "List", [["all", "All lists"], ["none", "No list"], ...opts], filters.list)}
      ${select(
        "status",
        "Status",
        [
          ["open", "Open"],
          ["due", "Due or overdue"],
          ["done", "Done"],
          ["", "All"],
        ],
        filters.status,
      )}
      ${select("person", "Owner", staff(), filters.person)}
      ${b("Reset", "tl-go")}
      <details class="tl-more" ${filters.patient || filters.basis === "visit" || filters.after || filters.through ? "open" : ""}><summary>Patient and date filters</summary><div>
      ${select(
        "patient",
        "Patient",
        [
          ["", "Any chart"],
          ["selected", patient(patientId)?.name || "Selected chart"],
        ],
        filters.patient,
      )}
      ${select(
        "basis",
        "Date filter",
        [
          ["due", "Due date"],
          ["visit", "Linked appointment"],
        ],
        filters.basis,
      )}
      ${field("after", "From date", "date", filters.after)}${field("through", "Through date", "date", filters.through)}
       </div></details></div><div id="tl-results">${results()}</div>`
    );
  }
  document.addEventListener("input", (event) => {
    const target = event.target;
    if (target.closest("#tl-filter")) {
      filters[target.name] = target.value;
      checked.clear();
      pageIndex = 0;
      $("#tl-results").innerHTML = results();
    }
    if (target.dataset.tlItem) {
      const t = byTask(target.dataset.tlItem);
      if (target.checked && checked.size >= 100) {
        target.checked = false;
        return notify("Select up to 100 tasks.");
      }
      if (target.checked) checked.set(t.id, t.revision || 0);
      else checked.delete(t.id);
      $("#tl-bulk").innerHTML = bulk();
    }
  });
  section("Inbox", "Team tasks", title, draw);
  action("tl-page", (dir) => {
    pageIndex += dir === "next" ? 1 : -1;
    $("#tl-results").innerHTML = results();
    $("#tl-results").scrollIntoView({ block: "start" });
  });
  action("tl-select", (which) => {
    if (which === "clear") checked.clear();
    else {
      const sample = items().slice(pageIndex * pageSize, pageIndex * pageSize + pageSize);
      if (checked.size + sample.filter((t) => !here(t)).length > 100)
        throw Error("Select up to 100 tasks.");
      sample.forEach((t) => checked.set(t.id, t.revision || 0));
    }
    $("#tl-results").innerHTML = results();
  });
  const refs = () => [...checked].map(([id, revision]) => ({ id, revision }));
  action("tl-mark", async (op, id) => {
    const tasks = id ? [reference(byTask(id))] : refs();
    const epoch = window.enamelSessionEpoch;
    await markRequest(op, { tasks });
    if (epoch !== window.enamelSessionEpoch) return;
    if (!id) checked.clear();
    await load();
  });
  action("tl-move", () => {
    const tasks = refs();
    dialog(
      "Move shared tasks",
      note(`Move ${countLabel("task", tasks.length)}. Owners and due dates stay the same.`) +
        listMenu("dest", "Destination list") +
        field("comment", "Handoff note", "text", "", "maxlength=240") +
        confirm("I reviewed the selected tasks and destination."),
      async (d) => {
        await api("tasklists/move", {
          tasks,
          task_list: listLink(byList(d.dest)),
          comment: d.comment,
        });
        checked.clear();
      },
      "Move tasks",
    );
  });
  action("tl-paper", () =>
    paper(
      title,
      `<article><h1>Shared tasks</h1><p>Internal list · ${esc(localDate())} · ${items().length} tasks</p>${display(items(), true)}</article>`,
    ),
  );
  let directory = false;
  window.addEventListener("enamel-logout", () => {
    directory = false;
  });
  action("tl-directory", () => {
    directory = true;
    go("Inbox", title);
  });
  action("tl-back", () => {
    directory = false;
    go("Inbox", title);
  });
  function directoryView() {
    const shown = [...available(), ...lists().filter((x) => x.status === "archived")];
    const body = shown.length
      ? table(
          ["List", "Subscription", "Open tasks", ""],
          shown.map((r) => {
            const active = r.status === "active";
            const follows = subscribed(r.id);
            const history = (r.events || [])
              .map(
                (e) =>
                  `<div class="work-event"><small>${esc(e.recorded_by?.name)} · ${esc(new Date(e.recorded_at).toLocaleString())}</small>${facts({ Action: e.action, "Prior name": e.before.name, "Prior purpose": e.before.purpose, "Prior parent": e.before.parent_id ? `#${e.before.parent_id}` : "Top level" })}</div>`,
              )
              .join("");
            return row([
              `<b>${esc(pathLabel(r))}</b>${active ? "" : " · Archived"}<small>${esc(r.purpose)}</small><details><summary>Version ${r.revision}</summary>${facts({ Created: new Date(r.created_at).toLocaleString(), By: r.recorded_by.name })}${history}</details>`,
              `${follows ? "Subscribed" : "Not subscribed"}${writable() && (active || follows) ? actions(b(follows ? "Unsubscribe" : "Subscribe", `tl-subscribe:${r.id}`)) : ""}`,
              String(watchedCount((t) => t.task_list_id === r.id)),
              actions(
                b("Show tasks", `tl-list:${r.id}`),
                admin() && active ? b("Edit list", `tl-edit:save:${r.id}`) : "",
                admin()
                  ? b(
                      active ? "Archive" : "Restore",
                      `tl-edit:${active ? "archive" : "restore"}:${r.id}`,
                    )
                  : "",
              ),
            ]);
          }),
        )
      : notice("No shared lists yet. An administrator can add the first one.");
    return (
      toolbar(
        "Manage lists",
        "A subscription follows one list. Children have their own subscriptions.",
        actions(b("Back to tasks", "tl-back"), admin() ? b("New list", "tl-edit:save", "") : ""),
      ) + panel("Practice directory", body)
    );
  }
  action("tl-subscribe", async (key) => {
    const r = byList(key);
    const epoch = window.enamelSessionEpoch;
    await markRequest(subscribed(r.id) ? "unsubscribe" : "subscribe", {
      list_id: r.id,
      revision: r.revision,
    });
    if (epoch === window.enamelSessionEpoch) await load();
  });
  action("tl-edit", (op, key) => {
    const r = byList(key);
    if (!admin() || (key && !r)) return;
    const archive = op === "archive";
    const title = archive
      ? "Archive list"
      : op === "restore"
        ? "Restore list"
        : key
          ? "Edit list"
          : "New list";
    const cards = archive
      ? note(
          "Archived lists keep completed tasks. Move or close open tasks and move child lists first.",
        ) + confirm(`Archive ${pathLabel(r)}?`)
      : field("name", "List name", "text", r?.name || "", "required maxlength=80") +
        listMenu("parent", "Parent list", r?.parent_id, r?.id || -1) +
        field("purpose", "Purpose", "text", r?.purpose || "", "maxlength=240") +
        note("All staff can see shared lists. Use a team or a function for the name.");
    dialog(
      title,
      cards,
      (d) =>
        api("tasklists/list", {
          action: op,
          id: r?.id,
          revision: r?.revision,
          ...(archive
            ? {}
            : { name: d.name, purpose: d.purpose, parent: listLink(byList(d.parent)) }),
        }),
      archive ? "Archive list" : "Save list",
    );
  });
  window.enamelTaskLists = {
    jump,
    meta,
    collect,
    fields,
    listMenu,
    listLink,
    byList,
    scopeLabel,
    unread,
    personal,
    reference,
    ext,
  };
})();

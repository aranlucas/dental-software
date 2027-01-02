"use strict";
(() => {
  const {
    button: b,
    section,
    action,
    go,
    role,
    byId: get,
    records: rows,
    actions,
    notice,
    select,
    paper,
  } = workspace;
  const title = "My work",
    pageSize = 24;
  const sources = new Map();
  const now = () => localDate() + "T" + new Date().toTimeString().slice(0, 5);
  const empty = () => ({
    scope: "all",
    owner: "",
    source: "",
    channel: "",
    search: "",
    when: "attention",
    patient: "",
  });
  let page = 0,
    filters = empty(),
    last = null;
  const model = workdayModel;
  const uid = () => window.enamelStaff.id;
  function source(code, title, channel, collect, allowed = () => true) {
    if (sources.has(code)) throw Error("Duplicate work source " + code);
    sources.set(code, { code, title, channel, collect, allowed });
  }
  function gather() {
    const charts = new Map(rows("patients").map((r) => [r.id, r.name]));
    const entries = [],
      failed = [];
    for (const item of sources.values()) {
      if (!item.allowed()) continue;
      try {
        const items = item.collect().map((x) => ({
          ...x,
          patient: x.pid ? charts.get(x.pid) || "Unavailable patient" : "Practice",
        }));
        entries.push({ ...item, items });
      } catch {
        // An unavailable queue must be visible without losing the rest of the day.
        failed.push(item);
      }
    }
    const time = now();
    return { items: model.rows(entries, uid(), time), available: entries, failed, time };
  }
  function reset() {
    last = null;
    filters = empty();
    page = 0;
  }
  window.addEventListener("enamel-logout", reset);

  const byName = (a, b) => String(a[1]).localeCompare(String(b[1]));
  const chips = [
    ["all", "All open"],
    ["late", "Overdue"],
    ["today", "Due today"],
    ["priority", "Priority"],
    ["undated", "No deadline"],
    ["upcoming", "Later"],
  ];
  const inScope = (d) => d.items.filter((x) => model.match(x, { ...filters, when: "" }));
  function results(d) {
    const data = inScope(d);
    const count = model.count(data);
    const match = data.filter((x) => model.match(x, filters));
    const end = Math.ceil(match.length / pageSize);
    page = Math.max(0, Math.min(end - 1, page));
    const tableRows = match.slice(page * pageSize, page * pageSize + pageSize);
    return (
      `<div id="wd-counters">${chips.map(([key, label]) => b(`${label} · ${count[key]}`, "wd-when:" + key, "secondary", `aria-pressed="${(filters.when || "all") === key}"`)).join("")}</div>` +
      panel(
        `${match.length} ${match.length === 1 ? "item" : "items"}${filters.when === "attention" ? " needing attention" : ""}${end > 1 ? ` · Page ${page + 1} of ${end}` : ""}`,
        match.length
          ? workTable(tableRows)
          : `<div class="body">${notice("No items match this view. Choose All open to include later deadlines or reset the filters.")}</div>`,
        actions(
          page ? b("Previous", "wd-page:prev") : "",
          page + 1 < end ? b("Next", "wd-page:next") : "",
          match.length && !d.failed.length ? b("Print worklist", "wd-print") : "",
        ),
      )
    );
  }
  function workTable(data, printing = false) {
    return table(
      ["Due", "Work", "Patient", "Owner", ...(printing ? [] : ["Open"])],
      data.map((r) => {
        const name = r.pid
          ? `<strong>${esc(r.patient)}</strong><small>Chart #${r.pid}</small>`
          : `<span class="muted">Practice</span>`;
        const due = r.due === localDate() && !printing ? "Today" : esc(r.due) || "No deadline";
        return row([
          `<span class="wd-date ${r.late ? "wd-late" : ""}">${due} ${esc(r.time)}</span>` +
            (r.priority ? `<small class="wd-priority">Priority</small>` : "") +
            (r.late ? `<small class="wd-late">Overdue</small>` : ""),
          `<b>${esc(r.label || r.title)}</b><small>${esc(r.title)} · #${r.id}</small>` +
            (!printing && r.detail ? `<small>${esc(r.detail)}</small>` : ""),
          name,
          `${esc(r.owner?.name || "Unassigned")}${r.following && r.owner?.id !== uid() ? "<small>Following</small>" : ""}`,
          ...(printing
            ? []
            : [
                actions(
                  b(r.open || "Review", r.action),
                  r.pid ? b("Overview", `jump:Patients:${r.pid}:Overview`) : "",
                ),
              ]),
        ]);
      }),
    );
  }
  const choice = (d) => {
    const people = new Map(d.items.filter((x) => x.owner).map((x) => [x.owner.id, x.owner.name]));
    const sections = d.available.filter((x) => !filters.channel || x.channel === filters.channel);
    const channels = [...new Set(d.available.map((x) => x.channel))].sort();
    return `<div id="wd-filters" class="rcm-filters" role="group" aria-label="Work filters">${field("search", "Find work", "search", filters.search, 'placeholder="Patient, topic or owner"')}
   ${select(
     "scope",
     "Responsibility",
     [
       ["all", "Everyone"],
       ["mine", "Mine or followed"],
       ["free", "Unassigned"],
       ["assigned", "Assigned"],
     ],
     filters.scope,
   )}
   ${select("channel", "Area", [["", "All areas"], ...channels], filters.channel)}
   ${select("source", "Worklist", [["", "All worklists"], ...sections.map((x) => [x.code, x.title]).sort(byName)], filters.source)}
   ${select("owner", "Owner", [["", "Any owner"], ...[...people.entries()].sort(byName)], filters.owner)}
   ${select("patient", "Patient", [["", "All charts"], ...(current() ? [[patientId, current().name]] : [])], filters.patient)}
   ${b("Reset", "wd-reset")}</div>`;
  };
  function draw() {
    if (filters.patient && Number(filters.patient) !== patientId) filters.patient = "";
    const d = gather();
    last = d;
    if (filters.owner && !d.items.some((t) => t.owner?.id === +filters.owner)) filters.owner = "";
    if (filters.source && !d.available.some((s) => s.code === filters.source)) filters.source = "";
    if (filters.channel && !d.available.some((s) => s.channel === filters.channel))
      filters.channel = "";
    const totals = model.count(d.items);
    return `<div id="wd-area">${toolbar(title, `Open tasks and reviews · Checked ${esc(d.time.replace("T", " "))}`, actions(b("Refresh", "refresh"), b("Task inbox", "tl-go"), role("read_only") ? "" : b("New task", "task-edit", "")))}
      ${d.failed.length ? notice("Unable to load " + d.failed.map((x) => x.title).join(", ") + ". Check the original lists before relying on the totals.") : ""}
      <div class="wd-top">${b(`Mine or followed · ${totals.mine}`, "wd-scope:mine", "secondary", `aria-pressed="${filters.scope === "mine"}"`)}
      ${b(`Unassigned · ${totals.free}`, "wd-scope:free", "secondary", `aria-pressed="${filters.scope === "free"}"`)}
      ${b(`Everyone · ${totals.all}`, "wd-scope:all", "secondary", `aria-pressed="${filters.scope === "all"}"`)}
      ${b("Needs attention", "wd-when:attention", "secondary", `aria-pressed="${filters.when === "attention"}" id="wd-attention"`)}</div>
      ${choice(d)}<div id="wd-result" aria-live="polite">${results(d)}</div>
      <p class="muted wd-help">Needs attention includes priority work, overdue items, items due today and work without a deadline. Reference numbers belong to each source. Open the original record to complete it.</p></div>`;
  }
  function refresh() {
    if (!last || !$("#wd-result")) return;
    $("#wd-result").innerHTML = results(last);
    $("#wd-attention")?.setAttribute("aria-pressed", String(filters.when === "attention"));
  }
  action("wd-when", (key) => {
    page = 0;
    filters.when = key === "all" ? "" : key;
    refresh();
  });
  action("wd-reset", () => {
    reset();
    go("Inbox", title);
  });
  action("wd-scope", (key) => {
    filters = { ...empty(), scope: key, when: "" };
    page = 0;
    go("Inbox", title);
  });
  action("wd-page", (dir) => {
    page += dir === "next" ? 1 : -1;
    refresh();
    $("#wd-counters")?.scrollIntoView({ block: "start" });
  });
  document.addEventListener("input", (event) => {
    const el = event.target;
    if (!el.closest("#wd-filters") || !last) return;
    filters[el.name] = el.value;
    page = 0;
    if (el.name === "owner" && el.value) filters.scope = "all";
    if (el.name === "scope") filters.owner = "";
    if (el.name === "channel") filters.source = "";
    if (["channel", "scope", "owner"].includes(el.name)) {
      $("#wd-filters").outerHTML = choice(last);
      for (const node of document.querySelectorAll(".wd-top [data-work^='wd-scope:']"))
        node.setAttribute(
          "aria-pressed",
          String(node.dataset.work === "wd-scope:" + filters.scope),
        );
      document.querySelector(`#wd-filters [name="${el.name}"]`)?.focus({ preventScroll: true });
    }
    refresh();
  });
  action("wd-print", () => {
    if (!last) return;
    const data = last.items.filter((x) => model.match(x, filters));
    const snapshot = state.workspace_token;
    paper(
      title,
      `<article class="wd-sheet"><h1>Daily work</h1><p>Staff list · ${esc(last.time.replace("T", " "))} · ${data.length} items · ${esc(window.enamelStaff.display_name)}</p>
     ${workTable(data, true)}</article>`,
      "",
      async () => {
        const fresh = await api("access/activity", { active: false, workspace_token: snapshot });
        if (fresh.workspace_changed)
          throw Error("Work has changed. Refresh this list before printing.");
      },
    );
  });
  section("Inbox", "Team tasks", title, draw);
  const clinical = () => role("admin", "read_only", "clinician");
  const billing = () => role("admin", "read_only", "billing");
  const team = () => window.enamelTaskLists;
  source("tasks", "Team tasks", "Team", () =>
    rows("tasks")
      .filter((t) => t.status === "open")
      .map((t) => ({
        id: t.id,
        pid: t.patient_id,
        owner: t.assignee,
        due: t.due_date,
        time: t.due_time,

        priority: t.priority,
        following: team().personal(t),
        label: t.title,
        detail: [
          t.task_list_id ? team().scopeLabel(t.task_list_id) : "",
          team().personal(t) && team().unread(t) ? "Unread" : "",
        ]
          .filter(Boolean)
          .join(" · "),
        action: role("read_only") ? "wd-task:" + t.id : "task-edit:" + t.id,
        open: role("read_only") ? "View" : "Edit task",
      })),
  );
  action("wd-task", (id) => {
    const t = get("tasks", id);
    if (t)
      paper("Shared task", `<article><h2>${esc(t.title)}</h2><p>${esc(t.details)}</p></article>`);
  });
  source(
    "intake",
    "Intake review",
    "Patient forms",
    () =>
      [...rows("contact_intakes"), ...rows("health_intakes")]
        .filter((t) => t.status === "pending")
        .map((t) => ({
          id: t.id,
          pid: t.patient_id,
          label: t.report ? "Health history" : "Contact details",
          action: `jump:Patients:${t.patient_id}:Intake`,
        })),
    () => clinical() || role("receptionist"),
  );
  source(
    "uploads",
    "File intake",
    "Patient forms",
    () => {
      const decided = new Set(rows("upload_reviews").map((r) => r.upload_id));
      return rows("patient_uploads")
        .filter((r) => !decided.has(r.id))
        .map((t) => ({
          id: t.id,
          pid: t.patient_id,
          label: "File awaiting review",
          action: `jump:Imaging:${t.patient_id}:Incoming files`,
        }));
    },
    clinical,
  );
  source(
    "outside",
    "Summary reviews",
    "Clinical",
    () =>
      rows("incoming_summaries")
        .filter((t) => window.enamelOutsideDecisions.count(t) > 0)
        .map((t) => ({
          id: t.id,
          pid: t.patient_id,
          label: "Incoming summary",
          action: `inc-link:${t.id}`,
        })),
    clinical,
  );
  source(
    "handouts",
    "Aftercare review",
    "Clinical",
    () => [
      ...rows("aftercare_prompts")
        .filter((t) => t.status === "pending")
        .map((t) => ({
          id: t.id,
          pid: t.patient_id,
          label: "Suggested instructions",
          action: `ac-chart:${t.patient_id}`,
        })),
      ...rows("aftercare_letters")
        .filter((t) => t.status === "signed")
        .flatMap((t) => {
          const follow = t.follow_up && !t.followed_at;
          const delivery = !t.handed_at && !t.acknowledged_at;
          return !follow && !delivery
            ? []
            : [
                {
                  id: t.id,
                  pid: t.patient_id,
                  label: follow ? "Aftercare follow-up" : "Handout delivery",
                  due: follow ? t.follow_up : "",
                  detail: delivery ? "Awaiting handoff or receipt" : "",
                  action: `ac-chart:${t.patient_id}`,
                },
              ];
        }),
    ],
    clinical,
  );
  source(
    "inquiries",
    "Inquiries",
    "Front desk",
    () =>
      rows("prospect_inquiries")
        .filter((t) => !["registered", "closed"].includes(t.status))
        .map((t) => ({
          id: t.id,
          label: "Inquiry · " + t.details.contact.name,
          due: t.next_on,
          owner: t.assignee,
          action: `wd-inquiry:${t.id}`,
        })),
    () => role("admin", "receptionist"),
  );
  source(
    "referrals",
    "Referral follow-up",
    "Clinical",
    () =>
      rows("referrals")
        .filter((t) => !["closed", "declined", "cancelled"].includes(t.status))
        .map((r) => ({
          id: r.id,
          pid: r.patient_id,
          label: r.direction === "outgoing" ? "Outgoing referral" : "Incoming referral",
          priority: r.followup?.priority,
          owner: r.followup?.owner,
          due: r.due_date,
          action: `consult-open:${r.id}`,
        })),
    clinical,
  );
  source(
    "pathology",
    "Pathology tracker",
    "Clinical",
    () =>
      rows("pathology_cases")
        .filter((c) => !["closed", "cancelled"].includes(c.stage))
        .map((c) => ({
          id: c.id,
          pid: c.patient_id,
          label: `Pathology · ${c.reference}`,
          owner: c.owner,
          priority: c.issue_id ? "urgent" : c.priority,
          due: c.due_date,
          action: `path-open:${c.id}`,
        })),
    clinical,
  );
  action("wd-inquiry", (id) => window.enamelProspects.open(id));
  window.enamelWorkday = { source, clinical, billing };
})();

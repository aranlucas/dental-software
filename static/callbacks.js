"use strict";
(() => {
  const {
    role,
    section,
    action,
    actions,
    button: b,
    dialog,
    select,
    confirm,
    check,
    requestId,
    notice,
    note,
    paper,
    go,
    records: rows,
    byId: get,
    summary,
  } = workspace;
  const { owners, contacts, chosenContact, contactSelect } = window.enamelClinicalLinks;
  const read = () => role("admin", "clinician", "read_only");
  const write = () => role("admin", "clinician");
  const admin = () => role("admin");
  const title = "Visit callbacks",
    setup = "Callback rules";
  const now = () => localDate() + "T" + new Date().toTimeString().slice(0, 5);
  const fmt = (s) => (s ? s.replace("T", " ") : "—");
  const rules = () => rows("visit_callback_rules");
  const clinicalTeam = (id) =>
    select("owner_id", "Clinical owner", [["", "Unassigned"], ...owners()], id || "");
  const priority = (value) =>
    select(
      "priority",
      "Priority",
      [
        ["normal", "Normal"],
        ["priority", "Priority"],
      ],
      value || "normal",
      "required",
    );
  const policies = (id) => rules().filter((r) => r.visit_type_id === id);
  const effective = (a, list) =>
    !a.visit_type_id
      ? null
      : list.findLast(
          (r) => r.visit_type_id === a.visit_type_id && r.effective <= a.start.slice(0, 10),
        );
  function drawSetup() {
    const entries = rows("visit_types").filter((t) => t.active || policies(t.id).length);
    return (
      toolbar(
        setup,
        "Schedule a clinical callback by appointment type. Each rule applies by visit date.",
        b("Open callbacks", "callbacks-home"),
      ) +
      notice(
        "Set a rule from today. Later revisions start no earlier than tomorrow so today’s list stays intact. Flag individual visits in Chair view.",
      ) +
      (entries.length
        ? entries
            .map((t) => {
              const all = policies(t.id).reverse(),
                last = all[0];
              return panel(
                `${esc(t.name)}${t.active ? "" : " · Inactive"}`,
                all.length
                  ? table(
                      ["Effective", "Timing", "Instruction", "Owner", "Published"],
                      all.map((r) =>
                        row([
                          esc(r.effective),
                          r.active ? (r.days ? `+${r.days} days` : "Visit day") : "Off",
                          r.active
                            ? `${r.priority === "priority" ? "Priority · " : ""}${esc(r.instruction)}`
                            : "—",
                          esc(r.owner?.name || "Unassigned"),
                          `<details><summary>${esc(r.recorded_by.name)} · #${r.id}</summary>${esc(r.reason || "Initial version")}</details>`,
                        ]),
                      ),
                    )
                  : `<div class="body">No automatic callback</div>`,
                admin()
                  ? actions(
                      t.active
                        ? b(last ? "Change rule" : "Set rule", `callbacks-rule:${t.id}`)
                        : "",
                      last?.active ? b("Turn off", `callbacks-rule:${t.id}:off`) : "",
                    )
                  : "",
              );
            })
            .join("")
        : notice("Create a visit type in Manage to set automatic callbacks."))
    );
  }
  section("Manage", "Practice setup", setup, drawSetup, read);
  action("callbacks-rule", (id, off) => {
    if (!admin()) return;
    const t = get("visit_types", id),
      old = policies(+id).at(-1);
    const min = old ? [dayOffset(localDate(), 1), old.effective].sort().at(-1) : localDate();
    const q = {
      visit_type_id: t.id,
      type_revision: t.revision,
      previous_id: old?.id ?? null,
      active: !off,
      request_id: requestId(),
    };
    dialog(
      off ? "Turn off callbacks" : "Set callback rule",
      note(
        `${t.name} · Applies to appointments on or after the effective date, including missed visits. Manually flagged visits and recorded follow-ups remain on file.`,
      ) +
        field("effective", "Effective date", "date", min, `required min="${min}"`) +
        (off
          ? ""
          : field(
              "days",
              "Days after visit",
              "number",
              old?.days ?? 0,
              "required min=0 max=60 step=1",
            ) +
            priority(old?.priority) +
            clinicalTeam(old?.owner?.id) +
            field(
              "instruction",
              "Callback instruction",
              "textarea",
              old?.instruction || "",
              "required maxlength=600",
            )) +
        (old ? field("reason", "Reason for change", "text", "", "required maxlength=500") : "") +
        confirm("Publish the callback rule for this visit type."),
      async (d) =>
        api("callbacks/policy", {
          ...q,
          effective: d.effective,
          reason: d.reason || "",
          confirm: !!d.confirm,
          ...(off
            ? {}
            : {
                instruction: d.instruction,
                priority: d.priority,
                days: Number(d.days),
                owner_id: Number(d.owner_id) || null,
              }),
        }),
      "Publish rule",
      true,
    );
  });
  const keys = [
    "id",
    "patient_id",
    "start",
    "end",
    "provider",
    "status",
    "visit_type_id",
    "office_id",
    "operatory",
    "reason",
    "procedure_ids",
  ];
  const snapshot = (a) => Object.fromEntries(keys.map((k) => [k, a[k] ?? null]));
  function describe(a, log, versions, clock) {
    const p = patient(a.patient_id);
    const last = log.at(-1);
    const policy = effective(a, versions),
      rule = policy?.active ? policy : null;
    const listed = Boolean(rule || last);
    const changed =
      last && keys.some((k) => JSON.stringify(last.visit[k]) !== JSON.stringify(a[k] ?? null));
    const closed = !!last?.closed && !changed;
    const due = closed ? "" : last?.due_date || dayOffset(a.start.slice(0, 10), rule?.days || 0);
    const ready =
      a.end.slice(0, 16) <= clock ||
      (["completed", "broken", "cancelled"].includes(a.status) && a.start.slice(0, 16) <= clock);
    const owner = last ? last.owner : rule?.owner;
    const priority = last?.priority || rule?.priority || "normal";
    const status = !listed
      ? "Unflagged"
      : closed
        ? last.action === "dismiss"
          ? "Removed"
          : "Complete"
        : changed
          ? "Visit changed"
          : !ready
            ? "Upcoming"
            : due < localDate()
              ? "Overdue"
              : due === localDate()
                ? "Due today"
                : "Planned";
    return { a, p, last, log, rule, listed, due, ready, owner, priority, status, closed, changed };
  }
  function list() {
    const groups = new Map(),
      versions = rules(),
      clock = now();
    for (const e of rows("visit_callbacks")) {
      const id = `${e.appointment_id}.${e.patient_id}`;
      if (!groups.has(id)) groups.set(id, []);
      groups.get(id).push(e);
    }
    return rows("appointments")
      .map((a) => describe(a, groups.get(`${a.id}.${a.patient_id}`) || [], versions, clock))
      .filter((r) => r.p);
  }
  const reference = (r) => ({
    patient_id: r.p.id,
    identity: { name: r.p.name, dob: r.p.dob ?? null },
    appointment_id: r.a.id,
    visit: snapshot(r.a),
    last_id: r.last?.id ?? null,
    rule_id: r.rule?.id ?? null,
  });
  const statuses = {
    due: "Due through today",
    open: "Open callbacks",
    late: "Overdue",
    flag: "Unflagged visits",
    priority: "Priority",
    missed: "Missed or cancelled",
    changed: "Visit changed",
    closed: "Completed or removed",
    all: "All flagged",
  };
  const defaults = () => ({
    view: "due",
    q: "",
    provider: "",
    owner: "",
    type: "",
    state: "",
    from: "",
    through: "",
  });
  let filters = defaults();
  const selected = new Map();
  function reset() {
    filters = defaults();
    selected.clear();
  }
  window.addEventListener("enamel-logout", reset);
  function match(r) {
    if (filters.view === "flag") return !r.listed;
    if (!r.listed) return false;
    switch (filters.view) {
      case "closed":
        return r.closed;
      case "all":
        return true;
      case "changed":
        return r.changed;
      case "missed":
        return !r.closed && ["broken", "cancelled"].includes(r.a.status);
      case "priority":
        return !r.closed && r.priority === "priority";
      case "open":
        return !r.closed;
      case "late":
        return !r.closed && r.ready && r.due < localDate();
      default:
        return !r.closed && r.ready && r.due <= localDate();
    }
  }
  function visible(items) {
    const term = filters.q.trim().toLowerCase();
    return items
      .filter((r) => {
        const a = r.a,
          day = a.start.slice(0, 10);
        return (
          match(r) &&
          (!filters.provider || a.provider === filters.provider) &&
          (!filters.owner || String(r.owner?.id || "none") === filters.owner) &&
          (!filters.type || String(a.visit_type_id || "other") === filters.type) &&
          (!filters.state || filters.state === a.status) &&
          (!filters.from || day >= filters.from) &&
          (!filters.through || day <= filters.through) &&
          (!term ||
            [
              r.p.name,
              a.reason,
              ...(a.procedure_ids || []).flatMap((id) => {
                const p = get("procedures", id);
                return p?.patient_id === r.p.id ? [p.code, p.description] : [];
              }),
            ]
              .join(" ")
              .toLowerCase()
              .includes(term))
        );
      })
      .sort(
        (a, b) =>
          Number(b.priority === "priority") - Number(a.priority === "priority") ||
          a.due.localeCompare(b.due) ||
          a.a.start.localeCompare(b.a.start) ||
          a.a.id - b.a.id,
      );
  }
  function filterBar(items) {
    const providers = [...new Set(items.map((r) => r.a.provider))].sort();
    return `<div id="callback-filter" class="rcm-filters">${select("view", "Show", Object.entries(statuses), filters.view)}
 ${field("q", "Patient or procedure", "search", filters.q)}${select("provider", "Visit provider", [["", "All providers"], ...providers], filters.provider)}
 ${select("owner", "Callback owner", [["", "All owners"], ["none", "Unassigned"], ...owners()], filters.owner)}
 ${select("type", "Visit type", [["", "All types"], ["other", "No type"], ...rows("visit_types").map((t) => [t.id, t.name])], filters.type)}
 ${select("state", "Visit status", [["", "Any status"], "scheduled", "arrived", "seated", "completed", "broken", "cancelled"], filters.state)}
 ${field("from", "Visit from", "date", filters.from)}${field("through", "Visit through", "date", filters.through)}
 ${actions(b("Apply filters", "callbacks-filter", ""), b("Reset", "callbacks-home"))}</div>`;
  }
  function history(r) {
    return `<details class="callback-history"><summary>Activity · ${r.log.length}</summary>${r.rule ? `<p>Visit type rule #${r.rule.id} · ${esc(r.rule.instruction)}</p>` : ""}${r.log
      .slice()
      .reverse()
      .map(
        (e) =>
          `<p><strong>${esc(e.title)} · #${e.id}</strong><br>${esc(e.description)}<br><small>${esc(e.recorded_by.name)} · ${esc(new Date(e.created_at).toLocaleString())}</small></p>`,
      )
      .join("")}</details>`;
  }
  function actionSet(r) {
    const id = r.a.id;
    const button = (label, key) => b(label, `callbacks-edit:${id}:${key}`);
    return actions(
      write() && r.p.status === "active"
        ? r.closed
          ? button("Reopen", "reopen")
          : r.listed
            ? button(r.ready ? "Record contact" : "Update callback", r.ready ? "attempt" : "assign")
            : button("Flag callback", "flag")
        : "",
      write() && r.last && !r.changed ? button("Add note", "addendum") : "",
      b("View visit", `callbacks-view:${id}`),
    );
  }
  const canSelect = (r) => write() && r.listed && !r.closed && r.p.status === "active";
  function board(items, print) {
    if (!items.length)
      return notice(
        "No matching visits. Use Unflagged visits to request a callback or change the filters.",
      );
    const columns = ["Patient", "Appointment", "Callback", "Owner"];
    if (!print) columns.push("Actions");
    return table(
      columns,
      items.map((r) => {
        const { a, p } = r;
        const label = `${p.name} · #${a.id}`;
        const selectRow = !print && canSelect(r);
        const first =
          (selectRow
            ? check(
                "choose",
                label,
                `data-callback="${a.id}" ${selected.has(a.id) ? "checked" : ""}`,
              )
            : `<b>${esc(label)}</b>`) + `<br>${esc(a.provider)}`;
        const cells = [
          first,
          `${esc(fmt(a.start))}<br>${esc(a.visit_type?.name || a.reason)} · ${esc(a.status)}`,
          `<b>${esc(r.status)}</b>${!r.closed && r.priority === "priority" ? " · Priority" : ""}${r.listed && !r.closed ? `<br>${esc(r.due)}` : ""}${print || !r.listed ? "" : history(r)}`,
          esc(r.owner?.name || "Unassigned"),
        ];
        if (!print) cells.push(actionSet(r));
        return row(cells);
      }),
    );
  }
  function draw() {
    const all = list(),
      items = visible(all),
      open = all.filter((r) => r.listed && !r.closed);
    const allowed = new Map(
      items.filter(canSelect).map((r) => [r.a.id, JSON.stringify(reference(r))]),
    );
    for (const [id, ref] of selected)
      if (allowed.get(id) !== JSON.stringify(ref)) selected.delete(id);
    return (
      toolbar(
        title,
        "Visit follow-up for the clinical team. All contacts are recorded manually.",
        actions(
          b("Flag a visit", "callbacks-unflagged"),
          b("Callback rules", "callbacks-setup"),
          b("Print worklist", "callbacks-print"),
        ),
      ) +
      summary([
        [
          "Due now",
          open.filter((r) => r.ready && r.due <= localDate()).length,
          "Including overdue",
        ],
        ["Upcoming", open.filter((r) => !r.ready).length, "Visit still pending"],
        ["Priority", open.filter((r) => r.priority === "priority").length, "Open callbacks"],
        ["Visit changed", open.filter((r) => r.changed).length, "Needs review"],
      ]) +
      filterBar(all) +
      panel(
        `${items.length} visit${items.length === 1 ? "" : "s"}`,
        `<div class="callback-board">${board(items, false)}</div>`,
        write() && items.some(canSelect)
          ? actions(
              `<span id="callback-selection" aria-live="polite">${selected.size} selected</span>`,
              b("Select shown", "callbacks-select"),
              b("Clear", "callbacks-clear"),
              b("Mark complete", "callbacks-group:complete"),
              b("Remove from list", "callbacks-group:dismiss"),
            )
          : "",
      )
    );
  }
  window.enamelWorkday?.source(
    "callbacks",
    title,
    "Clinical",
    () =>
      list()
        .filter((r) => r.listed && !r.closed)
        .map((r) => ({
          id: r.a.id,
          pid: r.p.id,
          label: "Visit callback",
          detail: r.status,
          due: r.due,
          time: !r.ready && r.due === r.a.end.slice(0, 10) ? r.a.end.slice(11, 16) : "",
          owner: r.owner,
          priority: r.priority,
          action: `wd-callback:${r.a.id}`,
        })),
    read,
  );
  action("wd-callback", (id) => {
    const a = get("appointments", id);
    reset();
    filters.view = "open";
    filters.q = patient(a.patient_id).name;
    filters.from = filters.through = a.start.slice(0, 10);
    go("Inbox", title, a.patient_id);
  });
  section("Inbox", "Team tasks", title, draw, read);
  action("callbacks-setup", () => go("Manage", setup));
  action("callbacks-home", () => {
    reset();
    go("Inbox", title);
  });
  action("callbacks-unflagged", () => {
    reset();
    filters.view = "flag";
    go("Inbox", title);
  });
  action("callbacks-filter", () => {
    const data = Object.fromEntries(
      [...$("#callback-filter").querySelectorAll("input,select")].map((el) => [el.name, el.value]),
    );
    if (data.from && data.through && data.from > data.through)
      throw Error("Visit start date must precede the end date.");
    selected.clear();
    filters = data;
    render();
  });
  action("callbacks-print", () =>
    paper(
      title,
      `<article><h2>${title} · ${esc(localDate())}</h2><p>Staff list · ${esc(statuses[filters.view])}</p>${board(visible(list()), true)}</article>`,
    ),
  );
  action("callbacks-view", (id) => {
    const a = get("appointments", id);
    if (a) window.enamelCalendar.openVisit(a.id, a.patient_id);
  });
  action("callbacks-select", () => {
    const active = visible(list()).filter(canSelect);
    if (active.length > 50)
      throw Error("Narrow the list to 50 callbacks or select individual rows.");
    selected.clear();
    for (const r of active) selected.set(r.a.id, reference(r));
    render();
  });
  action("callbacks-clear", () => {
    selected.clear();
    render();
  });
  document.addEventListener("change", (event) => {
    const el = event.target.closest("[data-callback]");
    if (!el) return;
    const r = list().find((r) => r.a.id === Number(el.dataset.callback));
    if (!r || !canSelect(r)) return;
    if (!el.checked) selected.delete(r.a.id);
    else if (selected.size >= 50) {
      el.checked = false;
      notify("Select up to 50 callbacks.");
    } else selected.set(r.a.id, reference(r));
    $("#callback-selection").textContent = `${selected.size} selected`;
  });
  action("callbacks-group", (op) => {
    const items = [...selected.values()];
    if (!items.length) throw Error("Select callbacks to update.");
    const complete = op === "complete";
    const key = requestId();
    dialog(
      complete ? "Complete selected callbacks" : "Remove selected callbacks",
      note(
        `${items.length} visits · One explanation will appear on each chart. Omit names and patient-specific details. No contact is sent.`,
      ) +
        `<ul class="wide">${items.map((r) => `<li>${esc(r.identity.name)} · ${esc(fmt(r.visit.start))} · #${r.appointment_id}</li>`).join("")}</ul>` +
        field("notes", "Shared explanation", "textarea", "", "required maxlength=2000") +
        confirm(
          complete
            ? "I reviewed each visit and confirm the callbacks are complete."
            : "I reviewed each visit and no further callback is requested.",
        ),
      async (d) => {
        await api("callbacks/log", {
          items,
          action: op,
          notes: d.notes,
          confirm: !!d.confirm,
          request_id: key,
        });
        selected.clear();
      },
      "Confirm changes",
      true,
    );
  });
  const operations = {
    flag: "Flag callback",
    assign: "Update callback",
    attempt: "Contact attempted",
    reached: "Contact made",
    complete: "Mark complete",
    dismiss: "Remove from list",
    reopen: "Reopen callback",
    addendum: "Add note",
  };
  function edit(r, op) {
    if (!write() || r.p.status !== "active") return;
    const { a, p } = r;
    if (patientId !== p.id) go(tab, tab === "Schedule" ? "Chair view" : title, p.id);
    const allowed = ["attempt", "assign"].includes(op)
      ? r.ready
        ? ["attempt", "reached", "assign", "complete", "dismiss"]
        : ["assign", "dismiss"]
      : [op];
    const items = [reference(r)],
      key = requestId();
    const recipients = contacts(p.id);
    const target = [r.due, localDate(), a.start.slice(0, 10)].sort().at(-1);
    dialog(
      `Visit callback · ${p.name}`,
      note(
        `Visit #${a.id} · ${fmt(a.start)} · ${a.provider} · ${a.status}. This records a follow-up only. No call or message is sent.`,
      ) +
        (r.rule ? note(`Type rule · ${r.rule.instruction}`) : "") +
        (r.changed
          ? note(
              "Appointment details changed. Check the current visit and earlier notes before continuing.",
            )
          : "") +
        (r.log.length ? `<div class="wide">${history(r)}</div>` : "") +
        select(
          "op",
          "Callback action",
          allowed.map((k) => [k, operations[k]]),
          op,
          "required",
        ) +
        `<div class="wide callback-fields" id="callback-contact">${field("at", "Contact time", "datetime-local", now(), `required max="${now()}"`)}${select(
          "channel",
          "Channel",
          [
            ["", "Choose channel"],
            ["phone", "Phone"],
            ["video", "Video"],
            ["in_person", "In person"],
            ["other", "Other"],
          ],
          "",
          "required",
        )}
 ${contactSelect(recipients)}<div class="wide">${check("verified", "I verified the person, contact authority and communication preferences.", "required")}</div></div>` +
        `<div class="wide" id="callback-resolve">${check("resolved", "No further callback needed")}</div>` +
        field(
          "notes",
          op === "addendum" ? "Additional note or correction" : "Reason or outcome",
          "textarea",
          "",
          "required maxlength=2000",
        ) +
        `<div class="wide callback-fields" id="callback-next">${field("due_date", "Next action date", "date", target, `required min="${a.start.slice(0, 10)}"`)}${clinicalTeam(r.owner?.id)}${priority(r.priority)}</div>` +
        confirm("Sign this entry on the selected patient’s chart."),
      async (d) => {
        const action = d.op,
          q = { items, action, notes: d.notes, confirm: !!d.confirm, request_id: key };
        if (["attempt", "reached"].includes(action))
          Object.assign(q, {
            at: d.at,
            channel: d.channel,
            contact: chosenContact(recipients, d.contact),
            verified: !!d.verified,
          });
        if (action === "reached") q.resolved = !!d.resolved;
        if (["flag", "assign", "reopen", "attempt"].includes(action) || q.resolved === false)
          Object.assign(q, {
            owner_id: Number(d.owner_id) || null,
            due_date: d.due_date,
            priority: d.priority,
          });
        await api("callbacks/log", q);
        selected.clear();
      },
      "Sign callback",
      true,
    );
    const f = $("#form").elements;
    const update = () => {
      const key = f.op.value;
      for (const [id, show] of [
        ["contact", ["attempt", "reached"].includes(key)],
        ["resolve", key === "reached"],
        [
          "next",
          ["flag", "assign", "attempt", "reopen"].includes(key) ||
            (key === "reached" && !f.resolved.checked),
        ],
      ]) {
        const area = $("#callback-" + id);
        area.hidden = !show;
        for (const el of area.querySelectorAll("input,select")) el.disabled = !show;
      }
    };
    f.op.addEventListener("change", update);
    f.resolved.addEventListener("change", update);
    update();
  }
  action("callbacks-edit", (id, op) => {
    const r = list().find((r) => r.a.id === Number(id));
    if (r) edit(r, op);
  });
  function button(a) {
    if (!write() || !a || !patient(a.patient_id)) return "";
    const r = describe(
      a,
      rows("visit_callbacks").filter(
        (e) => e.appointment_id === a.id && e.patient_id === a.patient_id,
      ),
      rules(),
      now(),
    );
    return r.closed
      ? b("Reopen callback", `callbacks-edit:${a.id}:reopen`)
      : r.listed
        ? b("Visit callback", `callbacks-edit:${a.id}:${r.ready ? "attempt" : "assign"}`)
        : b("Flag callback", `callbacks-edit:${a.id}:flag`);
  }
  window.enamelCallbacks = { button };
})();

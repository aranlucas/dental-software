"use strict";
(() => {
  const {
    section,
    role,
    go,
    records: rows,
    byId: get,
    select,
    actions,
    button: b,
    notice,
    action,
    summary,
    dialog,
    note,
    confirm,
    facts,
    paper,
    requestId,
  } = workspace;
  const surgery = window.enamelSurgery;
  const { read, write, appointmentName } = surgery;
  const { owners, team } = window.enamelClinicalLinks;
  const title = "Pathology",
    queue = "Pathology tracker";
  const stages = {
    registered: "Ready to send",
    sent: "Awaiting receipt",
    received: "Awaiting report",
    cancelled: "Cancelled",
  };
  const extensions = {};
  const local = () => localDate() + "T" + new Date().toTimeString().slice(0, 5);
  const find = (id) => get("pathology_cases", id);
  const event = (id) => get("pathology_events", id);
  const identity = () => ({ name: current().name, dob: current().dob ?? null });
  const open = (c) => !["closed", "cancelled"].includes(c.stage);
  const status = (c) => (c.issue_id ? "Issue open" : stages[c.stage]);
  const late = (c) => open(c) && c.due_date < localDate();
  const due = (c) => open(c) && c.due_date <= localDate();
  const labOptions = () => rows("laboratories").filter((l) => l.active);
  const appointments = () =>
    related("appointments")
      .filter(
        (a) =>
          !["cancelled", "broken"].includes(a.status) &&
          (a.arrived_at || a.seated_at || a.status === "completed") &&
          a.start.slice(0, 10) <= localDate(),
      )
      .sort((a, b) => b.start.localeCompare(a.start));
  const sort = (a, b) =>
    Number(open(b)) - Number(open(a)) ||
    Number(late(b)) - Number(late(a)) ||
    Number(!!b.issue_id) - Number(!!a.issue_id) ||
    Number(b.priority === "priority") - Number(a.priority === "priority") ||
    (a.due_date || "").localeCompare(b.due_date || "") ||
    b.id - a.id;
  const look = (c) =>
    [
      c.reference,
      c.lab_name,
      c.accession,
      c.provider,
      patient(c.patient_id)?.name,
      c.owner.name,
      event(c.dispatch_id)?.tracking,
      ...event(c.order_id).items.flatMap((r) => [r.label, r.site, r.tooth]),
    ]
      .join(" ")
      .toLowerCase();
  const reviewText = (c) =>
    open(c) ? `${late(c) ? "Overdue · " : due(c) ? "Due · " : ""}${c.due_date}` : "";
  const compact = (first, second) =>
    `<strong>${esc(first)}</strong>${second ? `<small class="pathology-sub">${esc(second)}</small>` : ""}`;
  const badge = (c) =>
    `<span class="pathology-status ${c.issue_id || late(c) ? "attention" : ""}">${esc(status(c))}</span>`;
  const menu = (c) => b("Open request", "path-open:" + c.id);
  const list = () => rows("pathology_cases").slice().sort(sort);
  const reset = () => ({ q: "", stage: "open", owner: "", lab: "", due: "" });
  let filters = reset();
  window.addEventListener("enamel-logout", () => {
    filters = reset();
  });
  const match = (c) =>
    (!filters.stage ||
      (filters.stage === "open"
        ? open(c)
        : filters.stage === "issue"
          ? c.issue_id
          : c.stage === filters.stage)) &&
    (!filters.owner || String(c.owner.id) === filters.owner) &&
    (!filters.lab || String(c.lab_id) === filters.lab) &&
    (!filters.due ||
      (filters.due === "overdue"
        ? late(c)
        : filters.due === "priority"
          ? open(c) && c.priority === "priority"
          : due(c))) &&
    (!filters.q || look(c).includes(filters.q.toLowerCase().trim()));
  const choices = (data) => [["", "All"], ...new Map(data)];
  function controls() {
    const all = list();
    return `<div class="rcm-filters pathology-filter" id="pathology-filter">
    ${field("q", "Find requests", "search", filters.q, 'placeholder="Chart, site, lab or reference"')}
    ${select("stage", "Tracking", [["open", "All open"], ["issue", "Issues"], ...Object.entries(stages), ["", "All history"]], filters.stage)}
    ${select("owner", "Owner", choices([...owners(), ...all.map((c) => [c.owner.id, c.owner.name])]), filters.owner)}
    ${select("lab", "Laboratory", choices(all.map((c) => [c.lab_id, c.lab_name])), filters.lab)}
    ${select(
      "due",
      "Attention",
      [
        ["", "All"],
        ["overdue", "Overdue"],
        ["due", "Through today"],
        ["priority", "Priority"],
      ],
      filters.due,
    )}
    ${b("Reset", "path-reset")}</div>`;
  }
  function worklist(data, print = false) {
    const labels = [
      "Patient",
      "Reference / accession",
      "Laboratory",
      "Tracking",
      "Owner",
      "Next date",
    ];
    if (!print) labels.push("");
    const body = data.map((c) => {
      const p = patient(c.patient_id);
      const parts = [
        compact(p.name, `Chart #${c.patient_id}${p.status !== "active" ? " · Inactive" : ""}`),
        compact(c.reference, c.accession),
        esc(c.lab_name),
        print ? esc(status(c)) : badge(c),
        compact(c.owner.name, team().some((t) => t.id === c.owner.id) ? "" : "Check owner"),
        compact(reviewText(c), open(c) && c.priority === "priority" ? "Priority" : ""),
      ];
      if (!print) parts.push(menu(c));
      return row(parts);
    });
    return data.length
      ? table(labels, body)
      : '<div class="empty">No requests match these filters.</div>';
  }
  function results() {
    const data = list().filter(match);
    const pending = data.filter(open);
    return (
      summary([
        ["Requests", data.length, "In this view"],
        ["Open", pending.length, "All stages"],
        ["Overdue", pending.filter(late).length, "Before today"],
        ["Issues", pending.filter((c) => c.issue_id).length, "Needs resolution"],
      ]) +
      panel(
        "Requests by next date",
        worklist(data),
        data.length ? b("Print worklist", "path-list-paper") : "",
      )
    );
  }
  function tracker() {
    return (
      toolbar(
        queue,
        "Review handoffs and outstanding reports across the practice.",
        b("Selected chart", "path-chart"),
      ) +
      controls() +
      `<div id="pathology-work">${results()}</div>`
    );
  }
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#pathology-filter")) return;
    filters[e.target.name] = e.target.value;
    $("#pathology-work").innerHTML = results();
  });
  action("path-reset", () => {
    filters = reset();
    go("Inbox", queue);
  });
  action("path-list", () => go("Inbox", queue));
  action("path-list-paper", () =>
    paper(
      "Pathology worklist",
      `<article><h1>Pathology worklist</h1><p>Staff use · ${esc(localDate())} · ${list().filter(match).length} requests</p>${worklist(list().filter(match), true)}</article>`,
    ),
  );
  action("path-chart", () => go("Chart", title));
  section("Inbox", "Team tasks", queue, tracker, read);
  const showCase = (c) => {
    go("Chart", title, c.patient_id);
    document.getElementById("pathology-" + c.id)?.scrollIntoView({ block: "start" });
  };
  action("path-open", (id) => showCase(find(id)));
  const specimens = (items) =>
    table(
      ["Label", "Site", "Tooth", "Description"],
      items.map((r) =>
        row([
          `<b>${esc(r.label)}</b>`,
          esc(r.site),
          esc(r.tooth || "—"),
          esc(r.description || "—"),
        ]),
      ),
    );
  function history(c) {
    const entries = related("pathology_events").filter((e) => e.case_id === c.id);
    const changed = new Map(entries.map((e) => [e.supersedes_id, e.id]));
    return `<details class="pathology-events"><summary>Signed history · ${entries.length}</summary>${entries
      .reverse()
      .map(
        (e) => `<div>
      <h4>#${e.id} · ${esc(e.title)}${changed.has(e.id) ? ` · Superseded by #${changed.get(e.id)}` : ""}</h4>
      <small>${esc(e.recorded_by?.name)} · ${esc(e.created_at)}${e.supersedes_id ? ` · Revises #${e.supersedes_id}` : ""}</small>
      <p>${esc(e.description)}</p>${e.reason && e.reason !== e.notes ? `<p>${esc(e.reason)}</p>` : ""}
      ${facts({ Owner: e.owner?.name, Priority: e.priority, "Next date": e.due_date })}</div>`,
      )
      .join("")}</details>`;
  }
  const button = (c, label, op, primary = false) =>
    b(label, `path-action:${c.id}:${op}`, primary ? "" : "secondary");
  function next(c) {
    if (!write()) return "";
    if (!open(c)) return extensions.closed?.(c) || "";
    if (c.issue_id)
      return actions(button(c, "Resolve issue", "resolve", true), button(c, "Reassign", "assign"));
    const registered = c.stage === "registered";
    return actions(
      registered
        ? button(c, "Record dispatch", "send", true)
        : c.stage === "sent"
          ? button(c, "Confirm receipt", "receive", true)
          : extensions.next?.(c) || "",
      button(c, "Owner & due date", "assign"),
      button(c, "Flag issue", "issue"),
      registered
        ? b("Correct request", "path-revise:" + c.id)
        : ["sent", "received"].includes(c.stage)
          ? button(c, c.stage === "sent" ? "Retract dispatch" : "Retract receipt", "undo")
          : "",
      ["registered", "sent", "received"].includes(c.stage)
        ? button(c, "Cancel request", "cancel")
        : "",
    );
  }
  function detail(c) {
    const order = event(c.order_id);
    const issue = event(c.issue_id);
    const dispatch = event(c.dispatch_id);
    const receipt = event(c.receipt_id);
    return `<div id="pathology-${c.id}" class="pathology-card">${panel(
      `${esc(c.reference)} · ${esc(c.lab_name)}`,
      `<div class="body">
        <div class="pathology-line">${badge(c)} ${open(c) ? `<strong>${esc(reviewText(c))}</strong>${c.priority === "priority" ? "<b>Priority</b>" : ""}` : ""} <span>${esc(c.owner.name)}${team().some((t) => t.id === c.owner.id) ? "" : " · Check owner"}</span></div>
        ${issue ? notice("Outstanding issue · " + issue.notes) : ""}
        ${facts({ Collected: c.collected.replace("T", " "), Provider: c.provider, Visit: `#${c.appointment_id} · ${order.visit.operatory}`, Surgery: c.surgery ? `#${c.surgery.id} · ${c.surgery.procedure}` : null, Dispatch: dispatch ? `${dispatch.carrier} · ${dispatch.tracking}` : null, Accession: c.accession, "Receipt confirmed by": receipt?.confirmed_by })}
        <p>${esc(order.request)}</p>${order.context ? `<p>${esc(order.context)}</p>` : ""}
      </div>${specimens(order.items)}
      <div class="body">${extensions.detail?.(c, order) || ""}${next(c)}${history(c)}</div>`,
      actions(
        c.surgery ? b("Surgical case", "path-surgery:" + c.surgery.id) : "",
        c.stage === "registered" && !c.issue_id ? b("Requisition", "path-paper:" + c.id) : "",
      ),
    )}</div>`;
  }
  function chart() {
    const visits = appointments(),
      labs = labOptions();
    const all = related("pathology_cases").slice().sort(sort);
    return (
      toolbar(
        title,
        "Specimens and outside reports for the selected patient.",
        b("Practice tracker", "path-list") +
          (write() && labs.length && visits.length ? b("New request", "path-new", "") : ""),
      ) +
      (write() && !labs.length
        ? panel(
            "Add a destination",
            `<div class="body">Choose an active laboratory from the practice directory.</div>`,
            role("admin") ? b("Add laboratory", "lw-add-lab") : "",
          )
        : "") +
      (write() && !visits.length
        ? notice("Record attendance on a visit before registering a specimen.")
        : "") +
      (all.length
        ? all.map(detail).join("")
        : '<div class="empty">No pathology requests for this patient.</div>')
    );
  }
  section("Chart", "Chart & history", title, chart, read);
  action("path-surgery", (id) => surgery.navigate(Number(id)));
  const prior = surgery.helpers.summary;
  surgery.helpers.summary = (c, e, flags) => {
    let html = prior(c, e, flags);
    if (!c.timing?.timeout) return html;
    const linked = related("pathology_cases").filter((r) => r.surgery?.id === c.id);
    if (linked.length || write())
      html += `<section class="surgery-entries"><h3>Pathology</h3>${linked.map((r) => `<div class="pathology-line">${badge(r)}<b>${esc(r.reference)}</b>${esc(r.lab_name)} ${menu(r)}</div>`).join("")}${write() ? b("Register specimen", "path-new:" + c.id) : ""}</section>`;
    return html;
  };
  function specimen(r, idx) {
    return `<fieldset class="pathology-specimen"><legend>Specimen ${idx + 1}</legend>
      ${field("label", "Label", "text", r.label || "", "required maxlength=60")}
      ${field("site", "Site", "text", r.site || "", "required maxlength=180")}
      ${field("tooth", "Tooth (optional)", "text", r.tooth || "", "maxlength=3")}
      ${field("description", "Description", "text", r.description || "", "maxlength=500")}
      ${b("Remove", "path-remove:" + idx)}</fieldset>`;
  }
  const readItems = () =>
    [...document.querySelectorAll("#pathology-items fieldset")].map((el) =>
      Object.fromEntries(
        [...el.querySelectorAll("input")].map((input) => [input.name, input.value]),
      ),
    );
  function setItems(items) {
    $("#pathology-items").innerHTML = items.map(specimen).join("");
    document.querySelectorAll("[data-work^='path-remove:']").forEach((node) => {
      node.disabled = items.length === 1;
    });
    $("#pathology-add").hidden = items.length >= 20;
  }
  action("path-add", () => {
    const items = readItems();
    if (items.length >= 20) return;
    items.push({});
    setItems(items);
    $("#pathology-items fieldset:last-child input").focus();
  });
  action("path-remove", (idx) => {
    const items = readItems();
    if (items.length > 1) items.splice(Number(idx), 1);
    setItems(items);
  });
  const ownerFields = (c) => {
    const staff = owners();
    if (c?.owner && !staff.some(([id]) => id === c.owner.id))
      staff.unshift(["", "Select an active owner"]);
    return (
      select(
        "owner_id",
        "Clinical owner",
        staff,
        c?.owner?.id || window.enamelStaff.id,
        "required",
      ) +
      select(
        "priority",
        "Review priority",
        [
          ["routine", "Routine"],
          ["priority", "Priority"],
        ],
        c?.priority,
      )
    );
  };
  const signature = (c, p = identity()) => ({
    patient_id: patientId,
    identity: p,
    case_id: c?.id ?? null,
    revision: c?.revision || 0,
    request_id: requestId(),
    confirm: true,
  });
  const dueInput = (label, value = "") => field("due_date", label, "date", value, "required");
  const assignment = (d) => ({ owner_id: Number(d.owner_id), priority: d.priority });
  function register(c, selected) {
    if (!write()) return;
    const labs = labOptions();
    const visits = appointments().filter((a) => !c || a.id === c.appointment_id);
    if (!visits.length) throw Error("Select an attended appointment on or before today.");
    if (!labs.length) {
      go("Chart", title);
      throw Error("An active laboratory is needed before a request can be signed.");
    }
    const previous = event(c?.order_id);
    const initial = visits.find((a) => a.id === selected?.appointment_id) || visits[0];
    const key = signature(c);
    const cases = related("surgery_cases").filter((r) => r.timing?.timeout);
    const selectedLab = labs.some((l) => l.id === c?.lab_id && l.name === c?.lab_name)
      ? c.lab_id
      : "";
    const visitName = (v) =>
      v.status === "completed" ? appointmentName(v) : appointmentName(v) + " · Attended";
    dialog(
      c ? "Correct pathology request" : "Register pathology request",
      note(
        `${key.identity.name} · ${key.identity.dob || "No DOB"} · Chart #${patientId}. This creates a local tracking record only.`,
      ) +
        select(
          "appointment_id",
          "Attended visit",
          visits.map((v) => [v.id, visitName(v)]),
          initial.id,
          "required",
        ) +
        select("surgery_id", "Surgical case", [["", "Visit only"]]) +
        field(
          "collected",
          "Collection time",
          "datetime-local",
          previous?.collected || "",
          `required max="${local()}"`,
        ) +
        field(
          "provider",
          "Requesting provider",
          "text",
          c?.provider || selected?.surgeon || initial.provider,
          "required maxlength=150",
        ) +
        field(
          "reference",
          "Request reference",
          "text",
          c?.reference || "",
          'required maxlength=60 placeholder="Unique practice reference"',
        ) +
        select(
          "lab_id",
          "Laboratory",
          [["", "Choose the destination"], ...labs.map((l) => [l.id, l.name])],
          selectedLab,
          "required",
        ) +
        `<div class="wide" id="pathology-items"></div><div class="wide" id="pathology-add">${b("Add specimen", "path-add")}</div>` +
        field(
          "request",
          "Request to laboratory",
          "textarea",
          previous?.request || "",
          "required maxlength=1500",
        ) +
        field(
          "context",
          "Clinical context for laboratory",
          "textarea",
          previous?.context || "",
          "maxlength=2500",
        ) +
        ownerFields(c) +
        dueInput("Report due", c?.due_date || "") +
        (c
          ? field("reason", "Reason for correction", "textarea", "", "required maxlength=1000")
          : "") +
        confirm(
          "The patient, specimen labels, sites, destination and requested review are correct.",
        ),
      async (d) => {
        const a = visits.find((a) => a.id === Number(d.appointment_id));
        const op = cases.find((s) => s.id === Number(d.surgery_id) && s.appointment_id === a.id);
        const lab = labs.find((l) => l.id === Number(d.lab_id));
        if (!lab || !a || (d.surgery_id && !op)) throw Error("Review the visit and destination.");
        await api("pathology/order", {
          ...key,
          appointment_id: a.id,
          visit: {
            id: a.id,
            start: a.start,
            provider: a.provider,
            status: a.status,
            operatory: a.operatory,
          },
          surgery_id: op?.id ?? null,
          surgery_revision: op?.revision ?? null,
          lab_id: lab.id,
          lab_name: lab.name,
          items: readItems(),
          reference: d.reference,
          collected: d.collected,
          provider: d.provider,
          request: d.request,
          context: d.context,
          ...assignment(d),
          due_date: d.due_date,
          reason: d.reason || "",
        });
        go("Chart", title);
      },
      c ? "Sign correction" : "Sign request",
      true,
    );
    setItems(previous?.items || [{}]);
    const f = $("#form").elements;
    const adjust = (preselect) => {
      const visit = visits.find((a) => a.id === Number(f.appointment_id.value));
      const linked = cases.filter((s) => s.appointment_id === visit.id);
      f.surgery_id.innerHTML =
        '<option value="">Visit only</option>' +
        linked
          .map(
            (s) =>
              `<option value="${s.id}">#${s.id} · ${esc(s.procedure)} · ${esc(surgery.stages[s.stage])}</option>`,
          )
          .join("");
      if (preselect) f.surgery_id.value = String(preselect);
    };
    function windowTimes() {
      const visit = visits.find((a) => a.id === Number(f.appointment_id.value));
      const op = cases.find((s) => s.id === Number(f.surgery_id.value));
      const date = visit.start.slice(0, 10);
      const begin = op?.timing.timeout || date + "T00:00";
      const end =
        op?.timing.departure?.at ||
        (op ? dayOffset(begin.slice(0, 10), 1) + begin.slice(10) : date + "T23:59");
      f.collected.min = begin;
      f.collected.max = [end, local()].sort()[0];
      f.collected.closest("label").title =
        `${begin.replace("T", " ")} – ${f.collected.max.replace("T", " ")}`;
      f.due_date.min = begin.slice(0, 10);
    }
    adjust(c?.surgery?.id || selected?.id);
    windowTimes();
    f.appointment_id.addEventListener("change", () => {
      adjust();
      f.provider.value = visits.find((a) => a.id === Number(f.appointment_id.value)).provider;
      f.collected.value = "";
      windowTimes();
    });
    f.surgery_id.addEventListener("change", windowTimes);
    f.collected.addEventListener("input", () => {
      f.due_date.min = f.collected.value.slice(0, 10);
    });
  }
  action("path-new", (id) => register(null, id ? surgery.find(id) : null));
  action("path-revise", (id) => register(find(id)));
  const operations = {
    send: "Record dispatch",
    receive: "Confirm lab receipt",
    resolve: "Resolve tracking issue",
    issue: "Flag tracking issue",
    undo: "Retract handoff",
    cancel: "Cancel request",
    assign: "Update responsibility",
  };
  const updateKey = (c) => ({ ...signature(c), order_id: c.order_id });
  const update = (key, action, d, data) =>
    api("pathology/update", { ...key, action, at: d.at, notes: d.notes, data });
  const dateInput = (c, label = "Activity time", from = c.stage_at) =>
    field("at", label, "datetime-local", local(), `required min="${from}" max="${local()}"`);
  const reminder = (c, key) =>
    note(
      `${key.identity.name} · ${key.identity.dob || "No DOB"} · ${c.reference} · ${c.lab_name}${c.accession ? " · " + c.accession : ""}`,
    );
  action("path-action", (id, op) => {
    const c = find(id);
    if (!write() || c?.patient_id !== patientId) return;
    const key = updateKey(c);
    const reason = ["cancel", "undo"].includes(op);
    const issue = event(c.issue_id);
    const warn =
      op === "undo"
        ? `Retract the last ${c.stage === "received" ? "lab receipt" : "dispatch"}. The original entry stays in the history.`
        : op === "cancel"
          ? "This closes local tracking. Confirm the outside status separately."
          : op === "resolve"
            ? issue.notes
            : "";
    const html =
      reminder(c, key) +
      (warn ? note(warn) : "") +
      dateInput(c, "Activity time", op === "resolve" ? issue.at : c.stage_at) +
      (op === "send"
        ? field("carrier", "Handoff method", "text", "", "required maxlength=180") +
          field("tracking", "Tracking or receipt reference", "text", "", "required maxlength=160")
        : op === "receive"
          ? field("accession", "Lab accession", "text", "", "required maxlength=60") +
            field("confirmed_by", "Receipt confirmed by", "text", "", "required maxlength=160")
          : op === "assign"
            ? ownerFields(c)
            : "") +
      (!reason
        ? dueInput(
            op === "issue" ? "Resolve by" : op === "assign" ? "Next date" : "Expected by",
            [localDate(), c.due_date || ""].sort().at(-1),
          )
        : "") +
      field(
        "notes",
        reason ? "Reason" : "Tracking note",
        "textarea",
        "",
        "required maxlength=2000",
      ) +
      confirm(
        reason
          ? "Retain the original history and sign this change."
          : "I reviewed this entry and the current request.",
      );
    dialog(
      operations[op],
      html,
      async (d) => {
        const data = reason ? {} : { due_date: d.due_date };
        if (op === "assign") Object.assign(data, assignment(d));
        if (op === "send") Object.assign(data, { carrier: d.carrier, tracking: d.tracking });
        if (op === "receive")
          Object.assign(data, { accession: d.accession, confirmed_by: d.confirmed_by });
        await update(key, op, d, data);
      },
      reason ? "Sign change" : "Sign update",
    );
  });
  action("path-paper", async (id) => {
    const c = find(id);
    if (!read() || !c || c.patient_id !== patientId) return;
    const epoch = window.enamelSessionEpoch;
    const check = async () => {
      const doc = await api("pathology/requisition/" + id, undefined, "GET");
      if (
        epoch !== window.enamelSessionEpoch ||
        doc.patient_id !== patientId ||
        doc.revision !== c.revision ||
        doc.order_id !== c.order_id
      )
        throw Error("The request changed. Refresh and review it before printing.");
      return doc;
    };
    const d = await check();
    paper(
      "Pathology requisition",
      `<article class="pathology-request"><h1>Pathology requisition · ${esc(d.reference)}</h1>
        <h2>${esc(d.lab_name)}</h2>
        <p><strong>${esc(d.identity.name)}</strong> · DOB ${esc(d.identity.dob || "Not recorded")} · Chart #${d.patient_id}</p>
        <p>${esc(d.provider)} · Collected ${esc(d.collected.replace("T", " "))}</p>
        ${specimens(d.items)}<h3>Request</h3><p>${esc(d.request)}</p>
        ${d.context ? `<h3>Clinical context</h3><p>${esc(d.context)}</p>` : ""}
        <p>Signed by ${esc(d.author)} · ${esc(d.signed_at)} · Request #${d.order_id}</p>
        <small>Fictional records · For demonstration only</small></article>`,
      "",
      check,
    );
  });
  window.enamelPathology = {
    find,
    event,
    extensions,
    stages,
    showCase,
    updateKey,
    update,
    dateInput,
    ownerFields,
    assignment,
    reminder,
    dueInput,
  };
})();

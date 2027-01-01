"use strict";
(() => {
  const {
    role,
    section,
    action,
    go,
    button: b,
    select,
    dialog,
    notice,
    note,
    summary,
    actions,
    confirm,
    requestId,
    facts,
    cents,
    records: rows,
    byId: get,
    paper,
    download,
  } = workspace;
  const { closed, ready, stage, alarms, effective, totals } = labTrackModel;
  const write = () => role("admin", "clinician"),
    view = () => write() || role("read_only");
  const labels = {
    dispatch: "Record dispatch",
    receive: "Record receipt",
    hold: "Place on hold",
    approve: "Approve for delivery",
    deliver: "Record delivery",
    return: "Return to lab",
    visit: "Link visit",
    cancel: "Cancel case",
    call: "Log lab contact",
    assign: "Assign follow-up",
    correct: "Correct last update",
  };
  const verbs = {
    dispatch: "Dispatched",
    receive: "Received",
    hold: "Held",
    approve: "Approved",
    deliver: "Delivered",
    return: "Returned",
    visit: "Visit updated",
    cancel: "Cancelled",
    call: "Lab contacted",
    assign: "Follow-up assigned",
    correct: "Correction",
  };
  const reasons = { remake: "Remake", adjustment: "Adjustment", try_in: "Try-in", other: "Other" };
  const entries = () => rows("lab_tracking"),
    item = (id) => get("lab_tracking", id);
  const all = () => rows("lab_cases").filter((c) => c.slip_id);
  const staff = () =>
    rows("team")
      .filter((p) => ["admin", "clinician"].includes(p.role))
      .map((p) => [p.id, p.name]);
  const visit = (c) => get("appointments", c.appointment_id),
    start = (c) => visit(c)?.start?.replace("T", " ");
  const when = (c) => [c.due_date, c.due_time].filter(Boolean).join(" ");
  const clock = () => new Date().toTimeString().slice(0, 5);
  const warn = (c) => alarms(c, visit(c), localDate(), clock());
  const pill = (c) =>
    `<span class="lt-pill ${ready(c) ? "lt-ready" : c.quality === "hold" && !closed(c) ? "lt-hold" : ""}">${esc(stage(c))}</span>`;
  const compact = (a, z) =>
    `<b class="lw-key">${esc(a)}</b><small class="lw-sub">${esc(z)}</small>`;
  const attention = (c) =>
    warn(c)
      .map((a) => `<span class="lt-flag">${esc(a)}</span>`)
      .join(" ");
  const defaults = () => ({
    search: "",
    lab: "",
    owner: "",
    scope: "open",
    from: "",
    through: "",
    dateField: "visit",
    by: "lab",
  });
  let filters = defaults();
  window.addEventListener("enamel-logout", () => {
    filters = defaults();
  });
  function subset() {
    const f = filters,
      q = f.search.trim().toLowerCase();
    return all()
      .filter((c) => {
        const owner = c.assignee?.id || "none",
          shipment = item(c.shipment_id),
          receipt = item(c.receipt_id);
        if ((f.lab && Number(f.lab) !== c.laboratory_id) || (f.owner && f.owner !== String(owner)))
          return false;
        if (
          q &&
          ![
            c.description,
            c.id,
            c.provider,
            c.assignee?.name,
            c.location,
            patient(c.patient_id)?.name,
            c.lab_snapshot?.name,
            receipt?.reference,
            shipment?.carrier,
            shipment?.tracking,
          ].some((x) => x && String(x).toLowerCase().includes(q))
        )
          return false;
        const date =
          f.dateField === "visit"
            ? visit(c)?.start?.slice(0, 10)
            : f.dateField === "sent"
              ? shipment?.day
              : f.dateField === "receipt"
                ? receipt?.day
                : c.due_date;
        if ((f.from && (!date || date < f.from)) || (f.through && (!date || date > f.through)))
          return false;
        switch (f.scope) {
          case "all":
            return true;
          case "open":
            return !closed(c);
          case "alerts":
            return !!warn(c).length;
          case "review":
            return c.status === "received" && !ready(c);
          case "ready":
            return ready(c);
          case "returns":
            return c.cycle > 1;
          case "hold":
            return !closed(c) && c.quality === "hold";
          default:
            return c.status === f.scope;
        }
      })
      .sort(
        (a, z) =>
          Number(!!warn(z).length) - Number(!!warn(a).length) ||
          a.due_date.localeCompare(z.due_date) ||
          a.id - z.id,
      );
  }
  function performance(list, print = false) {
    const data = totals(list, entries(), filters.by);
    return (
      table(
        [
          filters.by === "lab" ? "Laboratory" : "Provider",
          "Cases",
          "Estimates",
          "Shipping",
          "On time",
          "Returns",
          "Remakes",
          "Delivered",
        ],
        data.map((t) =>
          row([
            compact(t.name, `${t.cancelled} cancelled`),
            t.cases,
            money(t.ordered),
            money(t.shipping),
            t.receipts ? `${t.onTime} / ${t.receipts}` : "—",
            t.returns,
            t.remakes,
            t.delivered,
          ]),
        ),
      ) +
      (!print
        ? notice(
            "On time counts receipts on or before their promised day. Estimates exclude cancelled work. Shipping includes recorded shipments. Returns include try-ins, adjustments and remakes. Reversed updates are excluded.",
          )
        : "")
    );
  }
  function boardCases(list, print = false) {
    return table(
      [
        "Patient and laboratory",
        "Stage",
        "Due and visit",
        "Owner",
        "Location or shipment",
        ...(print ? [] : [""]),
      ],
      list.map((c) => {
        const shipping = item(c.shipment_id);
        return row([
          compact(patient(c.patient_id)?.name, `#${c.id} · ${c.lab_snapshot?.name}`),
          pill(c) + attention(c),
          compact(when(c), start(c) || "No linked visit"),
          compact(c.assignee?.name || "Unassigned", c.check_on ? "Check " + c.check_on : ""),
          compact(
            c.location || shipping?.carrier || "—",
            c.location ? item(c.receipt_id)?.reference || "" : shipping?.tracking || "",
          ),
          ...(print ? [] : [b("Open case", `lw-open:${c.id}`)]),
        ]);
      }),
    );
  }
  function results() {
    const list = subset();
    if (filters.from && filters.through && filters.from > filters.through)
      return notice("Choose an end date on or after the start date.");
    if (!list.length)
      return notice(
        "No detailed cases match. Clear filters or add an order from the lab worklist.",
      );
    return (
      summary([
        ["Cases", list.length, "Matching filters"],
        ["Attention", list.filter((c) => warn(c).length).length, "Timing or follow-up"],
        [
          "To review",
          list.filter((c) => c.status === "received" && !ready(c)).length,
          "Including holds",
        ],
        ["Ready", list.filter(ready).length, "Approved for delivery"],
      ]) +
      panel("Case tracking", boardCases(list)) +
      panel(
        "Delivery performance",
        performance(list),
        select(
          "by",
          "Group by",
          [
            ["lab", "Laboratory"],
            ["provider", "Ordering provider"],
          ],
          filters.by,
        ),
      )
    );
  }
  function board() {
    const f = filters;
    return (
      toolbar(
        "Lab tracking",
        "Track detailed orders from dispatch to delivery. Enter updates from the laboratory manually.",
        actions(
          b("All lab work", "lw-back"),
          b("Export CSV", "lt-csv"),
          b("Print report", "lt-print"),
        ),
      ) +
      `<div id="lt-board"><div class="panel"><div class="rcm-filters" id="lt-filters">
     ${field("search", "Patient, case or tracking", "search", f.search)}
     ${select(
       "scope",
       "Show",
       [
         ["open", "Open cases"],
         ["alerts", "Needs attention"],
         ["draft", "To dispatch"],
         ["sent", "At lab"],
         ["review", "Needs review"],
         ["hold", "On hold"],
         ["ready", "Ready to deliver"],
         ["returns", "Returned at least once"],
         ["delivered", "Delivered"],
         ["cancelled", "Cancelled"],
         ["all", "All stages"],
       ],
       f.scope,
     )}
     ${select("lab", "Laboratory", [["", "All laboratories"], ...rows("laboratories").map((l) => [l.id, l.name])], f.lab)}
     ${select("owner", "Follow-up owner", [["", "All owners"], ["none", "Unassigned"], ...staff()], f.owner)}
     ${select(
       "dateField",
       "Filter dates by",
       [
         ["visit", "Delivery visit"],
         ["due", "Promised return"],
         ["sent", "Last dispatch"],
         ["receipt", "Current receipt"],
       ],
       f.dateField,
     )}
     ${field("from", "From", "date", f.from)}${field("through", "Through", "date", f.through)}${b("Clear filters", "lt-clear")}
     </div></div><div id="lt-results">${results()}</div></div>`
    );
  }
  section("Supplies", "Inventory", "Lab tracking", board, view);
  action("lt-clear", () => {
    filters = defaults();
    render();
  });
  action("lt-board", () => go("Supplies", "Lab tracking"));
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#lt-board") || !Object.hasOwn(filters, e.target.name)) return;
    filters[e.target.name] = e.target.value;
    $("#lt-results").innerHTML = results();
  });
  action("lt-print", () => {
    const list = subset();
    if (!list.length) throw Error("Select cases before printing.");
    paper(
      "Laboratory tracking",
      `<article><h2>Lab tracking · ${esc(localDate())}</h2><p>Current selection · ${list.length} cases</p>${boardCases(list, true)}<h3>Performance for selected cases</h3>${performance(list, true)}</article>`,
    );
  });
  action("lt-csv", () =>
    download(
      `lab-tracking-${localDate()}`,
      [
        [
          "Case",
          "Lab",
          "Patient",
          "Provider",
          "Status",
          "Alerts",
          "Due",
          "Visit",
          "Owner",
          "Check on",
          "Shipment",
          "Tracking",
          "Location",
          "Reference",
          "Estimated cost (cents)",
          "Shipping (cents)",
          "Returns",
          "Remakes",
          "Delivered",
        ],
        ...subset().map((c) => {
          const s = item(c.shipment_id),
            t = totals([c], entries())[0];
          return [
            c.id,
            c.lab_snapshot?.name,
            patient(c.patient_id)?.name,
            c.provider,
            stage(c),
            warn(c).join(" · "),
            when(c),
            start(c),
            c.assignee?.name,
            c.check_on,
            s?.carrier,
            s?.tracking,
            c.location,
            item(c.receipt_id)?.reference,
            t.ordered,
            t.shipping,
            t.returns,
            t.remakes,
            c.delivery_day,
          ];
        }),
      ],
      "csv",
    ),
  );
  function choice(c, op, primary = false) {
    return b(labels[op], `lt-log:${c.id}:${op}`, primary ? "" : "secondary");
  }
  function toolbarButtons(c) {
    if (!write() || closed(c)) return "";
    const op =
      c.status === "draft"
        ? "dispatch"
        : c.status === "sent"
          ? "receive"
          : ready(c)
            ? "deliver"
            : "approve";
    return choice(c, op, true);
  }
  function history(c) {
    const log = entries()
        .filter((e) => e.case_id === c.id)
        .reverse(),
      live = new Set(effective(log).map((e) => e.id));
    if (!log.length) return "";
    return panel(
      "Tracking history",
      log
        .map(
          (e) => `<details class="lt-update">
    <summary>${esc(e.day)} · ${esc(verbs[e.operation])} · ${esc(e.recorded_by?.name)} ${!live.has(e.id) && e.operation !== "correct" ? badge("Reversed") : ""}</summary>
    ${facts({
      Entry: "#" + e.id,
      Order: "#" + e.slip_id,
      "Changed from": e.before.status,
      Status: e.after.status,
      "Promised return": when(e.after),
      Quality: e.after.quality,
      "Assigned to": e.after.assignee?.name,
      "Check on": e.after.check_on,
      "Return reason": reasons[e.return_kind],
      Location: e.after.location,
      Carrier: e.carrier,
      Tracking: e.tracking,
      Shipping: e.shipping_cents != null ? money(e.shipping_cents) : "",
      Contact: e.contact,
      "Receipt or reference": e.reference,
      "Visit at entry": e.visit_start?.replace("T", " "),
      "Reverses entry": e.target_id,
      Note: e.note,
      Recorded: date(e.created_at),
    })}</details>`,
        )
        .join(""),
    );
  }
  function panelFor(c) {
    const s = item(c.shipment_id),
      r = item(c.receipt_id),
      q = item(c.review_id),
      last = item(c.tracking_id);
    const review = c.status === "received";
    const controls = write()
      ? actions(
          ...(!closed(c)
            ? [
                ...(review
                  ? [...(c.quality !== "hold" ? [choice(c, "hold")] : []), choice(c, "return")]
                  : []),
                choice(c, "assign"),
                choice(c, "call"),
                choice(c, "visit"),
                choice(c, "cancel"),
              ]
            : []),
          last && last.operation !== "correct" && last.case_revision === c.revision
            ? choice(c, "correct")
            : "",
        )
      : "";
    const alerts = warn(c);
    return (
      panel(
        "Delivery tracking",
        `<div class="lt-box"><div class="lw-row">${pill(c)}${alerts.length ? attention(c) : ""}</div>
    ${facts({
      "Promised return": when(c),
      "Linked visit": start(c) || "No linked visit",
      "Follow-up": c.check_on,
      Owner: c.assignee?.name || "Unassigned",
      "Dispatch date": s?.day,
      Carrier: s?.carrier,
      Tracking: s?.tracking,
      Shipment: s?.shipping_cents != null ? money(s.shipping_cents) : "",
      Cycle: c.cycle,
      "Return type": reasons[c.return_kind],
      "Receipt date": r?.day,
      Reference: r?.reference,
      Location: c.location,
      "Last review": q ? `${verbs[q.operation]} · ${q.day} · ${q.recorded_by?.name}` : "",
      Delivered: c.delivery_day,
    })}
    ${controls}</div>`,
        b("Tracking list", "lt-board"),
      ) + history(c)
    );
  }
  function appointment(a) {
    const linked = all().filter((c) => c.appointment_id === a.id && !closed(c));
    if (!linked.length) return "";
    return linked
      .map((c) =>
        b("Lab · " + stage(c), `lw-open:${c.id}`, ready(c) ? "secondary" : "lt-attention"),
      )
      .join("");
  }
  function flag(a) {
    const linked = all().filter((c) => c.appointment_id === a.id && !closed(c));
    if (!linked.length) return "";
    return linked.every(ready) ? "Lab ready" : "Lab pending";
  }
  function fields(c, op) {
    const input = (name, label, value = "", required = false) =>
      field(name, label, "text", value, "maxlength=200 " + (required ? "required" : ""));
    const follow = field("check_on", "Next follow-up", "date", c.check_on || "");
    const due = op === "dispatch" || op === "return";
    const promise =
      field(
        "due_date",
        "Promised return",
        "date",
        op === "dispatch" ? c.due_date : "",
        due ? "required" : "",
      ) + field("due_time", "Return time", "time", due ? c.due_time : "");
    switch (op) {
      case "assign":
        return (
          select(
            "assignee_id",
            "Follow-up owner",
            [["", "Unassigned"], ...staff()],
            c.assignee?.id || "",
          ) + follow
        );
      case "call":
        return (
          input("contact", "Contact at laboratory", "", true) +
          follow +
          (c.status === "received"
            ? ""
            : note("Enter a new promised date only when the lab confirmed a change.") + promise)
        );
      case "visit":
        return select(
          "appointment_id",
          "Delivery appointment",
          [
            ["", "No linked visit"],
            ...related("appointments")
              .filter((a) => !["cancelled", "broken", "completed"].includes(a.status))
              .map((a) => [a.id, a.start.replace("T", " ") + " · " + a.reason]),
          ],
          c.appointment_id || "",
        );
      case "dispatch":
      case "return":
        return (
          (op === "return"
            ? select(
                "return_kind",
                "Return type",
                [["", "Choose a reason"], ...Object.entries(reasons)],
                "",
                "required",
              ) +
              note(
                "A return starts another shipment. A fresh receipt and quality review will be required.",
              )
            : "") +
          input(
            "carrier",
            "Courier or shipping method",
            get("lab_slips", c.slip_id)?.shipping,
            true,
          ) +
          input("tracking", "Tracking number") +
          field(
            "shipping",
            "Shipping cost ($)",
            "number",
            "0.00",
            "min=0 max=1000000 step=0.01 required",
          ) +
          promise
        );
      case "receive":
        return (
          input("reference", "Packing slip or receipt reference", "", true) +
          input("location", "Storage location", "", true) +
          note("Record the package here, then review its contents separately.")
        );
      case "hold":
      case "approve":
        return (
          note(
            `Reviewing ${item(c.receipt_id)?.reference || "the existing receipt"} for order #${c.slip_id}. Record the review outcome in the note.`,
          ) +
          input("location", "Storage location", c.location, true) +
          input("reference", "Review reference") +
          (op === "hold" ? follow : "")
        );
      case "deliver":
        return note(
          `Approved by ${item(c.review_id)?.recorded_by?.name}. ${c.appointment_id ? `Linked visit · ${start(c)}. Use the same date or update the visit link.` : "No linked visit."} This update does not complete or charge treatment.`,
        );
      case "cancel":
        return note("The order, receipts and tracking history will remain available.");
      case "correct": {
        const last = item(c.tracking_id);
        return note(
          `Reverse entry #${last.id} · ${verbs[last.operation]} · ${last.day} · ${last.note}. This restores the earlier tracking state and retains both entries.`,
        );
      }
    }
  }
  function details(c, op, d) {
    const follow = { check_on: d.check_on || "" };
    switch (op) {
      case "assign":
        return { ...follow, assignee_id: Number(d.assignee_id) || null };
      case "call":
        return {
          ...follow,
          contact: d.contact,
          due_date: d.due_date || "",
          due_time: d.due_time || "",
        };
      case "visit":
        return { appointment_id: Number(d.appointment_id) || null };
      case "dispatch":
      case "return":
        return {
          carrier: d.carrier,
          tracking: d.tracking,
          shipping_cents: cents(d.shipping),
          due_date: d.due_date,
          due_time: d.due_time,
          ...(op === "return" ? { return_kind: d.return_kind } : {}),
        };
      case "receive":
        return { location: d.location, reference: d.reference };
      case "approve":
      case "hold":
        return {
          ...follow,
          location: d.location,
          reference: d.reference,
          receipt_id: c.receipt_id || null,
        };
      case "deliver":
        return { review_id: c.review_id, appointment_id: c.appointment_id || null };
      case "correct":
        return { target_id: c.tracking_id };
    }
    return {};
  }
  action("lt-log", (id, op) => {
    const c = get("lab_cases", id),
      key = requestId();
    if (c?.patient_id !== patientId || !c.slip_id || !write())
      throw Error("Open a detailed order for this patient.");
    dialog(
      labels[op],
      note(`${current().name} · Case #${c.id} · ${c.lab_snapshot?.name} · ${stage(c)}`) +
        field("day", "Event date", "date", localDate(), `max="${localDate()}" required`) +
        fields(c, op) +
        field(
          "note",
          op === "correct" ? "Correction reason" : "Tracking note",
          "textarea",
          "",
          "required",
        ) +
        confirm("I verified the case, date and recorded details."),
      (d) =>
        api("labwork/track", {
          case_id: c.id,
          revision: c.revision,
          slip_id: c.slip_id,
          patient_id: c.patient_id,
          operation: op,
          day: d.day,
          note: d.note,
          confirm: !!d.confirm,
          request_id: key,
          ...details(c, op, d),
        }),
      labels[op],
      true,
    );
  });
  window.enamelLabTracking = Object.freeze({
    panel: panelFor,
    toolbarButtons,
    appointment,
    flag,
    ready,
    stage,
  });
})();

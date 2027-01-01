"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    actions,
    records,
    byId,
    notice,
    note,
    check,
    confirm,
    requestId,
    facts,
    summary,
  } = workspace;
  const title = "Inquiries",
    path = "prospects/",
    collection = "prospect_inquiries",
    registrations = "prospect_registrations";
  const actionsTaken = {
    assign: "Follow-up arranged",
    attempted: "Attempted contact",
    contacted: "Spoke with person",
    close: "Closed",
    reopen: "Reopened",
    edit: "Details corrected",
    opt_out: "Outbound contact stopped",
    release: "Requested time released",
    register: "Linked to chart",
  };
  const channels = {
    kiosk: "Welcome pass",
    phone: "Phone",
    email: "Email",
    walk_in: "Walk-in",
    referral: "Referral",
    website: "Website",
    social: "Social media",
    other: "Other",
  };
  const stages = {
    new: "New",
    attempted: "Attempted",
    contacted: "In touch",
    registered: "Registered",
    closed: "Closed",
  };
  const options = {
    phone: "Return phone call",
    email: "Reply by email",
    none: "No outbound contact",
  };
  const incoming = {
    incoming_call: "Incoming call",
    incoming_email: "Incoming email",
    in_person: "In person",
  };
  const outcomes = {
    declined: "Declined",
    unreachable: "Unable to reach",
    duplicate: "Duplicate inquiry",
    elsewhere: "Chose another practice",
    resolved: "Question answered",
    other: "Other",
  };
  const team = () => records("team").filter((s) => ["admin", "receptionist"].includes(s.role));
  const owners = (allowRules = false) => [
    ...(allowRules && state.inquiry_policy ? [["auto", "By office rules"]] : []),
    ["", "Unassigned"],
    ...team().map((s) => [s.id, s.name]),
  ];
  const defaultOwner = () => (state.inquiry_policy ? "auto" : window.enamelStaff.id);
  const assigneeBody = (d) =>
    d.assignee_id === "auto"
      ? { route: true, policy_id: state.inquiry_policy?.id }
      : { assignee_id: +d.assignee_id || null };
  const member = (id) => byId(collection, id);
  const today = () => localDate();
  const small = (msg) => `<small class="inq-extra">${esc(msg)}</small>`;
  const stateFilter = () => ({
    find: "",
    bucket: "open",
    owner: "",
    channel: "",
    origin: "",
    location: "",
  });
  let selected = 0,
    filter = stateFilter();
  window.addEventListener("enamel-logout", () => {
    selected = 0;
    filter = stateFilter();
  });
  const available = () => role("admin", "receptionist");
  const active = (r) => !["closed", "registered"].includes(r.status);
  const owner = (r) => r.assignee?.name || "Unassigned";
  const sourceOptions = () => {
    const m = window.enamelSources;
    return [
      ["", "No source recorded"],
      ...m
        .latest()
        .filter(m.usable)
        .map((r) => [r.id, m.label(r)]),
    ];
  };
  const offices = () => [
    ["", "Any office"],
    ...records("office_sites")
      .filter((s) => s.active)
      .map((s) => [s.id, s.name]),
  ];
  const assigned = (r) =>
    select("assignee_id", "Owner", owners(!r), r ? r.assignee?.id || "" : defaultOwner());
  const nextDay = (r) =>
    field(
      "next_on",
      "Next review",
      "date",
      r?.next_on > today() ? r.next_on : today(),
      `required min="${today()}"`,
    );
  const noteField = (label) => field("note", label, "text", "", "required maxlength=500");
  const person = (r) => r.details.contact;
  const allowed = (c) => c.permission && c.callback !== "none";
  function contactFields(r) {
    const d = r?.details,
      c = d?.contact;
    const expired = d?.source && !sourceOptions().some(([id]) => id === d.source.version_id);
    const officeClosed = d?.site && !offices().some(([id]) => id === d.site.id);
    return (
      field("name", "Full name", "text", c?.name || "", "required maxlength=200") +
      field("dob", "Date of birth", "date", c?.dob || "", `max="${today()}"`) +
      field("phone", "Phone", "tel", c?.phone || "", "maxlength=60") +
      field("email", "Email", "email", c?.email || "", "maxlength=254") +
      select("callback", "Follow-up permission", Object.entries(options), c?.callback || "none") +
      check(
        "permission",
        "This person requested a reply about this inquiry only.",
        c?.permission ? "checked" : "",
      ) +
      (expired || officeClosed
        ? note(
            "Review the office and referral source. An earlier selection has been revised or archived.",
          )
        : "") +
      select("site_id", "Preferred office", offices(), d?.site?.id || "") +
      select("source_version_id", "Referral source", sourceOptions(), d?.source?.version_id || "") +
      field(
        "interest",
        "What are they looking for?",
        "text",
        d?.interest || "",
        "required maxlength=200",
      ) +
      field("preference", "Preferred times", "text", d?.preference || "", "maxlength=250")
    );
  }
  const details = (d) => ({
    contact: {
      name: d.name,
      dob: d.dob,
      phone: d.phone,
      email: d.email,
      callback: d.callback,
      permission: !!d.permission,
    },
    interest: d.interest,
    preference: d.preference,
    source_version_id: +d.source_version_id || null,
    site_id: +d.site_id || null,
  });
  action("inq-new", () => {
    const request_id = requestId();
    dialog(
      "New inquiry",
      note(
        "Use fictional details. Collect only what the front desk needs. An inquiry can be recorded before a patient chart exists.",
      ) +
        select(
          "channel",
          "How they reached us",
          Object.entries(channels).filter(([key]) => key !== "kiosk"),
          "phone",
        ) +
        field("received_on", "Received on", "date", today(), `required max="${today()}"`) +
        contactFields() +
        assigned() +
        nextDay() +
        '<div class="wide" id="route-help" hidden>' +
        notice(
          "Office rules select the first owner and review date. If no rule matches, the inquiry is due today and unassigned.",
        ) +
        "</div>" +
        field("note", "Office note (optional)", "text", "", "maxlength=500") +
        confirm("I verified these contact and follow-up preferences."),
      async (d) => {
        const r = await api(path + "new", {
          channel: d.channel,
          received_on: d.received_on,
          details: details(d),
          ...assigneeBody(d),
          next_on: d.assignee_id === "auto" ? null : d.next_on,
          note: d.note,
          confirm: !!d.confirm,
          request_id,
        });
        selected = r.id;
      },
      "Save inquiry",
      true,
    );
    const choose = $("#fields [name=assignee_id]"),
      on = $("#fields [name=next_on]");
    const sync = () => {
      on.disabled = choose.value === "auto";
      on.closest("label").hidden = on.disabled;
      $("#route-help").hidden = !on.disabled;
    };
    choose.addEventListener("change", sync);
    sync();
  });
  const settings = {
    edit: ["Correct details", "Save correction", "Reason for correction"],
    release: ["Release hold", "Release requested time", "Reason for releasing the time"],
    assign: ["Assign or reschedule", "Save follow-up", "Handoff note"],
    attempted: ["Record attempt", "Record attempt", "Attempt note"],
    contacted: ["Log conversation", "Save conversation", "Conversation note"],
    close: ["Close inquiry", "Close inquiry", "Closing note"],
    reopen: ["Reopen inquiry", "Reopen inquiry", "Reason to reopen"],
    opt_out: ["Stop contact", "Stop outbound contact", "Reason to stop"],
  };
  action("inq-action", (id, k) => {
    const r = member(id),
      p = person(r),
      [heading, submit, label] = settings[k];
    const outbound = allowed(p) ? [[p.callback, options[p.callback]]] : [];
    const method = k === "attempted" || k === "contacted";
    if (k === "attempted" && !outbound.length)
      throw Error("This inquiry does not permit an outbound reply.");
    const form = method
      ? select("method", "Contact method", [
          ...outbound,
          ...(k === "contacted" ? Object.entries(incoming) : []),
        ]) + note("Only log actions taken outside Enamel. This form sends no messages.")
      : k === "edit"
        ? contactFields(r)
        : k === "close"
          ? select("outcome", "Closing outcome", Object.entries(outcomes))
          : k === "opt_out"
            ? note(
                "Remove permission for replies on this inquiry. This does not change any patient communication preferences.",
              )
            : "";
    dialog(
      `${heading} · ${p.name}`,
      form +
        assigned(r) +
        (k !== "close" ? nextDay(r) : "") +
        noteField(label) +
        confirm(
          k === "edit"
            ? "I verified the corrections and any permission for callbacks."
            : "I reviewed this inquiry and the update.",
        ),
      async (d) => {
        const next = await api(path + "update", {
          id: r.id,
          revision: r.revision,
          action: k,
          assignee_id: +d.assignee_id || null,
          next_on: d.next_on || null,
          note: d.note,
          confirm: !!d.confirm,
          method: d.method,
          outcome: d.outcome,
          ...(k === "edit" ? { details: details(d) } : {}),
        });
        selected = next.id;
      },
      submit,
      k === "edit",
    );
  });
  function log(r) {
    return (
      r.events
        .map((e) => {
          const channel = incoming[e.method] || options[e.method] || outcomes[e.outcome] || "";
          return `<div class="work-event"><b>${esc(actionsTaken[e.action] || e.action)}</b>
       ${channel ? " · " + esc(channel) : ""}${small(`${e.recorded_at.slice(0, 10)} · ${e.recorded_by?.name || "Office"}`)}
       <p>${esc(e.note)}</p>${e.action === "edit" ? `<details><summary>Previous details</summary>${description(e.previous)}</details>` : ""}
       ${e.next_on ? small(`Next review ${e.next_on} · ${e.assignee?.name || "Unassigned"}`) : ""}</div>`;
        })
        .reverse()
        .join("") +
      `<div class="work-event"><b>Inquiry received · ${esc(channels[r.channel])}</b>${small(`${r.received_on} · ${r.recorded_by?.name || "Office"}`)}${r.note ? `<p>${esc(r.note)}</p>` : ""}</div>`
    );
  }
  function description(d) {
    const c = d.contact;
    return facts({
      Name: c.name,
      "Birth date": c.dob,
      Phone: c.phone,
      Email: c.email,
      "Follow-up": options[c.callback],
      Interest: d.interest,
      "Preferred times": d.preference,
      Office: d.site?.name || "Any office",
      "Referral source": d.source?.name || "None recorded",
    });
  }
  const actionButton = (r, k, label = settings[k][0]) => b(label, `inq-action:${r.id}:${k}`);
  const regOf = (r) => byId(registrations, r.registration_id);
  function converted(r) {
    const reg = regOf(r),
      p = patient(reg.patient_id),
      later = records("first_visit_reviews").findLast((e) => e.registration_id === reg.id),
      v = byId("appointments", later ? later.appointment_id : reg.appointment_id);
    return panel(
      "Registration",
      `<div class="body"><b>${esc(p?.name)} · Chart #${reg.patient_id}</b>
      ${small(`${reg.created_chart ? "New chart" : "Existing chart"} · ${reg.registered_on} · ${reg.recorded_by.name}`)}
      <p>${esc(reg.note)}</p>${reg.link_id ? `<p>Recorded referral source · Entry #${reg.link_id}</p>` : ""}
      ${v ? `<p>${esc(v.start.replace("T", " "))} · ${esc(v.provider)} · ${esc(v.status)}</p>` : ""}
      ${actions(b("First visit review", "first-review:" + reg.id), b("Open chart", `inq-chart:${reg.patient_id}`, ""), v ? b("Open visit", `inq-visit:${v.id}`) : b("Schedule", `inq-book:${reg.patient_id}`))}</div>`,
    );
  }

  const heldTime = (r) =>
    r.requested_time ? records("first_visit_holds").find((h) => h.inquiry_id === r.id) : null;
  const holding = (h) => h?.status === "held" && h.expires * 1000 > Date.now();
  const showTime = (h) =>
    `${h.slot.start.replace("T", " ")}–${h.slot.end.slice(11)} · ${h.slot.provider} · ${h.slot.operatory}`;
  const holdStatus = (h) =>
    holding(h)
      ? `Held until ${new Date(h.expires * 1000).toLocaleTimeString()}`
      : h.status === "held" || h.status === "expired"
        ? "Hold expired"
        : h.status === "booked"
          ? "Booked during registration"
          : "Released";
  function requestPanel(r) {
    const h = heldTime(r);
    if (!h) return "";
    return panel(
      "Requested visit",
      `<div class="body"><b>${esc(showTime(h))}</b><p>${esc(holdStatus(h))}</p>
      ${holding(h) ? notice("Review registration to book this time. Closing the inquiry releases the hold.") : ""}</div>`,
      holding(h) ? actionButton(r, "release") : "",
    );
  }
  function holdFields(h) {
    if (!h) return "";
    if (!h.held)
      return note(
        `${showTime(h)} · This time is no longer held. Check availability with the visitor before scheduling.`,
      );
    return `<div class="wide">${notice(`${showTime(h)} · Held until ${new Date(h.expires * 1000).toLocaleTimeString()}`)}${select(
      "hold_action",
      "Requested time",
      [
        ["", "Choose after review"],
        ["book", "Book this exact time"],
        ["release", "Release it and choose separately"],
      ],
      "",
      "required",
    )}</div>`;
  }
  const asVisit = (slot, reason) => ({
    start: slot.start,
    minutes: (Date.parse(slot.end + "Z") - Date.parse(slot.start + "Z")) / 60000,
    provider: slot.provider,
    operatory: slot.operatory,
    reason,
  });
  function open(id) {
    selected = +id;
    go("Inbox", title);
  }
  window.enamelProspects = {
    offices,
    owners,
    defaultOwner,
    assigneeBody,
    sourceOptions,
    bookingField,
    appointmentFields,
    holdStatus,
    holding,
    showTime,
    open,
    channels,
    stages,
    outcomes,
  };

  function routeDetail(r) {
    const q = r.routing;
    if (!q || q.reason === "manual") return "";
    if (q.reason === "unmatched")
      return notice(
        "No office routing rule matched. The first review was left unassigned and due today.",
      );
    return facts({
      "Routing rule": `${q.rule} · Version ${q.version}`,
      "First owner": q.assignee?.name || "No eligible owner",
      "Original review": q.next_on,
      "First response target": `${q.target_minutes} minutes`,
    });
  }
  function detail(r) {
    const p = person(r);
    return (
      toolbar(
        p.name ? esc(p.name) : title,
        `Inquiry #${r.id} · ${esc(stages[r.status])} · ${esc(channels[r.channel])}`,
        actions(
          b("All inquiries", "inq-back"),
          active(r) ? b("Review registration", `inq-review:${r.id}`, "") : "",
        ),
      ) +
      `<div class="inq-grid"><div>${requestPanel(r)}${panel("Inquiry details", `<div class="body">${r.professional ? notice("A referring office submitted a separate clinical form. Check identity and register here. Ask the clinical team to review Referral intake.") : ""}${description(r.details)}${routeDetail(r)}</div>`, active(r) ? actionButton(r, "edit") : "")}
      ${
        active(r)
          ? panel(
              "Follow-up",
              `<div class="body"><strong>${esc(owner(r))} · ${esc(r.next_on)}</strong><p>${esc(options[p.callback])}</p>
      ${actions(allowed(p) ? actionButton(r, "attempted") : "", actionButton(r, "contacted"), actionButton(r, "assign"), allowed(p) ? actionButton(r, "opt_out") : "", actionButton(r, "close"))}</div>`,
            )
          : r.status === "registered"
            ? converted(r)
            : panel(
                "Closed",
                `<div class="body">${esc(outcomes[r.events.at(-1)?.outcome] || "Closed")}</div>`,
                actionButton(r, "reopen"),
              )
      }
      </div>${panel("Activity", `<div class="body">${log(r)}</div>`)}</div>`
    );
  }
  action("inq-back", () => {
    selected = 0;
    render();
  });
  action("inq-open", (id) => {
    selected = +id;
    render();
  });
  action("inq-chart", (id) => go("Patients", "Overview", +id));
  action("inq-book", (id) => go("Schedule", "Appointments", +id));
  action("inq-visit", (id) => {
    const x = byId("appointments", id);
    window.enamelCalendar.openVisit(x.id, x.patient_id);
  });
  const unique = (items, key) =>
    [
      ...new Map(
        items.filter((r) => r.details[key]).map((r) => [r.details[key].id, r.details[key].name]),
      ).entries(),
    ].sort((l, r) => l[1].localeCompare(r[1]));
  function board() {
    const all = records(collection);
    const open = all.filter(active);
    const pending = (r) => active(r) && r.next_on <= today();
    const due = open.filter(pending);
    const rows = all
      .filter((r) => {
        const p = person(r);
        if (
          filter.bucket === "open"
            ? !active(r)
            : filter.bucket === "due"
              ? !pending(r)
              : filter.bucket && r.status !== filter.bucket
        )
          return false;
        if (filter.channel && r.channel !== filter.channel) return false;
        if (
          filter.owner === "me"
            ? r.assignee?.id !== window.enamelStaff.id
            : filter.owner && +filter.owner !== (r.assignee?.id || 0)
        )
          return false;
        if (filter.origin && +filter.origin !== (r.details.source?.id || 0)) return false;
        if (filter.location && +filter.location !== (r.details.site?.id || 0)) return false;
        const terms = [r.id, p.name, p.phone, p.email, r.details.interest, r.details.source?.name]
          .join(" ")
          .toLowerCase();
        return filter.find
          .toLowerCase()
          .split(/\s+/)
          .every((t) => terms.includes(t));
      })
      .sort((a, b) => (a.next_on || "9999").localeCompare(b.next_on || "9999") || b.id - a.id);
    const menu = `<div id="inq-filters" class="rcm-filters">
    ${field("find", "Name, interest or contact", "search", filter.find)}
    ${select("bucket", "Status", [["open", "All open"], ["due", "Due now"], ...Object.entries(stages), ["", "All statuses"]], filter.bucket)}
    ${select("owner", "Owner", [["", "Everyone"], ["me", "Assigned to me"], ["0", "Unassigned"], ...owners().slice(1)], filter.owner)}
    ${select("channel", "Channel", [["", "All channels"], ...Object.entries(channels)], filter.channel)}
    ${select("origin", "Source", [["", "All sources"], ["0", "Unknown"], ...unique(all, "source")], filter.origin)}
    ${select("location", "Office", [["", "All offices"], ["0", "No preference"], ...unique(all, "site")], filter.location)}
    ${actions(b("Apply filters", "inq-filter"), b("Reset", "inq-reset"))}</div>`;
    const body = rows.length
      ? table(
          ["Person", "Inquiry", "Status", "Owner", "Review", "Actions"],
          rows.map((r) => {
            const d = r.details;
            const p = d.contact;
            return row([
              `<b>${esc(p.name)}</b>${small(`Inquiry #${r.id} · ${channels[r.channel]}`)}`,
              `${esc(d.interest)}${small([d.site?.name, d.source?.name].filter(Boolean).join(" · ") || "Received " + r.received_on)}`,
              `${esc(stages[r.status])}${active(r) ? small(options[p.callback]) : ""}${holding(heldTime(r)) ? small(holdStatus(heldTime(r))) : ""}`,
              esc(owner(r)),
              r.next_on
                ? `<span class="${r.next_on < today() ? "team-overdue" : ""}">${esc(r.next_on)}</span>`
                : "—",
              actions(
                b("Review", `inq-open:${r.id}`),
                active(r) ? actionButton(r, "assign", "Assign") : "",
              ),
            ]);
          }),
        )
      : notice(
          all.length
            ? "No inquiries match the current filters."
            : "Start with a call, walk-in or outside message. Review possible matches before linking to a chart.",
        );
    return (
      toolbar(
        title,
        "Coordinate first contacts and next visits across the practice.",
        actions(
          b("Referral sources", "inq-sources"),
          b("Welcome passes", "welcome-start"),
          role("admin") ? b("Inquiry routing", "inq-rules") : "",
          b("Refresh", "refresh"),
          b("New inquiry", "inq-new", ""),
        ),
      ) +
      summary([
        ["Open", open.length, "Across all offices"],
        ["Due now", due.length, `${due.filter((r) => r.next_on < today()).length} past due`],
        [
          "My reviews",
          open.filter((r) => r.assignee?.id === window.enamelStaff.id).length,
          "Open inquiries",
        ],
        ["Unassigned", open.filter((r) => !r.assignee).length, "Needs an owner"],
      ]) +
      menu +
      panel(`Inquiries · ${rows.length}`, body, b("Due now", "inq-due"))
    );
  }
  function draw() {
    const r = member(selected);
    return `<div class="inq-host">${r ? detail(r) : board()}</div>`;
  }
  section("Inbox", "Team tasks", title, draw, available);
  action("inq-filter", () => {
    for (const k of Object.keys(filter)) filter[k] = $(`#inq-filters [name=${k}]`).value.trim();
    render();
  });
  action("inq-reset", () => {
    filter = stateFilter();
    render();
  });
  action("inq-due", () => {
    filter = { ...stateFilter(), bucket: "due" };
    render();
  });
  action("inq-sources", () => go("Patients", "Referral sources"));
  const matches = {
    name: "Name",
    birthdate: "Birth date",
    shared_phone: "Shared phone",
    shared_email: "Shared email",
    different_birthdate: "Birth date differs",
  };
  const usable = (p) =>
    ["active", "prospective"].includes(p.status) && !p.reasons.includes("different_birthdate");
  const matchLabel = (p) => `${p.name} · #${p.id} · ${p.dob || "No birth date"}`;
  function bookingField(list, name, label, value) {
    const active = records(list).filter((r) => r.active !== false);
    return active.length
      ? select(
          name,
          label,
          [["", `Select ${label.toLowerCase()}`], ...active.map((r) => r.name)],
          "",
          "required",
        )
      : field(name, label, "text", value, "required maxlength=200");
  }
  function appointmentFields(standalone = false) {
    return (
      (standalone
        ? ""
        : `<div class="wide">${check("book", "Schedule a visit during registration")}</div>`) +
      `<fieldset class="wide inq-visit" id="inq-visit" ${standalone ? "" : "hidden disabled"}><legend>Appointment</legend>
    ${field("start", "Visit start", "datetime-local", "", "required")}
    ${field("minutes", "Duration in minutes", "number", 45, "min=5 max=480 step=5 required")}
    ${bookingField("providers", "provider", "Provider", "Dr. Morgan")}
    ${bookingField("operatories", "operatory", "Room", "Room 1")}
    ${field("reason", "Visit reason", "text", "New patient visit", "required maxlength=300")}
    <p class="muted">Check agreement with the patient first. Enamel rechecks availability when you save.</p></fieldset>`
    );
  }
  function candidates(report) {
    const possible = report.candidates;
    return (
      (possible.length
        ? `<div class="wide inq-matches"><h3>Review ${possible.length} possible ${possible.length === 1 ? "match" : "matches"}</h3>
      ${possible.map((p) => `<div><strong>${esc(matchLabel(p))}</strong> · ${esc(p.status)}${small(p.reasons.map((s) => matches[s]).join(" · "))}${!usable(p) ? small("Check this chart before linking.") : ""}</div>`).join("")}</div>`
        : note(
            "No matching name, phone or email found. Check for alternate names and earlier charts before registering.",
          )) +
      select(
        "choice",
        "Chart decision",
        [
          ["", "Choose after review"],
          ...possible.filter(usable).map((p) => [p.id, `Existing · ${matchLabel(p)}`]),
          ["new", "Create a new chart"],
        ],
        "",
        "required",
      ) +
      `<div id="inq-status" hidden>${select("new_status", "New chart status", [
        ["prospective", "Prospective"],
        ["active", "Active"],
      ])}</div>` +
      (possible.length
        ? `<div id="inq-separate" class="wide" hidden>${check("different_person", "I verified this is a different person from each possible match.")}</div>`
        : "")
    );
  }
  action("inq-review", async (id) => {
    const r = member(id),
      c = person(r),
      epoch = window.enamelSessionEpoch,
      original = $(".inq-host"),
      request_id = requestId();
    const request = { id: r.id, revision: r.revision };
    const report = await api(path + "review", request);
    if (epoch !== window.enamelSessionEpoch || !original?.isConnected) return;
    const source = r.details.source;
    const attach = source
      ? report.can_assign
        ? `<div class="wide">${check("assign_source", `Record ${source.name} as this patient’s referral source for ${r.received_on}.`)}<p id="inq-source-help" class="muted"></p></div>`
        : note(
            "The source changed. Review it in the inquiry details before assigning it to a chart.",
          )
      : "";
    dialog(
      `Review registration · ${c.name}`,
      `<div class="wide">${description(r.details)}</div>` +
        note(
          "Existing charts keep their details and consent. A new chart receives only the verified name, birth date, phone and email. Verify identity before linking.",
        ) +
        candidates(report) +
        attach +
        holdFields(report.hold) +
        appointmentFields() +
        noteField("Registration review note") +
        confirm("I checked the identity, matches, source and any appointment before registering."),
      async (d) => {
        if (!d.choice) throw Error("Choose a chart after review.");
        const book =
          d.hold_action === "book"
            ? asVisit(report.hold.slot, r.details.interest)
            : d.book
              ? {
                  start: d.start,
                  minutes: +d.minutes,
                  provider: d.provider,
                  operatory: d.operatory,
                  reason: d.reason,
                }
              : null;
        await api(path + "register", {
          ...request,
          digest: report.digest,
          patient_id: d.choice === "new" ? null : +d.choice,
          new_status: d.choice === "new" ? d.new_status : null,
          different_person: !!d.different_person,
          assign_source: !!d.assign_source,
          appointment: book,
          hold_action: d.hold_action || null,
          note: d.note,
          confirm: !!d.confirm,
          request_id,
        });
      },
      "Complete registration",
      true,
    );
    const choice = $("#fields [name=choice]"),
      book = $("#fields [name=book]"),
      visit = $("#inq-visit");
    const hold = $("#fields [name=hold_action]");
    const sync = () => {
      const creating = choice.value === "new";
      $("#inq-status").hidden = !creating;
      const separate = $("#inq-separate");
      if (separate) {
        separate.hidden = !creating;
        const box = separate.querySelector("input");
        box.required = creating;
        box.disabled = !creating;
      }
      const sourceBox = $("#fields [name=assign_source]");
      if (sourceBox) {
        const picked = report.candidates.find((p) => p.id === +choice.value);
        sourceBox.disabled = !!picked?.source || !choice.value;
        if (sourceBox.disabled) sourceBox.checked = false;
        $("#inq-source-help").textContent = picked?.source
          ? "A source is already on file. Use Referral sources to review it."
          : "";
      }
      book.disabled = !!hold && hold.value !== "release";
      book.closest("div").hidden = book.disabled;
      if (book.disabled) book.checked = false;
      visit.hidden = !book.checked;
      visit.disabled = !book.checked;
    };
    hold?.addEventListener("change", sync);
    book.addEventListener("change", sync);
    choice.addEventListener("change", sync);
    sync();
  });
})();

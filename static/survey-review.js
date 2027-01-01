"use strict";
(() => {
  const {
    section,
    role,
    go,
    button: b,
    action,
    actions,
    summary,
    byId,
    records,
    dialog,
    confirm,
    check,
    select,
    note,
    notice,
    requestId,
    download,
  } = workspace;
  const title = "Feedback review",
    admin = () => role("admin");
  const labels = {
    assign: "Assign review",
    note: "Add note",
    reply: "Portal follow-up",
    contact: "Record outside contact",
    close: "Close review",
    reopen: "Reopen review",
  };
  const resolution = {
    reviewed: "Reviewed",
    resolved: "Resolved",
    declined: "Patient declined",
    unreachable: "Unable to reach",
    withdrawn: "Request withdrawn",
    escalated: "Escalated",
  };
  const outcomes = {
    contacted: "Reached",
    attempted: "Attempted",
    declined: "Declined",
    returned: "Returned",
  };
  const modes = {
    phone: "Phone",
    email: "Email",
    letter: "Letter",
    in_person: "In person",
    other: "Other",
  };
  const status = {
    all: "All responses",
    requested: "Open requests",
    unread: "New responses",
    due: "Due or overdue",
    mine: "My open reviews",
    unassigned: "Unassigned",
    active: "Open reviews",
    closed: "Closed",
  };
  const initial = () => ({ stage: "active", search: "", survey: 0, owner: 0 });
  let filters = initial();
  const admins = () =>
    records("team")
      .filter((s) => s.role === "admin")
      .map((s) => [s.id, s.name]);
  const userId = () => Number(window.enamelStaff.id);
  const currentEvents = () => records("survey_reviews");
  function entry(r, byResponse) {
    const f = byId("survey_versions", r.edition_id),
      p = patient(r.patient_id);
    const events = byResponse?.get(r.id) || currentEvents().filter((x) => x.response_id === r.id);
    const last = events.at(-1),
      closed = last?.status === "closed",
      due = last?.due_date || new Date(r.created_at).toLocaleDateString("sv-SE");
    const stage = closed ? "Closed" : last ? "Open" : "New";
    return { r, f, p, events, last, closed, due, stage, owner: last?.owner };
  }
  function listed() {
    const map = new Map();
    for (const e of currentEvents()) {
      if (!map.has(e.response_id)) map.set(e.response_id, []);
      map.get(e.response_id).push(e);
    }
    return records("visit_feedback")
      .map((r) => entry(r, map))
      .sort(
        (a, b) =>
          Number(a.closed) - Number(b.closed) ||
          Number(b.r.followup) - Number(a.r.followup) ||
          a.due.localeCompare(b.due) ||
          a.r.id - b.r.id,
      );
  }
  function match(x) {
    if (filters.owner && x.owner?.id !== filters.owner) return false;
    if (filters.survey && x.f.id !== filters.survey) return false;
    if (
      filters.search &&
      !`${x.p?.name} ${x.r.provider} ${x.r.operatory}`
        .toLowerCase()
        .includes(filters.search.toLowerCase())
    )
      return false;
    if (filters.stage === "all") return true;
    if (x.closed) return filters.stage === "closed";
    return (
      filters.stage === "active" ||
      (filters.stage === "unread" && !x.last) ||
      (filters.stage === "due" && x.due <= localDate()) ||
      (filters.stage === "mine" && x.owner?.id === userId()) ||
      (filters.stage === "unassigned" && !x.owner) ||
      (filters.stage === "requested" && x.r.followup)
    );
  }
  const command = (x, k) =>
    b(labels[k], "fr-record:" + x.r.id + ":" + k, k === "reply" ? "" : "secondary");
  function details(x) {
    const { r, closed } = x;
    const items = x.events
      .slice()
      .reverse()
      .map((e) => {
        const m = e.message_id ? byId("communications", e.message_id) : null;
        return `<div class="work-event"><b>${esc(labels[e.action])}</b> · ${esc(e.recorded_by.name)} · ${esc(new Date(e.created_at).toLocaleString())}
    <p>${e.resolution ? esc(resolution[e.resolution]) : `${esc(e.owner?.name)} · Due ${esc(e.due_date)}`}</p>
    ${e.channel ? `<p>${esc(modes[e.channel])} · ${esc(e.contact_date)} · ${esc(outcomes[e.outcome])}</p>` : ""}
    <p>Private note · ${esc(e.note)}</p>${m ? `<details><summary>Posted to patient portal</summary><strong>${esc(m.subject)}</strong><p>${esc(m.body)}</p></details>` : ""}</div>`;
      })
      .join("");
    return `<details><summary>Review feedback</summary>${window.enamelFeedback.response(r)}
  ${actions(...(closed ? ["reopen"] : ["assign", "note", ...(r.followup ? ["contact", "reply"] : []), "close"]).map((k) => command(x, k)))}
  ${items || notice("No review activity yet.")}</details>`;
  }
  function draw() {
    const entries = listed(),
      open = entries.filter((x) => !x.closed),
      filtered = entries.filter(match);
    const choices = [
      ...new Map(entries.map((x) => [x.f.id, window.enamelFeedback.version(x.f)])).entries(),
    ];
    const bar = summary([
      ["New", open.filter((x) => !x.last).length, "Awaiting review"],
      ["Requested", open.filter((x) => x.r.followup).length, "Patient follow-ups"],
      ["Due", open.filter((x) => x.due <= localDate()).length, "Including today"],
      ["Assigned to me", open.filter((x) => x.owner?.id === userId()).length, "Open"],
    ]);
    const controls =
      select("fr_stage", "Review status", Object.entries(status), filters.stage) +
      select(
        "fr_owner",
        "Administrator",
        [["0", "Any administrator"], ...admins()],
        filters.owner,
      ) +
      select("fr_survey", "Survey version", [["0", "All versions"], ...choices], filters.survey) +
      field("fr_find", "Patient, provider or room", "search", filters.search) +
      actions(b("Filter reviews", "fr-apply", ""), b("Reset", "fr-reset"));
    const list = filtered.map((x) =>
      row([
        `${person(x.p)}<small>${esc(x.r.visit_date)} · ${esc(x.r.provider)}</small>`,
        `${esc(window.enamelFeedback.version(x.f))}<small>${esc(new Date(x.r.created_at).toLocaleString())}</small>`,
        `${badge(x.stage)}<small>${x.r.followup ? "Contact requested" : "Internal review only"}</small>`,
        `${esc(x.owner?.name || "Unassigned")}<small>${x.closed ? esc(resolution[x.last.resolution]) : `Due ${esc(x.due)}`}</small>`,
        details(x),
      ]),
    );
    return `<div class="sv fr">${toolbar(title, "Private to administrators. Patient contact requires a follow-up request.", actions(b("Survey results", "sv-results"), b("Survey passes", "sv-release")))}
  ${bar}<div class="rcm-filters" id="fr-filter">${controls}</div>
   ${panel(`Visit feedback · ${filtered.length}`, list.length ? table(["Visit", "Survey", "Status", "Owner", "History & actions"], list) : notice("No responses match this view."))}</div>`;
  }
  section("Inbox", "Team tasks", title, draw, admin);
  action("fr-open", () => {
    filters = initial();
    go("Inbox", title);
  });
  action("fr-reset", () => {
    filters = initial();
    render();
  });
  action("fr-apply", () => {
    const val = (k) => document.querySelector(`#fr-filter [name="fr_${k}"]`).value;
    filters = {
      search: val("find").trim(),
      stage: val("stage"),
      owner: +val("owner"),
      survey: +val("survey"),
    };
    render();
  });
  action("fr-record", (id, k) => {
    const x = entry(byId("visit_feedback", id));
    const { r, last, owner, p } = x,
      request = requestId();
    let tools =
      k === "close"
        ? select(
            "resolution",
            "Outcome",
            Object.entries(resolution).filter(([key]) => !r.followup || key !== "reviewed"),
            "resolved",
          )
        : select(
            "owner_id",
            "Review owner",
            admins(),
            owner && admins().some(([id]) => id === owner.id) ? owner.id : userId(),
          ) +
          field(
            "due_date",
            "Next review",
            "date",
            last?.due_date >= localDate() ? last.due_date : localDate(),
            `min="${localDate()}" required`,
          );
    if (k === "reply")
      tools +=
        note(
          "Only the new subject and message appear in the shared Conversations inbox and the personal patient portal. The original feedback and private notes stay with administrators.",
        ) +
        field("subject", "Subject for the patient", "text", "", "required maxlength=160") +
        field("body", "Message for the patient", "textarea", "", "required maxlength=3000") +
        field("patient_name", "Type the patient's name to verify", "text", "", "required") +
        `<div class="wide">${check("publish", "Post this separate reply to the patient portal.", "required")}</div>`;
    if (k === "contact")
      tools +=
        note(
          "Record a contact that already took place outside Enamel. This action does not send a message.",
        ) +
        select("channel", "Contact method", Object.entries(modes)) +
        select("outcome", "Contact outcome", Object.entries(outcomes)) +
        field("contact_date", "Contact date", "date", localDate(), `max="${localDate()}" required`);
    dialog(
      labels[k],
      note(`${p.name} · ${r.visit_date} · ${window.enamelFeedback.version(x.f)}`) +
        tools +
        field("note", "Private review note", "textarea", "", "required") +
        confirm("I checked the response and this review entry."),
      (d) => {
        const v = {
          response_id: r.id,
          patient_id: r.patient_id,
          last_id: last?.id || null,
          action: k,
          note: d.note,
          request_id: request,
          confirm: !!d.confirm,
        };
        if (k === "close") v.resolution = d.resolution;
        else Object.assign(v, { owner_id: +d.owner_id, due_date: d.due_date });
        if (k === "contact")
          Object.assign(v, {
            contact_date: d.contact_date,
            channel: d.channel,
            outcome: d.outcome,
          });
        if (k === "reply")
          Object.assign(v, {
            subject: d.subject,
            body: d.body,
            patient_name: d.patient_name,
            publish: !!d.publish,
          });
        return api("feedback/review", v);
      },
      k === "reply" ? "Post to portal" : "Record review",
      true,
    );
  });
  function release(f, entries) {
    if (f.mode !== "visit" || !entries.length || entries.length > 500)
      throw Error("Filter to 1–500 linked responses.");
    const selection = entries.map((r) => ({
      patient_id: r.patient_id,
      response_id: r.id,
      name: patient(r.patient_id).name,
    }));
    const req = requestId(),
      epoch = window.enamelSessionEpoch;
    dialog(
      "Export visit responses",
      note(
        `${window.enamelFeedback.version(f)} · ${entries.length} individual rows. Even without names, visit dates, provider, room, submission times and answers may identify a patient. Keep this fictional extract private.`,
      ) +
        `<details class="wide"><summary>Review included visits</summary>${entries.map((r, i) => `<p>${esc(selection[i].name)} · ${esc(r.visit_date)} · ${esc(r.provider)}</p>`).join("")}</details>` +
        check("names", "Include patient names") +
        (f.questions.some((q) => q.kind === "comment")
          ? check("comments", "Include written comments")
          : "") +
        field("reason", "Reason for extracting individual responses", "textarea", "", "required") +
        confirm("I checked the included visits and fields and will protect this local copy."),
      async (d) => {
        const response = await api("feedback/export", {
          selection,
          edition_id: f.id,
          comments: !!d.comments,
          names: !!d.names,
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: req,
        });
        if (epoch !== window.enamelSessionEpoch || !$("#dialog").open) return;
        const csv = [
          [
            ...(d.names ? ["Patient"] : []),
            "Visit date",
            "Received",
            "Provider",
            "Room",
            "Contact requested",
            ...response.questions.map((q) => q.prompt),
          ],
          ...response.rows.map((r) => [
            ...(d.names ? [r.name] : []),
            r.visit_date,
            r.received,
            r.provider,
            r.operatory,
            r.followup ? "Yes" : "No",
            ...response.questions.map((q, i) => surveyModel.display(q, r.answers[i])),
          ]),
        ];
        await download("visit-responses-" + response.log_id, csv, "csv");
      },
      "Export responses",
      true,
    );
  }
  window.enamelFeedbackReview = { release };
  window.addEventListener("enamel-logout", () => {
    filters = initial();
  });
})();

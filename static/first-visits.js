"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    go,
    dialog,
    action,
    select,
    notice,
    note,
    confirm,
    summary,
    check,
    actions,
    requestId,
    facts,
  } = workspace;
  const inq = window.enamelProspects,
    m = firstVisitsModel,
    title = "First visits",
    list = () => m.list(state).filter((r) => !!r.reg);
  const start = () => ({ name: "", stage: "needs", owner: "" });
  let filter = start(),
    selected = 0;
  const outcomes = {
    declined: "Declined a visit",
    other_office: "Chose another office",
    duplicate: "Duplicate registration",
    unreachable: "Unable to reach",
    no_visit: "No visit needed",
    other: "Other",
  };
  const captions = {
    assign: "Review follow-up",
    link: "Link scheduled visit",
    unlink: "Correct visit link",
    book: "Book first visit",
    close: "Close follow-up",
    reopen: "Reopen follow-up",
  };
  const written = (item) =>
    `${item.start.replace("T", " ")}–${item.end.slice(11)} · ${item.provider} · ${item.operatory}`;
  const slot = (item) => (item ? `${written(item)} · ${item.status}` : "No appointment linked");
  const who = (r) => `${r.person?.name || r.inquiry.details.contact.name} · #${r.reg.patient_id}`;
  const step = (r) =>
    r.stage === "completed" || r.stage === "closed" ? "" : r.next || (r.needs ? "Review now" : "");
  const small = (msg) => (msg ? `<small class="inq-extra">${esc(msg)}</small>` : "");
  window.addEventListener("enamel-logout", () => {
    filter = start();
    selected = 0;
  });
  function board(all) {
    const due = (r) =>
      r.next && r.next <= localDate() && !["completed", "closed"].includes(r.stage);
    const visible = all
      .filter((r) => {
        if (
          filter.owner === "me"
            ? r.owner?.id !== window.enamelStaff.id
            : filter.owner && +filter.owner !== (r.owner?.id || 0)
        )
          return false;
        if (
          filter.stage === "needs"
            ? !r.needs
            : filter.stage === "due"
              ? !due(r)
              : filter.stage && r.stage !== filter.stage
        )
          return false;
        return [
          who(r),
          r.inquiry.details.interest,
          r.inquiry.details.source?.name,
          r.visit?.provider,
          r.inquiry.details.site?.name,
        ]
          .join(" ")
          .toLowerCase()
          .includes(filter.name.toLowerCase());
      })
      .sort(
        (a, b) =>
          (a.next || a.reg.registered_on).localeCompare(b.next || b.reg.registered_on) ||
          a.reg.id - b.reg.id,
      );
    return (
      toolbar(
        title,
        "Track registered inquiries through their first visit. Check status and any open team tasks before following up.",
        actions(
          b("Open inquiries", "welcome-inbox"),
          b("Inquiry results", "results-open"),
          b("Refresh", "refresh"),
        ),
      ) +
      summary([
        ["Needs review", all.filter((r) => r.needs).length, "Missing, past or cancelled"],
        ["Review due", all.filter(due).length, "Assigned review dates"],
        [
          "Currently booked",
          all.filter((r) => r.booked && !r.attended).length,
          "Includes active visits",
        ],
        ["Completed", all.filter((r) => r.attended).length, "First visit completed"],
      ]) +
      `<div class="rcm-filters" id="first-filter">${field("name", "Patient, interest or source", "search", filter.name)}${select("stage", "Status", [["needs", "Needs review"], ["due", "Review due"], ["", "All statuses"], ...Object.entries(m.stages)], filter.stage)}
     ${select("owner", "Owner", [["", "All staff"], ["0", "Unassigned"], ["me", "Mine"], ...inq.owners().slice(1)], filter.owner)}
     ${actions(b("Apply filters", "first-filter"), b("Reset", "first-reset"))}</div>` +
      panel(
        `Registrations · ${visible.length}`,
        visible.length
          ? table(
              ["Patient", "Registration", "First visit", "Owner", "Next step", "Action"],
              visible.map((r) =>
                row([
                  `<b>${esc(who(r))}</b>${small(r.inquiry.details.interest)}`,
                  `${esc(r.reg.registered_on)}${small(`Inquiry #${r.reg.inquiry_id}`)}`,
                  `${esc(m.stages[r.stage])}${small(r.visit ? written(r.visit) : "")}`,
                  esc(r.owner?.name || "Unassigned"),
                  `${esc(step(r) || "—")}${small(r.activeTasks.length ? "Open team task" : "")}`,
                  b("Review", `first-review:${r.reg.id}`),
                ]),
              ),
            )
          : `<div class="body">${notice("No registrations match. Choose all statuses to include scheduled and completed visits.")}</div>`,
      )
    );
  }
  const btn = (r, k, primary = false) =>
    b(captions[k], `first-change:${r.reg.id}:${k}`, primary ? "" : "secondary");
  const heading = {
    book: "Booked first visit",
    link: "Linked appointment",
    assign: "Review arranged",
    unlink: "Corrected link",
    close: "Follow-up closed",
    reopen: "Follow-up reopened",
  };
  const history = (r) =>
    [...r.events]
      .reverse()
      .map(
        (e) => `<div class="work-event"><strong>${esc(heading[e.action])}</strong>
      ${small(`${e.recorded_by?.name} · ${new Date(e.created_at).toLocaleString()}`)}<p>${esc(e.note)}</p>
      ${e.outcome ? small(outcomes[e.outcome]) : ""}${e.next_on ? small(`${e.assignee?.name || "Unassigned"} · Review ${e.next_on}`) : ""}
      ${e.task_id ? small(`Team task #${e.task_id}`) : ""}${e.action === "unlink" ? small(`Earlier link · ${slot(e.previous_appointment)}`) : ""}
      ${["book", "link"].includes(e.action) ? small(slot(e.visit)) : ""}</div>`,
      )
      .join("");
  function detail(r) {
    const pid = r.reg.patient_id;
    const resolved = r.stage === "completed";
    const closed = r.stage === "closed";
    const ready = !r.visit || ["broken", "cancelled"].includes(r.stage);
    const inactive = !["active", "prospective"].includes(r.person?.status);
    const visit = r.visit;
    return (
      toolbar(
        esc(who(r)),
        `First visit · ${esc(m.stages[r.stage])} · Registration #${r.reg.id}`,
        actions(
          b("All first visits", "first-back"),
          b("Open inquiry", `welcome-open:${r.inquiry.id}`),
          b("Open chart", `inq-chart:${pid}`),
        ),
      ) +
      `<div class="inq-grid"><div>
      ${panel(
        "Current first visit",
        `<div class="body">${facts({
          Status: m.stages[r.stage],
          Appointment: visit ? written(visit) : "Not linked",
          "Visit number": visit?.id,
          Confirmation: visit?.confirmation,
          Registered: r.reg.registered_on,
          "First contact": r.inquiry.received_on,
          Interest: r.inquiry.details.interest,
          Location: r.inquiry.details.site?.name,
          "Original visit": r.reg.appointment_id ? `#${r.reg.appointment_id}` : "None",
        })}
      ${inactive ? notice("Review the chart status before arranging a first visit.") : ""}
      ${actions(visit ? b("Open visit", `inq-visit:${visit.id}`) : "", !closed && ready && !inactive ? btn(r, "book", true) : "", !closed && ready && !inactive ? btn(r, "link") : "", !closed && visit ? btn(r, "unlink") : "")}</div>`,
      )}
      ${panel(
        "Reception follow-up",
        `<div class="body">${facts({ Owner: r.owner?.name || "Unassigned", Review: step(r), Outcome: outcomes[r.last?.outcome] })}
      ${r.activeTasks.map((t) => notice(`Open task #${t.id} · ${t.assignee?.name || "Unassigned"} · Due ${t.due_date}`)).join("")}
      ${!resolved ? notice("Review chart contact preferences before arranging follow-up. An inquiry callback request does not grant ongoing contact permission.") : ""}
      ${actions(!inactive && !resolved ? btn(r, closed ? "reopen" : "assign") : "", !closed && ready ? btn(r, "close") : "", r.activeTasks.length ? b("Team tasks", `jump:Inbox:${pid}:Team tasks`) : "", b("Contact log", `jump:Inbox:${pid}:Contact log`))}</div>`,
      )}</div>
      ${panel(
        "Review history",
        `<div class="body">${history(r)}
         <div class="work-event"><strong>Registration #${r.reg.id}</strong>${small(`${r.reg.recorded_by?.name} · ${r.reg.registered_on}`)}
         <p>${esc(r.reg.note)}</p></div></div>`,
      )}</div>`
    );
  }
  section(
    "Schedule",
    "Appointments",
    title,
    () => {
      const all = list(),
        r = all.find((row) => row.reg.id === selected);
      return `<div class="inq-host first-visits">${r ? detail(r) : board(all)}</div>`;
    },
    () => role("admin", "receptionist"),
  );
  action("first-review", (id) => {
    selected = +id;
    go("Schedule", title);
  });
  action("first-back", () => {
    selected = 0;
    render();
  });
  action("first-filter", () => {
    for (const k of Object.keys(filter)) filter[k] = $(`#first-filter [name=${k}]`).value.trim();
    render();
  });
  action("first-reset", () => {
    filter = start();
    render();
  });
  function fields(q, k) {
    if (k === "book") return inq.appointmentFields(true);
    if (k === "link") {
      if (!q.eligible.length)
        throw Error("There are no eligible appointments. Book one here or review the schedule.");
      return (
        `<div class="wide">${select("visit", "Scheduled visit", [["", "Choose a visit"], ...q.eligible.map((v) => [v.id, `#${v.id} · ${slot(v)}`])], "", "required")}</div>` +
        note(
          "Check that the visit was scheduled for this inquiry. A visit can be linked to only one first-visit review at a time.",
        )
      );
    }
    if (k === "unlink")
      return note(
        "This removes only the link used to track this first visit. The appointment stays on the schedule and the original registration remains unchanged.",
      );
    if (k === "close")
      return (
        select("outcome", "Outcome", Object.entries(outcomes)) +
        note(
          "This closes first-visit follow-up. The chart, older appointments and team tasks remain on file.",
        )
      );
    const today = localDate();
    return (
      select("assignee_id", "Review owner", inq.owners(), q.owner?.id || "") +
      field(
        "next_on",
        "Review date",
        "date",
        q.next_on > today ? q.next_on : today,
        `required min="${today}"`,
      ) +
      (q.open_tasks.length
        ? ""
        : `<div class="wide">${check("make_task", "Create a shared team task with this chart, owner and review date.")}</div>`) +
      note("Only a scheduling reminder is shared. The review note stays with reception.")
    );
  }
  action("first-change", async (id, k) => {
    const host = $(".first-visits"),
      epoch = window.enamelSessionEpoch,
      request_id = requestId();
    const q = await api("prospects/monitor", { registration_id: +id });
    if (epoch !== window.enamelSessionEpoch || !host?.isConnected || selected !== +id) return;
    const follow = k === "assign" || k === "reopen";
    dialog(
      `${captions[k]} · ${q.name}`,
      `<div class="wide">${facts({ Chart: `#${q.patient_id}`, "Birth date": q.dob, Status: q.status, "Current visit": slot(q.selected) })}</div>` +
        (q.open_tasks.length
          ? note("An existing team task remains open. Update or close it separately in the Inbox.")
          : "") +
        fields(q, k) +
        field("note", "Private review note", "text", "", "required maxlength=500") +
        confirm("I verified the patient, appointment and follow-up details."),
      async (d) => {
        const command = {
          action: k,
          registration_id: +id,
          digest: q.digest,
          note: d.note,
          confirm: !!d.confirm,
          request_id,
        };
        if (follow)
          Object.assign(command, {
            assignee_id: +d.assignee_id || null,
            next_on: d.next_on,
            make_task: !!d.make_task,
          });
        if (k === "close") command.outcome = d.outcome;
        if (k === "book")
          command.appointment = {
            start: d.start,
            minutes: +d.minutes,
            reason: d.reason,
            provider: d.provider,
            operatory: d.operatory,
          };
        if (k === "link") command.appointment_id = +d.visit;
        await api("prospects/track", command);
      },
      "Save review",
      true,
    );
  });
})();

"use strict";
(() => {
  const {
    role,
    byId: get,
    records: rows,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    note,
    notice,
    facts,
    actions,
    confirm,
    summary,
    download,
    paper,
    requestId,
  } = workspace;
  const title = "Referral follow-up",
    canWrite = () => role("admin", "clinician"),
    canSee = () => canWrite() || role("read_only");
  const staff = () => rows("team").filter((s) => ["admin", "clinician"].includes(s.role));
  const ended = (r) => ["closed", "declined", "cancelled"].includes(r.status);
  const time = (s) => s?.slice(0, 16)?.replace("T", " ") || "";
  function localDay(timestamp) {
    const d = new Date(timestamp);
    return new Date(+d - d.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
  }
  const active = (a) => a && !["cancelled", "broken"].includes(a.status);
  const visit = (r) => r.followup?.visit,
    pending = (r) => (r.followup?.reports || []).filter((a) => !a.review_id && !a.withdrawal_id);
  const provider = (r) => r.followup?.owner?.name || "Unassigned";
  const retired = (r) => r.followup?.owner && !staff().some((u) => u.id === r.followup.owner.id);
  const urgent = (r) => r.followup?.priority === "urgent";
  const snap = (a) => ({
    appointment_id: a.id,
    start: a.start,
    end: a.end ?? null,
    provider: a.provider,
    operatory: a.operatory,
    status: a.status,
  });
  function chartVisit(r) {
    const a = get("appointments", visit(r)?.appointment_id);
    return a && a.patient_id === r.patient_id ? a : null;
  }
  function visitLine(r) {
    const v = visit(r),
      a = chartVisit(r);
    if (!v) return "No visit linked";
    if (v.visit_date) return `${v.visit_date} · ${v.provider} · ${v.location}`;
    return a
      ? `${time(a.start)} · ${a.provider} · ${a.operatory} · ${a.status}`
      : "Visit unavailable";
  }
  function issue(r) {
    const v = visit(r),
      a = chartVisit(r);
    if (!v?.appointment_id) return "";
    if (!active(a)) return "Rebooking needed";
    if (["start", "end", "provider", "operatory"].some((k) => v[k] !== a[k]))
      return "Time or team changed";
    return "";
  }
  const hint = (r) =>
    ended(r)
      ? ""
      : window.enamelSpecialist.pending(r)
        ? "Specialist reply"
        : pending(r).length
          ? `Awaiting review · ${pending(r).length}`
          : issue(r) ||
            (retired(r)
              ? "Reassign"
              : r.due_date < localDate()
                ? "Overdue"
                : r.due_date === localDate()
                  ? "Due today"
                  : "");
  const stages = {
    active: "All open",
    pending: "Awaiting report review",
    replies: "Specialist replies",
    urgent: "Urgent",
    mine: "Assigned to me",
    late: "Overdue",
    due: "Due by today",
    unassigned: "Needs owner",
    changed: "Visit changed or missed",
    incoming: "Awaiting acceptance",
    done: "Closed or declined",
    all: "All referrals",
  };
  const defaults = () => ({
    show: "active",
    direction: "",
    q: "",
    from: "",
    through: "",
    staff: "",
    specialty: "",
    inactive: "",
  });
  let filters = defaults(),
    focus = 0,
    page = 0;
  const patientName = (r) => patient(r.patient_id)?.name || "Unknown chart";
  const started = (r) => r.referred_on || localDay(r.created_at);
  const last = (r) => localDay(r.events.at(-1)?.recorded_at || r.created_at);
  const line = (s, desc) => `<b>${esc(s)}</b><small>${esc(desc)}</small>`;
  const help = (text) => (text ? `<span class="consult-alert">${esc(text)}</span>` : "");
  const ownerName = (r) => provider(r) + (retired(r) ? " · inactive" : "");
  const status = (r) =>
    facts({
      Owner: ownerName(r),
      Priority: r.followup?.priority || "normal",
      Visit: visitLine(r),
      "Needs attention": hint(r),
    });
  const labelFor = (r) => `${r.contact} · ${r.specialty} · #${r.id}`;
  function match(r) {
    const f = filters;
    if (
      (f.direction && r.direction !== f.direction) ||
      (f.staff && r.followup?.owner?.id !== +f.staff) ||
      (f.specialty && r.specialty !== f.specialty) ||
      (f.from && started(r) < f.from) ||
      (f.through && started(r) > f.through) ||
      (f.inactive && last(r) > dayOffset(localDate(), -Number(f.inactive)))
    )
      return false;
    if (
      f.q &&
      ![
        patientName(r),
        labelFor(r),
        r.phone,
        r.directory?.organization,
        r.tooth,
        `#${r.patient_id}`,
      ]
        .join(" ")
        .toLowerCase()
        .includes(f.q.toLowerCase())
    )
      return false;
    if (ended(r)) return ["all", "done"].includes(f.show);
    switch (f.show) {
      case "replies":
        return window.enamelSpecialist.pending(r);
      case "pending":
        return !!pending(r).length;
      case "urgent":
        return urgent(r);
      case "mine":
        return r.followup?.owner?.id === window.enamelStaff.id;
      case "unassigned":
        return !r.followup?.owner || retired(r);
      case "late":
        return r.due_date < localDate();
      case "due":
        return r.due_date <= localDate();
      case "changed":
        return !!issue(r);
      case "incoming":
        return r.direction === "incoming" && !r.followup?.decision && !visit(r);
      case "done":
        return false;
      default:
        return true;
    }
  }
  function list() {
    return rows("referrals")
      .filter(match)
      .sort(
        (a, b) =>
          Number(ended(a)) - Number(ended(b)) ||
          Number(urgent(b)) - Number(urgent(a)) ||
          a.due_date.localeCompare(b.due_date) ||
          b.id - a.id,
      );
  }
  function filterBar() {
    const f = filters,
      all = rows("referrals");
    return `<div class="rcm-filters" id="consult-options">${select("show", "Worklist", Object.entries(stages), f.show)}
  ${select("direction", "Direction", [["", "Both directions"], "incoming", "outgoing"], f.direction)}
  ${select("staff", "Owner", [["", "Any owner"], ...new Map(all.flatMap((r) => (r.followup?.owner ? [[r.followup.owner.id, ownerName(r)]] : [])))], f.staff)}
  ${select("specialty", "Service", [["", "All services"], ...new Set(all.map((r) => r.specialty))], f.specialty)}
  ${field("from", "Referred from", "date", f.from)}${field("through", "Referred through", "date", f.through)}${field("inactive", "Days since last update", "number", f.inactive, "min=0 max=3650")}
  ${field("q", "Patient or practice", "search", f.q)}${actions(b("Apply filters", "consult-filter", ""), b("Reset", "consult-reset"))}</div>`;
  }
  const columns = [
    "Referral",
    "Patient",
    "Referred",
    "Direction",
    "Contact",
    "Specialty",
    "Status",
    "Owner",
    "Priority",
    "Last activity",
    "Next review",
    "Visit",
    "Unreviewed reports",
  ];
  const values = (r) => [
    r.id,
    patientName(r),
    started(r),
    r.direction,
    r.contact,
    r.specialty,
    r.status,
    ownerName(r),
    r.followup?.priority || "normal",
    last(r),
    ended(r) ? "" : r.due_date,
    visitLine(r),
    pending(r).length,
  ];
  function results(items, print = false) {
    if (!items.length) return notice("No referrals match these filters.");
    return table(
      ["Patient", "Consultation", "Owner", "Progress", "Visit", ...(print ? [] : ["Open"])],
      items.map((r) =>
        row([
          line(patientName(r), `Chart #${r.patient_id}`),
          line(r.contact, `${r.specialty} · ${r.direction} · ${started(r)}`),
          line(ownerName(r), urgent(r) ? "Urgent" : "Normal"),
          line(r.status, ended(r) ? `Updated ${last(r)}` : "Review " + r.due_date) + help(hint(r)),
          esc(visitLine(r)),
          ...(print ? [] : [b("Review", `consult-open:${r.id}`)]),
        ]),
      ),
    );
  }
  function board() {
    const items = list(),
      n = 30;
    page = Math.min(page, Math.max(0, Math.ceil(items.length / n) - 1));
    const start = page * n,
      segment = items.slice(start, start + n);
    const open = items.filter((r) => !ended(r));
    return (
      toolbar(
        title,
        "Track appointments, consult reports and follow-up across the practice.",
        actions(
          b("Refresh", "refresh"),
          b("Export list", "consult-csv"),
          b("Print list", "consult-print"),
        ),
      ) +
      summary([
        ["Open", open.length, `${items.length} referrals in view`],
        ["Urgent", open.filter(urgent).length, "Staff priority"],
        ["Due by today", open.filter((r) => r.due_date <= localDate()).length, "Open referrals"],
        [
          "Unreviewed reports",
          open.reduce((n, r) => n + pending(r).length, 0),
          "Across open referrals",
        ],
      ]) +
      filterBar() +
      panel(
        items.length
          ? `Referrals · ${start + 1}–${start + segment.length} of ${items.length}`
          : "Referrals",
        results(segment),
        actions(
          page ? b("Previous", "consult-page:-1") : "",
          items.length > start + n ? b("Next", "consult-page:1") : "",
        ),
      )
    );
  }
  const names = {
    request_service: "Service requested",
    service_result: "Service outcome",
    reopen_service: "Service reopened",
    assign: "Assign follow-up",
    accept: "Accept referral",
    reply_read: "Reply reviewed",
    reply_declined: "Reply declined",
    decline: "Decline referral",
    link: "Link appointment",
    outside: "Outside visit",
    unlink: "Unlink visit",
    report: "Record report",
    review: "Sign review",
    withdraw: "Withdraw report",
    reopen: "Reopen referral",
  };
  const outcomes = {
    follow_up: "Follow-up planned",
    no_action: "No further action",
    clarify: "Clarification requested",
  };
  const btn = (r, k, id = "", style = "secondary") =>
    b(names[k], `consult-act:${r.id}:${k}:${id}`, style);
  const by = (id) => get("referral_reviews", id);
  const author = (r) =>
    `${r.recorded_by?.name || "Staff"} · ${new Date(r.created_at).toLocaleString()}`;
  function reportPanel(r, slot) {
    const x = by(slot.report_id),
      signature = by(slot.review_id),
      withdrawal = by(slot.withdrawal_id);
    if (!x) return notice("This report is unavailable.");
    const d = x.detail,
      doc = d.document,
      stored = doc && get("documents", doc.document_id),
      changed =
        doc && (!stored || stored.patient_id !== r.patient_id || stored.revision !== doc.revision);
    return `<section class="consult-report"><div>${line(`Report #${x.id} · ${d.author}`, `${d.report_date} · Entered by ${author(x)}`)}</div><p>${esc(d.summary)}</p>
   ${doc ? `<div>${line(doc.name, `File #${doc.document_id} · v${doc.revision}`)} ${changed ? help("File updated after entry") : `<a href="/api/documents/${stored.id}/file" data-document="${stored.id}" data-filename="${esc(stored.name)}">Download attached file</a>`}</div>` : ""}
   ${signature ? `<p>${line(outcomes[signature.detail.disposition], author(signature))}${esc(signature.note)}</p>` : ""}
   ${withdrawal ? `<p>${line("Report withdrawn", author(withdrawal))}${esc(withdrawal.note)}</p>` : !signature ? help(changed ? "Withdraw and replace this report before sign-off." : "Awaiting clinical review") : ""}
   ${canWrite() && !ended(r) && !withdrawal ? actions(!signature && !changed ? btn(r, "review", x.id, "") : "", btn(r, "withdraw", x.id)) : ""}</section>`;
  }
  function history(r) {
    return (
      r.events
        .slice()
        .reverse()
        .map((e) => {
          const x = by(e.review_id),
            d = x?.detail;
          let detail = "";
          if (x) {
            if (x.action === "request_service") detail = "Service #" + x.id + " · " + d.description;
            if (d.service_id)
              detail = "Service #" + d.service_id + " · " + (d.result || "reopened");
            if (x.action === "assign") detail = `${d.owner?.name || "Unassigned"} · ${d.priority}`;
            if (d.appointment_id)
              detail = `Appointment #${d.appointment_id} · ${time(d.start)} · ${d.provider}`;
            if (d.visit_date) detail = `${d.visit_date} · ${d.provider} · ${d.location}`;
            if (x.action === "report") detail = `Report #${x.id} · ${d.author}`;
            if (d.report_id && !d.service_id)
              detail = `Report #${d.report_id} · ${outcomes[d.disposition] || "withdrawn"}`;
          }
          return `<section class="work-event">${line(names[e.action] || e.status, `${e.recorded_by?.name || "Staff"} · ${new Date(e.recorded_at).toLocaleString()} · ${e.status}`)}${detail ? `<p>${esc(detail)}</p>` : ""}<p>${esc(e.note)}</p><small>Review date ${esc(e.previous_due_date)} → ${esc(e.due_date)}</small></section>`;
        })
        .join("") || notice("No updates recorded.")
    );
  }
  function detail(r) {
    const done = ended(r),
      incoming = r.direction === "incoming",
      v = visit(r),
      a = chartVisit(r),
      write = canWrite() && !done;
    const reports = r.followup?.reports || [];
    const openDate = started(r);
    return (
      toolbar(
        `Referral #${r.id}`,
        `${esc(patientName(r))} · ${esc(r.direction)} · ${esc(openDate)}`,
        actions(
          b("Back to list", "consult-board"),
          b("Chart referrals", "consult-chart"),
          b("Refresh", "refresh"),
        ),
      ) +
      panel(
        esc(labelFor(r)),
        `<div class="body">${help(hint(r))}${facts({
          "Recorded by": r.recorded_by?.name,
          Phone: r.phone,
          Tooth: r.tooth,
          Reason: r.reason,
          ...(r.origin
            ? {
                "From intake":
                  "#" + r.origin.form_id + " · " + r.origin.author + " · " + r.origin.received_on,
                "Referred teeth": r.origin.teeth.join(", ") || "Not specified",
              }
            : {}),
          Status: r.status,
          Decision: r.followup?.decision,
          Owner: ownerName(r),
          Priority: urgent(r) ? "Urgent" : "Normal",
          "Next review": done ? "" : r.due_date,
          "Last update": last(r),
        })}
       ${write ? actions(btn(r, "assign"), incoming && !v && !r.followup?.decision ? btn(r, "accept", "", "") + btn(r, "decline") : "", b("Log progress", `refer-progress:${r.id}`)) : canWrite() ? actions(btn(r, "reopen")) : ""}</div>`,
      ) +
      panel(
        "Consultation",
        `<div class="body">${line(visitLine(r), v?.appointment_id ? `Originally linked to #${v.appointment_id} · ${time(v.start)}` : incoming ? "Select an appointment for this chart." : "Outside visits do not reserve practice time.")}
    ${help(issue(r))}${actions(a ? b("View appointment", `consult-view:${a.id}`) : "", write ? btn(r, incoming ? "link" : "outside") : "", write && v ? btn(r, "unlink") : "")}</div>`,
      ) +
      (window.enamelConsultServices?.card(r) || "") +
      window.enamelIntakeFiles(r) +
      window.enamelSpecialist.replies(r) +
      (window.enamelConsultPacket?.card(r) || "") +
      panel(
        `Consult reports · ${reports.length}`,
        `<div class="body">${
          reports.length
            ? reports
                .slice()
                .reverse()
                .map((s) => reportPanel(r, s))
                .join("")
            : notice("No returned reports on file.")
        }</div>`,
        write ? btn(r, "report", "", "") : "",
      ) +
      panel("Referral history", `<div class="body">${history(r)}</div>`)
    );
  }
  function visitOption(a) {
    return [a.id, `#${a.id} · ${time(a.start)} · ${a.provider} · ${a.operatory} · ${a.status}`];
  }
  function input(r, key, ref) {
    const v = visit(r);
    switch (key) {
      case "assign":
        return (
          select(
            "owner_id",
            "Clinical owner",
            [["", "Unassigned"], ...staff().map((s) => [s.id, s.name])],
            r.followup?.owner?.id,
          ) + select("priority", "Follow-up priority", ["normal", "urgent"], r.followup?.priority)
        );
      case "outside":
        return (
          field(
            "visit_date",
            "Outside visit date",
            "date",
            v?.visit_date || localDate(),
            "required",
          ) +
          field("provider", "Outside provider", "text", v?.provider || r.contact, "required") +
          field(
            "location",
            "Visit location",
            "text",
            v?.location || r.directory?.organization || "",
            "required",
          ) +
          note(
            "This records information from another practice. It does not reserve an appointment here.",
          )
        );
      case "link":
        return (
          `<div class="wide">${select(
            "appointment_id",
            "Appointment",
            [
              ["", "Choose a visit"],
              ...related("appointments")
                .filter(active)
                .sort((a, b) => b.start.localeCompare(a.start))
                .map(visitOption),
            ],
            v?.appointment_id,
            "required",
          )}</div>` +
          note(
            "Link an existing visit or book one from Schedule first. A new link replaces the previous link in the worklist and preserves it in history.",
          )
        );
      case "unlink":
        return note(`${visitLine(r)}. The appointment itself will stay unchanged.`);
      case "report":
        return (
          field(
            "author",
            "Report author",
            "text",
            r.direction === "outgoing" ? r.contact : "",
            "required",
          ) +
          field(
            "report_date",
            "Report date",
            "date",
            localDate(),
            `max="${localDate()}" required`,
          ) +
          `<div class="wide">${select("document_id", "Chart document", [
            ["", "Transcription only"],
            ...related("documents")
              .slice()
              .reverse()
              .map((d) => [d.id, `#${d.id} · ${d.name} · v${d.revision}`]),
          ])}</div>` +
          field("summary", "Report summary", "textarea", "", "required")
        );
      case "review":
      case "withdraw": {
        const x = by(ref);
        if (!x || x.referral_id !== r.id) throw Error("Review the current report.");
        return (
          note(
            `Report #${x.id} · ${x.detail.author} · ${x.detail.report_date} · ${x.detail.summary}`,
          ) +
          (key === "review"
            ? select(
                "disposition",
                "Review outcome",
                [["", "Choose outcome"], ...Object.entries(outcomes)],
                "",
                "required",
              )
            : note(
                "This withdrawal stays on record with the original report and any signed review. Enter a correction separately.",
              ))
        );
      }
      case "decline":
        return note(
          "Declining removes the referral from active follow-up. Record why it is being declined.",
        );
      case "reopen":
        return note(
          "Reopening returns this referral to active follow-up and keeps the original decisions.",
        );
      default:
        return note("Accept this referral for clinical follow-up. Scheduling is a separate step.");
    }
  }
  function payload(key, d, ref) {
    switch (key) {
      case "assign":
        return { owner_id: +d.owner_id || null, priority: d.priority };
      case "outside":
        return { visit_date: d.visit_date, provider: d.provider, location: d.location };
      case "link":
        return snap(get("appointments", d.appointment_id));
      case "report": {
        const doc = get("documents", d.document_id);
        return {
          author: d.author,
          report_date: d.report_date,
          summary: d.summary,
          document: doc ? { document_id: doc.id, revision: doc.revision } : null,
        };
      }
      case "review":
        return { report_id: +ref, disposition: d.disposition };
      case "withdraw":
        return { report_id: +ref };
      default:
        return {};
    }
  }
  function record(r, key, fields, build, label = names[key]) {
    const request_id = requestId();
    dialog(
      label,
      note(`${patientName(r)} · ${labelFor(r)} · ${r.reason}`) +
        fields +
        field(
          "due_date",
          key === "decline" ? "Recorded review date" : "Next review",
          "date",
          r.due_date,
          "required",
        ) +
        field("note", "Reason or next step", "textarea", "", "required") +
        confirm(
          key === "review"
            ? "I reviewed this report and any attached file and approve the recorded outcome."
            : "I have verified the referral and this entry.",
        ),
      (d) =>
        api("consults/record", {
          patient_id: r.patient_id,
          referral_id: r.id,
          revision: r.revision,
          due_date: d.due_date,
          note: d.note,
          action: key,
          detail: build(d),
          confirm: true,
          request_id,
        }),
      label,
      true,
    );
  }
  const currentReferral = () => {
    const r = get("referrals", focus);
    return r?.patient_id === patientId ? r : null;
  };
  function draw() {
    const r = currentReferral();
    if (!r) focus = 0;
    return `<div class="consults">${r ? detail(r) : board()}</div>`;
  }
  function open(id) {
    const r = get("referrals", id);
    if (!r || !canSee()) throw Error("Refresh to review the selected referral.");
    focus = r.id;
    go("Inbox", title, r.patient_id);
  }
  section("Inbox", "Team tasks", title, draw, canSee);
  action("consult-open", open);
  action("consult-board", () => {
    focus = 0;
    go("Inbox", title);
  });
  action("consult-chart", () => {
    focus = 0;
    go("Chart", "Referrals");
  });
  action("consult-view", (id) => window.enamelCalendar.openVisit(+id, patientId));
  action("consult-act", (id, key, ref) => {
    const r = currentReferral();
    if (r?.id !== +id || !canWrite())
      throw Error("Reopen this referral before recording progress.");
    record(r, key, input(r, key, ref), (d) => payload(key, d, ref));
  });
  action("consult-filter", () => {
    const next = defaults();
    for (const k of Object.keys(next)) {
      const el = $(`#consult-options [name=${k}]`);
      if (!el.reportValidity()) return;
      next[k] = el.value.trim();
    }
    if (next.from && next.through && next.from > next.through)
      throw Error("The start must be on or before the end.");
    filters = next;
    page = 0;
    render();
  });
  action("consult-reset", () => {
    filters = defaults();
    page = 0;
    render();
  });
  action("consult-page", (n) => {
    page += +n;
    render();
  });
  action("consult-csv", () =>
    download("referral-follow-up", [columns, ...list().map(values)], "csv"),
  );
  action("consult-print", () =>
    paper(
      title,
      `<article class="consults"><h1>${title}</h1><p>${esc(stages[filters.show])} · ${esc(localDate())} · ${list().length} referrals · Staff copy</p>${results(list(), true)}</article>`,
    ),
  );
  function reset() {
    filters = defaults();
    focus = 0;
    page = 0;
  }
  window.addEventListener("enamel-logout", reset);
  $("#patient-select").addEventListener(
    "change",
    () => {
      focus = 0;
    },
    true,
  );
  window.enamelConsults = { open, status, record, ended, currentReferral };
})();

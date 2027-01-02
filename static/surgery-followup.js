"use strict";
(() => {
  const surgery = window.enamelSurgery;
  const { helpers, stages, read, write, timeline } = surgery;
  const {
    button: b,
    action,
    section,
    go,
    summary,
    notice,
    records: rows,
    select,
    byId: get,
    facts,
    dialog,
    confirm,
    check,
    note,
    requestId,
    paper,
    actions,
    role,
  } = workspace;
  const title = "Surgical follow-up";
  const { team, owners, contacts, contactSelect, chosenContact, appointment, bookingState } =
    window.enamelClinicalLinks;
  function status(c, d, records) {
    const log = records.filter((r) => r.departure_id === d?.id);
    const last = log.at(-1);
    const closed = last?.action === "close";
    const next = last?.next_date || (!closed && d?.follow_up_date) || "";
    const active = patient(c.patient_id)?.status === "active";
    const visit = bookingState(last?.visit, c.patient_id);
    const staff = last?.owner;
    const owner = team().find((p) => p.id === staff?.id);
    const state = !active
      ? "Inactive chart"
      : !d
        ? stages[c.stage]
        : closed
          ? "Follow-up closed"
          : staff && !owner
            ? "Reassign"
            : visit && visit !== "Booked"
              ? visit
              : last?.priority === "priority"
                ? "Priority"
                : next && next < localDate()
                  ? "Overdue"
                  : next === localDate()
                    ? "Due today"
                    : last?.action === "attempt"
                      ? "Try again"
                      : visit || (!next ? "Set follow-up" : "Planned");
    return {
      c,
      d,
      records,
      last,
      closed,
      next,
      visit,
      staff,
      active,
      state,
      due: next && next <= localDate(),
      late: next && next < localDate(),
      unsigned: d && c.stage !== "signed",
    };
  }
  function list() {
    const entries = rows("surgery_events"),
      old = new Set(entries.map((r) => r.supersedes_id));
    const departures = new Map(
      entries
        .filter((r) => r.action === "disposition" && !old.has(r.id))
        .map((r) => [r.case_id, r]),
    );
    const grouped = new Map();
    for (const r of rows("surgery_followups")) {
      if (!grouped.has(r.case_id)) grouped.set(r.case_id, []);
      grouped.get(r.case_id).push(r);
    }
    return rows("surgery_cases")
      .filter((c) => c.stage !== "cancelled")
      .map((c) => status(c, departures.get(c.id), grouped.get(c.id) || []));
  }
  const modes = {
    active: "Open work",
    follow: "Follow-up pending",
    today: "Due or overdue",
    priority: "Priority",
    unsigned: "Report unsigned",
    hold: "On hold",
    timing: "Procedure or recovery",
    closed: "Follow-up closed",
    all: "All cases",
  };
  const empty = () => ({ include: "active", q: "", owner: "", surgeon: "", through: "" });
  let filters = empty();
  window.addEventListener("enamel-logout", () => {
    filters = empty();
  });
  function filtered(items) {
    const matches = (r) => {
      switch (filters.include) {
        case "active":
          return !r.closed || r.unsigned;
        case "today":
          return r.due;
        case "follow":
          return r.d && !r.closed;
        case "priority":
          return r.last?.priority === "priority";
        case "unsigned":
          return r.unsigned;
        case "timing":
          return r.c.timing && !r.d;
        case "hold":
          return r.c.stage === "hold";
        case "closed":
          return r.closed;
        default:
          return true;
      }
    };
    const sortDay = (r) => r.next || r.c.visit_date;
    return items
      .filter(
        (r) =>
          matches(r) &&
          (!filters.owner || String(r.staff?.id || "none") === filters.owner) &&
          (!filters.surgeon || r.c.surgeon === filters.surgeon) &&
          (!filters.through || sortDay(r) <= filters.through) &&
          [patient(r.c.patient_id)?.name, r.c.site, r.c.procedure]
            .join(" ")
            .toLowerCase()
            .includes(filters.q.toLowerCase().trim()),
      )
      .sort(
        (a, b) =>
          Number(b.last?.priority === "priority") - Number(a.last?.priority === "priority") ||
          sortDay(a).localeCompare(sortDay(b)) ||
          a.c.id - b.c.id,
      );
  }
  function controls(r) {
    if (!r.active || !r.d || !role("admin", "clinician")) return "";
    return actions(
      b(r.closed ? "Reopen follow-up" : "Log follow-up", `postop:${r.c.id}`),
      r.last ? b("Correct follow-up", `postop:${r.c.id}:edit`) : "",
      !r.closed ? b("Book return", `postop-book:${r.c.id}`) : "",
    );
  }
  function history(r, print) {
    if (!r.records.length) return "";
    const prior = new Set(r.records.map((e) => e.supersedes_id));
    const signed = r.records
      .slice()
      .reverse()
      .map(
        (
          e,
        ) => `<section class="surgery-entry"><strong>#${e.id} · Disposition #${e.departure_id}${e.departure_id !== r.d?.id ? " · Previous disposition" : ""}${prior.has(e.id) ? " · Superseded" : ""}</strong>
 <p class="surgery-narrative">${esc(e.surgery_summary)}</p>
 ${e.supersedes_id ? `<p>Corrects #${e.supersedes_id} · ${esc(e.reason)}</p>` : ""}
 <small>${esc(e.recorded_by.name)} · ${esc(new Date(e.created_at).toLocaleString())}</small></section>`,
      )
      .join("");
    return print
      ? `<h3>Postoperative follow-up</h3>${signed}`
      : `<details class="surgery-entries"><summary>Follow-up history · ${r.records.length}</summary>${signed}</details>`;
  }
  function board(items, print) {
    if (!items.length) return notice("No matching surgical cases.");
    return table(
      ["Patient", "Visit", "Current work", "Owner", "Next step", ...(print ? [] : ["Actions"])],
      items.map((r) => {
        const c = r.c;
        const a = [
          `<b>${esc(patient(c.patient_id)?.name)}</b><br>Case #${c.id}`,
          `${esc(c.visit_date)}<br>${esc(c.surgeon)}`,
          `<b>${esc(r.state)}</b>${r.unsigned ? "<br>Report unsigned" : ""}`,
          esc(r.staff?.name || "Unassigned"),
          `${esc(r.next || "—")}<br>${esc(r.visit || (!r.d ? c.procedure : ""))}`,
        ];
        if (!print) a.push(actions(b("Open case", `postop-open:${c.id}`), controls(r)));
        return row(a);
      }),
    );
  }
  function draw() {
    const items = list(),
      selected = filtered(items);
    const surgeons = [...new Set(items.map((r) => r.c.surgeon))].sort();
    return (
      toolbar(
        title,
        "Surgical evaluations, unsigned reports and postoperative contact",
        b("Print list", "postop-print"),
      ) +
      summary([
        ["On hold", items.filter((r) => r.c.stage === "hold").length, "Evaluation"],
        ["Unsigned", items.filter((r) => r.unsigned).length, "After disposition"],
        ["Review due", items.filter((r) => r.due).length, "Through today"],
        ["Priority", items.filter((r) => r.last?.priority === "priority").length, "Follow-up"],
      ]) +
      `<div class="rcm-filters" id="postop-filters">${select("include", "Show", Object.entries(modes), filters.include)}${field("q", "Patient, procedure or site", "search", filters.q)}${select("owner", "Follow-up owner", [["", "All owners"], ["none", "Unassigned"], ...owners()], filters.owner)}${select("surgeon", "Surgeon", [["", "All surgeons"], ...surgeons], filters.surgeon)}${field("through", "Due or visit through", "date", filters.through)}${actions(b("Apply filters", "postop-filter", ""), b("Reset", "postop-filter:reset"))}</div>` +
      panel(`${selected.length} case${selected.length === 1 ? "" : "s"}`, board(selected, false))
    );
  }
  window.enamelWorkday?.source(
    "surgery",
    title,
    "Clinical",
    () =>
      list()
        .filter((r) => !r.closed || r.unsigned)
        .map((r) => ({
          id: r.c.id,
          pid: r.c.patient_id,
          label: r.unsigned ? "Unsigned operative report" : r.state,
          due: r.next,
          owner: r.staff,
          priority: r.last?.priority,
          action: `postop-open:${r.c.id}`,
        })),
    read,
  );
  section("Inbox", "Team tasks", title, draw, read);
  action("postop-filter", (reset) => {
    filters = reset
      ? empty()
      : Object.fromEntries(
          [...$("#postop-filters").querySelectorAll("input,select")].map((el) => [
            el.name,
            el.value,
          ]),
        );
    render();
  });
  action("postop-list", () => {
    filters = empty();
    go("Inbox", title);
  });
  action("postop-open", (id) => {
    const c = get("surgery_cases", id);
    if (!c) return;
    go("Chart", "Surgery", c.patient_id);
    $("#surgery-" + id)?.scrollIntoView({ block: "start" });
  });
  action("postop-print", () =>
    paper(
      title,
      `<article><h2>${title} · ${esc(localDate())}</h2><p>${esc(modes[filters.include])} · Staff use</p>${board(filtered(list()), true)}</article>`,
    ),
  );
  action("postop-book", async (id) => {
    const r = list().find((r) => r.c.id === Number(id));
    if (!r || !r.active || r.closed || !r.d || !role("admin", "clinician")) return;
    day = r.next > localDate() ? r.next : localDate();
    go("Schedule", "Appointments", r.c.patient_id);
    await act("appointment");
    if ($("#dialog").open && $("#fields [name=reason]"))
      $("#fields [name=reason]").value = "Follow-up visit";
  });
  const nav = helpers.nav,
    append = helpers.summary,
    print = helpers.print;
  const chart = (c) =>
    status(
      c,
      timeline.effective(c).find((e) => e.action === "disposition"),
      related("surgery_followups").filter((r) => r.case_id === c.id),
    );
  helpers.nav = () => (nav?.() || "") + b("Follow-up list", "postop-list");
  helpers.summary = (c, e, flags) => {
    const r = chart(c);
    return (
      append(c, e, flags) +
      (r.d
        ? `<section class="surgery-entries"><h3>Postoperative follow-up · ${esc(r.state)}</h3>${facts({ "Next date": r.next, Owner: r.staff?.name, Plan: r.last?.plan || r.d.follow_up, Visit: r.visit })}${controls(r)}</section>`
        : "") +
      history(r, false)
    );
  };
  helpers.print = (c) => print(c) + history(chart(c), true);
  action("postop", (id, mode) => {
    const r = list().find((r) => r.c.id === Number(id));
    if (!r?.d || !r.active) return;
    if (patientId !== r.c.patient_id) go("Inbox", title, r.c.patient_id);
    if (!write()) return;
    const { c, d, last } = r;
    const old = mode === "edit" ? last : null;
    const selections = contacts(c.patient_id);
    const ops =
      old?.action === "reopen" || (!old && r.closed)
        ? [["reopen", "Reopen follow-up"]]
        : [
            ["", "Choose action"],
            ["assign", "Assign follow-up"],
            ["attempt", "Contact attempted"],
            ["contact", "Reached patient or contact"],
            ["review", "Clinical review"],
            ["close", "Close follow-up"],
          ];
    const visits = related("appointments").filter(
      (v) =>
        v.id !== c.appointment_id && v.start >= d.at && !["broken", "cancelled"].includes(v.status),
    );
    const q = {
      case_id: c.id,
      patient_id: c.patient_id,
      identity: { name: current().name, dob: current().dob ?? null },
      revision: c.revision,
      departure_id: d.id,
      last_id: last?.id ?? null,
      supersedes_id: old?.id ?? null,
      request_id: requestId(),
    };
    const contact = old?.contact;
    const lost =
      contact &&
      !selections.some((v) => v.id === contact.id && v.permission === contact.permission);
    dialog(
      old ? "Correct postoperative follow-up" : "Postoperative follow-up",
      note(
        `${current().name} · ${c.procedure} · Disposition ${timeline.fmt(d.at)} · ${d.follow_up}. This records activity only and sends no messages.`,
      ) +
        select("activity", "Action", ops, old?.action || "", "required") +
        field(
          "at",
          "Activity time",
          "datetime-local",
          old?.at || timeline.local(),
          `required min="${d.at}" max="${timeline.local()}"`,
        ) +
        select(
          "owner_id",
          "Clinical owner",
          [["", "Choose owner"], ...owners()],
          last?.owner?.id || window.enamelStaff.id,
          "required",
        ) +
        `<div class="wide surgery-map" id="postop-contact">${select(
          "channel",
          "Channel",
          [
            ["", "Choose channel"],
            ["phone", "Telephone"],
            ["in_person", "In person"],
            ["video", "Video"],
            ["other", "Other"],
          ],
          old?.channel || "",
          "required",
        )}${contactSelect(selections, old?.contact)}
 ${lost ? note("The prior contact is no longer available. Review who was contacted.") : ""}<div class="wide">${check("verified", "I verified the contact, their authority and any applicable communication preferences.", "required")}</div></div>` +
        field(
          "notes",
          "Details or outcome",
          "textarea",
          old?.notes || "",
          "required maxlength=2500",
        ) +
        `<div class="wide surgery-map" id="postop-next">${select(
          "priority",
          "Priority",
          [
            ["normal", "Normal"],
            ["priority", "Priority"],
          ],
          last?.priority || "normal",
          "required",
        )}${field("next_date", "Next action date", "date", old?.next_date || (r.next >= localDate() ? r.next : ""), "required")}
 ${select("visit", "Return appointment", [["", "No linked appointment"], ...visits.map((v) => [v.id, `${timeline.fmt(v.start)} · ${v.provider} · ${v.status}`])], last?.visit?.id || "")}</div>` +
        field("plan", "Follow-up plan", "textarea", old?.plan || "", "maxlength=1500") +
        (old
          ? field("reason", "Reason for correction", "text", "", "required maxlength=1000")
          : "") +
        confirm("I reviewed the patient and follow-up details. Sign this entry."),
      async (values) => {
        const contact = ["contact", "attempt"].includes(values.activity),
          closed = values.activity === "close";
        const link = visits.find((v) => v.id === Number(values.visit));
        return api("surgery/followup", {
          ...q,
          action: values.activity,
          at: values.at,
          owner_id: Number(values.owner_id),
          contact: contact ? chosenContact(selections, values.contact) : null,
          verified: contact ? !!values.verified : null,
          channel: contact ? values.channel : null,
          priority: closed ? null : values.priority,
          next_date: closed ? "" : values.next_date,
          visit: !closed && link ? appointment(link) : null,
          notes: values.notes,
          plan: values.plan,
          reason: values.reason || "",
          confirm: !!values.confirm,
        });
      },
      "Sign follow-up",
      true,
    );
    const f = $("#form").elements;
    function refresh() {
      for (const [key, hide] of [
        ["postop-contact", !["contact", "attempt"].includes(f.activity.value)],
        ["postop-next", f.activity.value === "close"],
      ]) {
        const area = $("#" + key);
        area.hidden = hide;
        for (const el of area.querySelectorAll("select,input")) el.disabled = hide;
      }
      f.plan.required = f.activity.value !== "close";
      f.next_date.min = f.at.value.slice(0, 10);
    }
    f.activity.addEventListener("change", refresh);
    f.at.addEventListener("change", refresh);
    refresh();
  });
})();

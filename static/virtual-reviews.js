"use strict";
(() => {
  const {
    role,
    button: b,
    action,
    go,
    dialog,
    select,
    notice,
    facts,
    requestId,
    paper,
    actions,
    byId: get,
    records: rows,
    note,
    check,
    confirm,
  } = workspace;
  const edit = () => role("admin", "clinician");
  const read = () => edit() || role("read_only");
  const outcomes = {
    consulted: "Consultation held",
    interrupted: "Visit interrupted",
    reschedule: "Reschedule",
    no_contact: "No contact",
  };
  const types = {
    sign: "Consultation outcome",
    correct: "Correction",
    complete: "Follow-up completed",
  };
  const elapsed = (r) => date(r.created_at);
  function sessions(day) {
    const grouped = new Map();
    for (const e of rows("virtual_visit_events")) {
      if (day && e.scheduled_for.slice(0, 10) !== day) continue;
      if (e.event === "invited")
        grouped.set(e.id, { base: e, id: e.id, pid: e.patient_id, events: [], history: [] });
    }
    for (const e of rows("virtual_visit_events")) grouped.get(e.visit_id)?.events.push(e);
    for (const r of rows("virtual_visit_reviews")) grouped.get(r.visit_id)?.history.push(r);
    return Array.from(grouped.values())
      .reverse()
      .map((s) => {
        const last = s.history.sort((a, b) => a.id - b.id).at(-1),
          d = last?.review,
          a = get("appointments", s.base.appointment_id),
          usable =
            a &&
            a.patient_id === s.pid &&
            a.start === s.base.scheduled_for &&
            a.provider === s.base.provider;
        return {
          ...s,
          last,
          detail: d,
          usable,
          admitted: s.events.some((e) => e.event === "admitted"),
          ended: s.events.some((e) => e.event === "ended"),
          follow: last?.operation === "complete" ? null : d?.follow_up,
        };
      });
  }
  const lookup = (id) => sessions().find((s) => s.id === Number(id));
  const basics = (s) =>
    `${patient(s.pid).name} · #${s.pid} · ${s.base.scheduled_for.slice(0, 16).replace("T", " ")} · ${s.base.provider}`;
  const subtitle = (s) =>
    s.follow
      ? `${s.follow.owner.name} · Due ${s.follow.due}`
      : s.last?.operation === "complete"
        ? "Follow-up completed"
        : s.last
          ? "No further action"
          : "Awaiting review";
  const reviewHistory = (s) =>
    s.history
      .map((r) => {
        const v = r.review;
        return `<section class="vf-entry"><h3>${esc(types[r.operation])} · #${r.id}</h3>${facts({ "Signed by": r.recorded_by?.name, Recorded: elapsed(r), Outcome: outcomes[v.outcome], "Progress note": v.note_id ? `#${v.note_id}` : "", "Prior record": r.previous_id ? `#${r.previous_id}` : "", "Follow-up owner": v.follow_up?.owner.name, Due: v.follow_up?.due })}
   <p>${esc(v.summary)}</p>${v.follow_up ? `<p><strong>Follow-up</strong> ${esc(v.follow_up.instructions)}</p>` : ""}
   ${r.reason ? `<p><strong>${r.operation === "complete" ? "Result" : "Reason"}</strong> ${esc(r.reason)}</p>` : ""}</section>`;
      })
      .join("");
  function daily(day) {
    const all = sessions(day);
    if (!all.length) return "";
    return panel(
      "Consultation follow-up",
      table(
        ["Patient", "Room", "Outcome", "Next step", "Actions"],
        all.map((s) =>
          row([
            person(patient(s.pid)),
            `#${s.id} · ${esc(s.base.scheduled_for.slice(11, 16))}<small>${s.ended ? "Closed" : "No exit recorded"}</small>`,
            esc(outcomes[s.detail?.outcome] || "Unsigned"),
            esc(subtitle(s)),
            actions(
              edit() ? b(s.last ? "Correct outcome" : "Record outcome", `vf-review:${s.id}`) : "",
              s.follow && edit() ? b("Finish follow-up", `vf-closed:${s.id}`) : "",
              s.last ? b("View outcome", `vf-history:${s.id}`) : "",
              s.detail?.note_id
                ? b("Linked note", `pn-open:${s.pid}:${s.detail.note_id}`)
                : edit() && s.usable && s.admitted
                  ? b("Write progress note", `pn-visit:${s.base.appointment_id}`)
                  : "",
              b("Chart", `vf-chart:${s.id}`),
            ),
          ]),
        ),
      ),
    );
  }
  action("vf-chart", (id) => {
    const s = lookup(id);
    if (read() && s) go("Chart", "Chart & history", s.pid);
  });
  action("vf-history", (id) => {
    const s = lookup(id);
    if (!read() || !s?.last) return;
    paper(
      "Virtual visit outcome",
      `<article><h2>Virtual consultation · Room #${s.id}</h2><p>${esc(basics(s))}</p>
  ${facts({ Host: s.base.host_name, Admission: s.admitted ? "Confirmed" : "No admission", Exit: s.ended ? "Recorded" : "No exit recorded", "Illustrations opened": String(s.events.filter((e) => e.event === "opened").length), "Current status": subtitle(s) })}
  ${reviewHistory(s)}</article>`,
    );
  });
  function body(s, operation) {
    return {
      patient_id: s.pid,
      visit_id: s.id,
      previous_id: s.last?.id || null,
      request_id: requestId(),
      operation,
    };
  }
  action("vf-review", (id) => {
    const s = lookup(id);
    if (!s || !edit()) return;
    const old = s.detail,
      follow = s.follow,
      notes = s.usable
        ? rows("signed_notes").filter(
            (n) => n.patient_id === s.pid && n.appointment_id === s.base.appointment_id,
          )
        : [];
    const opts = Object.entries(outcomes).filter(([key]) =>
      s.admitted ? key !== "no_contact" : key !== "consulted",
    );
    const info = `Room #${s.id} · ${s.admitted ? "Visitor admitted" : "No admission"} · ${s.ended ? "Closed" : "No exit event. A room still in progress must close before signing."}`;
    const data = body(s, s.last ? "correct" : "sign");
    dialog(
      s.last ? "Correct virtual visit" : "Review virtual visit",
      note(basics(s)) +
        note(info) +
        (!s.usable
          ? note(
              "The original appointment changed. Review the consultation separately. Progress note links are unavailable.",
            )
          : "") +
        select(
          "outcome",
          "Visit outcome",
          [["", "Choose outcome"], ...opts],
          old?.outcome || "",
          "required",
        ) +
        select(
          "note_id",
          "Signed progress note",
          [
            ["", "No linked note"],
            ...notes.map((n) => [n.id, `#${n.id} · ${n.title || n.service_date} · ${n.provider}`]),
          ],
          old?.note_id || "",
        ) +
        field(
          "summary",
          "Consultation summary",
          "textarea",
          old?.summary || "",
          'required maxlength="4000"',
        ) +
        (s.last
          ? field("reason", "Reason for correction", "textarea", "", 'required maxlength="4000"')
          : "") +
        `<div class="wide">${check("follow", "Assign clinical follow-up", follow ? "checked" : "")}</div>
    <div class="wide vf-review-task" hidden>${select("owner_id", "Clinical owner", [["", "Choose owner"], ...window.enamelClinicalLinks.owners()], follow?.owner.id || window.enamelStaff.id)}
    ${field("due", "Due date", "date", follow?.due || localDate(), `min="${localDate()}"`)}
    ${field("instructions", "Follow-up instructions", "textarea", follow?.instructions || "", 'maxlength="4000"')}</div>` +
        note(
          "This entry leaves the appointment, progress notes, treatments and balance as they are.",
        ) +
        confirm("I reviewed the visit history and sign this outcome."),
      (d) =>
        api("virtual/review", {
          ...data,
          summary: d.summary,
          outcome: d.outcome,
          note_id: Number(d.note_id) || null,
          confirm: !!d.confirm,
          ...(s.last ? { reason: d.reason } : {}),
          follow: !!d.follow,
          ...(d.follow
            ? { owner_id: Number(d.owner_id), due: d.due, instructions: d.instructions }
            : {}),
        }),
      s.last ? "Sign correction" : "Sign outcome",
      true,
    );
    const flag = document.querySelector("#form [name=follow]"),
      task = document.querySelector(".vf-review-task");
    const show = () => {
      task.hidden = !flag.checked;
      for (const input of task.querySelectorAll("select,textarea,input")) {
        input.required = flag.checked;
        input.disabled = !flag.checked;
      }
    };
    flag.addEventListener("change", show);
    show();
  });
  action("vf-closed", (id) => {
    const s = lookup(id);
    if (!s?.follow || !edit()) return;
    const data = body(s, "complete");
    dialog(
      "Complete virtual follow-up",
      note(basics(s)) +
        note(subtitle(s)) +
        note(s.follow.instructions) +
        field("reason", "Follow-up result", "textarea", "", 'required maxlength="4000"') +
        confirm("I completed this follow-up and reviewed the result."),
      (d) => api("virtual/review", { ...data, reason: d.reason, confirm: !!d.confirm }),
      "Sign result",
    );
  });
  window.enamelWorkday?.source(
    "virtual",
    "Virtual follow-up",
    "Clinical",
    () =>
      sessions()
        .filter((s) => s.follow || (!s.last && s.admitted && s.ended))
        .map((s) => ({
          id: s.id,
          pid: s.pid,
          label: s.follow ? "Virtual follow-up" : "Unsigned virtual consultation",
          detail: s.follow?.instructions || s.base.provider,
          owner: s.follow?.owner || { id: s.base.host_id, name: s.base.host_name },
          due: s.follow?.due || s.base.scheduled_for.slice(0, 10),
          action: `vf-work:${s.id}`,
        })),
    read,
  );
  action("vf-work", (id) => {
    const s = lookup(id);
    if (!s || !read()) return;
    day = s.base.scheduled_for.slice(0, 10);
    go("Schedule", "Virtual visits", s.pid);
    document
      .querySelector(
        `[data-work="vf-${s.follow && edit() ? "closed" : s.last ? "history" : "review"}:${s.id}"]`,
      )
      ?.scrollIntoView({ block: "center" });
  });
  window.enamelVirtualReviews = { day: daily };
})();

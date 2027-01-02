"use strict";
(() => {
  const {
    button: b,
    action,
    dialog,
    note,
    check,
    confirm,
    notice,
    select,
    facts,
    byId: get,
  } = workspace;
  const {
    find,
    event,
    extensions,
    stages,
    updateKey,
    update,
    dateInput,
    ownerFields,
    assignment,
    reminder,
    dueInput,
  } = window.enamelPathology;
  const { next, detail, evidence, current, mine, resultButton } = extensions;
  const { contacts, contactSelect, chosenContact, appointment, bookingState } =
    window.enamelClinicalLinks;
  const { write, appointmentName } = window.enamelSurgery;
  Object.assign(stages, {
    attempted: "Try again",
    contacted: "Review follow-up",
    closed: "Follow-up complete",
  });
  const tool = (c, label, action, primary = false) =>
    b(label, `path-contact:${c.id}:${action}`, primary ? "" : "secondary");
  const links = (c) => c.followup || {};
  const lastPlan = (c) =>
    related("pathology_events")
      .filter((e) => e.case_id === c.id && e.contact_id === c.contact_id && e.action === "plan")
      .at(-1) || event(c.contact_id || c.attempt_id);
  const changed = (c) => {
    const { visit: v, referral: r } = links(c);
    const followup = v ? get("appointments", v.id) : null;
    const consult = r ? get("referrals", r.id) : null;
    return !!(
      (v &&
        (!followup ||
          v.start !== followup.start ||
          v.status !== followup.status ||
          v.provider !== followup.provider)) ||
      (r && (!consult || r.contact !== consult.contact || r.revision !== consult.revision))
    );
  };
  const complete = (c) => c.review_id && c.contact_id;
  extensions.next = (c) => {
    let html = "";
    if (c.review_id && current(c)) {
      if (complete(c)) {
        if (mine(c) && !changed(c)) html += tool(c, "Close follow-up", "close", true);
        html +=
          tool(c, "Update next step", "plan", changed(c)) +
          tool(c, "Retract contact", "retract_contact");
      } else
        html += tool(c, "Record contact", "communicate", true) + tool(c, "Log attempt", "attempt");
    }
    return html + next(c);
  };
  extensions.closed = (c) =>
    c.stage === "closed"
      ? `<div class="actions">${tool(c, "Reopen follow-up", "reopen")}${resultButton(c, "Amend report", "result")}${mine(c) ? resultButton(c, "Withdraw report", "withdraw") : ""}</div>`
      : "";
  const followupView = (c) => {
    const log = event(c.contact_id || c.attempt_id);
    if (!log) return "";
    const { visit: v, referral: r } = links(c);
    const closed = event(c.closure_id);
    const plan = lastPlan(c);
    return `<div class="pathology-report"><h3>${c.contact_id ? "Completed contact" : "Last attempt"} · #${log.id}</h3>
      ${facts({
        Recorded: log.at.replace("T", " "),
        Recipient: log.contact?.name || "Patient",
        Method: log.channel.replace("_", " "),
        "Recorded by": log.recorded_by?.name,
        "Return visit": v
          ? `#${v.id} · ${v.start.replace("T", " ")} · ${bookingState(v, c.patient_id)}`
          : null,
        "Outgoing referral": r ? `#${r.id} · ${r.contact}` : null,
      })}
      <p>${esc(log.notes)}</p><p><b>Next step</b><br>${esc(plan.plan)}</p>
      ${plan.id !== log.id ? `<p>Updated by ${esc(plan.recorded_by.name)} · ${esc(plan.notes)}</p>` : ""}
      ${
        closed
          ? `<h4>Closed by ${esc(closed.recorded_by.name)} · ${esc(closed.at.replace("T", " "))}</h4><p>${esc(closed.notes)}</p>`
          : changed(c)
            ? notice(
                "The return visit or referral changed. Review and update the next step before closing.",
              )
            : c.contact_id && !mine(c)
              ? notice(`Awaiting sign-off by ${c.owner.name}.`)
              : ""
      }
    </div>`;
  };
  extensions.detail = (c, o) => detail(c, o) + followupView(c);
  function selectLink(name, label, list, id, describe) {
    const gone = id && !list.some((r) => r.id === id);
    return select(
      name,
      label,
      [
        ...(gone ? [["", "Review the previous selection"]] : []),
        ["none", "None"],
        ...list.map((r) => [r.id, describe(r)]),
      ],
      gone ? "" : id || "none",
      "required",
    );
  }
  function communicate(c, op) {
    const key = updateKey(c);
    const attempt = op === "attempt";
    const revise = op === "plan";
    const previous = revise ? event(c.contact_id) : null;
    const people = contacts(c.patient_id);
    const visits = related("appointments")
      .filter(
        (v) =>
          !["cancelled", "broken"].includes(v.status) &&
          v.id !== c.appointment_id &&
          v.start >= (previous?.at || c.stage_at),
      )
      .sort((a, b) => a.start.localeCompare(b.start));
    const consults = related("referrals").filter(
      (r) => r.direction === "outgoing" && !["cancelled", "declined"].includes(r.status),
    );
    const desc = attempt
      ? "Log unsuccessful contact"
      : revise
        ? "Update next step"
        : "Record completed contact";
    dialog(
      desc,
      reminder(c, key) +
        note(`Report #${c.result_id} · Review #${c.review_id} · ${event(c.review_id).plan}`) +
        dateInput(c, revise ? "Update time" : "Contact time") +
        (revise
          ? ""
          : select(
              "channel",
              "Method",
              [
                ["", "Choose a method"],
                ["phone", "Phone"],
                ["in_person", "In person"],
                ["letter", "Letter"],
                ["portal", "Portal"],
                ["other", "Other"],
              ],
              "",
              "required",
            ) + contactSelect(people, null)) +
        (attempt
          ? ""
          : selectLink("visit", "Return visit", visits, links(c).visit?.id, appointmentName) +
            selectLink(
              "referral",
              "Outgoing referral",
              consults,
              links(c).referral?.id,
              (r) => `#${r.id} · ${r.contact} · ${r.specialty}`,
            )) +
        field(
          "notes",
          attempt ? "Attempt details" : revise ? "Reason for update" : "What was communicated",
          "textarea",
          "",
          "required maxlength=2000",
        ) +
        field(
          "plan",
          "Next step",
          "textarea",
          revise ? lastPlan(c).plan : "",
          "required maxlength=1500",
        ) +
        dueInput(attempt ? "Try again by" : "Next review date", localDate()) +
        (revise
          ? ""
          : check(
              "verified",
              attempt
                ? "I checked the intended recipient and attempted to reach them."
                : "I verified the recipient and communicated the reviewed result.",
              "required",
            )) +
        confirm("Sign this record of an outside action. No message will be sent."),
      async (d) => {
        const a = visits.find((v) => v.id === Number(d.visit));
        const r = consults.find((r) => r.id === Number(d.referral));
        const data = {
          ...evidence(c),
          contact_id: c.contact_id || null,
          due_date: d.due_date,
          plan: d.plan,
          visit: a ? appointment(a) : null,
          referral: r ? { id: r.id, contact: r.contact, revision: r.revision } : null,
        };
        if (!revise)
          Object.assign(data, {
            verified: !!d.verified,
            channel: d.channel,
            contact: chosenContact(people, d.contact),
          });
        await update(key, op, d, data);
      },
      attempt ? "Sign attempt" : revise ? "Sign next step" : "Sign contact",
      true,
    );
  }
  action("path-contact", (id, op) => {
    const c = find(id);
    if (c?.patient_id !== patientId || !write()) return;
    if (["attempt", "communicate", "plan"].includes(op)) return communicate(c, op);
    const key = updateKey(c);
    const done = op === "close",
      again = op === "reopen";
    dialog(
      done
        ? "Complete pathology follow-up"
        : again
          ? "Reopen pathology follow-up"
          : "Retract completed contact",
      reminder(c, key) +
        `<div class="wide">${followupView(c)}</div>` +
        dateInput(c, "Activity time") +
        (again ? ownerFields(c) : "") +
        (done ? "" : dueInput("Next contact due", localDate())) +
        field(
          "notes",
          done ? "Closure note" : "Reason",
          "textarea",
          "",
          "required maxlength=2000",
        ) +
        confirm(
          done
            ? "I checked the communication and follow-up for this report and accept closure."
            : "Retain the earlier record and return this case to the contact list.",
        ),
      (d) =>
        update(key, op, d, {
          ...evidence(c),
          ...(done
            ? { contact_id: c.contact_id, followup: c.followup, complete: !!d.confirm }
            : again
              ? { closure_id: c.closure_id, ...assignment(d), due_date: d.due_date }
              : { contact_id: c.contact_id, due_date: d.due_date }),
        }),
      done ? "Sign closure" : again ? "Sign reopening" : "Sign retraction",
      true,
    );
  });
})();

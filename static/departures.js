"use strict";
(() => {
  const {
    role,
    section,
    action,
    go,
    button: b,
    actions,
    dialog,
    confirm,
    note,
    notice,
    check,
    select,
    remote,
    records: rows,
    byId: get,
    requestId,
  } = workspace;
  const title = "Visit checkout",
    front = () => role("admin", "receptionist"),
    doctor = () => role("admin", "clinician"),
    finance = () => role("admin", "billing"),
    canBook = () => front() || doctor();
  const stages = {
    scheduled: "Expected",
    arrived: "Waiting",
    in_chair: "In chair",
    ready: "Ready",
    checkout: "At checkout",
    closed: "Checked out",
  };
  const labels = {
    phone: "Phone number",
    email: "Email address",
    visit: "Return visit",
    recare: "Unscheduled recall",
  };
  const actionLabel = {
    take: "Started checkout",
    release: "Returned to queue",
    finish: "Finished checkout",
    complete: "Completed visit",
    reopen: "Reopened checkout",
  };
  const outcomes = [
    ["follow_up", "Create follow-up task"],
    ["declined", "Patient declined"],
    ["elsewhere", "Handled elsewhere"],
    ["unneeded", "Not needed"],
  ];
  const nextLabel = (value) => new Map(outcomes).get(value) || "";
  let board = null,
    focus = 0,
    filter = "all",
    provider = "";
  window.addEventListener("enamel-logout", () => {
    board = null;
    focus = 0;
    filter = "all";
    provider = "";
  });
  const nonVisit = (x) => ["scheduled", "arrived", "in_chair"].includes(x.stage);
  const allowed = (x) => x.owner?.id === window.enamelStaff.id || role("admin");
  const getRow = (id) => {
    const v = board?.visits.find((x) => x.id === Number(id));
    if (!v || board.day !== day) throw Error("Refresh the visit list.");
    return v;
  };
  const item = (label, detail, controls = "", flavor = "") =>
    `<div class="dp-line ${flavor}"><div><b>${esc(label)}</b><small>${esc(detail)}</small></div>${controls}</div>`;
  const badgeFor = (x) => `<span class="dp-badge ${esc(x.stage)}">${esc(stages[x.stage])}</span>`;
  const link = (caption, v, where, area = "") =>
    b(caption, `jump:${where}:${v.patient_id}:${area}`);
  const event = (caption, v, kind, style = "secondary") =>
    b(caption, `dp-act:${v.id}:${kind}`, style);
  function choices(x) {
    if (board.day > board.today) return "";
    if (x.stage === "in_chair" && doctor() && board.day === board.today)
      return event("Review completion", x, "complete", "");
    if (x.stage === "ready" && front()) return event("Start checkout", x, "take", "");
    if (x.stage === "checkout" && front() && allowed(x))
      return actions(
        event("Return to queue", x, "release"),
        event("Finish checkout", x, "finish", ""),
      );
    if (x.stage === "closed" && role("admin")) return event("Reopen", x, "reopen");
    return "";
  }
  function history(x) {
    if (!x.history.length) return "";
    return `<details class="dp-events"><summary>Checkout history (${x.history.length})</summary>${x.history
      .toReversed()
      .map((e) => {
        const detail = Object.entries(e.decisions || {}).map(
          ([k, value]) => `${labels[k]} · ${nextLabel(value)}`,
        );
        if (e.dismissed) detail.push("Dismissal recorded");
        if (e.reason) detail.push(`Reason · ${e.reason.replaceAll("_", " ")}`);
        return `<div>${item(actionLabel[e.action], `${e.recorded_by.name} · ${date(e.at)}`)}${detail.map((text) => `<small>${esc(text)}</small>`).join("")}
       ${(e.task_ids || []).map((id) => `<small>Task #${id} · ${esc(get("tasks", id)?.status || "See inbox")}</small>`).join("")}</div>`;
      })
      .join("")}</details>`;
  }
  function services(c) {
    return (
      c.services
        .map((p) =>
          item(
            [p.code, p.description].filter(Boolean).join(" · "),
            [
              `#${p.id}`,
              p.tooth && "Tooth " + p.tooth,
              p.surfaces,
              p.provider,
              p.status === "completed" ? "Already complete" : "To complete",
            ]
              .filter(Boolean)
              .join(" · "),
            `<strong>${money(p.fee_cents)}</strong>`,
          ),
        )
        .join("") || `<p class="muted">No procedures are linked to this visit.</p>`
    );
  }
  function clinical(v) {
    const c = v.clinical;
    if (!c) return "";
    return `<section class="dp-group"><h4>Clinical handoff</h4>${services(c)}
    ${c.other_completed.length ? `<small>Other completed care on this date · ${esc(c.other_completed.map((id) => "#" + id).join(", "))}</small>` : ""}
    ${item("Signed notes & exams", `${c.linked_notes} linked to this appointment`, link("Notes", v, "Chart", "Progress notes"), !c.linked_notes ? "flag" : "")}
    ${item("Patient instructions", `${c.suggestions} to review · ${c.handouts} signed for this date`, link("Handouts", v, "Chart", "Patient instructions"), c.suggestions ? "flag" : "")}</section>`;
  }
  const paymentOutcomes = {
    received: "Patient payment recorded",
    no_balance: "No outstanding balance",
    benefits: "Awaiting benefits",
    installments: "Installment arrangement",
    later: "Collect later",
    declined: "Patient declined",
    not_due: "Payment not due today",
  };
  function billing(v) {
    const x = v.billing;
    if (!x) return "";
    const s = x.snapshot,
      total = Object.keys(s.claims).length;
    const status = x.reviewed
      ? `Reviewed by ${x.last.name} · ${date(x.last.at)} · ${paymentOutcomes[x.last.payment_outcome]}`
      : x.last
        ? "Account activity changed since review"
        : "Awaiting review";
    return `<section class="dp-group"><h4>Account review</h4><small>Activity for ${esc(s.day)} across this patient’s visits. The current balance includes prior dates.</small>
     <div class="dp-amounts">${[
       ["Day charges", s.charges],
       ["Net patient payments", s.payments],
       ["Current balance", s.balance],
     ]
       .map(
         ([title, value]) => `<div><small>${title}</small><strong>${money(value)}</strong></div>`,
       )
       .join("")}</div>
     ${s.missing_charges.length ? notice(`Review missing charges for ${s.missing_charges.map((id) => "#" + id).join(", ")}.`) : ""}
     ${item("Claims", s.unclaimed.length ? `${s.unclaimed.length} covered services without a claim` : s.covered ? `${total} claims linked to completed care` : "No coverage on file for this date", link("Unbilled", v, "Claims", "Unbilled"), s.unclaimed.length ? "flag" : "")}
     ${item("Receipt", s.walkouts.length ? `Saved walkouts · ${s.walkouts.map((id) => "#" + id).join(", ")}` : "No saved walkout for this date", finance() && board.day <= board.today ? b("Visit statement", `wo-open:${v.patient_id}:${board.day}`) : "")}
     ${item("Account", status, actions(link("Payments", v, "Finance", "Checkout"), finance() && !nonVisit(v) && board.day <= board.today && !x.reviewed ? event("Record review", v, "review") : ""), x.reviewed ? "done" : "")}
    </section>`;
  }
  function detail(x) {
    if (!x)
      return notice(
        focus < 0
          ? "No matching visit for the selected patient. Choose a visit from the list."
          : "No visits match this view.",
      );
    const todo = [!x.checks.phone ? "phone" : "", !x.checks.email ? "email" : ""].filter(Boolean);
    const next = x.next
      ? `${x.next.start.replace("T", " ").slice(0, 16)} · ${x.next.provider || "Office"}`
      : "No return visit booked";
    return `<div class="dp-detail" data-visit="${x.id}">
     <div class="dp-title"><div><small>${esc(`${x.start.slice(11, 16)} – ${x.end.slice(11, 16)} · ${x.provider} · ${x.operatory}`)}</small><h3>${esc(x.name)}</h3>
     ${badgeFor(x)}${x.owner ? ` <span>with ${esc(x.owner.name)}</span>` : ""}</div>${choices(x)}</div>
     <div class="dp-path">${[
       ["Arrived", x.arrived_at],
       ["Seated", x.seated_at],
       ["Completed", x.completed_at],
       ["Dismissed", x.dismissed_at],
     ]
       .map(
         ([label, time]) =>
           `<div class="${time ? "done" : ""}"><small>${label}</small><b>${time ? esc(new Date(time).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })) : "—"}</b></div>`,
       )
       .join("")}</div>
     ${nonVisit(x) ? `<div class="dp-callout">${x.stage === "in_chair" ? "Review linked treatment before completing this visit." : "Record arrival and seating from the waiting room."}${link("Waiting room", x, "Schedule", "Waiting room")}</div>` : ""}
     <section class="dp-group"><h4>Before the patient leaves</h4>
     ${item("Contact information", todo.length ? `Missing ${todo.join(" and ")}` : "Phone and email on file", canBook() ? b("Update contact", `dp-contact:${x.id}`) : "", todo.length ? "flag" : "done")}
     ${item("Return visit", next, canBook() ? b("Book visit", `dp-book:${x.id}`) : "", !x.next ? "flag" : "done")}
     ${x.due.map((r) => item(r.kind, `Recall due ${r.due_date}`, canBook() ? b("Book recall", `dp-book:${x.id}:${r.id}`) : "", "flag")).join("")}
     ${item("Recall schedule", `${x.scheduled_recalls} booked · ${x.due.length} unscheduled`, !role("billing") ? link("Recall center", x, "Schedule", "Recall center") : "")}
     </section>
     ${clinical(x)}${billing(x)}${history(x)}
     <div class="dp-foot">${actions(link("Patient overview", x, "Patients", "Overview"), link("Team tasks", x, "Inbox", "Team tasks"), vChart(x))}</div>
    </div>`;
  }
  function vChart(x) {
    return x.clinical ? link("Open chart", x, "Chart", "Chart & history") : "";
  }
  function queue(data) {
    board = data;
    const base = data.visits.filter(
      (v) =>
        tab !== "Schedule" ||
        (window.enamelOffice?.matches(get("appointments", v.id) || v) ?? true),
    );
    const providers = [...new Set(base.map((v) => v.provider).filter(Boolean))].sort();
    if (!providers.includes(provider)) provider = "";
    const subset = base.filter((v) => !provider || v.provider === provider);
    const list = subset.filter(
      (x) =>
        filter === "all" ||
        (filter === "working" && ["checkout", "ready"].includes(x.stage)) ||
        (filter === "review" && x.billing && !x.billing.reviewed && !nonVisit(x)) ||
        x.stage === filter,
    );
    if (focus < 0) {
      focus = list.find((v) => v.patient_id === -focus)?.id || focus;
    } else if (!list.some((v) => v.id === focus))
      focus =
        (
          list.find((v) => v.stage === "checkout" && v.owner?.id === window.enamelStaff.id) ||
          list.find((v) => v.stage === "ready") ||
          list.find((v) => v.stage === "in_chair") ||
          list[0]
        )?.id || 0;
    const selected = list.find((v) => v.id === focus);
    if (selected && selected.patient_id !== patientId) {
      if (!patient(selected.patient_id))
        return notice("A patient was added at another desk. Refresh the list.");
      go(tab, title, selected.patient_id);
      return "";
    }
    const stagesList = [
      ["all", "All visits"],
      ["working", "Ready or checking out"],
      ["in_chair", "In chair"],
      ["closed", "Checked out"],
    ];
    if (role("admin", "read_only", "billing"))
      stagesList.push(["review", "Awaiting account review"]);
    return `<div id="dp-work">
    <div id="dp-controls">${select("dp-filter", "Show", stagesList, filter)}${select("dp-provider", "Provider", [["", "All providers"], ...providers], provider)}</div>
    <div class="dp-split"><div class="dp-column"><div class="dp-count"><b>${list.length} visits</b><small>${subset.filter((v) => v.stage === "ready").length} ready</small></div>
    <div class="dp-queue" role="group" aria-label="Select visit">${list.map((x) => `<button type="button" class="dp-patient" data-work="dp-show:${x.id}" aria-pressed="${x.id === focus}"><span>${esc(x.start.slice(11, 16))}${badgeFor(x)}</span><b>${esc(x.name)}</b><small>${esc([x.provider, x.operatory].filter(Boolean).join(" · "))}</small></button>`).join("") || `<p class="muted">No visits</p>`}</div></div>
    ${detail(list.find((v) => v.id === focus))}</div></div>`;
  }
  $("#patient-select").addEventListener(
    "change",
    (e) => {
      if ($("#dp-work")) focus = -Number(e.target.value);
    },
    true,
  );
  function draw() {
    board = null;
    return `<div class="dp-page">${toolbar(title, "Review the visit, confirm next steps and close the front desk handoff.", actions(b("Today", "work-day:0"), `<input type="date" aria-label="Checkout date" id="dp-day" value="${esc(day)}">`, b("Refresh", "refresh")))}
    ${remote(`departures/day?day=${encodeURIComponent(day)}`, queue)}</div>`;
  }
  section("Schedule", "Appointments", title, draw);
  section("Finance", "Checkout", title, draw, () => role("admin", "read_only", "billing"));
  function repaint() {
    const view = $("#dp-work");
    if (view && board) view.outerHTML = queue(board);
  }
  action("dp-show", (id) => {
    focus = +id;
    repaint();
    const node = $(`[data-work="dp-show:${focus}"]`);
    node?.focus({ preventScroll: true });
    node?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });
  document.addEventListener("change", (e) => {
    const input = e.target;
    if (input.id === "dp-day" && input.value) {
      day = input.value;
      focus = 0;
      render();
      return;
    }
    if (!input.closest?.("#dp-controls")) return;
    if (input.name === "dp-filter") filter = input.value;
    if (input.name === "dp-provider") provider = input.value;
    repaint();
    $(`#dp-controls select[name="${input.name}"]`)?.focus();
  });
  action("dp-contact", (id) => {
    const x = getRow(id),
      p = patient(x.patient_id);
    if (!p || x.name !== p.name) throw Error("Refresh the patient details first.");
    dialog(
      `Contact details · ${p.name}`,
      field("phone", "Phone", "tel", p.phone, "maxlength=100") +
        field("email", "Email", "email", p.email, "maxlength=254") +
        note(
          "This updates only the phone and email on the chart. Communication permissions stay unchanged.",
        ) +
        confirm("I checked these details with the patient."),
      (d) =>
        api("departures/contact", {
          appointment_id: x.id,
          patient_id: p.id,
          expected: { phone: p.phone ?? null, email: p.email ?? null, name: p.name },
          phone: d.phone,
          email: d.email,
          confirm: !!d.confirm,
        }),
      "Update contact",
    );
  });
  action("dp-book", async (id, recall) => {
    const x = getRow(id);
    if (!patient(x.patient_id) || patient(x.patient_id).name !== x.name)
      throw Error("Refresh the patient list.");
    if (recall) {
      const r = get("recalls", recall);
      if (r?.status !== "due" || r.patient_id !== x.patient_id)
        throw Error("Refresh to check the recall.");
    }
    go("Schedule", title, x.patient_id);
    await act(recall ? `recall-schedule:${recall}` : "appointment");
    if (!recall && $("#dialog").open) {
      const next = dayOffset(localDate(), 1);
      $("#form").elements.start.value = next + "T09:00";
      $("#form").elements.end.value = next + "T10:00";
    }
  });
  function finishFields(x) {
    const staff = [
      ["", "Unassigned"],
      ...rows("team").map((p) => [p.id, `${p.name} · ${p.role.replaceAll("_", " ")}`]),
    ];
    return (
      note(
        `Check the remaining items with ${x.name}. Closing records the decisions below. Billing review and clinical follow-up remain separate.`,
      ) +
      x.missing
        .map((k) =>
          select(
            k,
            labels[k],
            [["", "Choose an outcome"], ...outcomes],
            "",
            "required data-dp-gap",
          ),
        )
        .join("") +
      (x.missing.length
        ? `<div id="dp-tasks" class="wide" hidden><p>One task per follow-up. Matching open tasks keep their date and assignee.</p>
       ${field("due_date", "Follow up on", "date", dayOffset(board.today, 1), `min="${board.today}" disabled required`)}
       ${select("assignee_id", "Assign follow-up", staff, "", "disabled")}</div>`
        : "") +
      (x.arrived_at && !x.dismissed_at && board.day === board.today
        ? `<div class="wide">${check("dismiss", "Record dismissal now", "checked")}</div>`
        : "") +
      confirm("I reviewed the visit and the remaining next steps.")
    );
  }
  function prompt(x, kind) {
    if (kind === "take")
      return [
        "Start checkout",
        note(
          "This visit will show your name at the front desk. Return it to the queue to hand off to a colleague.",
        ) + confirm("I’m taking responsibility for this checkout."),
      ];
    if (kind === "release")
      return [
        "Return to queue",
        note(`Currently assigned to ${x.owner?.name}.`) +
          confirm("Release this visit for another desk."),
      ];
    if (kind === "reopen")
      return [
        "Reopen checkout",
        select(
          "reason",
          "Reason",
          [
            ["", "Select reason"],
            ["patient_returned", "Patient returned"],
            ["missed_task", "Missed follow-up"],
            ["correction", "Correct checkout decisions"],
          ],
          "",
          "required",
        ) +
          note("Prior activity, attendance, open tasks and charges stay on file.") +
          confirm("Reopen the front desk review."),
      ];
    if (kind === "complete") {
      const c = x.clinical;
      return [
        "Complete visit",
        `<div class="wide dp-details">${services(c)}<h3>New charges · ${money(c.fees)}</h3></div>` +
          note(
            "Completion posts the linked procedures and charges. Already completed care stays as recorded. Later financial corrections require adjustments.",
          ) +
          confirm(`I verified all services completed for ${x.name} and the charges shown above.`),
      ];
    }
    if (kind === "review") {
      const s = x.billing.snapshot;
      return [
        "Record review",
        note(
          `Charges ${money(s.charges)} · Net patient payments ${money(s.payments)} · Current balance ${money(s.balance)}. Review the ledger and open claims. This step records no payment.`,
        ) +
          note(
            `${s.unclaimed.length} covered services without a claim · ${s.missing_charges.length} missing charges · ${s.walkouts.length} saved walkouts.`,
          ) +
          select(
            "payment_outcome",
            "Payment outcome",
            [
              ["", "Choose an outcome"],
              ...Object.entries(paymentOutcomes).filter(
                ([k]) =>
                  (k !== "received" || s.payments > 0) &&
                  (k !== "no_balance" || s.balance <= 0) &&
                  (k !== "benefits" || s.covered),
              ),
            ],
            "",
            "required",
          ) +
          confirm("I reviewed the account and any outstanding billing work."),
      ];
    }
    return ["Finish checkout", finishFields(x)];
  }
  action("dp-act", (id, kind) => {
    const x = getRow(id),
      key = requestId(),
      snapshot = board.day;
    const [title, fields] = prompt(x, kind);
    dialog(
      `${title} · ${x.name}`,
      fields,
      (d) => {
        const input = {
          appointment_id: x.id,
          patient_id: x.patient_id,
          action: kind,
          day: snapshot,
          digest: x.digest,
          request_id: key,
          confirm: !!d.confirm,
        };
        if (kind === "finish") {
          input.decisions = Object.fromEntries(x.missing.map((k) => [k, d[k]]));
          input.dismiss = !!d.dismiss;
          if (Object.values(input.decisions).includes("follow_up")) {
            input.due_date = d.due_date;
            input.assignee_id = Number(d.assignee_id) || null;
          }
        }
        if (kind === "reopen") input.reason = d.reason;
        if (kind === "review") input.payment_outcome = d.payment_outcome;
        return api("departures/update", input);
      },
      title,
      kind === "complete" || kind === "finish",
    );
    const box = $("#dp-tasks");
    if (box) {
      const choices = [...document.querySelectorAll("#form [data-dp-gap]")];
      for (const sel of choices)
        sel.onchange = () => {
          box.hidden = !choices.some((s) => s.value === "follow_up");
          for (const field of box.querySelectorAll("input,select")) field.disabled = box.hidden;
          $("#form").elements.confirm.checked = false;
        };
    }
  });
  action("dp-view", (id) => {
    const a = get("appointments", id);
    if (!a) return;
    day = a.start.slice(0, 10);
    filter = "all";
    provider = "";
    focus = a.id;
    go("Schedule", title, a.patient_id);
  });
})();

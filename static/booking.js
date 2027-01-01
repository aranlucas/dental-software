"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    records: rows,
    byId: get,
    dialog,
    notice,
    select,
    check,
    note,
    confirm,
    actions,
    go,
  } = workspace;
  const modes = {
    new: "New visit",
    recall: "Recall visit",
    move: "Reschedule visit",
    cancel: "Cancellation only",
  };
  const week = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  const allowed = () => role("admin", "clinician", "receptionist");
  let offer = null;
  window.addEventListener("enamel-logout", () => {
    offer = null;
  });
  const currentOffer = () => (offer?.patient_id === patientId ? offer : null);
  const openAppointments = () =>
    related("appointments")
      .filter(
        (a) => a.start.slice(0, 10) >= localDate() && a.status === "scheduled" && !a.arrived_at,
      )
      .sort((a, b) => a.start.localeCompare(b.start));
  function slotChoice(slot, index) {
    return `<label class="booking-slot"><input type="checkbox" data-book-index="${index}" aria-label="Offer ${esc(slot.start.replace("T", " "))}"><span>${esc(slot.start.slice(11))} – ${esc(slot.end.slice(11))}</span></label>`;
  }
  function review({ expected, plan }) {
    const days = new Map();
    expected.slots.forEach((s, index) => {
      const day = s.start.slice(0, 10);
      if (!days.has(day)) days.set(day, []);
      days.get(day).push(slotChoice(s, index));
    });
    const choices = Array.from(
      days.entries(),
      ([day, buttons]) =>
        `<div class="booking-day"><strong>${esc(new Date(day + "T12:00").toLocaleDateString([], { weekday: "short", month: "short", day: "numeric", year: "numeric" }))}</strong><div>${buttons.join("")}</div></div>`,
    ).join("");
    return panel(
      `${esc(modes[plan.mode])} · ${esc(expected.name)}`,
      `<div class="body">
 <div class="booking-review"><div><b>${esc(expected.label)}</b>
 <p>${esc(expected.current ? `Existing visit · ${expected.current.start.replace("T", " ")} · ${expected.current.provider}` : expected.due_date ? `Recall due ${expected.due_date}` : "New appointment")}</p>
 ${plan.mode !== "cancel" ? `<p>${esc(plan.provider)} · ${esc(plan.operatory)} · ${plan.duration} min</p>` : ""}</div>
 <div>${badge(`${plan.lead_hours} h notice`)} ${badge(expected.cancel ? "Cancellation allowed" : "Cancellation unavailable")}</div></div>
 ${plan.mode === "cancel" ? notice("This invitation only allows the patient to cancel the visit shown above.") : choices ? `<p>Select up to 36 times to share. Each opening is checked again at booking. No time is held.</p>${choices}` : notice("No available times in this range. Adjust the hours or resource selection and try again.")}
 <div class="booking-footer"><strong id="booking-count" role="status">${plan.mode === "cancel" ? "No rescheduling" : "0 times selected"}</strong>${actions(b("Change options", "booking-edit"), b("Clear", "booking-clear"), choices || plan.mode === "cancel" ? b("Review invitation", "booking-review", "") : "")}</div></div>`,
    );
  }
  function draw() {
    const p = current();
    if (!p) return notice("Choose a patient first.");
    if (!["active", "prospective"].includes(p.status || "active"))
      return notice("Booking invitations are available to active or prospective patients.");
    if (!currentOffer()) offer = null;
    const recalls = related("recalls").filter((r) => r.status === "due");
    return `<div class="booking-center">${toolbar("Patient booking", `${esc(p.name)} · Choose exactly what this patient can book or change through a local pass.`, b("Offer a visit", "booking-start:new", ""))}
 ${currentOffer() ? review(currentOffer()) : ""}
 ${panel(
   "Recall visits",
   recalls.length
     ? table(
         ["Recall", "Due", "Visit length", "Offer"],
         recalls.map((r) =>
           row([
             esc(r.kind),
             esc(r.due_date),
             r.recare ? `${r.recare.duration_minutes} min` : "Choose length",
             b("Offer recall times", `booking-start:recall:${r.id}`),
           ]),
         ),
       )
     : `<div class="body">${notice("This patient has no open recalls.")}</div>`,
   b("Recall center", "jump:Schedule:" + p.id + ":Recall center"),
 )}
 ${panel(
   "Upcoming visits",
   openAppointments().length
     ? table(
         ["Visit", "Provider", "Status", "Change options"],
         openAppointments().map((a) =>
           row([
             `<b>${esc(a.start.replace("T", " "))}</b><p>${esc(a.reason)}</p>`,
             `${esc(a.provider)}<p>${esc(a.operatory)}</p>`,
             badge(a.confirmation),
             actions(
               b("Offer a move", `booking-start:move:${a.id}`),
               b("Offer cancellation", `booking-start:cancel:${a.id}`),
             ),
           ]),
         ),
       )
     : `<div class="body">${notice("No future scheduled visits for this patient.")}</div>`,
 )}
 <div class="booking-help">${notice("The patient can take one action. A new pass replaces any prior pass or patient session. Use the Patient portal for forms and messages.")}${b("Patient portal", "jump:Inbox:" + p.id + ":Patient portal")}</div></div>`;
  }
  section("Schedule", "Appointments", "Patient booking", draw, allowed);
  function configure(mode, id, prior) {
    const epoch = window.enamelSessionEpoch,
      p = current();
    const a = ["move", "cancel"].includes(mode) ? get("appointments", id) : null;
    const r = mode === "recall" ? get("recalls", id) : null;
    const last = openAppointments()[0] || related("appointments").at(-1);
    const tomorrow = dayOffset(localDate(), 1);
    const from = prior?.from || (r?.due_date > tomorrow ? r.due_date : tomorrow);
    const duration = a
      ? (Date.parse(a.end + "Z") - Date.parse(a.start + "Z")) / 60000
      : r?.recare?.duration_minutes || prior?.duration || 30;
    const provider =
      a?.provider || prior?.provider || p.primary_provider || last?.provider || "Dr. Morgan";
    const room = a?.operatory || prior?.operatory || last?.operatory || "Room 1";
    const resource = (collection, name, label, value) => {
      const options = rows(collection)
        .filter((i) => i.active !== false)
        .map((i) => i.name);
      return options.length
        ? select(name, label, options, value, "required")
        : field(name, label, "text", value, "required maxlength=180");
    };
    const existing = a
      ? note(
          `Existing visit · ${a.start.replace("T", " ")} with ${a.provider} in ${a.operatory}. ${mode === "move" ? "The provider, room, length and linked treatment will stay the same." : "This invitation permits cancellation only."}`,
        )
      : r
        ? note(
            `Recall due ${r.due_date}. Only the public label entered here and approved openings will be shown. Planned procedure details stay private.`,
          )
        : "";
    dialog(
      `${modes[mode]} · ${p.name}`,
      existing +
        field(
          "label",
          "Patient-facing label",
          "text",
          prior?.label || (r ? "Recall visit" : "Dental visit"),
          "required maxlength=120",
        ) +
        field(
          "lead_hours",
          "Minimum notice (hours)",
          "number",
          prior?.lead_hours ?? 0,
          "required min=0 max=720",
        ) +
        (mode === "cancel"
          ? ""
          : field("from", "First date", "date", from, `min="${localDate()}" required`) +
            field(
              "through",
              "Last date",
              "date",
              prior?.through || dayOffset(from, 6),
              "required",
            ) +
            field("daily_start", "Hours from", "time", prior?.daily_start || "09:00", "required") +
            field("daily_end", "Hours through", "time", prior?.daily_end || "17:00", "required") +
            (!a
              ? resource("providers", "provider", "Provider", provider) +
                resource("operatories", "operatory", "Operatory", room)
              : "") +
            field(
              "duration",
              "Visit minutes",
              "number",
              duration,
              `required min=15 max=180 step=5${a || r?.recare ? " readonly" : ""}`,
            ) +
            select(
              "step",
              "Time between start options",
              [15, 20, 30, 45, 60].map((n) => [n, `${n} min`]),
              prior?.step || 30,
            ) +
            `<div class="wide booking-week">${week.map((day, i) => check(`day_${i}`, day, (prior?.weekdays || [0, 1, 2, 3, 4, 5, 6]).includes(i) ? "checked" : "")).join("")}</div>` +
            note(
              "Search up to 14 days within a year. Up to 84 available start times are spread across the dates. Review them before sharing.",
            ) +
            (a
              ? `<div class="wide">${check("cancel", "Also allow cancellation of this appointment", prior?.cancel ? "checked" : "")}</div>`
              : "")),
      async (d) => {
        const plan = {
          mode,
          source_id: Number(id) || null,
          lead_hours: +d.lead_hours,
          label: d.label,
          cancel: mode === "cancel" || !!d.cancel,
        };
        if (mode !== "cancel")
          Object.assign(plan, {
            from: d.from,
            through: d.through,
            daily_start: d.daily_start,
            daily_end: d.daily_end,
            provider: a?.provider || d.provider,
            operatory: a?.operatory || d.operatory,
            duration: +d.duration,
            step: +d.step,
            weekdays: week.map((_, i) => i).filter((i) => d["day_" + i]),
          });
        const expected = await api("booking/preview", { patient_id: p.id, plan });
        if (epoch === window.enamelSessionEpoch && p.id === patientId) {
          offer = { plan, expected, patient_id: p.id };
          render();
          window.scrollTo(0, 0);
        }
        return { skipReload: true };
      },
      mode === "cancel" ? "Preview cancellation" : "Find available times",
      true,
    );
  }
  action("booking-start", (mode, id) => configure(mode, id));
  action("booking-invite", (pid, id) => {
    go("Schedule", "Patient booking", Number(pid));
    configure("recall", id);
  });
  action("booking-edit", () => {
    const plan = currentOffer().plan;
    configure(plan.mode, plan.source_id, plan);
  });
  action("booking-clear", () => {
    offer = null;
    render();
  });
  const selected = () =>
    Array.from(document.querySelectorAll("[data-book-index]:checked"), (el) =>
      Number(el.dataset.bookIndex),
    );
  document.addEventListener("change", (e) => {
    if (e.target.hasAttribute("data-book-index"))
      $("#booking-count").textContent = `${selected().length} times selected`;
  });
  action("booking-review", () => {
    const p = current(),
      { plan, expected } = currentOffer(),
      indices = selected();
    if (plan.mode !== "cancel" && (!indices.length || indices.length > 36))
      throw Error("Choose between 1 and 36 times.");
    const epoch = window.enamelSessionEpoch;
    dialog(
      "Review booking invitation",
      note(
        `This replaces the current pass or session for ${p.name}. The patient can use it once for ${modes[plan.mode].toLowerCase()}. No messages will be sent.`,
      ) +
        (expected.current
          ? note(
              `Current visit · ${expected.current.start.replace("T", " ")} with ${expected.current.provider}`,
            )
          : "") +
        (indices.length
          ? `<div class="wide booking-confirm">${indices
              .map((n) => {
                const d = expected.slots[n];
                return `<p>${esc(d.start.replace("T", " "))} – ${esc(d.end.slice(11))} · ${esc(d.provider)} ${esc(d.location?.name || "")}</p>`;
              })
              .join("")}</div>`
          : "") +
        note(
          `Required notice · ${expected.lead_hours} hours. ${plan.cancel ? "Cancellation is allowed." : "Cancellation is unavailable."}`,
        ) +
        confirm("I verified the patient, visit and available actions."),
      async (d) => {
        const result = await api("portal/issue", {
          patient_id: p.id,
          form_ids: [],
          show_balance: false,
          booking: { plan, expected, selected: indices, confirm: !!d.confirm },
        });
        if (epoch === window.enamelSessionEpoch && p.id === patientId) {
          offer = null;
          $("#dialog").close();
          render();
          window.enamelPresentPass(result, p);
        }
        return { skipReload: true };
      },
      "Issue booking pass",
      true,
    );
  });
})();

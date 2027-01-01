"use strict";
(() => {
  const {
    role,
    section,
    records: rows,
    byId: get,
    action,
    button: b,
    dialog,
    notice,
    check,
    select,
    actions,
    note,
    requestId,
    paper,
    confirm,
  } = workspace;
  const edit = () => role("admin", "receptionist", "clinician"),
    visits = (g) =>
      g.appointment_ids
        .map((id) => get("appointments", id))
        .filter(Boolean)
        .sort((a, b) => a.start.localeCompare(b.start)),
    eligible = (a) => a.status === "scheduled" && !a.arrived_at && !a.seated_at,
    when = (a) => `${a.start.replace("T", " ")}–${a.end.slice(11)}`,
    household = () =>
      [
        current(),
        ...rows("patients").filter(
          (p) =>
            p.id !== patientId &&
            (p.guarantor_id || p.id) === (current().guarantor_id || patientId),
        ),
      ].filter((p) => ["active", "prospective"].includes(p.status)),
    description = (g) =>
      g.mode === "family"
        ? "Family booking"
        : `Every ${g.request.plan.every} ${g.request.plan.frequency.replace(/s$/, g.request.plan.every === 1 ? "" : "s")}`,
    label = (g) => `${description(g)} · #${g.id}`;
  const visitTable = (items, links = false) =>
    table(
      ["Patient", "Visit", "Time", "Provider / room", "Status", ...(links ? ["Action"] : [])],
      items.map((a) =>
        row([
          esc(patient(a.patient_id)?.name),
          esc(a.reason),
          esc(when(a)),
          `${esc(a.provider)}<br>${esc(a.operatory)}`,
          badge(a.status === "scheduled" ? a.confirmation : a.status),
          ...(links
            ? [edit() && eligible(a) ? btn("Reschedule", `reschedule:${a.id}`, "secondary") : ""]
            : []),
        ]),
      ),
    );
  function showGroup(g) {
    const list = visits(g),
      waiting = list.filter(eligible),
      omitted = g.request.expected.rows.filter((a) => a.skipped);
    return panel(
      esc(label(g)),
      `<div class="body group-meta">${waiting.length} scheduled · ${list.length} booked · ${esc(g.recorded_by?.name)}${omitted.length ? `<br>Omitted dates • ${omitted.map((a) => esc(a.start.slice(0, 10))).join(", ")}` : ""}</div>` +
        visitTable(list, true) +
        (g.events.length
          ? `<details class="body"><summary>Change history (${g.events.length})</summary>${g.events
              .slice()
              .reverse()
              .map(
                (e) =>
                  `<div class="work-event"><b>${e.action === "move" ? "Moved" : "Cancelled"} by ${esc(e.recorded_by?.name)}</b> · ${esc(date(e.recorded_at))}<p>${esc(e.note)}</p>${e.changes.map((a) => `<div>#${a.appointment_id} · ${esc(a.old_start.replace("T", " "))} → ${e.action === "move" ? esc(a.new_start.replace("T", " ")) : "cancelled"}</div>`).join("")}</div>`,
              )
              .join("")}</details>`
          : ""),
      actions(
        b("Itinerary", `grp-paper:${g.id}`),
        edit() && waiting.length ? b("Move or cancel", `grp-adjust:${g.id}`) : "",
      ),
    );
  }
  function draw() {
    if (!current()) return notice("Select a patient in the header to view group appointments.");
    const groups = rows("booking_groups")
      .filter((g) => visits(g).some((a) => a.patient_id === patientId))
      .reverse();
    const active = household().some((p) => p.id === patientId);
    return (
      toolbar(
        "Group booking",
        `${esc(current().name)} · Visits across all locations`,
        edit() && active
          ? b("Family visits", "grp-new:family") + b("Recurring visits", "grp-new:series", "")
          : "",
      ) +
      (groups.length
        ? groups.map(showGroup).join("")
        : panel(
            "Plan several visits together",
            `<div class="body group-options"><div><b>Recurring visits</b><p>Choose an interval and preview up to 52 appointments. Omit dates that don’t work before booking.</p></div><div><b>Family visits</b><p>Reserve consecutive or overlapping times for people with the same guarantor. Each visit can use a different provider and room.</p></div></div>`,
          ))
    );
  }
  section("Schedule", "Appointments", "Group booking", draw);
  action("grp-paper", (id) => {
    const g = get("booking_groups", id);
    paper(
      "Appointment itinerary",
      `<article><h1>Appointment itinerary</h1><p>${esc(label(g))}</p>${visitTable(visits(g).filter((a) => a.status === "scheduled"))}<p>Current as of ${esc(localDate())}. Please contact the practice if your plans change.</p></article>`,
    );
  });
  function reviewRows(report, mode) {
    if (report.action) {
      return (
        notice(
          `${report.action === "cancel" ? "Cancelling" : "Moving"} ${report.rows.length} visits · ${report.reason}`,
        ) +
        table(
          ["Patient", "Current visit", "After change"],
          report.rows.map((a) =>
            row([
              esc(a.name),
              esc(when(a.before)),
              a.status === "cancelled" ? badge("cancelled") : esc(when(a)),
            ]),
          ),
        )
      );
    }
    return (
      notice(
        `${report.available} available · ${report.issues} conflicts · ${report.rows.filter((a) => a.skipped).length} omitted`,
      ) +
      table(
        [
          "Patient",
          "When",
          "Provider / room",
          "Check",
          ...(mode === "series" ? ["Include or omit"] : []),
        ],
        report.rows.map((a) =>
          row([
            esc(a.name),
            esc(when(a)),
            `${esc(a.provider)} · ${esc(a.operatory)}`,
            a.issue
              ? `<strong class="grp-issue">${esc(a.issue)}</strong>`
              : badge(a.skipped ? "omitted" : "available"),
            ...(mode === "series"
              ? [
                  check(
                    `skip_${a.index}`,
                    `Omit ${a.start.slice(0, 10)}`,
                    a.skipped ? "checked" : "",
                  ),
                ]
              : []),
          ]),
        ),
      )
    );
  }
  function planDialog({ title, fields, build, base = "groups", mode, submit }) {
    const request_id = requestId(),
      editing = base !== "groups";
    let preview,
      dirty = 0;
    dialog(
      title,
      fields +
        `<div class="wide grp-controls">${b("Check schedule", "grp-preview")}<span role="status">Check the schedule before saving.</span></div><div class="wide grp-review" aria-live="polite"></div>` +
        confirm("I reviewed these visits and want to save them."),
      async (d) => {
        if (!preview || preview.dirty !== dirty || preview.report.issues)
          throw Error("Check the schedule again and resolve any conflicts.");
        const data = build(d);
        if (JSON.stringify(data) !== JSON.stringify(preview.data))
          throw Error("The plan changed. Check the schedule again.");
        await api(`${base}/${editing ? "change" : "book"}`, {
          plan: data,
          expected: preview.report,
          confirm: d.confirm === "on",
          ...(editing ? {} : { request_id }),
        });
      },
      submit,
      true,
    );
    const form = $("#form"),
      output = form.querySelector(".grp-review"),
      message = form.querySelector(".grp-controls span"),
      button = form.querySelector('[data-work="grp-preview"]'),
      confirmation = form.elements.confirm;
    const valid = (flag) => {
      confirmation.checked = false;
      confirmation.disabled = !flag;
      form.querySelector('button[type="submit"]').disabled = !flag;
    };
    valid(false);
    const signal = new AbortController();
    $("#dialog").addEventListener(
      "close",
      () => {
        signal.abort();
        if (!$("#dialog").open) form.querySelector('button[type="submit"]').disabled = false;
      },
      { once: true },
    );
    form.addEventListener(
      "input",
      (event) => {
        if (event.target === confirmation) return;
        dirty++;
        message.textContent = "Draft changed. Check the schedule again.";
        if (!event.target.name.startsWith("skip_")) output.replaceChildren();
        valid(false);
      },
      { signal: signal.signal },
    );
    button.addEventListener(
      "click",
      async () => {
        const epoch = window.enamelSessionEpoch,
          version = dirty;
        valid(false);
        if (!form.reportValidity()) return;
        $("#form-error").textContent = "";
        button.disabled = true;
        message.textContent = "Checking visits…";
        try {
          const data = build(Object.fromEntries(new FormData(form))),
            report = await api(`${base}/preview`, data);
          if (
            !output.isConnected ||
            signal.signal.aborted ||
            epoch !== window.enamelSessionEpoch ||
            dirty !== version
          )
            return;
          preview = { data, report, dirty };
          output.innerHTML = reviewRows(report, mode);
          message.textContent = report.issues
            ? "Resolve conflicts and recheck."
            : "Review the proposed visits below.";
          valid(!report.issues);
          output.scrollIntoView({ block: "nearest" });
        } catch (e) {
          if (output.isConnected && epoch === window.enamelSessionEpoch && dirty === version) {
            message.textContent = e.message;
            output.replaceChildren();
          }
        } finally {
          button.disabled = false;
        }
      },
      { signal: signal.signal },
    );
  }
  function member(p, i, family) {
    const k = p.id,
      providers = rows("providers").filter((r) => r.active !== false),
      rooms = rows("operatories").filter((r) => r.active !== false);
    const options = rows("visit_types")
      .filter((t) => t.active)
      .map((t) => [t.id, `${t.name} · ${t.minutes} min`]);
    return `<div class="wide grp-member">${i ? check(`include_${k}`, `Include ${p.name}`, `data-grp-member="${k}" checked`) : `<strong>${esc(p.name)}</strong>`}
<fieldset data-grp-fields="${k}" aria-label="${esc(p.name)}">${i ? `<div class="wide">${window.enamelPeople?.schedule(k) || ""}</div>` : ""}
${options.length ? select(`type_${k}`, "Visit type", [["", "Custom visit"], ...options], "", `data-grp-type="${k}"`) : ""}
${field(`reason_${k}`, "Reason", "text", "Dental visit", 'maxlength="500" required')}
${catalogField("providers", `provider_${k}`, "Provider", providers.find((r) => r.name === p.primary_provider)?.name || providers[0]?.name || p.primary_provider || "Dr. Morgan")}
${catalogField("operatories", `operatory_${k}`, "Room", rooms[0]?.name || "Room 1")}
${field(`duration_${k}`, "Duration (minutes)", "number", 30, 'min="5" max="720" step="5" required')}
${family ? field(`offset_${k}`, "Minutes after group start", "number", i * 30, 'min="0" max="1439" required') : ""}
</fieldset></div>`;
  }
  document.addEventListener("change", (e) => {
    const id = e.target.dataset.grpMember,
      key = e.target.dataset.grpType;
    if (id) $(`[data-grp-fields="${id}"]`).disabled = !e.target.checked;
    if (key) {
      const t = get("visit_types", e.target.value);
      if (!t) return;
      for (const [name, value] of Object.entries({
        duration: t.minutes,
        reason: t.reason,
        provider: t.provider,
        operatory: t.room,
      })) {
        if (value) $("#form").elements[`${name}_${key}`].value = value;
      }
    }
  });
  action("grp-new", (mode) => {
    const family = mode === "family",
      list = family ? household() : [current()];
    if (family && list.length < 2) {
      notify(
        "Choose a family with at least two active patients sharing a guarantor. Edit the guarantor in Patients.",
      );
      return;
    }
    const start = day > localDate() ? day : dayOffset(localDate(), 1);
    planDialog({
      title: family ? "Family visits" : "Recurring visits",
      mode,
      submit: "Book visits",
      fields:
        note(
          family
            ? "Offsets start at the group time. Visits may overlap only with available rooms and providers."
            : "Months use the original start day, or the last day in shorter months. Omit individual dates after checking.",
        ) +
        field(
          "first",
          "First start",
          "datetime-local",
          `${start}T09:00`,
          `min="${localDate()}T00:00" required`,
        ) +
        (family
          ? ""
          : field("every", "Repeat every", "number", 1, 'min="1" max="52" required') +
            select("frequency", "Interval", ["days", "weeks", "months"], "weeks") +
            field("count", "Visits", "number", 4, 'min="2" max="52" required')) +
        list.map((p, i) => member(p, i, family)).join("") +
        note("This reserves appointment time only. Link treatment separately on each visit."),
      build: (d) => ({
        mode,
        patient_id: patientId,
        start: d.first,
        ...(family ? {} : { frequency: d.frequency, every: +d.every, count: +d.count }),
        members: list
          .filter((p, i) => !i || d[`include_${p.id}`])
          .map(({ id }) => {
            const type = get("visit_types", d[`type_${id}`]);
            return {
              patient_id: id,
              provider: d[`provider_${id}`],
              operatory: d[`operatory_${id}`],
              duration: +d[`duration_${id}`],
              reason: d[`reason_${id}`],
              ...(family ? { offset: +d[`offset_${id}`] } : {}),
              ...(type ? { visit_type_id: type.id, type_revision: type.revision } : {}),
            };
          }),
        skipped: Object.keys(d)
          .filter((key) => key.startsWith("skip_"))
          .map((key) => +key.slice(5)),
      }),
    });
  });
  action("grp-adjust", (id) => {
    const group = get("booking_groups", id),
      available = visits(group).filter(eligible);
    planDialog({
      title: "Move or cancel visits",
      base: `groups/${id}`,
      submit: "Save group changes",
      fields:
        note(
          "Select visits to change. Moving a visit resets its confirmation. Cancellation keeps the appointment in the history.",
        ) +
        `<div class="wide grp-pick">${available.map((a) => check(`change_${a.id}`, `${patient(a.patient_id)?.name} · ${when(a)} · ${a.reason}`)).join("")}</div>` +
        select("operation", "Operation", [
          ["move", "Move by an interval"],
          ["cancel", "Cancel selected visits"],
        ]) +
        field("days", "Days to shift", "number", 0, 'min="-365" max="365" step="1" required') +
        field(
          "minutes",
          "Additional minutes",
          "number",
          0,
          'min="-1435" max="1435" step="5" required',
        ) +
        field("reason", "Reason for change", "textarea", "", "required maxlength=500"),
      build: (d) => ({
        patient_id: group.patient_id,
        revision: group.revision,
        action: d.operation,
        minutes: d.operation === "move" ? +d.days * 1440 + Number(d.minutes) : 0,
        appointment_ids: available.filter((a) => d[`change_${a.id}`]).map((a) => a.id),
        reason: d.reason,
      }),
    });
    $("#form").elements.operation.addEventListener("change", (e) => {
      for (const key of ["days", "minutes"])
        $("#form").elements[key].disabled = e.target.value === "cancel";
    });
  });
})();

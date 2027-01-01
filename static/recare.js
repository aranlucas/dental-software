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
    requestId,
    download,
    paper,
    summary,
    go,
  } = workspace;
  const write = () => role("admin", "clinician", "receptionist"),
    canReview = () => role("admin", "clinician"),
    types = () => rows("recare_types").filter((r) => r.status === "active");
  const active = (p) => ["active", "prospective"].includes(p?.status || "active");
  const root = (t) => t.root_id || t.id;
  const matching = (r, t) => r.kind.trim().toLowerCase() === t.name.trim().toLowerCase();
  const currentType = (r) => types().find((t) => matching(r, t));
  const existing = (t, pid) => {
    const list = rows("recalls").filter((r) => r.patient_id === pid && matching(r, t));
    return (
      list.find((r) => ["due", "scheduled"].includes(r.status)) ||
      list.filter((r) => r.status === "disabled").at(-1)
    );
  };
  const unit = (n, label) => (n ? `${n} ${label}${n === 1 ? "" : "s"}` : "");
  function interval(r) {
    return (
      [unit(r.interval_months, "month"), unit((r.recare || r).interval_days, "day")]
        .filter(Boolean)
        .join(" + ") || "One time"
    );
  }
  function endClock(duration) {
    const minutes = 9 * 60 + duration;
    return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
  }
  function booking(r) {
    const last = rows("appointments")
      .filter(
        (a) => a.patient_id === r.patient_id && a.status !== "cancelled" && a.status !== "broken",
      )
      .sort((a, b) => b.start.localeCompare(a.start))[0];
    const match = (kind, name) =>
      name && (!rows(kind).length || rows(kind).some((i) => i.active !== false && i.name === name))
        ? name
        : "";
    return {
      date: r.due_date > localDate() ? r.due_date : dayOffset(localDate(), 1),
      provider:
        match("providers", patient(r.patient_id)?.primary_provider) ||
        match("providers", last?.provider),
      operatory: match("operatories", last?.operatory),
    };
  }
  window.enamelRecare = { interval, endClock, booking };
  const tabNames = { queue: "Recall list", types: "Recall types", past: "Cycle history" };
  let screen = "queue",
    status = "due",
    kind = "",
    scope = "all",
    provider = "",
    from = "",
    through = "",
    generation = 0;
  const reset = () => {
    screen = "queue";
    status = "due";
    kind = provider = from = through = "";
    scope = "all";
    generation++;
  };
  window.addEventListener("enamel-logout", reset);
  function configured() {
    const all = rows("recare_types");
    return (
      panel(
        "Recall types",
        types().length
          ? table(
              ["Type", "Interval", "Procedure codes", "When completed", "Actions"],
              types().map((t) =>
                row([
                  `<b>${esc(t.name)}</b><p>${t.duration_minutes} min · ${rows("recalls").filter((r) => r.recare?.root_id === root(t) && ["due", "scheduled"].includes(r.status)).length} active</p>`,
                  esc(interval(t)),
                  esc(t.codes.join(", ") || "—"),
                  t.automatic ? "Automatic" : "Review only",
                  actions(
                    write() && current()
                      ? b("Use for patient", `cycle-link:${t.id}:${patientId}`)
                      : "",
                    canReview() ? b("Review changes", `cycle-sync:${t.id}`) : "",
                    role("admin")
                      ? b("Revise", `cycle-type:${t.id}`) + b("Archive", `cycle-archive:${t.id}`)
                      : "",
                  ),
                ]),
              ),
            )
          : `<div class="body">${notice("An administrator can add repeat intervals, visit lengths and procedure codes here. Single recalls can also be made from the recall list.")}</div>`,
        role("admin") ? b("New recall type", "cycle-type", "") : "",
      ) +
      (all.length > types().length
        ? `<details class="body"><summary>Archived or replaced versions</summary>${table(
            ["Type", "Status", "Interval", "Minutes", "Trigger codes"],
            all
              .filter((t) => t.status !== "active")
              .reverse()
              .map((t) =>
                row([
                  esc(t.name),
                  badge(t.status),
                  esc(interval(t)),
                  t.duration_minutes,
                  esc(t.codes.join(", ")),
                ]),
              ),
          )}</details>`
        : "")
    );
  }
  function history() {
    const records = rows("recare_events")
      .filter((e) => e.patient_id === patientId)
      .reverse();
    return panel(
      `Cycles · ${esc(current()?.name || "Choose a patient")}`,
      records.length
        ? table(
            ["Recorded", "Recall", "Reason", "Previous date", "Due date", "Details"],
            records.map((e) =>
              row([
                `${esc(date(e.created_at))}<p>${esc(e.recorded_by?.name)}</p>`,
                `${esc(e.kind)} · #${e.recall_id}`,
                badge(e.action),
                esc(e.before || "—"),
                esc(e.due_date),
                `${esc(interval(e.recare))}<p>${esc(e.note)}</p>${e.procedure_id ? `Procedure #${e.procedure_id}` : ""}`,
              ]),
            ),
          )
        : `<div class="body">${notice("No recall type changes for this patient.")}</div>`,
    );
  }
  const family = (p) => p?.guarantor_id || p?.id;
  function selection() {
    const filtered = rows("recalls").filter((r) => {
      const p = patient(r.patient_id);
      return (
        (!kind || r.kind === kind) &&
        (!status || r.status === status) &&
        (!provider || p?.primary_provider === provider) &&
        (scope === "all" ||
          (scope === "patient" && r.patient_id === patientId) ||
          (scope === "family" && family(p) === family(current()))) &&
        (!from || r.due_date >= from) &&
        (!through || r.due_date <= through)
      );
    });
    return filtered.sort((a, b) => a.due_date.localeCompare(b.due_date) || a.id - b.id);
  }
  const timeLabel = (r) => (r.status === "due" && r.due_date < localDate() ? "overdue" : r.status);
  const providerOptions = () =>
    [
      ...new Set(
        rows("patients")
          .map((p) => p.primary_provider)
          .filter(Boolean),
      ),
    ].sort();
  function filters() {
    const kinds = [...new Set(rows("recalls").map((r) => r.kind))].sort();
    return `<div class="cycle-filters">${select(
      "cy_scope",
      "Patients",
      [
        ["all", "All patients"],
        ["patient", "Selected patient"],
        ["family", "Selected family"],
      ],
      scope,
    )}
 ${select("cy_kind", "Type", [["", "All types"], ...kinds], kind)}
 ${select("cy_status", "Status", [["", "All statuses"], "due", "scheduled", "disabled", "completed"], status)}
 ${select("cy_provider", "Primary provider", [["", "All providers"], ...providerOptions()], provider)}
 ${field("cy_from", "Due from", "date", from)}${field("cy_through", "Due through", "date", through)}
 ${actions(b("Overdue", "cycle-overdue"), b("Next 30 days", "cycle-30"), b("Reset", "cycle-reset"))}</div>`;
  }
  function rowActions(r) {
    const writable = write() && active(patient(r.patient_id));
    const t = currentType(r);
    const edit = writable && ["due", "disabled"].includes(r.status);
    return actions(
      r.status === "due" && writable ? btn("Schedule", `recall-schedule:${r.id}`, "secondary") : "",
      r.status === "due" && writable
        ? b("Offer times", `booking-invite:${r.patient_id}:${r.id}`)
        : "",
      edit && t
        ? b(r.recare ? "Change cycle" : "Link type", `cycle-link:${t.id}:${r.patient_id}:${r.id}`)
        : "",
      edit ? btn("Edit recall", `recall-edit:${r.id}`, "secondary") : "",
      edit
        ? r.status === "disabled"
          ? btn("Reactivate", `recall-enable:${r.id}`, "secondary")
          : btn("Disable", `recall-disable:${r.id}`, "secondary")
        : "",
      r.status === "due" && writable ? b("Log contact", `contact:${r.patient_id}::recall`) : "",
      r.appointment_id ? b("Visit", `cycle-visit:${r.appointment_id}`) : "",
      b("Patient", `jump:Patients:${r.patient_id}:Overview`),
    );
  }
  function contact(r) {
    const last = rows("communications")
      .filter((i) => i.recall_id === r.id)
      .at(-1);
    return last
      ? `${esc(date(last.created_at))}<p>${esc(last.channel)} · ${esc(last.outcome)}</p>`
      : "—";
  }
  function listPage() {
    const filtered = selection(),
      today = localDate(),
      due = filtered.filter((r) => r.status === "due");
    const stats = summary([
      ["Showing", filtered.length, `${new Set(filtered.map((r) => r.patient_id)).size} patients`],
      ["Overdue", due.filter((r) => r.due_date < today).length, "Due before today"],
      [
        "Next 30 days",
        due.filter((r) => r.due_date >= today && r.due_date <= dayOffset(today, 30)).length,
        "Not yet booked",
      ],
      ["Protected", due.filter((r) => r.recare?.protect).length, "Manual date holds"],
    ]);
    const list = filtered.length
      ? table(
          ["Patient", "Recall", "Due", "Last reminder", "Actions"],
          filtered.map((r) => {
            const p = patient(r.patient_id);
            return row([
              `${person(p)}<p>${esc(p.primary_provider || "Unassigned")}</p>${!active(p) ? badge(p.status) : ""}`,
              `<b>${esc(r.kind)}</b><p>${esc(interval(r))}</p>${r.recare ? `<span>${r.recare.duration_minutes} min ${r.recare.custom ? " · Custom" : ""}</span>${r.recare.last_date ? `<p>Last ${esc(r.recare.last_date)}</p>` : ""}` : ""}`,
              `<time>${esc(r.due_date)}</time><p>${badge(timeLabel(r))}</p>${r.recare?.protect ? badge("protected") : ""}`,
              contact(r),
              rowActions(r),
            ]);
          }),
        )
      : `<div class="body">${notice("No recalls match. Check the filters or add a patient recall.")}</div>`;
    return (
      filters() +
      stats +
      panel(
        "Recall list",
        list,
        filtered.length
          ? actions(b("Print list", "cycle-print"), b("Export CSV", "cycle-export"))
          : "",
      )
    );
  }
  function draw() {
    generation++;
    return `<div class="cycle-center">${toolbar("Recall center", "Review repeat visits, completion dates and due dates.", write() && current() ? actions(btn("One-time recall", "recall", "secondary"), types().length ? b("Enroll patient", "cycle-pick", "") : role("admin") ? b("Add a type", "cycle-type", "") : "") : "")}
 <div class="cycle-tabs">${Object.entries(tabNames)
   .map(([key, label]) =>
     key === "past" && !role("admin", "clinician", "read_only")
       ? ""
       : b(
           label,
           `cycle-stage:${key}`,
           screen === key ? "" : "secondary",
           `aria-pressed="${screen === key}"`,
         ),
   )
   .join("")}</div>
 ${screen === "queue" ? listPage() : screen === "types" ? configured() : history()}</div>`;
  }
  section("Schedule", "Appointments", "Recall center", draw, () =>
    role("admin", "clinician", "read_only", "receptionist"),
  );
  action("cycle-stage", (key) => {
    screen = key;
    render();
  });
  action("cycle-reset", () => {
    reset();
    render();
  });
  action("cycle-overdue", () => {
    from = "";
    through = dayOffset(localDate(), -1);
    status = "due";
    render();
  });
  action("cycle-30", () => {
    from = localDate();
    through = dayOffset(from, 30);
    status = "due";
    render();
  });
  action("cycle-visit", (id) => {
    const a = get("appointments", id);
    day = a.start.slice(0, 10);
    go("Schedule", "Appointments", a.patient_id);
  });
  document.addEventListener("change", (event) => {
    const el = event.target;
    if (!el.closest(".cycle-filters")) return;
    if (el.name === "cy_status") status = el.value;
    else if (el.name === "cy_scope") scope = el.value;
    else if (el.name === "cy_kind") kind = el.value;
    else if (el.name === "cy_provider") provider = el.value;
    else if (el.name === "cy_from") from = el.value;
    else if (el.name === "cy_through") through = el.value;
    else return;
    render();
  });
  function exportData() {
    const headers = [
      "Patient",
      "Provider",
      "Type",
      "Last service",
      "Due",
      "Status",
      "Interval",
      "Visit length (min)",
      "Appointment",
    ];
    const records = selection().map((r) => {
      const p = patient(r.patient_id);
      return [
        p.name,
        p.primary_provider,
        r.kind,
        r.recare?.last_date,
        r.due_date,
        r.status,
        interval(r),
        r.recare?.duration_minutes,
        get("appointments", r.appointment_id)?.start,
      ];
    });
    return [headers, ...records];
  }
  action("cycle-export", async () => download("recall-list", exportData(), "csv"));
  action("cycle-print", () => {
    const [header, ...lines] = exportData();
    paper(
      "Recall list",
      `<article><h2>Recall list</h2><p>${esc(localDate())} · ${lines.length} recalls</p>${table(
        header.slice(0, 7),
        lines.map((r) => row(r.slice(0, 7).map(esc))),
      )}</article>`,
    );
  });
  function settings(t) {
    return (
      field(
        "interval_months",
        "Months",
        "number",
        t?.interval_months ?? 6,
        "required min=0 max=120",
      ) +
      field(
        "interval_days",
        "Additional days",
        "number",
        t?.interval_days ?? 0,
        "required min=0 max=366",
      ) +
      field(
        "duration_minutes",
        "Visit length (minutes)",
        "number",
        t?.duration_minutes ?? 45,
        "required min=15 max=180 step=5",
      )
    );
  }
  const numbers = (d) => ({
    interval_months: +d.interval_months,
    interval_days: +d.interval_days,
    duration_minutes: +d.duration_minutes,
  });
  action("cycle-type", (id) => {
    const t = get("recare_types", id),
      request = requestId();
    dialog(
      t ? "Revise recall type" : "New recall type",
      note(
        "Add months first, stopping at the end of a shorter month. Days are added afterward. Enter 0 months to use days alone.",
      ) +
        field(
          "name",
          "Type name",
          "text",
          t?.name || "",
          `required maxlength=80${t ? " readonly" : ""}`,
        ) +
        settings(t) +
        field(
          "codes",
          "Procedure codes (separate with commas or spaces)",
          "textarea",
          t?.codes.join(", ") || "",
          "maxlength=3300",
        ) +
        `<div class="wide">${check("automatic", "Create or advance recalls when matching procedures are completed", t?.automatic ? "checked" : "")}</div>` +
        note(
          "This applies to new completions. Use Review changes for earlier services or to update existing patients. Booked, disabled and protected recalls stay unchanged.",
        ),
      async (d) => {
        await api("recare/types", {
          name: d.name,
          ...numbers(d),
          codes: d.codes
            .trim()
            .split(/[,\s]+/)
            .filter(Boolean),
          automatic: !!d.automatic,
          request_id: request,
          previous_id: t?.id ?? null,
          revision: t?.revision ?? null,
        });
        screen = "types";
      },
      "Save recall type",
      true,
    );
  });
  action("cycle-archive", (id) => {
    const t = get("recare_types", id);
    dialog(
      "Archive recall type",
      note(
        `Stop new automatic triggers for ${t.name}. Patients already enrolled keep their repeat schedule and saved interval.`,
      ) + field("note", "Reason", "textarea", "", "required maxlength=700"),
      async (d) => api(`recare/types/${id}/archive`, { revision: t.revision, note: d.note }),
      "Archive type",
    );
  });
  action("cycle-pick", () => {
    if (!current()) return;
    const choices = types().map(
      (t) =>
        `<div class="cycle-choose"><div><b>${esc(t.name)}</b><p>${esc(interval(t))} · ${t.duration_minutes} min</p></div>${b("Choose", `cycle-link:${t.id}:${patientId}`)}</div>`,
    );
    dialog(
      "Choose recall type",
      note(`Select a type for ${current().name}.`) + `<div class="wide">${choices.join("")}</div>`,
      async () => ({ skipReload: true }),
      "Cancel",
    );
  });
  action("cycle-link", (typeId, id, recordId) => {
    const t = get("recare_types", typeId),
      pid = Number(id),
      p = patient(pid);
    if (!p || !active(p)) throw Error("Choose an active patient.");
    const r = existing(t, pid);
    if (recordId && r?.id !== Number(recordId))
      throw Error("Open the current recall for this patient.");
    if (r?.status === "scheduled")
      throw Error("This recall is already scheduled. Open the visit in the schedule first.");
    const form = r?.recare || t;
    dialog(
      `${r ? "Update" : "Enroll"} · ${p.name}`,
      note(
        `${t.name} · ${r?.status === "disabled" ? "This will reactivate a disabled recall. " : r ? `Editing the current recall due ${r.due_date}. ` : ""}Keep an explicit due date or leave it blank to calculate from the last service.`,
      ) +
        field("last_date", "Last service", "date", form.last_date || "", `max="${localDate()}"`) +
        field("due_date", "Due date override", "date", r?.due_date || "") +
        settings(form) +
        `<div>${b("Use type defaults", "cycle-defaults:" + t.id)}</div><div class="wide cycle-date" id="cycle-date" aria-live="polite"></div>` +
        `<div class="wide">${check("protect", "Protect this due date from automatic triggers and batch changes", r?.recare?.protect ? "checked" : "")}</div>` +
        field("note", "Reason or source", "textarea", "", "required maxlength=800"),
      async (d) => {
        await api("recare/enroll", {
          type_id: t.id,
          patient_id: pid,
          recall_id: r?.id ?? null,
          revision: r?.revision ?? null,
          ...numbers(d),
          last_date: d.last_date,
          due_date: d.due_date,
          protect: !!d.protect,
          note: d.note,
        });
        reset();
      },
      "Save enrollment",
      true,
    );
    previewDate();
  });
  function previewDate() {
    const out = $("#cycle-date");
    if (!out) return;
    const el = $("#form").elements;
    let target = el.due_date.value;
    const starts = el.last_date.value;
    if (!target && starts) {
      const d = new Date(starts + "T00:00:00Z");
      const day = d.getUTCDate();
      d.setUTCDate(1);
      d.setUTCMonth(d.getUTCMonth() + Number(el.interval_months.value) + 1);
      d.setUTCDate(0);
      d.setUTCDate(Math.min(day, d.getUTCDate()) + Number(el.interval_days.value));
      if (Number.isFinite(d.valueOf())) target = d.toISOString().slice(0, 10);
    }
    out.textContent = target ? `Next due date · ${target}` : "Enter a last service or due date.";
  }
  $("#form").addEventListener("input", previewDate);
  action("cycle-defaults", (id) => {
    const t = get("recare_types", id);
    for (const k of ["interval_months", "interval_days", "duration_minutes"])
      $("#form").elements[k].value = t[k];
    if ($("#form").elements.last_date.value) $("#form").elements.due_date.value = "";
    previewDate();
  });
  action("cycle-sync", async (id) => {
    const epoch = window.enamelSessionEpoch,
      gen = generation,
      type = get("recare_types", id),
      key = requestId();
    const data = await api("recare/preview", { type_id: type.id });
    if (epoch !== window.enamelSessionEpoch || gen !== generation || !$(".cycle-center")) return;
    const list = data.suggestions;
    const suggestions = list.length
      ? table(
          ["Apply", "Review", "Last service", "Current due", "New due"],
          list.map((item, i) =>
            row([
              check(`apply_${i}`, `${item.name}`),
              badge(item.action),
              esc(item.last_date),
              esc(item.previous_due || "—"),
              `<b>${esc(item.due_date)}</b><p>${esc(interval(item.recare))}</p>`,
            ]),
          ),
        )
      : notice("There are no changes to apply.");
    const skipped = data.excluded.length
      ? `<details><summary>Excluded (${data.excluded.length})</summary>${table(
          ["Patient", "Reason"],
          data.excluded.map((i) => row([esc(patient(i.patient_id)?.name), esc(i.reason)])),
        )}</details>`
      : "";
    dialog(
      `Review changes · ${type.name}`,
      note(
        "The most recent matching service sets the next due date. Choose up to 100 patients. Review changes before applying them. Patient-specific intervals are retained.",
      ) +
        `<div class="wide cycle-compare">${suggestions}${skipped}</div>` +
        (list.length ? confirm("I reviewed the selected services and dates.") : ""),
      async (d) => {
        if (!list.length) return { skipReload: true };
        const chosen = list.filter((_, i) => d["apply_" + i]);
        if (!chosen.length || chosen.length > 100)
          throw Error("Choose between 1 and 100 patients.");
        await api("recare/apply", {
          request_id: key,
          type_id: type.id,
          rows: chosen,
          confirm: !!d.confirm,
        });
        reset();
        kind = type.name;
      },
      list.length ? "Apply selected" : "Close",
      true,
    );
  });
})();

"use strict";
(() => {
  const {
    role,
    section,
    records,
    byId: get,
    button: b,
    actions,
    action,
    dialog,
    select,
    notice,
    confirm,
    requestId,
    go,
  } = workspace;
  const clinic = () => role("admin", "clinician");
  const capable = () => clinic() || role("read_only");
  const canSchedule = () => clinic() || role("receptionist");
  const title = "Visit sequences";
  const sequenceRoot = (x) => x.root_id || x.id;
  function plans() {
    const map = new Map();
    for (const r of records("visit_sequences")) map.set(sequenceRoot(r), r);
    return Array.from(map.values()).reverse();
  }
  const pending = (v) => ["planned", "unscheduled"].includes(v.status);
  function excluded() {
    const assigned = new Set();
    const add = (v) => (v.procedure_ids || []).forEach((id) => assigned.add(id));
    related("appointments")
      .filter((a) => !["cancelled", "broken"].includes(a.status))
      .forEach(add);
    related("appointment_queue")
      .filter((q) => pending(q) || q.status === "scheduled")
      .forEach(add);
    related("recalls")
      .filter((r) => r.status !== "completed")
      .forEach(add);
    return assigned;
  }
  function available(item = null) {
    const skip = excluded();
    const list = related("procedures").filter(
      (p) => ["planned", "accepted"].includes(p.status) && !skip.has(p.id),
    );
    if (!item) return list;
    return item.options[item.selected_option].lines
      .map((line) => {
        const s = list.find((p) => p.id === line.procedure_id && p.status === "accepted");
        return s && { ...s, phase: line.phase };
      })
      .filter(Boolean)
      .sort((a, b) => a.phase - b.phase);
  }
  function waiting() {
    const links = new Set(
      plans()
        .filter((p) => p.status === "active")
        .flatMap((p) => p.entries.map((e) => e.queue_id)),
    );
    return related("appointment_queue").filter((q) => pending(q) && !links.has(q.id));
  }
  const detail = (p) =>
    `${p.code}${p.tooth ? ` · #${p.tooth} ${p.surfaces || ""}` : ""} · ${p.description}`;
  function completedDay(stamp) {
    if (!stamp) return "";
    const d = new Date(stamp);
    if (!Number.isFinite(d.valueOf())) return "";
    return [
      d.getFullYear(),
      String(d.getMonth() + 1).padStart(2, "0"),
      String(d.getDate()).padStart(2, "0"),
    ].join("-");
  }
  function timeline(p) {
    let base = p.first_target,
      prior = null;
    return p.entries.map((e, i) => {
      const q = get("appointment_queue", e.queue_id),
        a = q && get("appointments", q.appointment_id);
      if (!q || q.patient_id !== p.patient_id)
        throw Error("Review the visit sequence and patient.");
      const target = i ? dayOffset(base, e.after_days) : base;
      const actual =
        a &&
        ["scheduled", "completed"].includes(q.status) &&
        !["cancelled", "broken"].includes(a.status)
          ? a.start.slice(0, 10)
          : "";
      const date =
        actual ||
        (q.status === "completed" && q.completed_at && completedDay(q.completed_at)) ||
        "";
      const warnings = [];
      if (prior && prior.waiting && actual) warnings.push("An earlier visit is awaiting a date");
      if (actual && actual < target) warnings.push("Earlier than target");
      if (a && prior?.a && a.start < prior.a.end) warnings.push("Check visit order");
      if (pending(q) && target < localDate()) warnings.push("Past target");
      if (q.treatment_progress?.unavailable) warnings.push("Review linked care");
      if (q.status === "closed") warnings.push("Closed without booking");
      base = date || target;
      prior = { a, waiting: pending(q) || prior?.waiting };
      return { q, a, entry: e, patient_id: q.patient_id, target, date, position: i + 1, warnings };
    });
  }
  const handoff = (v, tracker = false) => {
    const q = v.q;
    if (!canSchedule() || !pending(q)) return "";
    return actions(
      b("Find times", `sq-queue:${q.id}:find:${v.target || ""}`, ""),
      b("Pin", `sq-queue:${q.id}:pin`),
      b("Book", `sq-queue:${q.id}:book`),
      !tracker ? b("Queue details", `sq-queue:${q.id}:edit`) : "",
    );
  };
  function view(item) {
    const versions = window.enamelSequenceRevision;
    if (item.status === "retired") {
      return panel(
        esc(item.name) + " · Retired",
        '<div class="body"><p>The sequence was retired. The queue and appointment histories are preserved.</p>' +
          versions.history(item) +
          "</div>",
      );
    }
    const rows = timeline(item);
    return panel(
      `${esc(item.name)} · ${rows.length} ${rows.length === 1 ? "visit" : "visits"}`,
      `<div class="body"><p class="muted">Targets follow the previous booking or completion. No time is held.</p><div class="sq-visits">${rows
        .map((v) => {
          const { q, a, entry: e } = v;
          const services = capable()
            ? q.procedure_ids
                .map((id) => get("procedures", id))
                .filter((s) => s && s.patient_id === q.patient_id)
            : [];
          return `<article class="sq-visit"><div class="sq-index">${v.position}</div><div class="sq-info"><div><b>${esc(a?.reason || q.reason)}</b> ${badge(q.status)}</div>
     <small>Target ${esc(v.target)}${e.after_days ? ` · ${e.after_days} days after prior visit` : ""}</small>
     ${a ? `<b>${esc(a.start.replace("T", " "))} – ${esc(a.end.slice(11, 16))}</b>` : `<small>${q.duration_minutes} minutes</small>`}
     <small>${esc(a?.provider || q.provider)} · ${esc(a?.operatory || q.operatory)} · Queue #${q.id}</small>
     ${services.map((s) => `<div>${esc(detail(s))} · ${esc(s.status)}</div>`).join("")}
     ${v.warnings.length ? notice(v.warnings.join(" · ")) : ""}
     ${handoff(v)}${a ? b("Open visit", `sq-calendar:${a.id}`) : ""}</div></article>`;
        })
        .join(
          "",
        )}</div><p class="muted">Recorded ${esc(date(item.created_at))} · ${esc(item.recorded_by.name)} · Version ${item.version}</p>${versions.history(item)}</div>`,
      versions.controls(item),
    );
  }
  function draw() {
    if (!current()) return notice("Select a patient first.");
    const care = available(),
      queued = waiting();
    const items = plans().filter((p) => p.patient_id === patientId);
    return (
      toolbar(
        title,
        `${esc(current().name)} · Put care in order before the front desk books it.`,
        actions(
          b("Planned visits", `jump:Schedule:${patientId}:Planned visits`),
          b("Treatment cases", `jump:Treatment:${patientId}:Cases`),
          clinic() ? b("New sequence", "sq-start", "") : "",
        ),
      ) +
      (clinic()
        ? `<div class="sq-overview">${care.length} available services · ${queued.length} queued visits without a sequence</div>`
        : "") +
      (items.map(view).join("") ||
        notice(
          "No visit sequences for this patient. Start from available care or an accepted treatment case.",
        ))
    );
  }
  section("Treatment", "Procedures", title, draw, capable);
  action("sq-calendar", (id) => {
    const a = get("appointments", id);
    if (!a) throw Error("Refresh the visit list.");
    window.enamelCalendar.openVisit(a.id, a.patient_id);
  });
  action("sq-queue", async (id, kind, target) => {
    const q = get("appointment_queue", id);
    if (!q || !pending(q) || !canSchedule())
      throw Error("The queued visit changed. Refresh the schedule.");
    if (target && target >= localDate()) day = target;
    go("Schedule", "Appointments", q.patient_id);
    await act(kind === "pin" ? `pin-add:${q.id}` : `queue-${kind}:${q.id}`);
  });
  window.enamelSequences = { available, plans, timeline, handoff, pending, completedDay };
  let draft = null;
  window.addEventListener("enamel-logout", () => {
    draft = null;
  });
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) draft = null;
  });
  function initial(kind, fallback) {
    return (
      records(kind).find((x) => x.active !== false)?.name ||
      related("appointments").at(-1)?.[kind === "providers" ? "provider" : "operatory"] ||
      fallback
    );
  }
  function entry(d, queue, reason) {
    return {
      uid: ++d.serial,
      queue,
      reason: reason || "Care visit",
      duration_minutes: 45,
      priority: "normal",
      provider: initial("providers", "Dr. Morgan"),
      operatory: initial("operatories", "Room 1"),
      after_days: 0,
    };
  }
  const live = (d) =>
    d && d === draft && patientId === d.pid && window.enamelSessionEpoch === d.epoch;
  function editor(d) {
    const choices = [
      ["", "Leave unassigned"],
      ...d.entries.flatMap((e, i) => (e.queue ? [] : [[e.uid, `Visit ${i + 1}`]])),
    ];
    const list = d.services
      .map(
        (
          s,
        ) => `<div class="sq-service"><span><b>${esc(detail(s))}</b><small>${s.phase ? `Phase ${s.phase} · ` : ""}${esc(s.status)}</small></span>
    ${select("service_" + s.id, `Visit for #${s.id}`, choices, d.links[s.id] || "")}</div>`,
      )
      .join("");
    const cards = d.entries
      .map((e, i) => {
        const q = e.queue;
        const move = (label, kind, invalid) =>
          b(label, `sq-edit:${kind}:${i}`, "secondary", invalid ? "disabled" : "");
        const controls = actions(
          move("Move up", "up", i === 0),
          move("Move down", "down", i === d.entries.length - 1),
          move("Remove", "remove", false),
        );
        return `<section class="sq-edit-card" data-sq-uid="${e.uid}"><div class="sq-titlerow"><h4>Visit ${i + 1}${q ? ` · Queue #${q.id}` : ""}</h4>${controls}</div>
      <div class="sq-detail-fields">${
        q
          ? `<div class="wide"><b>${esc(q.reason)}</b><small>${esc(q.provider)} · ${esc(q.operatory)} · ${q.duration_minutes} minutes</small></div>`
          : field(
              "reason_" + e.uid,
              `Visit ${i + 1} reason`,
              "text",
              e.reason,
              "maxlength=140 required",
            ) +
            field(
              "duration_" + e.uid,
              `Visit ${i + 1} minutes`,
              "number",
              e.duration_minutes,
              "required min=5 max=720 step=5",
            ) +
            catalogField("providers", "provider_" + e.uid, `Visit ${i + 1} provider`, e.provider) +
            catalogField("operatories", "room_" + e.uid, `Visit ${i + 1} room`, e.operatory) +
            select(
              "priority_" + e.uid,
              `Visit ${i + 1} priority`,
              [
                ["normal", "Normal"],
                ["asap", "ASAP"],
              ],
              e.priority,
            )
      }
      ${i ? field("after_" + e.uid, "Days after prior visit", "number", e.after_days, "min=0 max=730 step=1 required") : ""}</div></section>`;
      })
      .join("");
    const existing = d.queued.filter((q) => !d.entries.some((e) => e.queue?.id === q.id));
    return `<div class="sq-inputs">${field("sequence", "Sequence name", "text", d.name, "required maxlength=140")}${field("first", "First target", "date", d.target, "required")}</div>
      ${list ? `<h4>Assign unbooked services</h4>${list}` : ""}
      ${cards}
      <div class="sq-edit-tools">${d.services.length ? b("Add visit", "sq-edit:add") : ""}
      ${existing.length ? select("existing", "Reuse queued visit", [["", "Select a visit"], ...existing.map((q) => [q.id, `#${q.id} · ${q.reason}`])], "") + b("Include visit", "sq-edit:existing") : ""}
      ${b("Review sequence", "sq-preview", "")}</div>`;
  }
  function update(d) {
    d.version++;
    d.review = null;
    $("#sq-preview").innerHTML = "";
    $("#sq-sign").hidden = true;
    $("#sq-sign input").disabled = true;
    $("#sq-sign input").checked = false;
  }
  function capture(d) {
    const fields = $("#form").elements;
    const read = (k) => fields.namedItem(k)?.value || "";
    d.name = read("sequence");
    d.target = read("first");
    for (const s of d.services) d.links[s.id] = +read("service_" + s.id) || 0;
    for (const [i, e] of d.entries.entries()) {
      if (i) e.after_days = read("after_" + e.uid);
      if (e.queue) continue;
      e.reason = read("reason_" + e.uid);
      e.duration_minutes = read("duration_" + e.uid);
      e.provider = read("provider_" + e.uid);
      e.operatory = read("room_" + e.uid);
      e.priority = read("priority_" + e.uid);
    }
  }
  function payload(d) {
    return {
      patient_id: d.pid,
      name: d.name,
      first_target: d.target,
      case_id: d.item?.id ?? null,
      case_revision: d.item?.revision ?? null,
      entries: d.entries.map((e, i) => {
        const after_days = i ? +e.after_days : 0;
        if (e.queue) return { queue_id: e.queue.id, revision: e.queue.revision, after_days };
        return {
          reason: e.reason,
          priority: e.priority,
          provider: e.provider,
          operatory: e.operatory,
          duration_minutes: +e.duration_minutes,
          after_days,
          procedure_ids: d.services.filter((s) => d.links[s.id] === e.uid).map((s) => s.id),
        };
      }),
    };
  }
  action("sq-start", (id) => {
    const item = id ? get("treatment_cases", id) : null;
    if (
      !clinic() ||
      !current() ||
      (item && (item.patient_id !== patientId || item.status !== "accepted"))
    )
      throw Error("Select an active patient and accepted option.");
    const services = available(item),
      queued = item ? [] : waiting();
    if (!services.length && !queued.length)
      throw Error("No unassigned care or pending visits are available.");
    const d = {
      item,
      pid: patientId,
      epoch: window.enamelSessionEpoch,
      queued,
      services,
      entries: [],
      serial: 0,
      links: {},
      version: 0,
      name: item?.name || "Next visits",
      target: localDate(),
      req: requestId(),
    };
    if (item) {
      for (const phase of new Set(services.map((s) => s.phase))) {
        const e = entry(d, null, `Phase ${phase}`);
        d.entries.push(e);
        for (const s of services.filter((x) => x.phase === phase)) d.links[s.id] = e.uid;
      }
    } else if (services.length) {
      const e = entry(d);
      d.entries.push(e);
      if (services.length === 1) d.links[services[0].id] = e.uid;
    } else if (queued.length) d.entries.push(entry(d, queued[0]));
    draft = d;
    dialog(
      "Plan visits",
      `<div class="wide"><b>${esc(current().name)}${item ? ` · Accepted case #${item.id}` : ""}</b>
     ${notice("Allow one or more services per new visit. Use a scheduling reason suitable for the front desk. New visits use the duration entered here. No appointment or charge is created.")}</div>
     <div id="sq-editor" class="wide">${editor(d)}</div><div id="sq-preview" class="wide" aria-live="polite"></div>
     <div id="sq-sign" class="wide" hidden>${confirm("Send the reviewed visits to the scheduling queue.")}</div>`,
      async (f) => {
        if (!live(d) || !d.review || JSON.stringify(payload(d)) !== d.review.key || !f.confirm)
          throw Error("Review the current sequence before saving.");
        await api("sequences/create", {
          plan: d.review.plan,
          digest: d.review.digest,
          request_id: d.req,
          confirm: true,
        });
        if (live(d)) go("Treatment", title, d.pid);
      },
      "Send to scheduling",
      true,
    );
    update(d);
    $("#sq-editor").addEventListener("input", () => {
      if (live(d)) update(d);
    });
  });
  action("sq-edit", (kind, index) => {
    const d = draft;
    if (!live(d)) throw Error("Reopen the visit planner.");
    capture(d);
    const i = +index;
    if (kind === "add" || kind === "existing") {
      if (d.entries.length === 24) throw Error("Use up to 24 visits.");
      const q =
        kind === "existing" && d.queued.find((q) => q.id === +$("#form").elements.existing.value);
      if (kind === "existing" && !q) throw Error("Select a pending visit.");
      d.entries.push(entry(d, q));
    } else if (kind === "remove") {
      const [removed] = d.entries.splice(i, 1);
      for (const [id, value] of Object.entries(d.links)) if (value === removed.uid) d.links[id] = 0;
    } else {
      const next = kind === "up" ? i - 1 : i + 1;
      if (next < 0 || next >= d.entries.length) return;
      [d.entries[next], d.entries[i]] = [d.entries[i], d.entries[next]];
    }
    update(d);
    $("#sq-editor").innerHTML = editor(d);
  });
  action("sq-preview", async () => {
    const d = draft;
    if (!live(d)) throw Error("Reopen the visit planner.");
    if (!$("#form").reportValidity()) return;
    capture(d);
    update(d);
    const version = d.version,
      plan = payload(d);
    if (!plan.entries.length) throw Error("Include at least one visit.");
    const empty = plan.entries.findIndex((e) => !e.queue_id && !e.procedure_ids.length);
    if (empty >= 0) throw Error(`Assign services to visit ${empty + 1} or remove it.`);
    $("#form-error").textContent = "";
    const { preview, digest } = await api("sequences/preview", plan);
    if (!live(d) || version !== d.version || !$("#dialog").open) return;
    d.review = { key: JSON.stringify(plan), plan, digest };
    $("#sq-preview").innerHTML =
      `<h4>Review ${esc(preview.name)}</h4>` +
      preview.rows
        .map(
          (
            v,
            i,
          ) => `<div class="sq-review"><b>${i + 1}. ${esc(v.target)} · ${esc(v.reason)}</b><small>${esc(v.provider)} · ${esc(v.operatory)} · ${v.minutes} minutes${v.queue_id ? ` · Reuse queue #${v.queue_id}` : ""}</small>
      ${v.services.map((s) => `<div>${esc(detail(s))}</div>`).join("")}</div>`,
        )
        .join("");
    $("#sq-sign").hidden = false;
    $("#sq-sign input").disabled = false;
    $("#sq-preview").scrollIntoView({ block: "nearest" });
  });
})();

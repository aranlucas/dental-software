"use strict";
(() => {
  const surgery = window.enamelSurgery;
  const { find, events, evaluation, helpers, write, stages, changed, methods } = surgery;
  const {
    button: b,
    action,
    actions,
    summary,
    dialog,
    check,
    confirm,
    select,
    note,
    notice,
    byId: get,
    facts,
    requestId,
  } = workspace;
  Object.assign(stages, { procedure: "Procedure record open", recovery: "Recovery record open" });
  const types = {
    timeout: "Team time out",
    anesthesia_start: "Anesthesia started",
    surgery_start: "Surgery started",
    pause: "Attendance break",
    surgery_end: "Surgery ended",
    anesthesia_end: "Anesthesia ended",
    recovery: "Transfer to recovery",
    note: "Timed note",
  };
  const extensions = {};
  function effective(c) {
    const log = events(c).filter((r) => r.at);
    const replaced = new Set(log.map((r) => r.supersedes_id));
    const rank = (k) => Object.keys(types).indexOf(k);
    return log
      .filter((r) => !r.void && !replaced.has(r.id))
      .sort((a, b) => a.at.localeCompare(b.at) || rank(a.action) - rank(b.action) || a.id - b.id);
  }
  const editable = (c) => write() && ["procedure", "recovery"].includes(c.stage);
  const attending = (c) => {
    const visit = get("appointments", c.appointment_id);
    return visit && (visit.status === "completed" || visit.arrived_at || visit.seated_at);
  };
  const time = (c, s) =>
    s ? (s.startsWith(c.visit_date) ? "" : s.slice(0, 10) + " · ") + s.slice(11, 16) : "";
  const line = (c, from, to) => [time(c, from) || "No start", time(c, to) || "No end"].join(" – ");
  const elapsed = (n) => (Number.isInteger(n) ? `${n} min` : "—");
  const fmt = (s) => (s ? String(s).replace("T", " ") : "");
  const main = (c) =>
    c.timing
      ? [
          [
            "Anesthesia",
            elapsed(c.timing.anesthesia_minutes),
            line(c, c.timing.anesthesia_start, c.timing.anesthesia_end),
          ],
          [
            "Surgery",
            elapsed(c.timing.surgery_minutes),
            line(c, c.timing.surgery_start, c.timing.surgery_end),
          ],
          [
            "Attendance breaks",
            elapsed(c.timing.break_minutes),
            c.timing.break_count + " recorded",
          ],
          [
            "Transfer",
            time(c, c.timing.recovery) || "—",
            c.timing.recovery ? "To recovery" : "No transfer recorded",
          ],
        ]
      : [];
  const detail = (r) => `<p class="surgery-narrative">${esc(r.surgery_summary)}</p>`;
  const buttons = (c, r) => {
    if (!editable(c)) return "";
    const ext = extensions[r.action];
    return actions(
      ext?.button?.(c, r) ?? b("Correct", `surgery-correct-time:${c.id}:${r.id}`),
      b("Retract", `surgery-retract:${c.id}:${r.id}`),
    );
  };
  function rows(c, list, print) {
    return `<ol class="surgery-log">${list
      .map(
        (
          r,
        ) => `<li><time datetime="${esc(r.at)}">${esc(time(c, r.at))}${r.until ? " – " + esc(time(c, r.until)) : ""}</time><div><strong>${esc(r.title)}</strong>
 ${r.team ? facts({ Surgeon: r.team.surgeon, Anesthesia: r.team.anesthesia, "Other team": r.team.assistants, "Reviewed with": r.team.witness }) : ""}
 ${extensions[r.action]?.line?.(c, r, print) || ""}${r.notes ? `<p>${esc(r.notes)}</p>` : ""}
 <small>${esc(r.recorded_by.name)} · #${r.id}${r.supersedes_id ? ` · Replaces #${r.supersedes_id}` : ""}</small></div>${print ? "" : buttons(c, r)}</li>`,
      )
      .join("")}</ol>`;
  }
  const all = () => [...new Set(Object.values(extensions))];
  const additions = (key, ...args) =>
    all()
      .map((ext) => ext[key]?.(...args) || "")
      .join("");
  function timeline(c, print = false) {
    if (!c.timing) return "";
    const list = effective(c);
    return `<section class="surgery-timing"><h3>Visit timeline</h3>
 ${summary(main(c))}<p class="muted">Local times · Elapsed minutes include separately recorded breaks. No billing calculation.</p>
 ${additions("summary", c, list, print)}
 ${print ? rows(c, list, true) : `<details class="surgery-clock" open><summary>Current entries · ${list.length}</summary>${rows(c, list, false)}</details>`}</section>`;
  }
  helpers.print = (c) => timeline(c, true);
  helpers.details = (c, e) => (e.at ? detail(e) : "");
  helpers.summary = (c, e, flags) => {
    if (c.timing) return timeline(c);
    if (!write() || c.stage !== "evaluation" || flags.length) return "";
    if (c.method === "pending")
      return notice("Record the planned anesthesia on the evaluation before a team time out.");
    if (!attending(c))
      return notice("Log attendance on the appointment to document the surgical visit.");
    return "";
  };
  helpers.buttons = (c, e, flags) => {
    if (!write()) return "";
    if (c.stage === "evaluation" && c.method !== "pending" && !flags.length && attending(c))
      return b("Team time out", `surgery-timeout:${c.id}`, "");
    if (!editable(c)) return "";
    return additions("tools", c) + b("Log event", `surgery-time:${c.id}`, "");
  };
  const base = (c, old) => ({
    patient_id: c.patient_id,
    identity: { name: current().name, dob: current().dob ?? null },
    case_id: c.id,
    evaluation_id: c.evaluation_id,
    revision: c.revision,
    supersedes_id: old?.id ?? null,
    request_id: requestId(),
  });
  const revision = (old) =>
    old
      ? field("reason", `Reason for correcting #${old.id}`, "text", "", "required maxlength=1000")
      : "";
  const local = () => localDate() + "T" + new Date().toTimeString().slice(0, 5);
  function timeField(c, key, label, value) {
    return field(
      key,
      label,
      "datetime-local",
      value || "",
      `required min="${c.visit_date}T00:00" max="${[dayOffset(c.visit_date, 1) + "T23:59", local()].sort()[0]}"`,
    );
  }
  function nowButton(c, key) {
    return local() >= c.visit_date + "T00:00" && local() <= dayOffset(c.visit_date, 1) + "T23:59"
      ? `<div class="actions">${b("Use current time", "surgery-now:" + key)}</div>`
      : "";
  }
  action("surgery-now", (key) => {
    const at = $("#form").elements[key];
    if (at) {
      at.max = at.value = local();
      at.dispatchEvent(new Event("change", { bubbles: true }));
    }
  });
  function review(c, e, old) {
    const team = old?.team;
    return (
      note(
        `${current().name} · ${current().dob || "Date of birth unavailable"} · ${fmt(e.appointment_start)} · ${e.visit.operatory}`,
      ) +
      `<div class="wide surgery-selection"><strong>${esc(c.procedure)}</strong>${facts({ Site: c.site, Teeth: e.evaluation.teeth.join(", "), "Planned anesthesia": methods[c.method], "Reviewed forms": e.form_summary, Services: e.service_summary, Baseline: e.vital_reading, "Consent documentation": e.evaluation.consent, Plan: e.evaluation.assessment })}</div>` +
      window.enamelMedical.evidence(e.medical_snapshot) +
      field(
        "surgeon",
        "Attending surgeon",
        "text",
        team?.surgeon || c.surgeon,
        "required maxlength=150",
      ) +
      field(
        "anesthesia",
        "Attending anesthesia provider",
        "text",
        team?.anesthesia ?? e.evaluation.anesthesia_lead ?? "",
        "maxlength=150",
      ) +
      field("assistants", "Other team members", "text", team?.assistants || "", "maxlength=1000") +
      field(
        "witness",
        "Review participants",
        "text",
        team?.witness || "",
        "maxlength=500 required",
      ) +
      `<div class="wide">${check("reviewed", "I reviewed the patient's identity, site, planned procedure, consent and selected records with the team.", "required")}</div>`
    );
  }
  function choices(c) {
    return Object.entries(types).filter(([k]) => {
      if (k === "timeout" || c.timing[k]) return false;
      if (c.timing.recovery && k !== "note") return false;
      if (k === "recovery")
        return (
          (!c.timing.surgery_start || c.timing.surgery_end) &&
          (!c.timing.anesthesia_start || c.timing.anesthesia_end)
        );
      if (k.endsWith("_end")) return c.timing[k.replace("_end", "_start")];
      return true;
    });
  }
  function log(c, initial = false, old = null) {
    if (!write() || !c) return;
    const first = old?.action === "timeout" || initial;
    if (!old && initial && changed(evaluation(c)).length)
      throw Error("Review changes to the surgical evaluation.");
    const options = old
      ? [[old.action, old.title]]
      : first
        ? [["timeout", types.timeout]]
        : choices(c);
    const query = base(c, old);
    dialog(
      old ? "Correct timeline entry" : first ? "Record team time out" : "Add timeline entry",
      (first
        ? review(c, evaluation(c), old)
        : note(`Case #${c.id} · ${c.procedure} · ${current().name} · ${c.visit_date}`)) +
        select("action", "Event", options, old?.action || "", "required") +
        timeField(c, "at", "Local time", old?.at) +
        nowButton(c, "at") +
        `<div class="wide" id="surgery-return">${timeField(c, "until", "Returned at", old?.until)}</div>` +
        field("notes", "Event notes", "textarea", old?.notes || "", "maxlength=3000") +
        revision(old) +
        confirm("I reviewed the visit, team and documented time. Sign this entry."),
      async (d) =>
        api("surgery/time", {
          ...query,
          action: d.action,
          at: d.at,
          until: d.action === "pause" ? d.until : null,
          notes: d.notes,
          team: first
            ? {
                surgeon: d.surgeon,
                anesthesia: d.anesthesia,
                assistants: d.assistants,
                witness: d.witness,
                reviewed: !!d.reviewed,
              }
            : null,
          reason: d.reason || "",
          confirm: !!d.confirm,
        }),
      old ? "Sign correction" : first ? "Sign time out" : "Sign event",
      true,
    );
    const fields = $("#form").elements;
    const update = () => {
      const kind = fields.namedItem("action").value;
      fields.until.disabled = kind !== "pause";
      $("#surgery-return").hidden = kind !== "pause";
      fields.notes.required = ["pause", "note"].includes(kind);
    };
    fields.namedItem("action").addEventListener("change", update);
    update();
  }
  action("surgery-timeout", (id) => log(find(id), true));
  action("surgery-time", (id) => log(find(id)));
  action("surgery-correct-time", (id, key) => {
    const c = find(id),
      old = effective(c).find((r) => r.id === Number(key));
    if (old && editable(c)) log(c, false, old);
  });
  action("surgery-retract", (id, key) => {
    const c = find(id);
    const old = effective(c).find((r) => r.id === Number(key));
    if (!old || !editable(c)) return;
    const query = base(c, old);
    dialog(
      "Retract timeline entry",
      note(`${current().name} · #${old.id} · ${old.title}. The original stays in signed history.`) +
        `<div class="wide">${detail(old)}</div>` +
        field("reason", "Reason for retraction", "textarea", "", "required maxlength=1000") +
        confirm("Retract this entry and recalculate the current timeline."),
      async (d) =>
        api("surgery/time", {
          ...query,
          action: "retract",
          reason: d.reason,
          confirm: !!d.confirm,
        }),
      "Sign retraction",
    );
  });
  surgery.timeline = {
    extensions,
    editable,
    effective,
    base,
    revision,
    timeField,
    nowButton,
    time,
    fmt,
    local,
    detail,
  };
})();

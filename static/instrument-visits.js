"use strict";
(() => {
  const {
    byId: get,
    section,
    go,
    button: b,
    actions,
    action,
    requestId,
    notice,
    dialog,
    confirm,
    note,
    check,
    select,
    paper,
    facts,
  } = workspace;
  const { stage, loadKind, time, mark, dateTime } = window.enamelInstruments;
  const { read, write } = window.enamelInstrumentDirectory;
  const title = "Instrument packs",
    eventKind = "instrument_pack_events";
  let preferred = 0,
    scan = null;
  const attended = (a) =>
    !["broken", "cancelled"].includes(a.status) &&
    (a.status === "completed" || !!a.arrived_at || !!a.seated_at);
  const visits = () =>
    related("appointments")
      .filter((a) => attended(a) && a.start.slice(0, 10) <= localDate())
      .sort((a, b) => b.start.localeCompare(a.start));
  const label = (a) => `${time(a.start)} · ${a.provider} · ${a.operatory} · #${a.id}`;
  const events = () => related(eventKind).slice().reverse();
  function history(print = false) {
    const list = events();
    const corrected = new Set(list.filter((e) => e.action === "retracted").map((e) => e.prior_id));
    if (!list.length) return notice("No instrument packs have been recorded on this chart.");
    return table(
      ["Recorded use", "Pack", "Load", "Record", "Staff", ...(print ? [] : ["Actions"])],
      list.map((e) => {
        const l = get(loadKind, e.load_id);
        const active = !corrected.has(e.id) && e.action === "used";
        return row([
          `<strong>${esc(time(e.used_at))}</strong><small>Visit #${e.appointment_id} · ${esc(e.provider)}</small>`,
          `<code>${esc(e.code)}</code><small>${esc(e.label)}</small>`,
          `${esc(e.reference)}<small>${mark(stage(l))}</small>`,
          active ? badge("Signed") : badge(e.action === "retracted" ? "Retracted" : "Superseded"),
          `${esc(e.recorded_by.name)}<small>${esc(new Date(e.created_at).toLocaleString())}</small>`,
          ...(print
            ? []
            : [
                actions(
                  b("Visit", "iv-visit:" + e.appointment_id),
                  b("Load", "il-open:" + e.load_id),
                  ["failed", "held"].includes(stage(l))
                    ? b("Trace packs", "it-focus:" + e.load_id)
                    : "",
                  active && write() ? b("Correct", "iv-correct:" + e.id) : "",
                ),
              ]),
        ]);
      }),
    );
  }
  function draw() {
    const p = current(),
      available = visits();
    if (!p) return notice("Select a patient chart.");
    const visiting = available.find((a) => a.id === preferred);
    return `<div class="inst">${toolbar(title, `${esc(p.name)} · Visit and load history`, actions(b("Load register", "il-back"), events().length ? b("Print history", "iv-print") : ""))}
        ${
          write()
            ? available.length
              ? panel(
                  "Record packs at a visit",
                  `<div class="body iv-pick">${select(
                    "visit",
                    "Attended appointment",
                    available.map((v) => [v.id, label(v)]),
                    visiting?.id || available[0].id,
                    'id="iv-appointment"',
                  )}${b("Scan packs", "iv-scan", "")}</div>`,
                )
              : notice(
                  "Check in or seat the patient before recording packs. Completed appointments also appear here.",
                )
            : ""
        }
        ${panel("Instrument history", history())}
        <p class="inst-caption">Each pack code is recorded once. Correcting a link preserves its history and keeps the pack unavailable for reuse.</p></div>`;
  }
  const view = (id) => {
    const a = get("appointments", id);
    if (!a) throw Error("Refresh the appointment list.");
    preferred = a.id;
    go("Chart", title, a.patient_id);
  };
  const button = (a) => (read() && attended(a) ? b("Instrument packs", "iv-open:" + a.id) : "");
  section("Chart", "Chart & history", title, draw, read);
  action("iv-open", view);
  action("iv-visit", (id) => window.enamelCalendar.openVisit(+id, patientId));
  action("iv-print", () =>
    paper(
      title,
      `<article class="inst"><h1>${title}</h1><p>${esc(current().name)} · #${patientId} · ${esc(localDate())}</p>${history(true)}</article>`,
    ),
  );
  action("iv-correct", (id) => {
    const record = get(eventKind, id),
      key = requestId();
    if (record?.patient_id !== patientId)
      throw Error("Reopen the chart and select a current link.");
    dialog(
      "Correct pack record",
      note(
        `${record.code} · ${record.label} · Visit #${record.appointment_id} · ${current().name}. Retracting a scan keeps the original visible. Only an administrator can review a corrected link.`,
      ) +
        field("code", "Re-enter pack code", "text", "", 'required autocomplete="off"') +
        field("reason", "Private reason", "textarea", "", "required") +
        confirm("I checked this pack and visit. Retract the incorrect link."),
      (d) =>
        api("instruments/correct", {
          patient_id: record.patient_id,
          event_id: record.id,
          code: d.code,
          reason: d.reason,
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Retract link",
    );
  });
  const fields = () => ({
    patient_id: patientId,
    appointment_id: scan.visit,
    used_at: $("#fields [name=recorded]").value,
    codes: [...scan.codes],
  });
  function invalidate() {
    if (!scan) return;
    scan.approval = null;
    $("#iv-review").replaceChildren();
    $("#iv-chips").innerHTML = scan.codes.length
      ? scan.codes.map((code, i) => b("Remove " + code, "iv-drop:" + i)).join("")
      : notice("Add one or more pack codes.");
  }
  function add() {
    const input = $("#iv-code"),
      code = input.value.trim().toUpperCase();
    if (!/^[A-Z0-9][A-Z0-9_.-]{0,31}$/.test(code)) throw Error("Enter a valid pack code.");
    if (scan.codes.includes(code)) throw Error("That pack is already in the list.");
    if (scan.codes.length >= 20) throw Error("Check up to 20 packs per review.");
    scan.codes.push(code);
    input.value = "";
    input.focus();
    invalidate();
  }
  action("iv-add", add);
  action("iv-drop", (i) => {
    scan.codes.splice(+i, 1);
    invalidate();
  });
  action("iv-scan", () => {
    const visit = get("appointments", $("#iv-appointment").value);
    if (visit?.patient_id !== patientId) throw Error("Select a visit on this chart.");
    const key = requestId();
    preferred = visit.id;
    scan = { visit: visit.id, codes: [], approval: null };
    dialog(
      "Record instrument packs",
      note(
        `${current().name} · #${patientId} · ${label(visit)}. Scan each pack with Enter or use Add code. Review all codes together before signing.`,
      ) +
        field(
          "recorded",
          "Time of use",
          "datetime-local",
          visit.start.slice(0, 10) === localDate() ? dateTime() : visit.start,
          "required",
        ) +
        `<div class="wide iv-pick">${field("code", "Pack code", "text", "", 'id="iv-code" autocomplete="off" autocapitalize="characters"')}${b("Add code", "iv-add")}</div>
      <div id="iv-chips" class="wide inst-add"></div><div class="wide">${b("Review packs", "iv-review", "")}</div><div class="wide inst" id="iv-review" aria-live="polite"></div>`,
      async (d) => {
        if (
          !scan ||
          !scan.approval ||
          d.code.trim() ||
          JSON.stringify(fields()) !== JSON.stringify(scan.approval.query)
        )
          throw Error("Add every code and review the current selection before signing.");
        if (!d.confirm) throw Error("Confirm the reviewed pack selection.");
        await api("instruments/use", {
          ...scan.approval,
          note: d.note,
          reassign: !!d.reassign,
          confirm: true,
          request_id: key,
        });
      },
      "Sign pack record",
      true,
    );
    invalidate();
    $("#iv-code").focus();
    $("#iv-code").addEventListener("keydown", (e) => {
      if (e.key !== "Enter") return;
      e.preventDefault();
      $("#form-error").textContent = "";
      try {
        add();
      } catch (err) {
        $("#form-error").textContent = err.message;
      }
    });
    $("#iv-code").addEventListener("input", invalidate);
    $("#fields [name=recorded]").addEventListener("input", invalidate);
  });
  action("iv-review", async () => {
    if ($("#iv-code").value.trim()) add();
    if (!scan.codes.length) throw Error("Add at least one pack.");
    const ref = scan,
      query = fields();
    invalidate();
    const response = await api("instruments/preview", query);
    if (
      !scan ||
      scan !== ref ||
      !$("#dialog").open ||
      $("#iv-code").value.trim() ||
      JSON.stringify(fields()) !== JSON.stringify(query)
    )
      return;
    const { visit: v, packs } = response,
      corrected = packs.some((r) => r.reassign);
    scan.approval = { query, digest: response.digest };
    const body = $("#iv-review");
    body.innerHTML = `${facts({ Patient: `${v.name} · #${v.patient_id}`, "Date of birth": v.dob, Appointment: `${time(v.start)} · #${v.appointment_id}`, Provider: v.provider, Room: v.room, Office: v.site || "Unassigned" })}
      ${table(
        ["Code", "Pack", "Load", "Expiry"],
        packs.map((p) =>
          row([
            `<code>${esc(p.code)}</code>`,
            esc(p.label),
            esc(p.reference),
            esc(p.expires || "Not specified"),
          ]),
        ),
      )}
      ${field("note", "Private staff note", "textarea", "", corrected ? "required" : "")}
      ${corrected ? check("reassign", "I reviewed and confirmed the corrected assignment for the previously retracted pack codes.", "required") : ""}
      ${confirm("I reviewed this chart, appointment and every pack code.")}`;
    body.scrollIntoView({ block: "nearest" });
  });
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) scan = null;
  });
  window.addEventListener("enamel-logout", () => {
    scan = null;
    preferred = 0;
  });
  window.enamelInstrumentVisits = { button, view, events, history };
})();

"use strict";
(() => {
  const {
    byId: get,
    records,
    role,
    go,
    section,
    action,
    button: b,
    actions,
    notice,
    facts,
    select,
    confirm,
    check,
    dialog,
    requestId,
    paper,
  } = workspace;
  const title = "Health summary",
    kind = "clinical_summaries",
    documentHTML = window.enamelSummaryDocument.render;
  const read = () => role("admin", "clinician", "read_only"),
    write = () => role("admin", "clinician");
  const available = () => write() && current()?.status === "active";
  const signed = () => related(kind).filter((x) => x.status === "signed");
  const stamp = (v) => v.replace("T", " · ");
  const short = (v) => new Date(v).toLocaleString();
  const completed = () =>
    related("appointments")
      .filter((v) => v.status === "completed" && v.start.slice(0, 10) <= localDate())
      .sort((a, b) => b.start.localeCompare(a.start));
  const label = (v) => `${stamp(v.start)} · ${v.provider} · #${v.id}`;
  const currentCopy = (id) => {
    const s = get(kind, id);
    if (!s || s.patient_id !== patientId) throw Error("Reopen this summary from its chart.");
    return s;
  };
  const status = (s) =>
    s.status === "signed" ? "Signed" : s.status === "superseded" ? "Replaced" : "Withdrawn";
  const types = {
    paper: "Paper copy handed to patient",
    corrected: "Replaced",
    withdraw: "Withdrawn",
    portal_release: "Released on a personal pass",
    structured: "FHIR file prepared",
    portal_open: "Summary opened in portal",
    portal_print: "Print requested in portal",
    portal_receipt: "Receipt confirmed in portal",
  };
  const sections = {
    visits: "Completed visits",
    completed: "Completed treatment",
    vitals: "Vital signs",
    accepted: "Accepted treatment still to complete",
    upcoming: "Later appointments",
    allergy: "Allergies",
    condition: "Health conditions",
    medication: "Reported medications",
  };
  let selected = 0,
    active = null;
  function heading(s) {
    return s.appointment_id
      ? `Visit #${s.appointment_id} · ${s.service_date}`
      : s.document.from
        ? `${s.document.from} to ${s.service_date}`
        : `Through ${s.service_date}`;
  }

  function timeline(s) {
    const portal = related("summary_actions")
      .filter(
        (e) =>
          e.summary_id === s.id && (e.action.startsWith("portal_") || e.action === "structured"),
      )
      .map((e) => ({
        ...e,
        recorded_at: e.created_at,
        note:
          e.action === "portal_release"
            ? e.allow_print
              ? "Printing allowed"
              : "View only"
            : e.action === "structured"
              ? [e.recipient, e.purpose, e.document_id].join(" · ")
              : "",
      }));
    return [...s.events, ...portal].sort((a, b) => a.recorded_at.localeCompare(b.recorded_at));
  }
  function view(s) {
    const live = s.status === "signed";
    return `<div class="hs-page">${toolbar(
      esc(s.title),
      esc(`${status(s)} · ${heading(s)} · Copy #${s.id}`),
      actions(
        b("All summaries", "hs-home"),
        live && available() ? b("Share on portal", "hs-pass:" + s.id) : "",
        live ? b("Print copy", "hs-print:" + s.id) : "",
        live && available() ? b("Export FHIR", "hs-structured:" + s.id) : "",
        live && available() ? b("Log paper delivery", "hs-action:" + s.id + ":paper") : "",
        live && available() ? b("Correct", "hs-new:" + s.id) : "",
        live && write() ? b("Withdraw", "hs-action:" + s.id + ":withdraw") : "",
      ),
    )}
     ${live ? notice("This signed record shows the selected information at signing. Before release, check the name, date of birth and the complete patient copy. The app checks for changes again at print time.") : notice("This copy is retained for chart history. It is unavailable for delivery.")}
     <div class="hs-card">${documentHTML({ document: s.document, author: s.provider, signed_at: s.created_at })}</div>
     ${panel(
       "Staff history",
       `<div class="body">${s.reason ? `<p>${esc(s.reason)}</p>` : ""}${actions(s.previous_id ? b("Previous version", "hs-view:" + s.previous_id) : "", s.replacement_id ? b("Replacement", "hs-view:" + s.replacement_id) : "")}
      ${table(
        ["Recorded", "Event", "By", "Private note"],
        [
          { action: "signed", recorded_at: s.created_at, recorded_by: s.recorded_by },
          ...timeline(s),
        ]
          .reverse()
          .map((e) =>
            row([
              esc(short(e.recorded_at)),
              esc(types[e.action] || "Signed"),
              esc(e.recorded_by?.name || "Patient"),
              esc(e.note || "—"),
            ]),
          ),
      )}</div>`,
     )}
     </div>`;
  }
  function draw() {
    const p = current();
    if (!p) return notice("Choose a chart to review patient summaries.");
    const recent = get(kind, selected);
    if (recent && recent.patient_id === patientId) return view(recent);
    selected = 0;
    const all = related(kind).reverse(),
      visits = completed();
    const written = new Set(signed().map((x) => x.appointment_id));
    return `<div class="hs-page">${toolbar(
      title,
      esc(`${p.name} · Selected chart information for the patient`),
      actions(
        b("Medical lists", "hs-lists"),
        b("Handouts", "ac-chart:" + p.id),
        b("View incoming summaries", "inc-home"),
        available() ? b("New summary", "hs-new", "") : "",
      ),
    )}
   ${
     available()
       ? panel(
           "Start with a completed visit",
           visits.length
             ? `<div class="body hs-pick">${select(
                 "appointment",
                 "Visit",
                 visits.map((a) => [
                   a.id,
                   label(a) + (written.has(a.id) ? " · Summary signed" : ""),
                 ]),
                 visits[0].id,
                 'id="hs-appointment"',
               )}${b("Prepare visit summary", "hs-visit")}</div>`
             : notice(
                 "Use New summary for a date range. Individual appointments appear here after completion.",
               ),
         )
       : ""
   }
   ${panel(
     "Summary history",
     all.length
       ? table(
           ["Signed", "Title & scope", "By", "Status", "Delivery log", "Actions"],
           all.map((s) =>
             row([
               esc(short(s.created_at)),
               `<strong>${esc(s.title)}</strong><small>${esc(heading(s))}</small>`,
               esc(s.provider),
               badge(status(s)),
               esc(types[timeline(s).at(-1)?.action] || "—"),
               actions(
                 b("Open summary", "hs-view:" + s.id),
                 s.status === "signed" ? b("Print copy", "hs-print:" + s.id) : "",
               ),
             ]),
           ),
         )
       : notice("No summaries have been signed for this patient."),
   )}
   ${notice("Use a single visit for care linked to that appointment. Use dates for other services, including historical records without a visit link. Remaining treatment, later appointments and medical lists reflect the current chart.")}
   </div>`;
  }
  function checkout(v) {
    if (!read() || !["ready", "checkout", "closed"].includes(v.stage)) return "";
    const found = records(kind)
      .filter(
        (s) => s.appointment_id === v.id && s.patient_id === v.patient_id && s.status === "signed",
      )
      .at(-1);
    return `<div class="dp-line"><div><b>Health summary</b><small>${found ? `Signed by ${esc(found.provider)}` : "No signed visit summary"}</small></div>${found ? b("Review summary", "hs-open:" + v.id) : write() ? b("Prepare summary", "hs-open:" + v.id) : ""}</div>`;
  }
  section("Chart", "Chart & history", title, draw, read);
  const show = (id = 0, pid = patientId) => {
    selected = +id;
    go("Chart", title, pid);
  };
  action("hs-home", () => show());
  action("hs-view", (id) => show(currentCopy(id).id));
  action("hs-lists", () => go("Chart", "Medical lists"));
  action("hs-new", (id) => editor(id ? currentCopy(id) : null));
  action("hs-visit", () => editor(null, +$("#hs-appointment").value));
  action("hs-open", (id) => {
    const visit = get("appointments", id);
    if (visit?.status !== "completed") throw Error("Refresh before starting a summary.");
    const current = records(kind)
      .filter(
        (s) =>
          s.appointment_id === visit.id &&
          s.patient_id === visit.patient_id &&
          s.status === "signed",
      )
      .at(-1);
    show(current?.id || 0, visit.patient_id);
    if (!current && available()) editor(null, visit.id);
  });
  function group(label, keys, defaults, blocked = false) {
    return `<fieldset class="hs-options"><legend>${esc(label)}</legend>${keys.map((key) => check("hs_" + key, sections[key], `${defaults.includes(key) ? "checked" : ""} ${blocked ? "disabled" : ""}`)).join("")}</fieldset>`;
  }
  function editor(prev = null, visit = null) {
    if (!available()) throw Error("Prepare a summary from an active chart.");
    const p = current(),
      q = prev?.query || {},
      all = completed(),
      appointment = q.appointment_id || visit;
    if (appointment && !all.some((a) => a.id === appointment))
      throw Error("Check the recorded visit before preparing this summary.");
    const defaults = q.sections || ["visits", "completed"];
    const review = related("list_reviews").at(-1),
      blocked = !review || window.enamelMedical.stale(p.id);
    const handouts = related("aftercare_letters")
      .filter((h) => h.status === "signed" && h.patient_name === p.name)
      .reverse();
    const prior = new Set(q.instruction_ids || []);
    const medical = ["allergy", "condition", "medication"];
    const office = records("office_profiles").at(-1);
    active = {
      patient: p.id,
      id: prev?.id || null,
      epoch: window.enamelSessionEpoch,
      key: requestId(),
    };
    const html = `<div class="hs-edit wide" id="hs-edit">
     ${facts({ Patient: p.name, "Date of birth": p.dob || "Missing", "Chart number": p.id, Replacing: prev && `Copy #${prev.id}` })}
     ${prev ? field("reason", "Private correction reason", "textarea", "", "required rows=2") : ""}
     ${field("title", "Summary title", "text", q.title || "Dental health summary", "required maxlength=120")}
     ${select("visit", "History to include", [["", "Date range or all dates"], ...all.map((v) => [v.id, label(v)])], appointment || "", 'id="hs-visit"')}
     <div class="hs-period" id="hs-period">${field("from", "From (optional)", "date", q.from || "", `max="${localDate()}"`)}${field("through", "Through", "date", q.through || localDate(), `required max="${localDate()}"`)}</div>
     <p id="hs-coverage" class="hs-hint"></p>
     ${group("Care in this history", ["visits", "completed", "vitals"], defaults)}
     ${check("performers", "Include the recorded providers as measurement performers")}
     ${group("Current plans", ["accepted", "upcoming"], defaults)}
     ${group("Current medical lists", medical, defaults, blocked)}
     ${blocked ? notice("A current signed list review is required to include medical lists. Check Medical lists before sharing them.") : notice(`Lists reviewed ${review.service_date}. Check each result and any follow-up findings in the preview.`)}
     ${blocked && medical.some((k) => defaults.includes(k)) ? notice("This correction cannot include the earlier medical lists until they are reviewed again.") : ""}
     ${handouts.length ? `<fieldset class="hs-options hs-letters"><legend>Signed patient instructions</legend>${handouts.map((h) => `<label class="work-check"><input name="letter" type="checkbox" value="${h.id}" ${prior.has(h.id) ? "checked" : ""}><span>${esc(h.service_date + " · " + h.title + " · " + h.language)}</span></label>`).join("")}<p class="hs-hint" id="hs-no-letters" hidden>No signed handouts match this history.</p></fieldset>` : ""}
     ${prior.size ? '<p class="hs-hint">Check the selected handouts again. Replaced and withdrawn copies cannot be included.</p>' : ""}
     ${field("message", "Message for the patient", "textarea", q.message || "", "required maxlength=6000 rows=4")}
     ${field("next_steps", "Next steps (optional)", "textarea", q.next_steps || "", "maxlength=4000 rows=3")}
     ${field("contact", "Contact instructions (optional)", "text", q.contact || "", "maxlength=300")}
     ${office ? check("office", "Include office contact details", q.office ? "checked" : "") : ""}
     ${notice("Write for the patient. Check care descriptions and handouts for private details. Keep internal notes out of this copy.")}
     ${actions(b("Preview patient copy", "hs-preview", ""))}
     </div><div class="wide hs-preview" id="hs-preview" hidden></div>`;
    dialog(
      prev ? "Correct health summary" : "Prepare health summary",
      html,
      async (data) => {
        const d = active;
        if (!d?.reviewed || !data.confirm || JSON.stringify(plan(d)) !== JSON.stringify(d.reviewed))
          throw Error("Preview this selection before signing.");
        const saved = await api("summaries/sign", {
          plan: d.reviewed,
          digest: d.digest,
          request_id: d.key,
          confirm: true,
        });
        if (d === active && patientId === d.patient && d.epoch === window.enamelSessionEpoch)
          selected = saved.id;
      },
      "Sign summary",
      true,
    );
    $("#hs-edit").addEventListener("change", (e) => {
      if (["visit", "from", "through", "hs_vitals"].includes(e.target.name)) scope();
    });
    scope();
  }
  function scope() {
    const v = +$("#hs-visit").value;
    $("#hs-period").hidden = !!v;
    const dates = $("#hs-period").querySelectorAll("input");
    dates.forEach((x) => (x.disabled = !!v));
    const providerBox = $('#hs-edit [name="performers"]');
    providerBox.disabled = !$('#hs-edit [name="hs_vitals"]').checked;
    providerBox.closest("label").hidden = providerBox.disabled;
    if (providerBox.disabled) providerBox.checked = false;
    const encounters = $('#hs-edit [name="hs_visits"]');
    encounters.disabled = !!v;
    encounters.closest("label").hidden = !!v;
    $("#hs-coverage").textContent = v
      ? "The date, provider and office of this visit appear on the copy. Only care explicitly linked to this appointment is included."
      : "Leave From blank for all recorded history through the end date.";
    let count = 0;
    $("#hs-edit")
      .querySelectorAll("[name=letter]")
      .forEach((box) => {
        const h = get("aftercare_letters", box.value);
        const show = v
          ? h.procedure_ids.every((id) => get("procedures", id)?.completed_visit_id === v)
          : (!dates[0].value || h.service_date >= dates[0].value) &&
            (!dates[1].value || h.service_date <= dates[1].value);
        box.closest("label").hidden = !show;
        box.disabled = !show;
        if (!show) box.checked = false;
        else count++;
      });
    if ($("#hs-no-letters")) $("#hs-no-letters").hidden = count > 0;
  }
  function plan(d) {
    const f = new FormData($("#form"));
    const appointment_id = Number(f.get("visit")) || null;
    const keys = Object.keys(sections).filter((k) => f.get("hs_" + k));
    const instruction_ids = f.getAll("letter").map(Number);
    if (instruction_ids.length) keys.push("instructions");
    return {
      query: {
        patient_id: d.patient,
        title: f.get("title"),
        appointment_id,
        from: f.get("from") || "",
        through: f.get("through") || "",
        sections: keys,
        performers: f.has("performers"),
        instruction_ids,
        office: f.has("office"),
        message: f.get("message"),
        next_steps: f.get("next_steps"),
        contact: f.get("contact"),
      },
      previous_id: d.id,
      reason: f.get("reason") || "",
    };
  }
  action("hs-preview", async () => {
    const d = active;
    if (!d || d.patient !== patientId || d.epoch !== window.enamelSessionEpoch) return;
    scope();
    if (!$("#form").reportValidity()) return;
    const request = plan(d);
    if (!request.query.sections.length)
      throw Error("Choose one or more sections or signed instructions.");
    $("#form-error").textContent = "";
    const review = await api("summaries/preview", request);
    if (
      d !== active ||
      !$("#dialog").open ||
      d.patient !== patientId ||
      d.epoch !== window.enamelSessionEpoch
    )
      return;
    if (JSON.stringify(request) !== JSON.stringify(plan(d)))
      throw Error("The selection changed. Preview the current information again.");
    d.reviewed = request;
    d.digest = review.digest;
    $("#hs-edit").hidden = true;
    const box = $("#hs-preview");
    box.innerHTML =
      actions(b("Change selection", "hs-change")) +
      documentHTML(review) +
      confirm(
        request.query.performers
          ? "I verified the patient, wording and that each named provider performed the listed measurements."
          : "I checked the patient, selected information and wording in this copy.",
      );
    box.hidden = false;
    $("#dialog").scrollTop = 0;
    $("#fields").scrollTop = 0;
    box.querySelector("button").focus();
  });
  action("hs-change", () => {
    if (active) {
      active.reviewed = null;
      active.key = requestId();
    }
    $("#hs-edit").hidden = false;
    $("#hs-preview").hidden = true;
    $("#hs-preview").replaceChildren();
    $("#form-error").textContent = "";
    $("#dialog").scrollTop = 0;
    $("#fields").scrollTop = 0;
    $('#hs-edit [name="title"]').focus();
  });
  const key = (s) => ({
    patient_id: s.patient_id,
    summary_id: s.id,
    source_digest: s.source_digest,
  });
  async function checked(s) {
    const before = window.enamelSessionEpoch,
      pid = patientId;
    const data = await api("summaries/check", key(s));
    if (before !== window.enamelSessionEpoch || patientId !== pid || pid !== s.patient_id)
      throw Error("Reopen this patient copy.");
    return data;
  }
  action("hs-print", async (id) => {
    const s = currentCopy(id),
      shown = await checked(s);
    paper("Patient health summary", documentHTML(shown), "", async () => {
      const next = await checked(s);
      if (JSON.stringify(next) !== JSON.stringify(shown))
        throw Error("This copy changed. Open the latest summary.");
    });
  });
  action("hs-action", async (id, kind) => {
    const s = currentCopy(id),
      delivered = kind === "paper",
      request_id = requestId();
    if (delivered) await checked(s);
    dialog(
      delivered ? "Log paper delivery" : "Withdraw summary",
      `<div class="wide">${facts({ Patient: s.document.patient.name, Copy: `${s.title} · #${s.id}`, Signed: short(s.created_at) })}
      ${notice(delivered ? "Record a paper copy already handed to this patient. Printing alone does not confirm delivery." : "Withdrawal prevents future release. Previously printed or downloaded copies cannot be recalled.")}</div>` +
        field(
          "note",
          delivered ? "Private handoff note" : "Private withdrawal reason",
          "textarea",
          "",
          "required",
        ) +
        confirm(
          delivered
            ? "I verified the recipient and handed over this copy."
            : "Withdraw this version and retain the original in chart history.",
        ),
      (data) =>
        api("summaries/action", {
          ...key(s),
          action: kind,
          revision: s.revision,
          note: data.note,
          confirm: true,
          request_id,
        }),
      delivered ? "Record handoff" : "Confirm withdrawal",
    );
  });
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) active = null;
  });
  window.addEventListener("enamel-logout", () => {
    selected = 0;
    active = null;
  });
  window.enamelSummaries = { checkout, show, signed, checked };
})();

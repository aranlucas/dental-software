"use strict";
(() => {
  const {
    section,
    button: b,
    action,
    role,
    byId: get,
    dialog,
    notice,
    select,
    actions,
    go,
    note,
    check,
    confirm,
    requestId,
  } = workspace;
  const editable = () =>
    role("admin", "clinician") && !state.my_permissions?.blocked?.some((r) => r.key === "forms");
  const templates = () =>
    state.form_templates.filter(
      (t) => t.active && get("form_template_versions", t.current_version_id)?.kind === "consent",
    );
  const services = () =>
    related("procedures").filter((p) => ["planned", "accepted"].includes(p.status));
  const line = (p) => window.enamelConsentDocument.line(p);
  const forms = () =>
    related("patient_forms")
      .filter((f) => f.consent)
      .reverse();
  const changes = (f) => related("consent_actions").filter((x) => x.form_id === f.id);
  function draw() {
    if (!current()) return notice("Choose a patient to manage procedure consents.");
    const rows = forms(),
      review = window.enamelConsentReview.index(rows, related("consent_actions"));
    const help = !templates().length
      ? "An administrator can create a consent template in Patient forms."
      : !services().length
        ? "Plan treatment or accept a case before preparing a procedure consent."
        : "";
    return (
      toolbar(
        "Procedure consents",
        `${esc(current().name)} · Keep the treatment shown to the signer with each form.`,
        actions(
          b("Patient forms", `jump:Forms:${patientId}:Patient forms`),
          b("Consent requirements", "cr-settings"),
          editable() && !help ? b("Prepare consent", "consent-new", "") : "",
        ),
      ) +
      (help && editable() ? notice(help) : "") +
      window.enamelConsentRules.overview(current(), editable()) +
      panel(
        "Consent requests",
        rows.length
          ? table(
              ["Form", "Selected treatment", "Sign by", "Status", ""],
              rows.map((f) => {
                const ctx = f.consent;
                const status = review(f).label;
                const ready = status === "draft" && ctx.sign_by >= localDate();
                const close = changes(f).find((e) => e.status === "cancelled");
                return row([
                  `<strong>${esc(f.template_snapshot.title)}</strong><small>#${f.id} · Version ${f.template_snapshot.version}${f.correction ? ` · Corrects #${f.correction.source_id}` : ""}</small>`,
                  `${ctx.services.map((p) => `<div>${esc(line(p))}</div>`).join("")}<small>${esc([ctx.case?.name, ctx.visit?.start.replace("T", " ")].filter(Boolean).join(" · "))}</small>`,
                  esc(ctx.sign_by) +
                    `<small>${ctx.witness_required ? "Provider and witness" : "Provider"}</small>`,
                  badge(
                    status !== "draft"
                      ? status
                      : f.status === "draft" && !ready
                        ? "expired"
                        : f.status,
                  ) + `<small>${esc(close?.reason || f.signature?.signer_name || "")}</small>`,
                  actions(
                    b("Open consent", `consent-open:${f.id}`),
                    f.status === "final"
                      ? b("Review signatures", `consent-evidence:${f.id}`, "")
                      : "",
                    editable() && ready && !f.correction && !Object.keys(f.answers).length
                      ? b("Offer to patient", `make-pass:${f.id}:${patientId}`, "")
                      : "",
                    editable() && f.status === "draft"
                      ? b("Close draft", `consent-close:${f.id}`)
                      : "",
                  ),
                ]);
              }),
            )
          : notice(
              "Prepare a consent for one or more procedures. Accepting a financial option does not sign a consent.",
            ),
      )
    );
  }
  section("Forms", "Patient forms", "Consents", draw, () =>
    role("admin", "clinician", "read_only"),
  );
  function own(id) {
    const f = get("patient_forms", id);
    if (!f?.consent || f.patient_id !== patientId)
      throw Error("Select the original patient's consent.");
    return f;
  }
  action("consent-open", (id) => {
    const f = own(id);
    go("Forms", "Patient forms", patientId);
    openPatientForm(f.id);
  });
  action("consent-close", (id) => {
    const f = own(id),
      req = requestId();
    dialog(
      `Close unsigned form #${id}`,
      note(`${current().name} · ${f.template_snapshot.title}`) +
        field("reason", "Reason for closing", "textarea", "", "required maxlength=1000") +
        confirm("Keep this draft for history and prevent any further signing."),
      () =>
        api("consents/cancel", {
          form_id: f.id,
          revision: f.revision,
          patient_id: f.patient_id,
          reason: $("#fields [name=reason]").value,
          confirm: true,
          request_id: req,
        }),
      "Close unsigned form",
    );
  });

  function preview(s) {
    const t = window.enamelTranslations.definition(s);
    const display = (v) => (v === true ? "Checked" : v === false ? "Unchecked" : v);
    return `<div class="care-consent-review">
       <h3>${esc(s.patient_snapshot.name)} · ${esc(s.patient_snapshot.dob || "No date of birth")}</h3>
       ${window.enamelConsentDocument.contents(s.consent)}
       <strong>${esc(t.title)} · Version ${t.version}</strong>
       <div class="form-plain-text">${esc(t.body)}</div>
       <ol class="consent-review-list">${window.enamelFormConditions
         .fields(t)
         .map((q) => {
           const rules = q.show_if,
             source = rules ? t.fields.find((x) => x.key === rules.field) : null;
           return `<li>${esc(q.label)}${q.required ? " · Required" : ""}<small>${esc(q.options?.map((x) => window.enamelTranslations.value(s, q, x)).join(" / ") || q.type)}</small>${source ? `<small>If ${esc(source.label)} is ${esc(rules.values.map((x) => display(window.enamelTranslations.value(s, source, x))).join(" or "))}</small>` : ""}</li>`;
         })
         .join("")}</ol></div>`;
  }
  action("consent-new", () => prepare());
  window.enamelConsentForVisit = prepare;
  function prepare(requirement = null) {
    const pid = patientId,
      epoch = window.enamelSessionEpoch,
      p = current();
    const items = services();
    const options = related("treatment_cases").filter(
      (c) =>
        c.status === "accepted" &&
        c.options[c.selected_option]?.lines.some((l) => items.some((p) => p.id === l.procedure_id)),
    );
    const visits = related("appointments").filter(
      (a) =>
        !["completed", "broken", "cancelled"].includes(a.status) &&
        a.start.slice(0, 10) >= localDate() &&
        a.procedure_ids?.some((id) => items.some((p) => p.id === id)),
    );
    if (
      requirement &&
      (!editable() ||
        requirement.patient_id !== pid ||
        !visits.some((a) => a.id === requirement.appointment_id && a.start === requirement.start) ||
        !templates().some(
          (t) =>
            t.id === requirement.template_id &&
            t.current_version_id === requirement.template_version_id,
        ) ||
        requirement.missing.some((id) => !items.some((item) => item.id === id)))
    )
      throw Error("Refresh and review the appointment and procedures first.");
    let generation = 0,
      review = null;
    dialog(
      "Prepare procedure consent",
      note(
        `${p.name} · Select the exact treatment the patient will see. No fees or private case notes are included.`,
      ) +
        select(
          "template_id",
          "Consent template",
          templates().map((t) => [t.id, `${t.title} · #${t.id}`]),
          "",
          "required",
        ) +
        field(
          "sign_by",
          "Sign by",
          "date",
          requirement ? requirement.start.slice(0, 10) : dayOffset(localDate(), 30),
          `required min="${localDate()}" max="${dayOffset(localDate(), 366)}"`,
        ) +
        select("case_id", "Accepted case", [
          ["", "Any planned or accepted treatment"],
          ...options.map((c) => [c.id, `${c.name} · ${c.options[c.selected_option].name}`]),
        ]) +
        select("appointment_id", "Visit", [
          ["", "No visit link"],
          ...visits.map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.provider}`]),
        ]) +
        `<div class="wide"><strong>Procedures to include</strong>
        <div class="procedure-checks consent-selection">${items.map((p) => `<label><input type="checkbox" name="service_${p.id}">${esc(line(p))}</label>`).join("")}
        <p class="muted" data-no-services hidden>No procedures match both selections.</p></div>
        ${check("witness_required", "Request a separate witness signature along with the provider review")}</div>
        <div class="wide"><button type="button" class="secondary" data-preview-consent>Preview consent</button></div>
        <div class="wide" data-consent-result aria-live="polite"></div>`,
      async (d) => {
        if (!review || !d.confirm || JSON.stringify(input()) !== JSON.stringify(review.selection))
          throw Error("Preview and confirm the current selection first.");
        await api("consents/prepare", review);
      },
      "Create unsigned consent",
      true,
    );
    const root = $("#fields"),
      out = $("[data-consent-result]"),
      trigger = $("[data-preview-consent]");
    const el = (key) => root.querySelector(`[name="${key}"]`);
    if (requirement) {
      el("template_id").value = String(requirement.template_id);
      el("appointment_id").value = String(requirement.appointment_id);
      for (const key of ["template_id", "appointment_id", "case_id"]) el(key).disabled = true;
      el("witness_required").checked = requirement.witness_required;
      el("witness_required").disabled = requirement.witness_required;
      for (const item of items)
        el(`service_${item.id}`).checked = requirement.missing.includes(item.id);
    }
    const input = () => ({
      ...(requirement
        ? { requirement: { id: requirement.rule_id, digest: requirement.digest } }
        : {}),
      patient_id: pid,
      template_id: Number(el("template_id").value),
      case_id: Number(el("case_id").value) || null,
      appointment_id: Number(el("appointment_id").value) || null,
      sign_by: el("sign_by").value,
      witness_required: el("witness_required").checked,
      procedure_ids: items.filter((p) => el(`service_${p.id}`).checked).map((p) => p.id),
    });
    const update = () => {
      generation++;
      review = null;
      out.replaceChildren();
      const c = options.find((x) => x.id === Number(el("case_id").value));
      const a = visits.find((x) => x.id === Number(el("appointment_id").value));
      let shown = 0;
      for (const item of items) {
        const box = el(`service_${item.id}`);
        const ok =
          (!c || c.options[c.selected_option].lines.some((l) => l.procedure_id === item.id)) &&
          (!a || a.procedure_ids.includes(item.id));
        box.disabled = !!requirement || !ok;
        box.closest("label").hidden =
          !ok || (requirement && !requirement.missing.includes(item.id));
        if (!ok) box.checked = false;
        else shown++;
      }
      root.querySelector("[data-no-services]").hidden = shown > 0;
    };
    trigger
      .closest("form")
      .querySelectorAll("#fields input,#fields select")
      .forEach((x) => x.addEventListener("input", update));
    update();
    trigger.addEventListener("click", async () => {
      const selection = input(),
        turn = ++generation;
      const current = () =>
        turn === generation &&
        trigger.isConnected &&
        $("#dialog").open &&
        epoch === window.enamelSessionEpoch &&
        pid === patientId;
      trigger.disabled = true;
      review = null;
      out.replaceChildren();
      $("#form-error").textContent = "";
      try {
        const result = await api("consents/preview", selection);
        if (!current()) return;
        out.innerHTML =
          preview(result.snapshot) +
          confirm(
            "I verified the patient, exact procedures and consent text. Prepare this draft without releasing it.",
          );
        review = { selection, digest: result.digest, confirm: true, request_id: requestId() };
        out.scrollIntoView({ block: "nearest" });
      } catch (err) {
        if (current()) $("#form-error").textContent = err.message;
      } finally {
        trigger.disabled = false;
      }
    });
  }
})();

"use strict";
(() => {
  const {
    button: b,
    role,
    records,
    byId: get,
    notice,
    remote,
    select,
    dialog,
    note,
    actions,
    action,
    check,
    confirm,
    requestId,
  } = workspace;
  let editing = false,
    requests = [];
  window.addEventListener("enamel-logout", () => {
    editing = false;
    requests = [];
  });
  const versions = () => records("consent_requirements");
  const currentRules = () => new Map(versions().map((r) => [r.template_id, r]));
  const templates = () =>
    records("form_templates").filter(
      (t) => t.active && get("form_template_versions", t.current_version_id)?.kind === "consent",
    );
  function scope(d) {
    const names = Object.values(d.types);
    return [
      d.codes.join(", "),
      names.length ? names.join(", ") : "Any visit type",
      d.witness_required ? "Provider and witness" : "Provider",
      d.latest_required ? "Latest wording" : "Signed wording",
      d.visit_required ? "Same appointment" : "Same treatment",
    ]
      .map((s) => `<div>${esc(s)}</div>`)
      .join("");
  }
  function history(tpl) {
    const items = versions()
      .filter((r) => r.template_id === tpl)
      .reverse();
    return `<details><summary>History · ${items.length}</summary>
      ${items
        .map(
          (
            r,
          ) => `<div class="work-event"><strong>Version ${r.version} · ${esc(r.status)}</strong> · ${esc(r.recorded_by.name)} · ${esc(date(r.created_at))}
       <p>${esc(r.reason)}</p><p>${esc(r.definition.title)} · Template v${r.definition.version}</p>
       ${scope(r.definition)}</div>`,
        )
        .join("")}</details>`;
  }
  function settings() {
    const list = [...currentRules().values()];
    const content = list.length
      ? table(
          ["Consent", "When it applies", "History", ""],
          list.map((r) => {
            const d = r.definition,
              t = templates().find((t) => t.id === r.template_id);
            return row([
              `<strong>${esc(t?.title || d.title)}</strong><small>#${r.template_id} · Rule v${r.version}</small>${badge(r.status)}${!t ? "<small>Template inactive</small>" : t.current_version_id !== d.template_version_id ? "<small>New wording on file</small>" : ""}`,
              scope(d),
              history(r.template_id),
              role("admin")
                ? actions(
                    t
                      ? b(
                          r.status === "retired" ? "Reactivate" : "Edit requirement",
                          `cr-edit:${r.id}`,
                        )
                      : "",
                    r.status === "active" ? b("Retire", `cr-retire:${r.id}`) : "",
                  )
                : "",
            ]);
          }),
        )
      : notice("No practice requirements yet. Use an active consent template to start.");
    return panel(
      "Practice requirements",
      `<div class="body">${notice("Each template has one current rule. Every matching procedure is checked separately. Staff still review the consent and decide what to do.")}${content}</div>`,
      actions(
        role("admin") && templates().some((t) => !currentRules().has(t.id))
          ? b("Add requirement", "cr-edit", "")
          : "",
        b("Done", "cr-settings"),
      ),
    );
  }
  action("cr-settings", () => {
    editing = !editing;
    render();
  });
  action("cr-retire", (id) => {
    const r = get("consent_requirements", id),
      request_id = requestId();
    dialog(
      "Retire consent requirement",
      note(`${r.definition.title} · Existing drafts and signatures stay on file.`) +
        field("reason", "Reason for retiring", "textarea", "", "required maxlength=800") +
        confirm("Stop checking this rule on the schedule."),
      (d) =>
        api("consents/requirements", {
          previous_id: r.id,
          template_id: r.template_id,
          status: "retired",
          reason: d.reason,
          request_id,
          confirm: !!d.confirm,
        }),
      "Retire requirement",
    );
  });
  action("cr-edit", (id) => {
    const r = get("consent_requirements", id),
      d = r?.definition;
    const choices = templates().filter((t) =>
      r ? t.id === r.template_id : !currentRules().has(t.id),
    );
    const visits = records("visit_types").filter((t) => t.active);
    const unavailable = Object.entries(d?.types ?? {}).filter(
      ([id]) => !visits.some((v) => v.id === Number(id)),
    );
    const request_id = requestId();
    if (!choices.length)
      throw Error("Create a consent template or edit an existing requirement first.");
    dialog(
      r ? "Revise consent requirement" : "Add consent requirement",
      select(
        "template",
        "Consent template",
        choices.map((t) => [
          t.id,
          `${t.title} · v${get("form_template_versions", t.current_version_id).version}`,
        ]),
        r?.template_id ?? choices[0].id,
        "required",
      ) +
        field(
          "codes",
          "Matching procedure codes",
          "textarea",
          d?.codes.join(", ") || "",
          "required maxlength=2700",
        ) +
        note(
          "Enter up to 100 procedure codes, separated by spaces or commas. Each match refers to a planned or accepted service attached to that appointment.",
        ) +
        (unavailable.length
          ? note(
              `These visit types are no longer active and will be removed on save. Review your selection. ${unavailable.map(([, name]) => name).join(", ")}`,
            )
          : "") +
        (visits.length
          ? `<div class="wide"><h3>Limit to visit types</h3><p>Leave unchecked to include every type.</p><div class="procedure-checks">${visits.map((t) => check(`visit_${t.id}`, t.name, d?.types[t.id] ? "checked" : "")).join("")}</div></div>`
          : "") +
        `<div class="wide">${check("witness", "Request a separate witness signature", d?.witness_required ? "checked" : "")}${check("latest", "Require the current consent wording", d?.latest_required === false ? "" : "checked")}${check("visit", "Require a link to this exact appointment", d?.visit_required === false ? "" : "checked")}</div>` +
        field("reason", "Reason for this rule", "textarea", "", "required maxlength=800") +
        confirm("I reviewed the procedure codes, visit types and signature settings."),
      (input) => {
        const t = choices.find((x) => x.id === Number(input.template));
        if (!t) throw Error("Choose a consent template.");
        return api("consents/requirements", {
          status: "active",
          template_id: t.id,
          template_version_id: t.current_version_id,
          previous_id: r?.id ?? null,
          codes: input.codes
            .trim()
            .split(/[,\s]+/)
            .filter(Boolean),
          visit_type_ids: visits.filter((t) => input[`visit_${t.id}`]).map((t) => t.id),
          witness_required: !!input.witness,
          latest_required: !!input.latest,
          visit_required: !!input.visit,
          reason: input.reason,
          confirm: !!input.confirm,
          request_id,
        });
      },
      "Save requirement",
      true,
    );
  });
  function upcoming(data, editable) {
    const p = current();
    if (
      data.patient_id !== p?.id ||
      data.name !== p?.name ||
      (data.dob ?? null) !== (p.dob ?? null)
    )
      return notice("Patient details changed. Refresh before reviewing scheduled consents.");
    requests = data.rows;
    if (!requests.length) return "";
    return panel(
      "Scheduled consent checks",
      table(
        ["Appointment", "Consent", "Procedure and current status", ""],
        requests.map((q, i) => {
          const template = get("form_templates", q.template_id);
          const ready =
            editable &&
            q.active &&
            q.missing.length > 0 &&
            q.missing.length <= 40 &&
            template?.current_version_id === q.template_version_id;
          return row([
            `${esc(q.start.replace("T", " "))}<small>Visit #${q.appointment_id} · ${esc(q.provider)}</small>`,
            `<strong>${esc(q.title)}</strong><small>${q.witness_required ? "Provider and witness" : "Provider review"}</small>${!q.active ? badge("Template inactive") : ""}`,
            q.lines
              .map(
                (line) =>
                  `<div>${esc(window.enamelConsentDocument.line(line))}<small>${line.form_id ? `Form #${line.form_id} · ` : ""}${esc(line.status)}</small></div>`,
              )
              .join(""),
            ready
              ? b("Prepare missing consent", `cr-start:${i}`, "")
              : q.missing.length > 40
                ? "<small>Use Prepare consent in smaller groups.</small>"
                : "",
          ]);
        }),
      ),
      b("Refresh", "refresh"),
    );
  }
  action("cr-start", (i) => {
    const row = requests[i];
    if (!row || row.patient_id !== patientId) throw Error("Refresh the selected chart.");
    window.enamelConsentForVisit(row);
  });
  window.enamelConsentRules = {
    overview(p, editable) {
      requests = [];
      return (
        (editing ? settings() : "") +
        ([...currentRules().values()].some((r) => r.status === "active")
          ? remote("consents/requests", (data) => upcoming(data, editable), { patient_id: p.id })
          : "")
      );
    },
  };
})();

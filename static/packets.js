"use strict";
(() => {
  const {
    section,
    button: b,
    byId: get,
    records: all,
    role,
    action,
    check,
    select,
    dialog,
    actions,
    note,
    notice,
    go,
    remote,
    paper,
    requestId,
    summary,
    events,
    confirm,
  } = workspace;
  const clinical = () =>
      role("admin", "clinician") && !state.my_permissions?.blocked?.some((r) => r.key === "forms"),
    admin = () => role("admin");
  const name = (id) => get("form_templates", id)?.title || `Form #${id}`;
  const interval = (p) =>
    ({
      visit: "Every appointment",
      once: "Once",
      days: `Every ${p.interval} day${p.interval === 1 ? "" : "s"}`,
      months: `Every ${p.interval} month${p.interval === 1 ? "" : "s"}`,
    })[p.frequency];
  const audiences = {
    all: "All patients",
    new: "No completed visits",
    returning: "Returning patients",
  };
  const types = { once: "Once", visit: "Every appointment", months: "By month", days: "By day" };
  const descriptions = {
    due: "Needs draft",
    current: "Signed",
    ready: "Ready",
    started: "In progress",
    language_review: "Review language",
    unavailable: "Unavailable",
  };
  let group = [],
    focus = "",
    scope = "visits",
    filter = "all",
    queue = [];
  window.addEventListener("enamel-logout", () => {
    focus = "";
    scope = "visits";
    filter = "all";
    queue = [];
    group = [];
  });

  const optionName = (kind, id) => get(kind, id)?.name || `#${id}`;
  function describe(p) {
    const r = p?.criteria;
    if (!r) return "";
    return [
      r.min_age != null || r.max_age != null ? `Age ${r.min_age ?? 0}–${r.max_age ?? 150}` : "",
      r.office_ids.length
        ? `Office · ${r.office_ids.map((id) => optionName("office_sites", id)).join(", ")}`
        : "",
      r.visit_type_ids.length
        ? `Visit type · ${r.visit_type_ids.map((id) => optionName("visit_types", id)).join(", ")}`
        : "",
      r.providers.length ? `Provider · ${r.providers.join(", ")}` : "",
      r.codes.length ? `Procedure · ${r.codes.join(", ")}` : "",
    ]
      .filter(Boolean)
      .join(" / ");
  }
  function explanation(q) {
    const m = q.qualification?.matched;
    if (!m) return "";
    const labels = [
      m.age != null ? `Age ${m.age}` : "",
      m.office_id ? optionName("office_sites", m.office_id) : "",
      m.visit_type_id ? optionName("visit_types", m.visit_type_id) : "",
      m.providers?.join(", "),
      m.services?.map((s) => `${s.code} (#${s.id})`).join(", "),
    ].filter(Boolean);
    return labels.length
      ? `<p class="fp-matched"><b>Matches</b> · ${esc(labels.join(" · "))}</p>`
      : "";
  }
  function eligibility(p) {
    const rules = p?.criteria ?? {};
    const directory = all("providers");
    const names = directory.length
      ? directory.filter((x) => x.active).map((x) => x.name)
      : [
          ...new Set(
            ["schedules", "recurring_schedules", "appointments"]
              .flatMap((k) => all(k).flatMap((a) => [a.provider, a.secondary_provider]))
              .filter(Boolean),
          ),
        ];
    const items = (k) =>
      all(k)
        .filter((x) => x.active)
        .map((x) => [x.id, x.name]);
    const groups = [
      ["office_ids", "Offices", items("office_sites")],
      ["visit_type_ids", "Visit types", items("visit_types")],
      ["providers", "Providers", names.map((n) => [n, n])],
    ];
    const html = groups
      .map(([key, label, list]) => {
        const checked = rules[key] ?? [];
        for (const id of checked) {
          if (!list.some(([o]) => o === id))
            list.push([id, `${id} · unavailable, remove before saving`]);
        }
        if (!list.length) return "";
        list.sort((a, b) => a[1].localeCompare(b[1]));
        return `<fieldset class="procedure-checks"><legend>${esc(label)}</legend>${list.map(([id, title], i) => check(`match_${key}_${i}`, title, checked.includes(id) ? "checked" : "")).join("")}</fieldset>`;
      })
      .join("");
    const current = describe(p);
    return {
      html: `<details class="wide fp-criteria" ${current ? "open" : ""}><summary>Limit by age or scheduled care</summary>
       <p class="muted">Leave filters blank to include everyone in the selected group. Each filter must match. Select several choices in one group to match any of them.</p>
       <div class="fp-age">${field("min_age", "Minimum age", "number", rules.min_age ?? "", "min=0 max=150 step=1")}${field("max_age", "Maximum age", "number", rules.max_age ?? "", "min=0 max=150 step=1")}</div>
       <p class="muted">Age uses the visit or review date. A birth date is required to match an age limit.</p>
       ${field("codes", "Procedure codes (commas or spaces)", "textarea", rules.codes?.join(", ") ?? "", "maxlength=2800")}
       ${html}
       <p class="muted">Codes match attached planned or accepted care. Either booked provider can match. Filters for codes, offices, providers or visit types require an appointment.</p></details>`,
      data: (d) => ({
        min_age: d.min_age ? Number(d.min_age) : null,
        max_age: d.max_age ? Number(d.max_age) : null,
        codes: (d.codes ?? "")
          .trim()
          .split(/[,\s]+/)
          .filter(Boolean),
        ...Object.fromEntries(
          groups.map(([key, , list]) => [
            key,
            list.filter((_, i) => d[`match_${key}_${i}`]).map((x) => x[0]),
          ]),
        ),
      }),
    };
  }
  function config() {
    const packets = all("form_packets").slice().reverse();
    const list = (retired) => {
      const rows = packets.filter((p) => (p.status === "retired") === retired);
      return rows.length
        ? panel(
            retired ? "Retired packets" : "Available packets",
            table(
              ["Packet", "Patients", "Renewal", "Forms", ""],
              rows.map((p) =>
                row([
                  `<strong>${esc(p.name)}</strong><small>Version ${p.version}</small>`,
                  esc(audiences[p.audience]) + `<small>${esc(describe(p))}</small>`,
                  `${esc(interval(p))}<small>${p.on_update ? "Renew on template change" : "Keep existing renewals"}</small>`,
                  p.template_ids.map((id) => `<div>${esc(name(id))}</div>`).join(""),
                  actions(
                    b("Details", `fp-info:${p.id}`),
                    admin() && !retired
                      ? b("Revise", `fp-config:${p.id}`) + b("Retire", `fp-retire:${p.id}`)
                      : "",
                  ),
                ]),
              ),
            ),
          )
        : "";
    };
    return (
      toolbar(
        "Form packets",
        "Group intake and consent templates and choose when they are due.",
        admin() ? b("Create packet", "fp-config", "") : "",
      ) +
      (packets.length
        ? list(false) + list(true)
        : notice(
            "Create at least one intake or consent template in Patient forms, then combine them into a reusable packet.",
          )) +
      panel(
        "Preparing paperwork",
        `<div class="body"><p>Open Forms due to check each visit. Prepare creates the missing drafts together. Choose Share ready forms to review a patient pass before issuing it.</p>${actions(b("See forms due", "jump:Forms:" + patientId + ":Forms due"), b("View templates", "jump:Forms:" + patientId + ":Patient forms"))}</div>`,
      )
    );
  }
  section("Forms", "Patient forms", "Forms due", due);
  section("Forms", "Patient forms", "Packets", config);
  action("fp-config", (id) => {
    const p = get("form_packets", id),
      eligibilityFields = eligibility(p),
      templates = all("form_templates").filter(
        (t) =>
          t.active &&
          ["intake", "consent"].includes(get("form_template_versions", t.current_version_id)?.kind),
      );
    if (!templates.length)
      throw Error("Create an intake or consent template under Patient forms first.");
    dialog(
      p ? "Revise form packet" : "Create form packet",
      field("name", "Packet name", "text", p?.name || "", "required maxlength=140") +
        select("audience", "Applies to", Object.entries(audiences), p?.audience || "all") +
        select("frequency", "Renewal", Object.entries(types), p?.frequency || "once") +
        field("interval", "Interval", "number", p?.interval || 6, "required min=1 max=3650") +
        `<div class="wide">${check("on_update", "Require a new signature if a template version changes", p?.on_update === false ? "" : "checked")}</div>` +
        `<div class="wide"><h3>Include forms</h3><div class="procedure-checks">${templates.map((t) => check(`t_${t.id}`, `${t.title} · v${get("form_template_versions", t.current_version_id).version}`, p?.template_ids.includes(t.id) ? "checked" : "")).join("")}</div></div>` +
        eligibilityFields.html +
        note(
          "Only active consent and intake forms can be offered to patients. Due dates are based on the signature date. A correction keeps the original renewal date.",
        ),
      (d) =>
        api("packets/create", {
          name: d.name,
          audience: d.audience,
          criteria: eligibilityFields.data(d),
          frequency: d.frequency,
          interval: Number(d.interval) || 0,
          on_update: !!d.on_update,
          template_ids: templates.filter((t) => d[`t_${t.id}`]).map((t) => t.id),
          previous_id: p?.id ?? null,
          revision: p?.revision ?? null,
        }),
      p ? "Save new version" : "Save packet",
      true,
    );
    const repeat = $("#fields [name=frequency]"),
      n = $("#fields [name=interval]");
    function change() {
      n.disabled = !["months", "days"].includes(repeat.value);
      n.max = repeat.value === "months" ? 120 : 3650;
      n.closest("label").hidden = n.disabled;
    }
    repeat.addEventListener("change", change);
    change();
  });
  action("fp-info", (id) => {
    const p = get("form_packets", id);
    paper(
      "Form packet",
      `<article><h1>${esc(p.name)}</h1><p>Version ${p.version} · ${esc(p.status)} · ${esc(p.recorded_by.name)} · ${esc(date(p.created_at))}</p><p>${esc(audiences[p.audience])} · ${esc(interval(p))}</p>
   <p>${esc(describe(p))}</p><p>${p.on_update ? "New template versions require a new signature." : "Prior versions remain current through the regular due date."}</p><h2>Linked templates</h2>${p.template_ids.map((id) => `<p>#${id} · ${esc(name(id))}</p>`).join("")}${events(p)}</article>`,
    );
  });
  action("fp-retire", (id) => {
    const p = get("form_packets", id);
    dialog(
      "Retire packet",
      note(
        `${p.name} will no longer appear on the due list. Previously prepared forms and patient signatures stay on file.`,
      ) + field("reason", "Reason", "textarea", "", "required"),
      (d) => api(`packets/${p.id}/archive`, { revision: p.revision, reason: d.reason }),
      "Retire packet",
    );
  });
  window.enamelVisitForms = (pid, when) => {
    focus = when;
    scope = "patient";
    filter = "all";
    go("Forms", "Forms due", pid);
  };
  function due() {
    focus ||= localDate();
    queue = [];
    group = [];
    const url =
      `packets/due?day=${focus}` +
      (scope === "patient" && patientId ? `&patient_id=${patientId}` : "");
    return (
      toolbar(
        "Forms due",
        "Review outstanding paperwork before issuing a local patient pass.",
        actions(b("Refresh", "refresh"), b("Manage packets", `jump:Forms:${patientId}:Packets`)),
      ) +
      `<div class="rcm-filters" id="fp-filters">${field("fp_day", "Review date", "date", focus, "required")}${select(
        "fp_scope",
        "Show",
        [
          ["visits", "Scheduled visits"],
          ["patient", `Selected patient · ${current()?.name || "Choose patient"}`],
        ],
        scope,
      )}${select(
        "fp_filter",
        "Status",
        [
          ["all", "All packets"],
          ["due", "Needs drafts"],
          ["ready", "Ready to share"],
          ["started", "In progress"],
          ["language_review", "Review language"],
          ["current", "All signed"],
          ["unavailable", "Unavailable"],
        ],
        filter,
      )}</div>` +
      (all("form_packets").some((p) => p.status === "active")
        ? remote(url, draw)
        : notice("No active packets. Open Manage packets to set one up."))
    );
  }
  document.addEventListener("change", (e) => {
    if (!e.target.closest("#fp-filters")) return;
    const date = $("#fp-filters input").value;
    if (!date) return;
    focus = date;
    scope = $("#fp-filters [name=fp_scope]").value;
    filter = $("#fp-filters [name=fp_filter]").value;
    render();
  });
  const languageLabel = (l) =>
    l.translation
      ? `<small class="form-lang-context">${esc(l.translation.title)} · ${esc(window.enamelTranslations.tag(l.translation))}</small>`
      : "";
  const buttons = (q, i) => {
    const ready = q.lines.filter((l) => l.status === "ready").map((l) => l.form_id);
    const blocked = q.lines.some((l) => l.status === "unavailable");
    return actions(
      clinical() && !blocked && q.lines.some((l) => l.status === "due")
        ? b("Prepare packet", `fp-prepare:${i}`, "")
        : "",
      clinical() && ready.length ? b("Share ready forms", `fp-share:${i}`, "") : "",
      q.lines.some((l) => ["due", "ready"].includes(l.status))
        ? b("Print packet", `fp-print:${i}`)
        : "",
      b("Patient record", `jump:Forms:${q.patient_id}:Patient forms`),
    );
  };
  function draw(data) {
    queue = data.rows;
    const flat = queue.flatMap((p) => p.lines),
      count = (status) => {
        const lines = flat.filter((l) => l.status === status);
        return status === "due" ? lines.length : new Set(lines.map((l) => l.form_id)).size;
      };
    const shown = queue
      .map((q, i) => [q, i])
      .filter(
        ([q]) =>
          filter === "all" ||
          (filter === "current"
            ? q.lines.every((l) => l.status === "current")
            : q.lines.some((l) => l.status === filter)),
      );
    group = clinical()
      ? shown
          .map(([q]) => q)
          .filter(
            (q) =>
              q.appointment_id &&
              samePerson(q, data) &&
              q.revision === get("form_packets", q.packet_id)?.revision &&
              q.lines.some((l) => l.status === "due") &&
              !q.lines.some(
                (l) => l.status === "unavailable" || !get("form_template_versions", l.version_id),
              ),
          )
      : [];
    return (
      summary([
        ["Packets", queue.length, "For this date"],
        ["Needs draft", count("due"), "Outstanding requests"],
        ["Ready to share", count("ready"), "Distinct blank drafts"],
        ["Signed", count("current"), "Current through this date"],
      ]) +
      (group.length > 1
        ? `<div class="fp-bulk">${b("Prepare several packets", "fp-many", "")}<span>${group.length} scheduled packets need drafts in this view.</span></div>`
        : "") +
      (!shown.length
        ? notice("No matching packets. Try a different date or the selected patient view.")
        : shown
            .map(([q, i]) => {
              const p = get("form_packets", q.packet_id),
                patientLabel = patient(q.patient_id)?.name;
              if (
                !patientLabel ||
                !p ||
                !samePerson(q, data) ||
                q.revision !== p.revision ||
                q.lines.some((l) => l.version_id && !get("form_template_versions", l.version_id))
              )
                return notice("Patient or packet details changed. Refresh to view.");
              return panel(
                `${esc(patientLabel)} · ${esc(p.name)}`,
                `<div class="body"><p>${q.appointment_id ? `Visit #${q.appointment_id} · ${esc(q.start.replace("T", " "))}` : "Patient review without a visit"} · ${esc(interval(p))}</p>${explanation(q)}` +
                  table(
                    ["Form", "Last signed", "Next due", "Status", ""],
                    q.lines.map((l) =>
                      row([
                        `${esc(l.title || name(l.template_id))}${l.version ? ` <small>v${l.version}</small>` : ""}${languageLabel(l)}`,
                        esc(l.last || "—"),
                        esc(l.next || (l.status === "current" ? "Current" : "—")),
                        `<span class="badge ${["due", "language_review"].includes(l.status) ? "warm" : l.status === "unavailable" ? "gray" : ""}">${esc(descriptions[l.status])}</span>`,
                        l.form_id ? b(`Open #${l.form_id}`, `fp-open:${l.form_id}`) : "",
                      ]),
                    ),
                  ) +
                  buttons(q, i) +
                  "</div>",
              );
            })
            .join(""))
    );
  }
  action("fp-open", (id) => {
    const f = get("patient_forms", id);
    go("Forms", "Forms due", f.patient_id);
    openPatientForm(f.id);
  });

  function samePerson(q, data) {
    const saved = data.people?.[q.patient_id],
      local = patient(q.patient_id);
    return (
      saved && local && saved.name === local.name && (saved.dob ?? null) === (local.dob ?? null)
    );
  }
  async function currentPacket(q) {
    const active = window.enamelSessionEpoch;
    const current = await api(
      `packets/due?day=${q.day}&patient_id=${q.patient_id}`,
      undefined,
      "GET",
    );
    if (
      active !== window.enamelSessionEpoch ||
      !samePerson(q, current) ||
      !current.rows.some((row) => JSON.stringify(row) === JSON.stringify(q))
    )
      throw Error("The patient, appointment or forms changed. Refresh forms due.");
  }
  action("fp-share", async (i) => {
    const q = queue[i],
      active = window.enamelSessionEpoch,
      chart = patientId;
    await currentPacket(q);
    if (
      q !== queue[i] ||
      active !== window.enamelSessionEpoch ||
      chart !== patientId ||
      tab !== "Forms" ||
      !$("#fp-filters")
    )
      return;
    const ready = q.lines.filter((l) => l.status === "ready").map((l) => l.form_id);
    if (ready.length) window.enamelPacketPass(ready, q.patient_id);
  });

  function packetPage(q, p, person, l) {
    const template = get("form_template_versions", l.version_id);
    const translation = l.translation
      ? window.enamelTranslations.active(l.version_id).find((t) => t.id === l.translation.id)
      : null;
    if (!template || (l.translation && !translation))
      throw Error("The form or language changed. Refresh forms due.");
    const form = { template_snapshot: template, translation };
    const t = window.enamelTranslations.definition(form);
    const fields = window.enamelFormConditions.fields(t);
    const show = (field, value) => window.enamelTranslations.value(form, field, value);
    const es = translation?.language.split("-")[0] === "es";
    const tr = (en, spanish) => (es ? spanish : en);
    function directions(f) {
      if (!f.show_if) return "";
      const source = fields.find((p) => p.key === f.show_if.field);
      const choices = f.show_if.values
        .map((v) => (typeof v === "boolean" ? (v ? tr("Yes", "Sí") : "No") : show(source, v)))
        .join(tr(" or ", " o "));
      return es
        ? `<small>Responda solo si contestó “${esc(source.label)}” con ${esc(choices)}.</small>`
        : `<small>Answer only if you answered “${esc(source.label)}” with ${esc(choices)}.</small>`;
    }
    function blank(f) {
      if (f.type === "select") return f.options.map((o) => `☐ ${esc(show(f, o))}`).join(" &nbsp; ");
      if (f.type === "checkbox") return `☐ ${tr("Yes", "Sí")} &nbsp; ☐ No`;
      if (f.type === "date") return `${tr("Date", "Fecha")} ______________________`;
      return "___________________________________________________";
    }
    const questions = fields
      .map(
        (f) =>
          `<section class="fp-question">${directions(f)}<b dir="auto">${esc(f.label)}${f.required ? " *" : ""}</b><p>${blank(f)}</p></section>`,
      )
      .join("");
    return `<article lang="${esc(translation?.language || "en")}"><small>${esc(p.name)} · ${esc(q.day)} · ${tr("Template", "Plantilla")} #${l.template_id} · ${tr("Version", "Versión")} ${l.version}${translation ? ` · ${esc(translation.name)} · ${tr("Edition", "Edición")} ${translation.edition}` : ""}${l.form_id ? ` · ${tr("Draft", "Borrador")} #${l.form_id}` : ""}</small>
      <h1 dir="auto">${esc(t.title)}</h1><p>${esc(person.name)} · ${tr("Patient", "Paciente")} #${person.id}${q.appointment_id ? ` · ${tr("Visit", "Visita")} #${q.appointment_id}` : ""}</p><p dir="auto" class="ik-value">${esc(t.body)}</p>
      ${questions}
      <section class="fp-question"><p>${tr("Signature", "Firma")} _________________________________ &nbsp; ${tr("Date", "Fecha")} _______________</p><p>${tr("Print name", "Nombre en letra de imprenta")} _____________________ ${tr("Relationship", "Parentesco")} _____________________</p><small>${tr("Fictional patient information only · Manual copy", "Solo datos ficticios del paciente · Copia en papel")}</small></section></article>`;
  }
  action("fp-many", () => window.enamelPacketBatch(group));
  action("fp-prepare", (i) => {
    const q = queue[i],
      p = get("form_packets", q.packet_id),
      items = q.lines.filter((l) => l.status === "due"),
      request_id = requestId();
    dialog(
      "Prepare patient forms",
      note(
        `${patient(q.patient_id).name} · ${q.day} · ${p.name}${q.appointment_id ? ` · Visit #${q.appointment_id}` : ""}`,
      ) +
        `<div class="wide">${explanation(q)}${items.map((l) => `<div class="work-line"><b>${esc(l.title)}</b>Version ${l.version}${languageLabel(l)}</div>`).join("")}</div>` +
        confirm(
          "I checked the patient and forms. Create the missing drafts without issuing a pass.",
        ),
      () => api("packets/prepare", { preview: q, request_id }),
      "Create drafts",
    );
  });
  action("fp-print", (i) => {
    const q = queue[i],
      p = get("form_packets", q.packet_id),
      person = patient(q.patient_id);
    const pages = q.lines
      .filter((l) => ["ready", "due"].includes(l.status))
      .map((l) => packetPage(q, p, person, l));
    paper(
      "Print form packet",
      pages.join("") ||
        `<article><h2>${esc(person.name)} · ${esc(p.name)}</h2><p>No blank forms due. Open the signed record or the draft to print it individually.</p></article>`,
      "",
      () => currentPacket(q),
    );
  });
})();

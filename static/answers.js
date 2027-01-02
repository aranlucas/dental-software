"use strict";
(() => {
  const {
    section,
    action,
    role,
    byId: get,
    records: list,
    actions,
    button: b,
    notice,
    note,
    paper,
    dialog,
    confirm,
    check,
    select,
    events,
  } = workspace;
  const contact = Object.fromEntries(
    Object.entries(window.enamelIntakeFields.contact).filter(
      ([k]) => !["consent_text", "contact_preference", "recall_preference"].includes(k),
    ),
  );
  const health = { ...window.enamelIntakeFields.health, concerns: "Other concerns" };
  const links = { ...contact, ...health };
  const mapping = (id) =>
    list("intake_mappings").find((v) => v.version_id === id && v.status === "active");
  const admin = () => role("admin");
  const fieldLabel = (v, key) => v.fields.find((f) => f.key === key)?.label;
  const submitted = (kind, form) =>
    list(kind + "_intakes").find((o) => o.source?.form_id === form.id);
  const corrected = (f) => list("patient_forms").some((p) => p.correction?.source_id === f.id);
  const categories = [
    ["contact", "Contact", contact],
    ["health", "Health", health],
  ];
  let showAll = false;
  window.addEventListener("enamel-logout", () => {
    showAll = false;
  });
  function choices(form, map) {
    return categories
      .map(([k, label, names]) => {
        const linked = Object.keys(names).filter((t) => map?.links[t]);
        const answers = linked.map((t) => [
          t,
          map.links[t],
          typeof form.answers[map.links[t]] === "string" ? form.answers[map.links[t]].trim() : "",
        ]);
        const completed = answers.filter((a) => a[2]);
        const sent = submitted(k, form);
        const valid =
          !!completed.length &&
          (k === "contact" ||
            ["allergies", "medications", "conditions"].every((t) =>
              completed.some(([key]) => key === t),
            ));
        return { k, label, answers, valid, sent };
      })
      .filter((o) => o.answers.length || o.sent);
  }
  function routeOptions(form) {
    const v = form.template_snapshot,
      map = mapping(v.id),
      groups = choices(form, map),
      old = corrected(form);
    const status = old
      ? "Correction started"
      : groups.length
        ? groups
            .map(
              (g) =>
                `${g.label} · ${g.sent ? g.sent.status : g.valid ? "Available" : "Incomplete"}`,
            )
            .join("\n")
        : "No field links";
    return row([
      person(patient(form.patient_id)),
      `<b>${esc(v.title)}</b><small>#${form.id} · v${v.version}${form.correction ? ` · Corrects #${form.correction.source_id}` : ""}</small>`,
      `${esc(form.signature.signer_name)}<small>${esc(date(form.finalized_at))}</small>`,
      `<span class="ik-value">${esc(status)}</span>`,
      actions(
        b("Open signed form", `fp-open:${form.id}`),
        !old ? b("Compare answers", `ic-show:${form.id}`) : "",
        !old && map && role("admin", "clinician") && groups.some((g) => !g.sent && g.valid)
          ? b("Review answers", `af-route:${form.id}`, "")
          : "",
        groups.some((g) => g.sent)
          ? b("View handoff", `jump:Patients:${form.patient_id}:Intake`)
          : "",
        admin() && !map && !old ? b("Link fields", `af-new:${v.id}`) : "",
      ),
    ]);
  }
  function review() {
    const forms = list("patient_forms")
      .filter(
        (f) =>
          f.template_snapshot.kind === "intake" &&
          f.status === "final" &&
          (showAll || f.patient_id === patientId),
      )
      .reverse();
    const templates = list("form_template_versions")
      .filter((t) => t.kind === "intake")
      .reverse();
    const maps = list("intake_mappings").slice().reverse();
    return (
      toolbar(
        "Signed intake forms",
        "Check the original answers before routing them to the appropriate reviewer.",
        actions(
          b(showAll ? "Selected patient" : "All patients", "af-scope"),
          b("Refresh", "refresh"),
          b("Open intake review", `jump:Inbox:${patientId}:Intake review`),
        ),
      ) +
      panel(
        showAll
          ? "Practice submissions"
          : `Signed by or for ${esc(current()?.name || "the selected patient")}`,
        forms.length
          ? table(["Patient", "Signed form", "Signer", "Sections", ""], forms.map(routeOptions))
          : notice(
              "No signed intake forms in this view. Intake templates can be included in a form packet.",
            ),
      ) +
      panel(
        "Field links by template version",
        templates.length
          ? table(
              ["Intake template", "Version", "Linked questions", ""],
              templates.map((t) => {
                const m = mapping(t.id),
                  root = get("form_templates", t.template_id);
                return row([
                  esc(t.title),
                  `v${t.version} · ${root?.active && root.current_version_id === t.id ? "Current" : "Earlier"}`,
                  m ? `${Object.keys(m.links).length} linked` : "No links",
                  actions(
                    m ? b("Inspect links", `af-details:${m.id}`) : "",
                    admin()
                      ? m
                        ? b("Retire links", `af-retire:${m.id}`)
                        : b("Link questions", `af-new:${t.id}`)
                      : "",
                  ),
                ]);
              }),
            )
          : notice("Create an intake template with text or choice questions in Patient forms."),
      ) +
      (maps.some((m) => m.status === "retired")
        ? panel(
            "Previous field links",
            table(
              ["Template", "Retired", ""],
              maps
                .filter((m) => m.status === "retired")
                .map((m) => {
                  const t = get("form_template_versions", m.version_id);
                  return row([
                    `${esc(t.title)} · v${t.version}`,
                    esc(date(m.events.at(-1).recorded_at)),
                    b("View retired links", `af-details:${m.id}`),
                  ]);
                }),
            ),
          )
        : "")
    );
  }
  section("Forms", "Patient forms", "Signed intakes", review);
  action("af-scope", () => {
    showAll = !showAll;
    render();
  });
  action("af-new", (id) => {
    const v = get("form_template_versions", id);
    const questions = v.fields.filter((f) => ["text", "select"].includes(f.type));
    if (!questions.length)
      throw Error(
        "This version has no text or choice fields. Add questions to a new template version.",
      );
    const options = [["", "No link"], ...questions.map((f) => [f.key, `${f.label} (${f.key})`])];
    const selects = (fields) =>
      Object.entries(fields)
        .map(([k, label]) => select(k, label, options))
        .join("");
    dialog(
      "Link intake questions",
      note(
        `${v.title} · v${v.version}. Select the question that supplies each value. Use each question once. Blank answers are ignored.`,
      ) +
        `<h3 class="wide">Contact changes</h3>${selects(contact)}<h3 class="wide">Clinical answers</h3>` +
        note(
          "Link allergies, medications and health conditions together, or leave all clinical questions unlinked. Other concerns are optional.",
        ) +
        selects(health) +
        confirm(
          "I checked the links. All questions assigned to contact changes may be reviewed at reception.",
        ),
      (d) =>
        api("answer-maps", {
          version_id: v.id,
          links: Object.fromEntries(
            Object.keys(links)
              .filter((k) => d[k])
              .map((k) => [k, d[k]]),
          ),
          confirm: true,
        }),
      "Save field links",
      true,
    );
  });
  action("af-details", (id) => {
    const m = get("intake_mappings", id),
      v = get("form_template_versions", m.version_id);
    paper(
      "Field links",
      `<article><h2>${esc(v.title)} · v${v.version}</h2><p>${esc(m.recorded_by.name)} · ${esc(date(m.created_at))} · ${esc(m.status)}</p>${table(
        ["Form question", "Destination", "Who reviews"],
        Object.entries(m.links).map(([t, k]) =>
          row([
            esc(fieldLabel(v, k)),
            esc(links[t]),
            contact[t] ? "Contact team" : "Clinical team",
          ]),
        ),
      )}${events(m)}</article>`,
    );
  });
  action("af-retire", (id) => {
    const m = get("intake_mappings", id);
    dialog(
      "Retire field links",
      note("This stops new imports using these links. Existing reviews stay on file.") +
        field("reason", "Reason", "textarea", "", "required"),
      (d) => api(`answer-maps/${id}/retire`, { revision: m.revision, reason: d.reason }),
      "Retire links",
    );
  });
  action("af-route", async (id) => {
    const f = get("patient_forms", id),
      v = f.template_snapshot,
      m = mapping(v.id),
      groups = choices(f, m),
      compare = window.enamelIntakeCompare,
      doc = await compare.read(f);
    if (!doc) return;
    const earlier = doc.status === "comparable";
    const section = (g) => {
      const msg =
        g.k === "contact"
          ? "These changes will be visible at reception."
          : "Health answers are visible to clinical chart reviewers.";
      return (
        `<div class="wide ik-sheet"><h3>${esc(g.label)}</h3><p>${msg}</p>` +
        table(
          ["Question", ...(earlier ? ["Previous answer"] : []), "Signed answer", "Send as"],
          g.answers.map(([name, key, answer]) =>
            row([
              esc(fieldLabel(v, key)),
              ...(earlier ? [compare.previous(doc, key)] : []),
              `<span class="ik-value">${esc(answer || "Blank · ignored")}</span>${window.enamelTranslations.captured(f, key)}`,
              esc(links[name]),
            ]),
          ),
        ) +
        (g.sent
          ? notice(`Already routed · ${g.sent.status}`)
          : !g.valid
            ? notice("The signed form does not have complete answers for this section.")
            : check(g.k, `Send ${g.label.toLowerCase()} answers for review`)) +
        "</div>"
      );
    };
    dialog(
      "Review signed answers",
      note(
        `${patient(f.patient_id).name} · ${v.title} · Form #${f.id} · Signed by ${f.signature.signer_name} on ${date(f.finalized_at)}`,
      ) +
        (f.translation
          ? `<div class="wide">${window.enamelTranslations.context(doc.current.translation)}${notice("The chart receives the original option value. Check the wording the patient signed beside it.")}</div>`
          : "") +
        compare.routeIntro(doc) +
        groups.map(section).join("") +
        confirm("I checked this patient’s signed answers and selected the appropriate reviewers."),
      (d) =>
        api("care/answers", {
          patient_id: f.patient_id,
          form_id: f.id,
          mapping_id: m.id,
          comparison_digest: doc.digest,
          revision: f.revision,
          contact: !!d.contact,
          health: !!d.health,
          confirm: true,
        }),
      "Send to intake review",
      true,
    );
  });
})();

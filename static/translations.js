"use strict";
(() => {
  const {
    section,
    role,
    dialog,
    action,
    actions,
    button: b,
    confirm,
    check,
    select,
    notice,
    requestId,
    records: rows,
    byId: get,
    paper,
  } = workspace;
  const admin = () => role("admin");
  const template = (id) => get("form_template_versions", Number(id));
  const all = () => rows("form_translations");
  const active = (id) =>
    [
      ...new Map(
        all()
          .filter((r) => r.version_id === id)
          .map((r) => [r.language, r]),
      ).values(),
    ].filter((r) => r.active);
  const history = (id, language) =>
    all()
      .filter((r) => r.version_id === id && (!language || language === r.language))
      .reverse();
  const tag = (r) => `${r.name} · ${r.language} · Edition ${r.edition}`;
  function definition(f) {
    const t = f.template_snapshot,
      w = f.translation?.content;
    if (!w) return t;
    return {
      ...t,
      title: w.title,
      body: w.body,
      fields: t.fields.map((q, i) => ({ ...q, label: w.fields[i].label })),
    };
  }
  function value(f, q, answer) {
    if (!f.translation || q.type !== "select") return answer;
    const i = q.options.indexOf(answer);
    return i === -1 ? answer : f.translation.content.fields.find((x) => x.key === q.key).options[i];
  }
  function banner(f, canEdit) {
    const data = f.translation,
      choices = active(f.template_snapshot.id);
    const hasChoice = choices.length || data;
    if (!hasChoice) return "";
    const expired = !!data && !choices.some((x) => x.id === data.id);
    const label = data ? tag(data) : "Original wording";
    const usable =
      canEdit && !f.correction && !state.my_permissions?.blocked?.some((r) => r.key === "forms");
    const message = f.correction
      ? "A correction keeps the wording of the original signed copy."
      : expired && canEdit
        ? "This wording was replaced or retired. Choose a current version before signing."
        : data
          ? `Original title · ${f.template_snapshot.title}`
          : "";
    return `<div class="form-lang-banner"><div><strong>${esc(label)}</strong>${message ? `<p>${esc(message)}</p>` : ""}</div>${usable ? b("Change form language", `form-lang-use:${f.id}`) : ""}</div>`;
  }
  action("form-lang-use", (id) => {
    const f = activePatientForm,
      epoch = window.enamelSessionEpoch;
    const current = () =>
      epoch === window.enamelSessionEpoch &&
      tab === "Forms" &&
      patientId === f.patient_id &&
      activePatientForm?.id === f.id &&
      activePatientForm?.revision === f.revision &&
      $("#patient-answers");
    if (!f || Number(id) !== f.id || f.status !== "draft" || f.correction || !current())
      throw Error("Reopen an unsigned form.");
    const choices = [
      ...(f.translation ? [["original", "Original wording"]] : []),
      ...active(f.template_snapshot.id)
        .filter((r) => r.id !== f.translation?.id)
        .map((r) => [r.id, tag(r)]),
    ];
    const started =
      f.prefill ||
      Object.keys(f.answers).length ||
      [...$("#patient-answers").elements].some((e) =>
        e.type === "checkbox" ? e.checked : !!e.value,
      );
    dialog(
      "Change form language",
      notice(
        `${f.patient_snapshot.name} · ${f.template_snapshot.title}. This changes only the wording for this draft.`,
      ) +
        select("wording", "New wording", [["", "Select wording"], ...choices], "", "required") +
        (started
          ? check(
              "clear_answers",
              "Clear saved and unsaved answers, including any copied answers.",
              "required",
            )
          : "") +
        confirm("I will review the new wording and enter the answers again."),
      async (d) => {
        if (!current()) throw Error("This form changed. Open it again.");
        const saved = await api(`translations/${id}/use`, {
          patient_id: f.patient_id,
          revision: f.revision,
          translation_id: d.wording === "original" ? null : Number(d.wording),
          clear_answers: !!d.clear_answers,
          confirm: !!d.confirm,
        });
        if (current()) {
          const i = state.patient_forms.findIndex((x) => x.id === saved.id);
          if (i >= 0) state.patient_forms[i] = saved;
          activePatientForm = saved;
          renderPatientForm();
        }
        return { skipReload: true };
      },
      "Change wording",
    );
  });
  const describe = (q) =>
    [q.type, q.required ? "Required" : "Optional", q.show_if ? "Conditional" : ""]
      .filter(Boolean)
      .join(" · ");
  function formsList() {
    const list = rows("form_templates").slice().reverse();
    const body = list
      .map((t) => {
        const version = template(t.current_version_id),
          versions = history(version.id),
          now = active(version.id);
        const previous = all().some((x) => x.template_id === t.id);
        const choices = now
          .map(
            (r) =>
              `<div class="form-lang-row"><span><b>${esc(r.name)}</b> · ${esc(r.language)}<small>${esc(r.alias)} · Edition ${r.edition} · ${esc(r.content.title)}</small></span>${actions(b("Read wording", `form-lang-read:${r.id}`), admin() && t.active ? b("Revise", `form-lang-edit:${version.id}:${r.id}`) : "", admin() ? b("Retire", `form-lang-retire:${r.id}`) : "")}</div>`,
          )
          .join("");
        const old = versions.filter(
          (r) =>
            !r.active &&
            !now.some((x) => x.language === r.language) &&
            r.id === versions.find((x) => x.language === r.language).id,
        );
        const retired = old
          .map(
            (r) =>
              `<div class="form-lang-row"><span>${esc(r.name)} · Retired</span>${b("Reopen language", `form-lang-edit:${version.id}:${r.last_id}`)}</div>`,
          )
          .join("");
        const previousVersion =
          version.parent_version_id &&
          active(version.parent_version_id).filter(
            (x) => !versions.some((row) => row.language === x.language),
          );
        const reuse = (previousVersion || [])
          .map(
            (r) =>
              `<div class="form-lang-row"><span>${esc(r.name)}<small>Previous template version · Review every field</small></span>${b("Adapt wording", `form-lang-edit:${version.id}:${r.id}`)}</div>`,
          )
          .join("");
        return `<section class="form-lang-template"><header><div><h3>${esc(t.title)}</h3><small>Version ${version.version} · ${esc(version.kind)} · ${version.fields.length} questions${t.active ? "" : " · Inactive"}</small></div>${actions(previous ? b("History", `form-lang-history:${t.id}`) : "", admin() && t.active ? b("Add language", `form-lang-edit:${version.id}`, "") : "")}</header>${choices || `<p>Original wording only</p>`}${admin() && t.active ? retired + reuse : ""}</section>`;
      })
      .join("");
    return `<div class="form-lang-page">${toolbar("Form languages", "Translate a specific template version. The chart keeps the original answer values and the wording used at signing.")}${notice("New drafts match a patient’s language to the language name, code or staff label. Review each translation with a qualified reader. Clinical notes and service descriptions stay in the language entered.")}${body || notice("Create a form template first.")}</div>`;
  }
  section("Forms", "Patient forms", "Form languages", formsList, () =>
    role("admin", "clinician", "read_only"),
  );
  function sourceRow(original, key, title, initial, limit = 200, long = false) {
    return `<div class="form-lang-pair"><span><small>Original</small>${esc(original)}</span>${field(key, title, long ? "textarea" : "text", initial, `required maxlength="${limit}" autocomplete="off" dir="auto"`)}</div>`;
  }
  function textPairs(v, old) {
    const original = old && template(old.version_id),
      drafts = old?.content;
    const same = (k) => (drafts && original[k] === v[k] ? drafts[k] : "");
    let pairs = sourceRow(v.title, "tl_title", "Translated title", same("title"));
    if (v.body?.trim())
      pairs += sourceRow(v.body, "tl_body", "Translated introduction", same("body"), 20000, true);
    const qs = window.enamelFormConditions.fields(v);
    for (const [i, q] of qs.entries()) {
      const previous = original?.fields.find((x) => x.key === q.key && x.type === q.type);
      const before = drafts?.fields.find((x) => x.key === q.key);
      const label = previous && previous.label === q.label ? before?.label : "";
      pairs += `<fieldset><legend>Question ${i + 1} · ${esc(describe(q))}</legend>${sourceRow(q.label, "question_" + i, `Question ${i + 1}`, label)}${(
        q.options || []
      )
        .map((label, j) => {
          const index = previous?.options?.indexOf(label) ?? -1;
          return sourceRow(
            label,
            `option_${i}_${j}`,
            `Question ${i + 1}, choice ${j + 1}`,
            index < 0 ? "" : before.options[index],
            100,
          );
        })
        .join("")}</fieldset>`;
    }
    return pairs;
  }
  function content(v, d) {
    return {
      title: d.tl_title.trim(),
      body: d.tl_body?.trim() || "",
      fields: v.fields.map((q, i) => ({
        key: q.key,
        label: d["question_" + i].trim(),
        options: (q.options || []).map((_, j) => d[`option_${i}_${j}`].trim()),
      })),
    };
  }
  function copy(t, w) {
    const v = w.content;
    return `<div class="form-lang-copy" lang="${esc(w.language)}" dir="auto"><h3>${esc(v.title)}</h3><p>${esc(v.body)}</p><ol>${v.fields.map((q, i) => `<li><b>${esc(q.label)}</b>${t.fields[i].required ? " *" : ""}${q.options.length ? `<ul>${q.options.map((x) => `<li>${esc(x)}</li>`).join("")}</ul>` : ""}</li>`).join("")}</ol></div>`;
  }
  action("form-lang-edit", (id, oldId) => {
    const t = template(id),
      source = oldId && get("form_translations", oldId);
    if (!admin() || !t) throw Error("Choose an active template.");
    const last = source ? history(t.id, source.language)[0]?.id : null;
    const request_id = requestId();
    dialog(
      source ? "Review translation" : "Add form language",
      `<div class="wide form-lang-head"><h3>${esc(t.title)} · Version ${t.version}</h3><p>${source && source.version_id !== t.id ? "Only unchanged questions and options were copied. " : ""}Use a language code such as es or pt-BR. Match an existing language by code, patient-facing name or staff label.</p></div>` +
        field(
          "language",
          "Language code",
          "text",
          source?.language || "",
          `required maxlength="7" pattern="[a-z]{2,3}(-[A-Z]{2})?" placeholder="es" ${source ? "readonly" : ""}`,
        ) +
        field(
          "language_name",
          "Name shown to patients",
          "text",
          source?.name || "",
          'required maxlength=60 placeholder="Español" dir="auto"',
        ) +
        field(
          "language_alias",
          "Staff language label",
          "text",
          source?.alias || "",
          'required maxlength=60 placeholder="Spanish"',
        ) +
        `<div class="wide form-lang-pairs">${textPairs(t, source)}</div><details class="wide form-lang-details"><summary>Read translated wording</summary><div id="form-lang-preview"></div></details>` +
        confirm(
          "I reviewed the complete translation, including the order and meaning of every option.",
        ),
      async (d) =>
        api("translations/publish", {
          version_id: t.id,
          language: d.language.trim(),
          name: d.language_name.trim(),
          alias: d.language_alias.trim(),
          last_id: last ?? null,
          content: content(t, d),
          request_id,
          confirm: !!d.confirm,
        }),
      "Publish translation",
      true,
    );
    const form = $("#form"),
      preview = $("#form-lang-preview"),
      details = preview.closest("details");
    const refresh = () => {
      if (!details.open) return;
      const data = Object.fromEntries(new FormData(form));
      preview.innerHTML = copy(t, { language: data.language, content: content(t, data) });
    };
    details.addEventListener("toggle", refresh);
    for (const control of $("#fields").querySelectorAll("input:not([type=checkbox]),textarea"))
      control.addEventListener("input", () => {
        form.elements.confirm.checked = false;
        refresh();
      });
  });
  action("form-lang-retire", (id) => {
    const r = get("form_translations", id);
    dialog(
      "Retire translation",
      notice(
        `${r.content.title} · ${tag(r)}. Unsigned originals in this language will require review. Signed forms and corrections keep this wording.`,
      ) +
        field("reason", "Reason for retiring", "text", "", "required maxlength=400") +
        confirm("Retire this language for this version."),
      (d) => api(`translations/${id}/retire`, { reason: d.reason.trim(), confirm: !!d.confirm }),
      "Retire translation",
    );
  });
  function article(r) {
    const t = template(r.version_id);
    return `<article><h2>${esc(t.title)} · Version ${t.version}</h2><p>${esc(tag(r))} · ${esc(r.recorded_by?.name)} · ${esc(date(r.created_at))}</p>${r.active ? copy(t, r) : `<p>Retired · ${esc(r.reason)}</p>`}</article>`;
  }
  action("form-lang-read", (id) => paper("Translation", article(get("form_translations", id))));
  action("form-lang-history", (id) =>
    paper(
      "Translation history",
      all()
        .filter((x) => x.template_id === Number(id))
        .reverse()
        .map(article)
        .join(""),
    ),
  );

  function context(t) {
    return t
      ? `<small class="form-lang-context" lang="${esc(t.language)}" dir="auto">${esc(t.title)} · ${esc(tag(t))}</small>`
      : "";
  }
  function response(q) {
    return q
      ? `<small class="form-lang-signed" dir="auto">${esc(q.label)}${q.choice ? ` · ${esc(q.choice)}` : ""}</small>`
      : "";
  }
  function captured(f, key) {
    if (!f.translation) return "";
    const q = definition(f).fields.find((item) => item.key === key);
    if (!q || !Object.hasOwn(f.answers, key)) return "";
    return response({
      label: q.label,
      choice: q.type === "select" ? value(f, q, f.answers[key]) : null,
    });
  }
  window.enamelTranslations = {
    definition,
    value,
    banner,
    active,
    tag,
    context,
    response,
    captured,
  };
})();

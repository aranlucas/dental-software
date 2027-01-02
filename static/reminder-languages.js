"use strict";
(() => {
  const { check, select, notice } = workspace;
  const examples = {
    confirmation: [
      "Confirme su cita",
      "Hola, {first}. Confirme su cita en {practice} el {date} a las {time}. Comuníquese con nosotros si necesita cambiarla.",
    ],
    appointment: [
      "Próxima cita",
      "Hola, {first}. Le esperamos para su cita con {provider} el {date} a las {time}. Gracias, {practice}.",
    ],
    recall: [
      "Programe su próxima visita",
      "Hola, {first}. Su próxima visita está prevista para el {date}. Comuníquese con {practice} para elegir una hora.",
    ],
    followup: [
      "Después de su visita",
      "Hola, {first}. Gracias por visitar {practice} el {date}. Si tiene preguntas, comuníquese con nuestra clínica.",
    ],
    missed: [
      "Elija otra fecha",
      "Hola, {first}. No pudimos atenderle el {date}. Comuníquese con {practice} para programar una nueva cita.",
    ],
  };
  function label(language) {
    if (!language) return "";
    const reason = {
      unspecified: "No preference recorded",
      primary: "Matches preference",
      translation: "Matches preference",
      fallback: `No match for ${language.requested} · Using default`,
    }[language.mode];
    return `<small class="rem-language-note${language.mode === "fallback" ? " fallback" : ""}">${esc(language.name)} · ${esc(reason)}</small>`;
  }
  function review(rule) {
    const config = rule.language_profile;
    if (!config) return "";
    return `<details class="rem-language-review"><summary>${esc(config.primary.name)} · ${config.alternatives.length} additional ${config.alternatives.length === 1 ? "language" : "languages"}</summary>
     <small>${config.unmatched === "hold" ? "Hold when unmatched" : "Use default when unmatched"}</small>
     ${config.alternatives.map((x) => `<div lang="${esc(x.language)}" dir="auto"><small>${esc(x.name)} · ${esc(x.language)}</small><b>${esc(x.subject)}</b><p>${esc(x.body)}</p></div>`).join("")}</details>`;
  }
  function identity(prefix, item) {
    return `<div class="rem-language-identity">${field(prefix + "language", "Code", "text", item.language || "", 'maxlength=7 pattern="[a-z]{2,3}(-[A-Z]{2})?" placeholder="es" required')}${field(prefix + "name", "Patient label", "text", item.name || "", 'maxlength=60 required placeholder="Español"')}${field(prefix + "alias", "Staff label", "text", item.alias || "", 'maxlength=60 required placeholder="Spanish"')}</div>`;
  }
  function attach(config) {
    const root = $("#rem-languages");
    root.innerHTML = `${check("lang_enabled", "Match the patient’s preferred language", config ? "checked" : "")}
      <fieldset class="rem-language-set">
        <legend>Message languages</legend>
        <p>Use the stored language code, patient label or staff label. If the patient has no preference, use the default.</p>
        <div class="rem-default"><b>Default message above</b>${identity("primary_", config?.primary || { language: "en", name: "English", alias: "English" })}</div>
        ${select(
          "lang_fallback",
          "When the preference has no match",
          [
            ["hold", "Hold for staff review"],
            ["default", "Use default wording"],
          ],
          config?.unmatched || "hold",
        )}
        <div class="rem-other-languages"></div>
        <div class="actions">
        <button type="button" class="secondary" data-language-add>Add language</button>
        <button type="button" class="secondary" data-spanish-example>Add Spanish example</button></div>
        <small>Use language codes such as es or pt-BR. Spanish uses long dates and 24-hour times. Other translations outside English use numeric dates and 24-hour times.</small>
        ${check("lang_confirm", "I reviewed the default and each translated message.", "required")}
      </fieldset>${config ? `<div class="rem-language-disable">${notice("This revision will remove language choices. The default message will apply to all preferences.")}${check("lang_disable", "Remove language matching on this rule.", "required")}</div>` : ""}`;
    let next = 0;
    const form = $("#form"),
      toggle = root.querySelector('[name="lang_enabled"]'),
      fields = root.querySelector(".rem-language-set"),
      disabled = root.querySelector(".rem-language-disable"),
      body = root.querySelector(".rem-other-languages"),
      attest = fields.querySelector('[name="lang_confirm"]'),
      spanish = root.querySelector("[data-spanish-example]"),
      add = root.querySelector("[data-language-add]");
    const cards = () => Array.from(body.querySelectorAll(".rem-language-copy"));
    const value = (name) => form.elements.namedItem(name).value.trim();
    function counts() {
      const existing = cards();
      const labels = [
        value("primary_language"),
        ...existing.map((x) => value(x.dataset.prefix + "language")),
      ];
      add.disabled = existing.length >= 16;
      spanish.disabled = add.disabled || labels.includes("es");
    }
    function refresh() {
      fields.hidden = fields.disabled = !toggle.checked;
      if (disabled) {
        disabled.hidden = toggle.checked;
        const input = disabled.querySelector("input");
        input.disabled = toggle.checked;
        if (toggle.checked) input.checked = false;
      }
      attest.checked = false;
      counts();
    }
    function insert(item = {}, focus = true) {
      if (cards().length >= 16) return;
      const prefix = `add_${next++}_`;
      const block = document.createElement("fieldset");
      block.className = "rem-language-copy";
      block.dataset.prefix = prefix;
      block.innerHTML = `<legend>Additional language</legend><button type="button" class="secondary" data-remove-lang>Remove language</button>
         ${identity(prefix, item)}
         ${field(prefix + "subject", "Translated subject", "text", item.subject || "", 'required dir="auto" maxlength=160')}
         ${field(prefix + "body", "Translated message", "textarea", item.body || "", 'required rows=4 dir="auto" maxlength=2400')}`;
      body.append(block);
      block.querySelector("[data-remove-lang]").onclick = () => {
        block.remove();
        refresh();
        add.focus();
      };
      refresh();
      if (focus) block.querySelector(item.language ? "textarea" : "input").focus();
    }
    toggle.onchange = refresh;
    add.onclick = () => insert();
    spanish.onclick = () => {
      const [subject, body] = examples[value("event")];
      insert({ language: "es", name: "Español", alias: "Spanish", subject, body });
    };
    for (const item of config?.alternatives || []) insert(item, false);
    refresh();
    root.addEventListener("input", (event) => {
      if (event.target !== attest && !disabled?.contains(event.target)) refresh();
    });
    // The surrounding form is reused for the next dialog. Bind to its current
    // controls so reopening the editor never attaches stale event handlers.
    for (const name of [
      "name",
      "subject",
      "body",
      "event",
      "channel",
      "offset_hours",
      "window_hours",
      "skip_confirmed",
    ]) {
      form.elements.namedItem(name).addEventListener("input", refresh);
    }
    function data(prefix) {
      return {
        language: value(prefix + "language"),
        name: value(prefix + "name"),
        alias: value(prefix + "alias"),
      };
    }
    return () => {
      if (!toggle.checked) {
        if (disabled && !disabled.querySelector("input").checked)
          throw Error("Confirm removal of language matching.");
        return null;
      }
      if (!attest.checked) throw Error("Review each language before saving this rule.");
      return {
        primary: data("primary_"),
        unmatched: value("lang_fallback"),
        confirm: true,
        alternatives: cards().map((el) => {
          const k = el.dataset.prefix;
          return { ...data(k), subject: value(k + "subject"), body: value(k + "body") };
        }),
      };
    };
  }
  window.enamelReminderLanguages = { attach, label, review };
})();

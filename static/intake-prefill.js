"use strict";
(() => {
  const { dialog, button: b, check, action, note, confirm, notice, byId: get } = workspace;
  const editable = () => !state.my_permissions?.blocked?.some((r) => r.key === "forms");
  const signed = (draft) =>
    related("patient_forms").some(
      (f) =>
        f.status === "final" &&
        f.template_id === draft.template_id &&
        f.template_snapshot.id === draft.template_snapshot.id,
    );
  function eligible(f) {
    return (
      f?.status === "draft" &&
      f.template_snapshot.kind === "intake" &&
      !f.prefill &&
      !f.correction &&
      !Object.keys(f.answers).length &&
      signed(f)
    );
  }
  function banner(f, canEdit) {
    if (f.prefill) {
      const n = f.prefill.fields.length;
      return `<div class="intake-copy-note">${notice(`Started with ${n} previous ${n === 1 ? "answer" : "answers"} from intake #${f.prefill.source_id}, signed ${date(f.prefill.source_signed_at)}. ${f.status === "draft" ? "Check each answer for changes before signing." : "The signed answers below include any edits."}`)}
       ${canEdit && editable() ? b("Clear copied answers", `ip-clear:${f.id}`) : ""}</div>`;
    }
    if (!canEdit || !editable() || !eligible(f)) return "";
    return `<div class="intake-copy-note"><span>Returning patient · Start blank or review earlier answers.</span>${b("Review prior answers", `ip-options:${f.id}`)}</div>`;
  }
  const description = (v) => (v === true ? "Yes" : v === false ? "No" : v);
  function questionFields(doc, prefix = "previous_") {
    return `<div class="wide ip-answers">${window.enamelTranslations.context(doc.source_translation)}${doc.items.map((q, i) => `<div class="ip-answer">${check(prefix + i, q.label, `data-ip-key="${esc(q.key)}"`)}<p>${esc(description(q.answer))}</p>${window.enamelTranslations.response(doc.source_wording?.[q.key])}${q.parent ? `<small>Requires “${esc(doc.items.find((f) => f.key === q.parent)?.label)}”</small>` : ""}</div>`).join("")}</div>`;
  }
  function bind(root, doc) {
    const options = [...root.querySelectorAll("[data-ip-key]")];
    function sync() {
      const chosen = new Set();
      for (const [i, q] of doc.items.entries()) {
        const box = options[i];
        box.disabled = !!q.parent && !chosen.has(q.parent);
        if (box.disabled) box.checked = false;
        if (box.checked) chosen.add(q.key);
      }
      return [...chosen];
    }
    for (const item of options) item.addEventListener("change", sync);
    sync();
    return sync;
  }
  function request(f) {
    return { patient_id: f.patient_id, form_id: f.id, revision: f.revision };
  }
  function editor(id) {
    const f = get("patient_forms", id),
      scope = $("#patient-answers"),
      epoch = window.enamelSessionEpoch;
    const current = () =>
      scope?.isConnected &&
      epoch === window.enamelSessionEpoch &&
      tab === "Forms" &&
      patientId === f?.patient_id &&
      activePatientForm?.id === f?.id &&
      activePatientForm?.revision === f?.revision;
    if (!current() || !editable() || f.status !== "draft")
      throw Error("Open the current intake draft first.");
    const changed = () =>
      [...scope.elements].some((el) => (el.type === "checkbox" ? el.checked : !!el.value));
    const apply = async (path, payload) => {
      if (!current()) throw Error("The draft changed. Reopen it.");
      if (path === "prefill" && changed())
        throw Error("This draft has unsaved changes. Clear the entries or save this draft.");
      const saved = await api(`patient-forms/${path}`, { ...request(f), ...payload });
      if (current()) {
        const index = state.patient_forms.findIndex((x) => x.id === saved.id);
        if (index >= 0) state.patient_forms[index] = saved;
        activePatientForm = saved;
        renderPatientForm();
      }
      return { skipReload: true };
    };
    return { f, current, changed, apply };
  }
  action("ip-options", async (id) => {
    const { f, current, changed, apply } = editor(id);
    if (!eligible(f) || changed())
      throw Error("Copy only into a blank intake. Clear your entries or save this draft.");
    const { proposal: doc } = await api("patient-forms/prefill-options", request(f));
    if (!current() || $("#dialog").open) return;
    if (changed()) throw Error("You started entering answers. No earlier answers were added.");
    if (!doc)
      throw Error(
        "No matching signed intake is available. Check for changes or continue with a blank form.",
      );
    let fields;
    dialog(
      "Review prior intake answers",
      note(
        `${f.patient_snapshot.name} · ${doc.title} · Version ${doc.version} · Intake #${doc.source_id} signed ${date(doc.signed_at)}. Required acknowledgements start blank. Check for changes before signing.`,
      ) +
        questionFields(doc) +
        confirm("I checked the patient and each selected answer."),
      (d) => apply("prefill", { digest: doc.digest, fields: fields(), confirm: !!d.confirm }),
      "Copy selected answers",
      true,
    );
    const options = $("#fields .ip-answers");
    fields = bind(options, doc);
    options.addEventListener("change", () => {
      $("#fields [name=confirm]").checked = false;
    });
    $("#dialog").addEventListener("close", () => options.remove(), { once: true });
  });
  action("ip-clear", (id) => {
    const { f, apply } = editor(id);
    dialog(
      "Clear copied answers",
      note(
        `${f.patient_snapshot.name} · ${f.template_snapshot.title} · Draft #${f.id}. All saved and unsaved edits on this draft will also be cleared. Earlier signed forms are unchanged.`,
      ) + confirm("Clear every answer on this unsigned draft."),
      (d) => apply("reset-prefill", { confirm: !!d.confirm }),
      "Clear all draft answers",
    );
  });

  function grantControls(drafts) {
    const allowed =
      editable() &&
      !state.my_permissions?.blocked?.some((r) => r.key === "portal") &&
      workspace.role("admin", "clinician");
    if (!allowed) return () => [];
    const entries = new Map(),
      pending = new Set(),
      modal = $("#dialog"),
      epoch = window.enamelSessionEpoch;
    const alive = () => modal.open && window.enamelSessionEpoch === epoch;
    for (const f of drafts.filter(eligible)) {
      const box = $(`#fields [name=release_${f.id}]`);
      const area = document.createElement("div");
      area.className = "wide ip-release";
      const group = box.closest(".procedure-checks");
      group.after(area);

      const confirmationError = `Select and confirm the answers for intake #${f.id} or remove the prior answers.`;
      const waiting = `Wait for the answers for intake #${f.id} or deselect the form.`;
      function dismiss() {
        const error = $("#form-error");
        if (error && [confirmationError, waiting].includes(error.textContent))
          error.textContent = "";
      }
      function rebuild() {
        entries.delete(f.id);
        pending.delete(f.id);
        dismiss();
        area.hidden = !box.checked;
        area.replaceChildren();
        if (area.hidden) return;
        const title = document.createElement("h4");
        title.textContent = `${window.enamelTranslations.definition(f).title} · #${f.id}`;
        const toggle = document.createElement("button");
        toggle.type = "button";
        toggle.className = "secondary";
        toggle.textContent = `Review answers to share for #${f.id}`;
        const output = document.createElement("div");
        output.setAttribute("aria-live", "polite");
        area.append(title, toggle, output);
        toggle.addEventListener("click", async () => {
          if (entries.has(f.id)) {
            rebuild();
            return;
          }
          if (toggle.disabled) return;
          toggle.disabled = true;
          pending.add(f.id);
          output.textContent = "Checking the prior intake…";
          const current = () =>
            alive() && patientId === f.patient_id && toggle.isConnected && box.checked;
          try {
            const { proposal: doc } = await api("patient-forms/prefill-options", request(f));
            if (!current()) return;
            if (!doc) {
              output.textContent = "No current prior answers. This intake will start blank.";
              return;
            }
            output.innerHTML = `<p>Choose what ${esc(f.patient_snapshot.name)} can see from intake #${doc.source_id} signed ${esc(date(doc.signed_at))}. Share only on a private device.</p>${questionFields(doc, `intake_${f.id}_`)}${check(`confirm_prior_${f.id}`, "Allow this patient to see the selected previous answers on this pass.")}`;
            toggle.textContent = "Remove prior answers";
            const fields = bind(output, doc),
              confirmBox = output.querySelector(`[name=confirm_prior_${f.id}]`);
            output.querySelector(".ip-answers").addEventListener("change", () => {
              confirmBox.checked = false;
            });
            output.addEventListener("change", dismiss);
            entries.set(f.id, () => {
              const keys = fields();
              if (!keys.length && !confirmBox.checked) return null;
              if (!current() || !keys.length || !confirmBox.checked) throw Error(confirmationError);
              return { form_id: f.id, digest: doc.digest, fields: keys, confirm: true };
            });
          } catch (error) {
            if (current()) output.textContent = error.message;
          } finally {
            if (current()) {
              pending.delete(f.id);
              dismiss();
            }
            toggle.disabled = false;
          }
        });
      }
      box.addEventListener("change", rebuild);
      rebuild();
      modal.addEventListener(
        "close",
        () => {
          area.remove();
          entries.clear();
        },
        { once: true },
      );
    }
    return () => {
      if (pending.size)
        throw Error(
          `Wait for the answers for intake #${pending.values().next().value} or deselect the form.`,
        );
      return [...entries.values()].map((build) => build()).filter(Boolean);
    };
  }
  window.enamelIntakePrefill = { banner, grantControls };
})();

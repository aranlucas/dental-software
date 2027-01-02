"use strict";
(() => {
  const V = window.enamelSpeech,
    M = dictationModel;
  const { button: b, action, select, check } = workspace;
  const button = (mode) =>
    V.activeRole()
      ? `<div class="wide dict-link">${b("Dictate or paste text", "dict-clinic:" + mode)}<small>Review additions before inserting them.</small></div>`
      : "";
  function fields(form, mode) {
    const list = [];
    function add(element, command, name = command) {
      if (
        !element ||
        element.disabled ||
        element.readOnly ||
        !(element.tagName === "TEXTAREA" || element.type === "text")
      )
        return;
      list.push({
        element,
        name,
        command,
        short: element.type === "text",
        before: element.value,
        limit: element.maxLength > 0 ? element.maxLength : 20000,
      });
    }
    if (mode === "soap") {
      for (const key of M.soap) add(form.elements.namedItem(key.toLowerCase()), key);
      if (list.length !== 4) throw Error("Open the examination again.");
    } else if (mode === "progress") {
      add(form.elements.namedItem("pn_body"), "Note", "Note text");
      const inputs = form.querySelectorAll("#pn-prompts textarea, #pn-prompts input[type=text]");
      for (const [i, el] of inputs.entries()) {
        const number = i + 1,
          label = el.closest("label")?.firstChild?.textContent?.trim();
        add(el, "Prompt " + number, `Prompt ${number} · ${label || "Template answer"}`);
      }
    }
    if (!list.length) throw Error("Open an editable exam or progress note.");
    return list;
  }
  action("dict-clinic", (mode) => {
    const parent = $("#dialog"),
      form = $("#form"),
      person = current(),
      source = state,
      epoch = window.enamelSessionEpoch;
    if (!parent.open || !person || !V.activeRole() || document.querySelector("#dictation")) return;
    const targets = fields(form, mode),
      visit = form.elements.namedItem(mode === "soap" ? "appointment_id" : "pn_visit"),
      visitId = visit?.value,
      template = form.elements.namedItem("pn_template"),
      templateId = template?.value;
    const valid = () =>
      parent.open &&
      epoch === window.enamelSessionEpoch &&
      source === state &&
      person === current() &&
      V.activeRole() &&
      visitId === visit?.value &&
      templateId === template?.value &&
      targets.every(
        (t) =>
          t.element.isConnected &&
          form.contains(t.element) &&
          !t.element.disabled &&
          !t.element.readOnly &&
          t.element.value === t.before,
      );
    const panel = document.createElement("dialog");
    panel.id = "dictation";
    panel.setAttribute("aria-label", "Review dictated text");
    panel.innerHTML = `<div class="dict-panel">
     <div class="dict-heading"><div><h2>Dictate or paste text</h2><p>${esc(person.name)} · #${person.id} · ${esc(person.dob || "No birth date")} · ${mode === "soap" ? "Examination" : "Progress note"}</p></div><button type="button" class="icon" aria-label="Close dictation" data-dict="cancel">×</button></div>
     ${V.markup()}
     <div class="dict-target">${select(
       "destination",
       "Add to",
       targets.map((t, i) => [i, t.name]),
       0,
     )}
        <button type="button" class="secondary" data-dict="undo">Undo phrase</button>
     </div>
     <label class="dict-text">Text to add<textarea class="dict-add" spellcheck="false" autocorrect="off" autocomplete="off" placeholder="Type, paste or dictate what you want to record."></textarea></label>
     <div class="dict-activity" aria-live="polite"></div>
     <details class="dict-help"><summary>Speaking and editing</summary>
       <p>Say “next section”, “previous section”, “undo phrase”, “new paragraph” or “stop listening” on its own. Say “section ${esc(targets[0].command)}” to return here. ${mode === "progress" ? "Use the number shown to move, for example “section prompt 1”. Only free text prompts are available." : "Use full section names, for example “section Assessment”."}</p>
       <p>Type to correct the current addition. Manual edits clear the phrase undo history. The transcript stays in this window until inserted. Verify every word and field before continuing.</p>
     </details>
     ${
       mode === "soap"
         ? `<details class="dict-split"><summary>Paste labeled SOAP sections</summary>
      <p>Start each section on its own line with a full heading and a colon. Each addition follows any existing text in that section.</p>
      <label>Section text<textarea spellcheck="false" autocorrect="off" autocomplete="off" placeholder="Subjective: …&#10;Objective: …&#10;Assessment: …&#10;Plan: …"></textarea></label>
      <button class="secondary" type="button" data-dict="split">Separate by heading</button>
     </details>`
         : ""
     }
     <div class="dict-review" aria-label="Combined draft preview"></div>
     <div class="dict-errors" role="alert"></div>
     ${check("reviewed", "I checked each addition and its destination against the visit.")}
     <div class="dict-end"><button type="button" class="secondary" data-dict="cancel">Discard additions</button>
       <button type="button" data-dict="insert">Insert reviewed text</button></div>
    </div>`;
    document.body.append(panel);
    panel.showModal();
    const root = panel.querySelector(".dict-panel"),
      places = panel.querySelector("[name=destination]"),
      editor = panel.querySelector(".dict-add"),
      paste = panel.querySelector(".dict-split textarea"),
      confirmed = panel.querySelector("[name=reviewed]"),
      message = panel.querySelector(".dict-activity"),
      problem = panel.querySelector(".dict-errors"),
      preview = panel.querySelector(".dict-review");
    let index = 0,
      lines = targets.map(() => ""),
      history = [],
      control,
      proposed = [],
      fault = "",
      closed = false;
    const pick = (name) => panel.querySelector(`[data-dict="${name}"]`);
    function flip() {
      const active = control?.active();
      confirmed.disabled = !!(
        active ||
        !proposed.length ||
        problem.textContent ||
        paste?.value.trim()
      );
      pick("insert").disabled = confirmed.disabled || !confirmed.checked;
      pick("undo").disabled = !!active || history.length === 0;
      if (pick("split")) pick("split").disabled = !!active;
      places.disabled = !!active;
      editor.readOnly = !!active;
      if (paste) paste.readOnly = !!active;
    }
    function additions(next) {
      const writes = M.validate(targets, next);
      if (mode !== "progress") return writes;
      const t = workspace.byId(
        "progress_templates",
        Number(templateId || $("#pn-prompts")?.dataset.template),
      );
      const revised = new Map(writes.map((w) => [targets[w.index].element.name, w.value]));
      const value = (name) =>
        (revised.get(name) ?? form.elements.namedItem(name)?.value ?? "").trim();
      const combined = (t?.prompts || []).flatMap((p, i) => {
        const answer = value("prompt_" + i);
        return answer ? [p.label + " — " + answer] : [];
      });
      if (value("pn_body")) combined.push(value("pn_body"));
      if (new TextEncoder().encode(combined.join("\n")).length > 20000)
        throw Error(
          "Shorten the complete note to 20,000 bytes, including prompt labels and answers.",
        );
      return writes;
    }
    function refresh() {
      confirmed.checked = false;
      places.value = String(index);
      const target = targets[index];
      if (editor.value !== lines[index]) editor.value = lines[index];
      message.textContent = `${target.name} · ${lines[index].length} added characters · ${target.before.length} already present`;
      problem.textContent = fault;
      proposed = [];
      try {
        proposed = additions(lines);
      } catch (e) {
        problem.textContent = e.message;
      }
      if (paste?.value.trim() && !problem.textContent)
        problem.textContent = "Separate the labeled text or clear it before inserting.";
      preview.innerHTML = proposed.length
        ? `<h3>Review combined text</h3>${proposed
            .map(({ index: i }) => {
              const t = targets[i];
              return `<section><button type="button" class="secondary" data-focus="${i}">${esc(t.name)}</button>
          ${t.before ? `<div class="dict-before">${esc(t.before)}</div>` : ""}<div class="dict-after">${esc(lines[i].trim())}</div></section>`;
            })
            .join("")}`
        : `<p>New text will appear here with any existing content.</p>`;
      flip();
    }
    function switchField(to) {
      index = to;
      refresh();
    }
    function change(next) {
      history.push({ index, lines });
      if (history.length > 100) history.shift();
      lines = next;
      fault = "";
      refresh();
    }
    function undo() {
      if (history.length) {
        const prior = history.pop();
        index = prior.index;
        lines = prior.lines;
        fault = "";
      }
      refresh();
    }
    function phrase(text) {
      try {
        const result = M.phrase(targets, lines, index, text);
        if (result.action === "pause") return control.stop();
        if (result.action === "go") return switchField(result.index);
        if (result.action === "undo") return undo();
        change(result.lines);
        editor.scrollTop = editor.scrollHeight;
      } catch (e) {
        control.stop();
        fault = `Phrase not added. ${e.message} Edit the active field to continue.`;
        refresh();
      }
    }
    function close(changed) {
      if (closed) return;
      closed = true;
      parent.removeEventListener("close", discard);
      panel.close();
      panel.replaceChildren();
      panel.remove();
      if (changed && parent.open && window.enamelStaff)
        $("#form-error").textContent =
          "The chart or form changed. Dictation was discarded. Review this draft before continuing.";
    }
    function discard() {
      control.dispose();
    }
    control = V.bind(root, {
      quality: "dictation",
      current: valid,
      phrase,
      change: (on) => {
        if (on) confirmed.checked = false;
        flip();
      },
      close,
    });
    parent.addEventListener("close", discard, { once: true });
    confirmed.addEventListener("change", flip);
    places.addEventListener("change", () => switchField(Number(places.value)));
    editor.addEventListener("input", () => {
      lines = lines.slice();
      lines[index] = editor.value;
      history = [];
      fault = "";
      refresh();
    });
    paste?.addEventListener("input", () => {
      fault = "";
      refresh();
    });
    pick("split")?.addEventListener("click", () => {
      try {
        const chunks = M.split(paste.value),
          next = lines.map((before, i) => M.append(before, chunks[i]));
        M.validate(targets, next);
        paste.value = "";
        paste.closest("details").open = false;
        change(next);
        switchField(chunks.findIndex((x) => x));
      } catch (e) {
        fault = e.message;
        refresh();
      }
    });
    for (const button of panel.querySelectorAll("[data-dict=cancel]"))
      button.addEventListener("click", discard);
    pick("undo").addEventListener("click", undo);
    preview.addEventListener("click", (event) => {
      const to = event.target.closest("[data-focus]");
      if (to && !control.active()) {
        switchField(+to.dataset.focus);
        editor.focus();
      }
    });
    pick("insert").addEventListener("click", () => {
      if (!valid()) return control.dispose("context");
      if (
        control.active() ||
        !confirmed.checked ||
        confirmed.disabled ||
        !proposed.length ||
        problem.textContent
      )
        return;
      const writes = additions(lines);
      const attestation = form.elements.namedItem("attest");
      if (attestation?.type === "checkbox") attestation.checked = false;
      for (const { index: i, value } of writes) targets[i].element.value = value;
      const first = targets[writes[0].index].element;
      control.dispose();
      for (const { index: i } of writes)
        targets[i].element.dispatchEvent(new Event("input", { bubbles: true }));
      first.focus();
      first.setSelectionRange(first.value.length, first.value.length);
    });
    refresh();
    editor.focus({ preventScroll: true });
  });
  window.enamelDictation = { button };
})();

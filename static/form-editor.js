"use strict";
(() => {
  const get = (row, key) => row.querySelector(`[data-schema="${key}"]`);
  const keys = /^[a-z][a-z0-9_]{0,63}$/;
  const rows = (root) => Array.from(root.querySelectorAll(".schema-row"));
  function question(f = {}) {
    return `<div class="schema-row">
      <div class="question-head wide"><strong></strong><div>
      <button type="button" class="secondary" data-move="-1">Move up</button>
      <button type="button" class="secondary" data-move="1">Move down</button>
      <button type="button" class="secondary" data-remove>Remove field</button></div></div>
      <label>Label<input data-schema="label" value="${esc(f.label || "")}" required maxlength="200"></label>
      <label>Field key<input data-schema="key" value="${esc(f.key || "")}" required pattern="[a-z][a-z0-9_]{0,63}" placeholder="e.g. contact_time"></label>
      <label>Type<select data-schema="type">${["text", "checkbox", "select", "date"].map((t) => `<option ${t === f.type ? "selected" : ""}>${t}</option>`).join("")}</select></label>
      <label class="schema-required"><input data-schema="required" type="checkbox" ${f.required ? "checked" : ""}> Required</label>
      <label class="schema-options">Select choices (one per line)<textarea data-schema="options" rows="3">${esc((f.options || []).join("\n"))}</textarea></label>
      <div class="question-rule wide">
        <label>Show this question<select data-schema="source"></select></label>
        <fieldset><legend>When the answer is</legend><div data-choices></div></fieldset>
        <small role="status"></small>
      </div></div>`;
  }
  const base = (row) => {
    const val = (k) => get(row, k).value.trim(),
      type = val("type");
    return {
      key: val("key"),
      label: val("label"),
      type,
      required: get(row, "required").checked,
      ...(type === "select"
        ? {
            options: val("options")
              .split("\n")
              .map((v) => v.trim())
              .filter(Boolean),
          }
        : {}),
    };
  };
  const capture = (row) => {
    const field = get(row, "source").value;
    if (!field) return null;
    return {
      field,
      values: Array.from(row.querySelectorAll("[data-pick]:checked"), (el) =>
        JSON.parse(el.dataset.pick),
      ),
    };
  };
  const possible = (f) =>
    f.type === "checkbox" ? (f.required ? [true] : [true, false]) : f.options;
  const sourceAllowed = (f) => keys.test(f.key) && ["select", "checkbox"].includes(f.type);
  function refresh(root, previous) {
    const all = rows(root);
    const items = all.map(base);
    all.forEach((row, index) => {
      const current = previous ? previous[index]?.show_if : capture(row);
      const earlier = items.slice(0, index).filter(sourceAllowed);
      const source = get(row, "source"),
        container = row.querySelector(".question-rule");
      const from = earlier.find((f) => f.key === current?.field);
      const choices = from ? possible(from) : [];
      row.querySelector(".question-head strong").textContent = `Question ${index + 1}`;
      row.querySelector('[data-move="-1"]').disabled = index === 0;
      row.querySelector('[data-move="1"]').disabled = index === all.length - 1;
      row.querySelector(".schema-options").hidden = items[index].type !== "select";
      container.hidden = !current && !earlier.length;
      source.replaceChildren(new Option("Always", ""));
      for (const f of earlier) source.add(new Option(`If “${f.label || f.key}” · ${f.key}`, f.key));
      if (current && !from) source.add(new Option(`Unavailable · ${current.field}`, current.field));
      source.value = current?.field || "";
      const fieldset = container.querySelector("fieldset");
      fieldset.hidden = !from;
      const display = (choice) =>
        choice === true ? "Checked" : choice === false ? "Unchecked" : choice;
      container.querySelector("[data-choices]").innerHTML = choices
        .map(
          (choice) =>
            `<label><input type="checkbox" data-pick="${esc(JSON.stringify(choice))}" ${current?.values.includes(choice) ? "checked" : ""}>${esc(display(choice))}</label>`,
        )
        .join("");
      const warn =
        current && !from
          ? "Choose an earlier checkbox or select question, or choose Always."
          : current && !choices.some((v) => current.values.includes(v))
            ? "Choose at least one answer."
            : "";
      container.querySelector("small").textContent = warn;
      source.setCustomValidity(warn);
    });
  }
  function read(root) {
    const result = [];
    for (const row of rows(root)) {
      const item = base(row);
      if (!item.label || !keys.test(item.key) || result.some((f) => f.key === item.key))
        throw Error("Give each question a label and a unique lowercase field key.");
      if (
        item.type === "select" &&
        (!item.options.length ||
          item.options.length > 30 ||
          new Set(item.options).size !== item.options.length)
      )
        throw Error(`Enter 1–30 different choices for ${item.label}.`);
      const condition = capture(row);
      if (condition) {
        const from = result.find((f) => f.key === condition.field && sourceAllowed(f));
        if (
          !from ||
          !condition.values.length ||
          !condition.values.every((v) => possible(from).includes(v))
        )
          throw Error(`Review the condition on ${item.label}.`);
        item.show_if = condition;
      }
      result.push(item);
    }
    return result;
  }
  const markup = (questions) => `<div class="wide question-editor">
      <div id="schema-fields">${questions.map(question).join("")}</div>
      <div class="question-controls">
      <button type="button" class="secondary" data-new-field>+ Add field</button>
      <button type="button" class="secondary" data-test-fields>Preview questions</button>
      </div><div class="question-example" hidden></div></div>`;
  function bind(questions) {
    const root = document.querySelector(".question-editor");
    const preview = root.querySelector(".question-example");
    const fail = (message) => {
      document.querySelector("#form-error").textContent = message;
    };
    const clear = () => {
      preview.hidden = true;
      preview.replaceChildren();
      fail("");
    };
    function update(event) {
      if (preview.contains(event.target)) return;
      clear();
      const el = event.target;
      if (el.matches("[data-pick]")) {
        const row = el.closest(".schema-row");
        const source = rows(root)
          .map(base)
          .find((f) => f.key === get(row, "source").value);
        if (source?.type === "checkbox" && el.checked)
          for (const other of row.querySelectorAll("[data-pick]"))
            if (other !== el) other.checked = false;
        const valid = !!row.querySelector("[data-pick]:checked");
        const msg = valid ? "" : "Choose at least one answer.";
        row.querySelector(".question-rule small").textContent = msg;
        get(row, "source").setCustomValidity(msg);
        return;
      }
      if (el.matches('[data-schema="source"]'))
        el.closest(".question-rule").querySelector("[data-choices]").replaceChildren();
      if (el.matches("[data-schema]")) refresh(root);
    }
    root.addEventListener("input", update);
    const form = root.closest("form");
    for (const input of form.querySelectorAll('[name="title"],[name="body"]'))
      input.addEventListener("input", clear);
    root.addEventListener("click", (event) => {
      const btn = event.target.closest("button");
      if (!btn) return;
      clear();
      const row = btn.closest(".schema-row");
      if (btn.hasAttribute("data-new-field")) {
        if (rows(root).length >= 50) return fail("A template can have up to 50 questions.");
        const list = root.querySelector("#schema-fields");
        list.insertAdjacentHTML("beforeend", question());
        get(list.lastElementChild, "label").focus();
      } else if (btn.hasAttribute("data-move")) {
        const other =
          btn.dataset.move === "1" ? row.nextElementSibling : row.previousElementSibling;
        if (!other) return;
        if (btn.dataset.move === "1") other.after(row);
        else other.before(row);
        get(row, "label").focus();
      } else if (btn.hasAttribute("data-remove")) {
        row.remove();
      } else if (btn.hasAttribute("data-test-fields")) {
        try {
          const fields = read(root);
          preview.innerHTML = `<div class="question-head"><strong>Preview · sample answers are discarded</strong><button type="button" class="secondary" data-hide-fields>Close preview</button></div>
            <h3>${esc(form.querySelector('[name="title"]').value)}</h3>
            <p>${esc(form.querySelector('[name="body"]').value)}</p>
            <div class="form-answer-grid">${answerFields({ template_snapshot: { fields, conditions_version: 1 }, answers: {} }, true)}</div>`;
          for (const input of preview.querySelectorAll("[name]"))
            input.name = "sample_" + input.name;
          window.enamelFormConditions.bind(preview, fields, "sample_");
          preview.hidden = false;
          preview.scrollIntoView({ block: "nearest" });
        } catch (err) {
          fail(err.message);
        }
        return;
      }
      refresh(root);
    });
    refresh(root, questions);
  }
  window.enamelFormEditor = {
    markup,
    bind,
    read: () => read(document.querySelector(".question-editor")),
  };
})();

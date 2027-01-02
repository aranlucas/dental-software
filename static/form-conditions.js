"use strict";
const formConditions = (() => {
  // Old template versions accepted extension properties. Interpret only
  // versioned rules in staff snapshots, released fields are server-filtered.
  function fields(snapshot) {
    if (snapshot.conditions_version === 1) return snapshot.fields;
    return snapshot.fields.map((f) => {
      if (!Object.hasOwn(f, "show_if")) return f;
      const copy = { ...f };
      delete copy.show_if;
      return copy;
    });
  }
  function applicable(field, visible, values) {
    const rule = field.show_if;
    return (
      !rule ||
      (visible.has(rule.field) &&
        Object.hasOwn(values, rule.field) &&
        rule.values.includes(values[rule.field]))
    );
  }
  function shown(questions, values) {
    const result = new Set();
    for (const q of questions) if (applicable(q, result, values)) result.add(q.key);
    return result;
  }
  function bind(root, questions, prefix = "") {
    const controls = new Map(
      Array.from(root.querySelectorAll("input[name],select[name],textarea[name]"), (el) => [
        el.name,
        el,
      ]),
    );
    const entries = questions.map((q) => ({ q, input: controls.get(prefix + q.key) }));
    const sync = () => {
      const values = Object.create(null),
        visible = new Set();
      for (const { q, input } of entries) {
        const show = applicable(q, visible, values);
        input.closest("label").hidden = !show;
        input.disabled = !show;
        if (!show) {
          if (q.type === "checkbox") input.checked = false;
          else input.value = "";
        } else {
          visible.add(q.key);
          if (q.type === "checkbox") values[q.key] = input.checked;
          else if (input.value !== "") values[q.key] = input.value;
        }
      }
      return values;
    };
    for (const { q, input } of entries)
      if (q.type === "checkbox" || q.type === "select") {
        input.addEventListener("input", sync);
        input.addEventListener("change", sync);
      }
    sync();
    return sync;
  }
  return { fields, shown, bind };
})();
if (typeof window !== "undefined") window.enamelFormConditions = formConditions;
if (typeof module !== "undefined") module.exports = formConditions;

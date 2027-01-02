"use strict";
(() => {
  const { select } = workspace;
  const { search } = window.enamelSearchModel;
  const max = 40;
  const large = () => state.patients?.length > 250;
  function eligible(p, scope, except) {
    if (!p || state.duplicate_charts?.[p.id] || p.id === except) return false;
    switch (scope) {
      case "active":
        return p.status === "active";
      case "contact":
        return p.status !== "deceased" && p.status !== "archived";
      case "head":
        return !p.guarantor_id;
      case "responsible":
        return p.status === "active" && (!p.guarantor_id || p.guarantor_id === p.id);
      case "chart":
        return true;
      default:
        return false;
    }
  }
  const household = (p) => p.guarantor_id || p.id;
  function shortcuts(pid, scope, except) {
    const group = patient(pid) || current(),
      people = new Set();
    const add = (p) => {
      if (people.size < max && eligible(p, scope, except)) people.add(p);
    };
    if (group) {
      add(group);
      for (const p of state.patients) {
        if (people.size === max) break;
        if (household(p) === household(group)) add(p);
      }
    }
    for (const option of $("#patient-select")?.options || []) add(patient(option.value));
    for (const p of state.patients) {
      if (people.size === max) break;
      add(p);
    }
    return Array.from(people);
  }
  const label = (p) =>
    `${p.name} · #${p.id}${p.dob ? " · " + p.dob : ""}${p.status && p.status !== "active" ? " · " + p.status : ""}`;
  const choices = (people, empty) => [
    ...(empty ? [["", empty]] : []),
    ...people.map((p) => [p.id, label(p)]),
  ];
  const hint =
    "Choose a record above, or search all eligible patients. Confirm the name, number and date of birth.";
  function field({
    name = "patient_id",
    title = "Patient",
    scope = "chart",
    except = 0,
    selected = patientId,
    empty = "",
    id = "",
  } = {}) {
    const initial = shortcuts(selected, scope, Number(except)),
      valid = initial.some((p) => p.id === Number(selected));
    const opts = choices(initial, empty);
    if (!valid && !empty) opts.unshift(["", "Choose a match"]);
    const changed = !!empty && !!selected && !valid;
    if (changed) opts.unshift(["pending", "Choose a match"]);
    return `<div class="wide chart-picker" data-scope="${esc(scope)}" data-except="${Number(except)}" data-empty="${esc(empty)}" data-initial="${Number(selected) || 0}">
     <label>Find ${name === "guarantor_id" ? "guarantor" : "patient"}<input type="search" autocomplete="off" spellcheck="false" maxlength="160" placeholder="Name, phone, DOB or #chart"></label>
     ${select(name, title, opts, changed ? "pending" : valid ? selected : "", (id ? `id="${esc(id)}" ` : "") + (!empty ? "required" : ""))}
     <small aria-live="polite">${esc(hint)}</small>
    </div>`;
  }
  function set(root, query) {
    const pick = root.querySelector("select"),
      status = root.querySelector("small"),
      { scope, except, empty, initial } = root.dataset;
    const hits = query
      ? search(
          window.enamelDirectory
            .patients()
            .index.filter((r) => eligible(r.person, scope, Number(except))),
          query,
          max + 1,
        ).map((r) => r.person)
      : shortcuts(initial, scope, Number(except));
    const options = choices(hits.slice(0, max), empty);
    const changed = pick.selectedIndex !== -1;
    pick.replaceChildren(...options.map(([value, name]) => new Option(name, String(value))));
    pick.selectedIndex = -1;
    pick.setCustomValidity("Choose a result to finish the search.");
    status.textContent = !query
      ? "Choose a record or enter another search."
      : !hits.length
        ? "No matching records. Try a different search."
        : hits.length > max
          ? `Showing the first ${max} matches. Refine the search or choose a record.`
          : `${hits.length} ${hits.length === 1 ? "match" : "matches"}. Choose a record from the list.`;
    if (changed) pick.dispatchEvent(new Event("change", { bubbles: true }));
  }
  document.addEventListener("input", (e) => {
    if (!e.target.matches?.(".chart-picker input[type=search]")) return;
    set(e.target.closest(".chart-picker"), e.target.value.trim());
  });
  function currentChoice(pick) {
    const { scope, except, empty } = pick.closest(".chart-picker").dataset;
    if (pick.selectedIndex < 0) return false;
    if (!pick.value) return !!empty;
    const p = patient(+pick.value);
    return eligible(p, scope, Number(except)) && pick.selectedOptions[0].textContent === label(p);
  }
  document.addEventListener("change", (e) => {
    const pick = e.target;
    if (!pick.matches?.(".chart-picker select") || pick.selectedIndex < 0) return;
    const root = pick.closest(".chart-picker");
    const valid = currentChoice(pick);
    const message = valid ? "" : "The patient selection changed. Search again.";
    pick.setCustomValidity(message);
    root.querySelector("small").textContent =
      message || `Selected ${pick.selectedOptions[0].textContent}.`;
  });
  document.addEventListener("keydown", (e) => {
    if (
      e.isComposing ||
      !e.target.matches?.(".chart-picker input[type=search]") ||
      !["Enter", "ArrowDown"].includes(e.key)
    )
      return;
    e.preventDefault();
    e.target.closest(".chart-picker").querySelector("select").focus();
  });
  // A passive refresh can update the eligible roster while a form is still open.
  document.addEventListener(
    "submit",
    (e) => {
      for (const pick of e.target.querySelectorAll(".chart-picker select")) {
        const root = pick.closest(".chart-picker");
        if (!currentChoice(pick)) {
          e.preventDefault();
          e.stopImmediatePropagation();
          const message = "Choose an available record to continue.";
          pick.setCustomValidity(message);
          root.querySelector("small").textContent = message;
          pick.reportValidity();
          return;
        }
      }
    },
    true,
  );
  window.enamelChartPicker = { field, large };
})();

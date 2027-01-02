"use strict";
(() => {
  const M = noteSitesModel;
  const { action, button: b, check, select, actions } = workspace;
  function describe(note) {
    const teeth = note.tooth_numbers || [];
    return !teeth.length && !note.secondary_provider
      ? ""
      : `<div class="pn-focus">${teeth.length ? `<span>Teeth · ${esc(teeth.join(", "))}</span>` : ""}${note.secondary_provider ? `<span>Additional provider · ${esc(note.secondary_provider)}</span>` : ""}</div>`;
  }
  function grid(group, label, count) {
    const halves = [group.slice(0, count), group.slice(count).reverse()];
    return `<div class="pn-sites-set"><b>${esc(label)}</b>${halves.map((ids) => `<div class="pn-sites-row">${ids.map((t) => b(t, "pn-tooth:" + t, "secondary", `data-site="${t}" aria-label="Include tooth ${t}" aria-pressed="false"`)).join("")}</div>`).join("")}</div>`;
  }
  const controls =
    () => `<div class="wide pn-site-links"><div class="pn-site-input">${field("pn_teeth", "Teeth (optional)", "text", "", "id=pn-teeth autocomplete=off maxlength=500 placeholder='1, 5-8, A, 52'")}${b("Choose teeth", "pn-toggle-sites", "secondary", 'aria-expanded="false" aria-controls="pn-tooth-grid"')}${b("Use procedure teeth", "pn-use-service")}</div>
   <div id="pn-tooth-grid" hidden></div><small id="pn-site-result" role="status"></small></div>`;
  function update(values) {
    const field = $("#pn-teeth");
    if (!field) return;
    if (values) field.value = values.join(", ");
    const result = $("#pn-site-result");
    try {
      const teeth = M.parse(field.value);
      field.setCustomValidity("");
      result.textContent = teeth.length
        ? `Direct links · ${teeth.join(", ")}`
        : "Link observations without adding procedures. Use Universal numbers, letters or ranges.";
      document
        .querySelectorAll("#pn-tooth-grid [data-site]")
        .forEach((el) => el.setAttribute("aria-pressed", String(teeth.includes(el.dataset.site))));
    } catch (e) {
      field.setCustomValidity(e.message);
      result.textContent = e.message;
      document
        .querySelectorAll("#pn-tooth-grid [data-site]")
        .forEach((el) => el.setAttribute("aria-pressed", "false"));
    }
  }
  document.addEventListener("input", (e) => {
    if (e.target.id === "pn-teeth") update();
  });
  action("pn-toggle-sites", () => {
    const div = $("#pn-tooth-grid");
    div.hidden = !div.hidden;
    $('[data-work="pn-toggle-sites"]').setAttribute("aria-expanded", String(!div.hidden));
    if (!div.hidden && !div.children.length) {
      const labels = ["Permanent", "Primary", "Additional permanent", "Additional primary"];
      div.innerHTML =
        M.sets.map((g, i) => grid(g, labels[i], g.length / 2)).join("") +
        b("Clear teeth", "pn-clear-sites");
    }
    update();
  });
  action("pn-clear-sites", () => update([]));
  action("pn-tooth", (tooth) => {
    const set = new Set(M.parse($("#pn-teeth").value));
    if (!set.delete(tooth)) set.add(tooth);
    update([...set]);
  });
  action("pn-use-service", () => {
    const teeth = new Set(M.parse($("#pn-teeth").value));
    const ids = [...document.querySelectorAll("#fields [data-pn-service]:checked")].map(
      (c) => +c.value,
    );
    const services = related("procedures").filter((p) => ids.includes(p.id) && p.tooth);
    if (!services.length) throw Error("Select at least one linked procedure with a tooth first.");
    for (const p of services) teeth.add(p.tooth);
    update([...teeth]);
    $("#form-error").textContent = "";
  });
  const initial = () => ({ text: "", teeth: [], provider: "", date: "", includeGeneral: false });
  function filters(f, notes) {
    const names = [
      ...new Set(
        [...notes.flatMap((s) => [s.provider, s.secondary_provider]), f.provider].filter(Boolean),
      ),
    ].sort((a, b) => a.localeCompare(b));
    return `<div class="pn-note-filters"><div class="rcm-filters">${field("pn_sites", "Filter by teeth", "text", f.text, 'placeholder="3, 7-9 or A" maxlength="500"')}
    ${select("pn_provider_filter", "Treating provider", [["", "All providers"], ...names], f.provider)}
    ${field("pn_on", "Service date filter", "date", f.date)}
    ${actions(b("Filter notes", "pn-filter", ""), b("Today’s notes", "pn-today"), b("Reset filters", "pn-no-filter"))}</div>
    ${check("pn_general", "Include general notes with no tooth assignment", f.includeGeneral ? "checked" : "")}</div>`;
  }
  function read() {
    const text = $("[name=pn_sites]").value.trim();
    return {
      text,
      teeth: M.parse(text),
      date: $("[name=pn_on]").value,
      provider: $("[name=pn_provider_filter]").value,
      includeGeneral: $("[name=pn_general]").checked,
    };
  }
  window.enamelNoteSites = { describe, controls, update, filters, initial, read };
})();

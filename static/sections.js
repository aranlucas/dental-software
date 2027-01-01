"use strict";
(() => {
  // Remove the former shared last-patient preference on upgrade.
  try {
    localStorage.removeItem("enamel.patient");
  } catch {}
  const { destinations, go, action } = workspace;
  const { organize, valid } = sectionDirectory;
  const icon = `<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><rect x="3" y="3" width="7" height="7" rx="1.6"/><rect x="14" y="3" width="7" height="7" rx="1.6"/><rect x="3" y="14" width="7" height="7" rx="1.6"/><rect x="14" y="14" width="7" height="7" rx="1.6"/></svg>`;
  const home = `<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-linejoin="round" stroke-width="1.8" aria-hidden="true"><path d="M3 10 12 3 21 10V21H15V14H9V21H3Z"/></svg>`;
  const modal = document.createElement("dialog");
  modal.id = "section-directory";
  modal.setAttribute("aria-labelledby", "sd-title");
  document.body.append(modal);
  let scope = "",
    epoch = 0,
    pages = [],
    focused = 0,
    active = "",
    defaultLabel = "",
    temporary = new Map();
  const storageKey = (name) =>
    `enamel.start-section.${window.enamelStaff.id}.${window.enamelStaff.role}.${name}`;
  function landing(name) {
    if (!window.enamelStaff) return "";
    const key = storageKey(name);
    const choices = destinations().filter((r) => r.tab === name);
    try {
      return valid(choices, temporary.get(key) || localStorage.getItem(key));
    } catch {
      return valid(choices, temporary.get(key));
    }
  }
  const trigger = (name) =>
    `<button type="button" data-work="sd-open" class="sd-trigger" title="Browse sections" aria-haspopup="dialog" aria-label="Browse ${esc(name)} sections">${icon}<span>Sections</span></button>`;
  function dispose() {
    if (modal.open) modal.close();
    scope = "";
    active = "";
    defaultLabel = "";
    pages = [];
    focused = 0;
    modal.replaceChildren();
  }
  function clear() {
    temporary.clear();
    dispose();
  }
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  modal.addEventListener("close", () => {
    if (!modal.open) dispose();
  });
  function current() {
    return modal.open && window.enamelStaff && scope === tab && epoch === window.enamelSessionEpoch;
  }
  function buttons() {
    return Array.from(modal.querySelectorAll("[data-sd-open]"));
  }
  function mark(idx, scroll = false) {
    const all = buttons();
    if (!all.length) return;
    focused = (idx + all.length) % all.length;
    for (const [i, el] of all.entries()) el.classList.toggle("sd-focus", i === focused);
    if (scroll) all[focused].scrollIntoView({ block: "nearest" });
  }
  function results() {
    const { routeIndex, search } = window.enamelSearchModel;
    const q = $("#sd-query").value.trim();
    const options = q ? search(pages.map(routeIndex), q, 100) : pages;
    const groups = q ? [{ name: "Matches", entries: options }] : organize(scope, options);
    const box = $("#sd-results");
    box.innerHTML = options.length
      ? groups
          .map(
            (group) =>
              `<section><h3>${esc(group.name)}</h3>${group.entries
                .map((r) => {
                  const selected = r.label === active,
                    isDefault = r.label === defaultLabel;
                  return `<div class="sd-row"><button type="button" data-sd-open="${esc(r.label)}"${selected ? ' aria-current="page"' : ""}>${esc(r.label)}${selected ? '<span aria-hidden="true">✓</span>' : ""}</button><button type="button" class="sd-home" data-sd-home="${esc(r.label)}" aria-pressed="${isDefault}" aria-label="Open ${esc(r.label)} first" title="${isDefault ? "Opens first" : "Set as start section"}">${home}</button></div>`;
                })
                .join("")}</section>`,
          )
          .join("")
      : '<p class="sd-none">No matching section in this workspace.</p>';
    $("#sd-live").textContent =
      `${options.length} ${options.length === 1 ? "section" : "sections"}`;
    box.scrollTop = 0;
    const position = buttons().findIndex((b) => b.dataset.sdOpen === active);
    mark(q || position === -1 ? 0 : position);
  }
  function open() {
    if (
      !window.enamelStaff ||
      document.querySelector("dialog[open]") ||
      document.body.classList.contains("chart-enlarged")
    )
      return;
    pages = destinations().filter((r) => r.tab === tab);
    if (pages.length < 2) return;
    epoch = window.enamelSessionEpoch;
    scope = tab;
    active = $("#content .work-sections [aria-pressed=true]")?.textContent.trim() || pages[0].label;
    defaultLabel = landing(scope) || pages[0].label;
    modal.innerHTML = `<div class="sd-wrap"><div class="sd-top"><div><small>WORKSPACE</small><h2 id="sd-title">${esc(scope)} sections</h2></div><button type="button" class="secondary" data-sd-close aria-label="Close sections">Esc</button></div><label class="sd-input"><input type="search" id="sd-query" aria-label="Filter sections" autocomplete="off" maxlength="120" placeholder="Find a section or task" aria-controls="sd-results"><span role="status" id="sd-live"></span></label><div id="sd-results"></div><div class="sd-footer">${home}<span id="sd-start" role="status">Choose a home icon to open that section first from the sidebar.</span></div></div>`;
    modal.showModal();
    results();
    $("#sd-query").focus();
  }
  action("sd-open", open);
  function pick(label) {
    if (
      !current() ||
      !valid(
        destinations().filter((r) => r.tab === scope),
        label,
      )
    ) {
      dispose();
      return;
    }
    const name = scope;
    dispose();
    go(name, label);
    $("#content .work-sections [aria-pressed=true]")?.focus({ preventScroll: true });
  }
  modal.addEventListener("input", (e) => {
    if (e.target.id === "sd-query" && current()) results();
  });
  modal.addEventListener("click", (e) => {
    if (e.target === modal || e.target.closest("[data-sd-close]")) {
      dispose();
      return;
    }
    const el = e.target.closest("[data-sd-open],[data-sd-home]");
    if (!el || !current()) return;
    if (el.hasAttribute("data-sd-open")) {
      pick(el.dataset.sdOpen);
      return;
    }
    const label = el.dataset.sdHome;
    if (
      !valid(
        destinations().filter((r) => r.tab === scope),
        label,
      )
    )
      return;
    defaultLabel = label;
    const key = storageKey(scope);
    temporary.set(key, label);
    let saved = true;
    try {
      localStorage.setItem(key, label);
    } catch {
      saved = false;
    }
    for (const item of modal.querySelectorAll("[data-sd-home]")) {
      item.setAttribute("aria-pressed", String(item.dataset.sdHome === label));
      item.title = item.dataset.sdHome === label ? "Opens first" : "Set as start section";
    }
    $("#sd-start").textContent =
      `${scope} opens ${label} first ${saved ? "on this device" : "during this session"}.`;
  });
  modal.addEventListener("keydown", (e) => {
    if (!current() || e.isComposing) return;
    if (e.key === "Escape") {
      e.preventDefault();
      dispose();
      return;
    }
    if (e.target.id !== "sd-query") return;
    if (["ArrowDown", "ArrowUp"].includes(e.key)) {
      e.preventDefault();
      mark(focused + (e.key === "ArrowDown" ? 1 : -1), true);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const item = buttons()[focused];
      if (item) pick(item.dataset.sdOpen);
    }
  });
  document.addEventListener(
    "keydown",
    (e) => {
      if (
        e.defaultPrevented ||
        e.isComposing ||
        e.altKey ||
        !e.shiftKey ||
        !(e.ctrlKey || e.metaKey) ||
        e.key.toLowerCase() !== "k"
      )
        return;
      if (modal.open) {
        e.preventDefault();
        dispose();
        return;
      }
      if (!document.querySelector("dialog[open]") && $("#content .sd-trigger")) {
        e.preventDefault();
        open();
      }
    },
    true,
  );
  document.addEventListener("keydown", (e) => {
    const current = e.target.closest(".work-sections button");
    if (!current || e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
    const controls = Array.from(current.parentElement.querySelectorAll("button"));
    const idx = controls.indexOf(current);
    const target = {
      ArrowRight: controls[(idx + 1) % controls.length],
      ArrowLeft: controls.at(idx - 1),
      End: controls.at(-1),
      Home: controls[0],
    }[e.key];
    if (target instanceof HTMLButtonElement) {
      e.preventDefault();
      target.focus();
      target.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  });
  window.enamelSections = Object.freeze({ landing, trigger });
})();

"use strict";
// Shared navigation for related workflows. Existing views remain the default
// section and own their original forms, filters and print modes.
const workspace = (() => {
  const sections = new Map(),
    handlers = new Map(),
    visibility = new Map();
  let selected = "";
  const role = (...roles) => roles.includes(window.enamelStaff?.role);
  const canSee = (name) => !visibility.has(name) || visibility.get(name)();
  function section(name, base, label, draw, allowed = () => true) {
    if (!sections.has(name))
      sections.set(name, [{ label: base, draw: () => views[name](), allowed: () => true }]);
    sections.get(name).push({ label, draw, allowed });
  }
  function addTab(name, svg, draw, allowed = () => true, patient = false) {
    tabs.push(name);
    icons.push(`<svg viewBox="0 0 24 24" aria-hidden="true">${svg}</svg>`);
    if (patient) patientTabs.push(name);
    views[name] = draw;
    visibility.set(name, allowed);
  }
  function button(label, key, cls = "secondary", attrs = "") {
    return `<button type="button" data-work="${esc(key)}" class="${esc(cls)}" ${attrs}>${esc(label)}</button>`;
  }
  function action(name, run) {
    if (handlers.has(name)) throw new Error("Duplicate workspace action " + name);
    handlers.set(name, run);
  }
  function go(name, label = "", id = patientId) {
    if (!canSee(name)) return;
    if (id !== patientId && patient(id)) {
      patientId = Number(id);
      $("#patient-select").value = patientId;
    }
    tab = name;
    selected = label;
    notify("");
    render();
    window.scrollTo(0, 0);
  }

  function destinations() {
    return [...document.querySelectorAll("nav [data-tab]")]
      .filter((node) => !node.hidden && canSee(node.dataset.tab))
      .flatMap((node) => {
        const name = node.dataset.tab,
          items = sections.get(name)?.filter((s) => s.allowed());
        return (items?.length ? items : [{ label: name }]).map((s, i) => ({
          tab: name,
          label: s.label,
          key: `${name}/${s.label}`,
          primary: i === 0,
        }));
      });
  }
  function draw(name) {
    window.enamelFinder?.remember(patientId);
    window.enamelActivity?.opened(name, selected, patientId);
    window.enamelImages?.selectPatient(patientId);
    window.enamelOffice?.updateHeader();
    if (!canSee(name)) return '<div class="empty">Access unavailable.</div>';
    const items = (sections.get(name) || []).filter((s) => s.allowed());
    const banners =
      (window.enamelConsolidation?.banner(name) || "") +
      (window.enamelMedical?.banner(name) || "") +
      (window.enamelPeople?.banner(name) || "");
    if (!items.length) return banners + views[name]();
    const active = items.find((s) => s.label === selected) || items[0];
    const links = items
      .map((s, i) => button(s.label, `section:${i}`, "", `aria-pressed="${active === s}"`))
      .join("");
    return (
      (items.length > 1
        ? `<div class="find-strip">${window.enamelSections?.trigger(name) || ""}<button type="button" class="find-shift" data-shift="-1" aria-label="Previous sections" hidden>‹</button><div class="work-sections" role="group" aria-label="${esc(name)} sections">${links}</div><button type="button" class="find-shift" data-shift="1" aria-label="More sections" hidden>›</button></div>`
        : "") +
      (name === "Schedule" && !["Compare openings","Closures"].includes(active.label) ? window.enamelOffice?.scheduleBar() || "" : "") +
      (name === "Schedule" && active === items[0] ? window.enamelSetup?.invitation() || "" : "") +
      banners +
      active.draw()
    );
  }
  action("section", (index) => {
    const item = sections.get(tab)?.filter((s) => s.allowed())[Number(index)];
    if (item) go(tab, item.label);
  });
  action("jump", (name, id, label) => go(name, label, Number(id)));
  action("refresh", () => load());
  action("print", async () => {
    const check = beforePrint;
    if (!check) return window.print();
    const epoch = window.enamelSessionEpoch;
    try {
      await check();
      if (check === beforePrint && paperView.open && epoch === window.enamelSessionEpoch)
        window.print();
    } catch (error) {
      if (check === beforePrint && paperView.open && epoch === window.enamelSessionEpoch) {
        clearPaper();
        notify(error);
      }
    }
  });
  document.addEventListener("click", async (event) => {
    const target = event.target.closest("[data-work]");
    if (!target || target.disabled || !window.enamelStaff) return;
    const [name, ...args] = target.dataset.work.split(":");
    const run = handlers.get(name);
    if (!run) return;
    const epoch = window.enamelSessionEpoch;
    notify("");
    target.disabled = true;
    try {
      await run(...args);
    } catch (error) {
      if (epoch === window.enamelSessionEpoch) {
        if ($("#dialog").open) $("#form-error").textContent = error.message;
        else notify(error);
      }
    } finally {
      target.disabled = false;
    }
  });
  // Only explicit sidebar navigation uses the staff member’s preferred section.
  document.addEventListener(
    "click",
    (event) => {
      const launcher = event.target.closest("nav [data-tab]");
      if (launcher) selected = window.enamelSections?.landing(launcher.dataset.tab) || "";
      else if (event.target.closest('[data-action^="patient:"]')) selected = "";
    },
    true,
  );
  window.addEventListener("enamel-logout", () => {
    selected = "";
  });
  function dialog(title, html, save, submit = "Save changes", wide = false) {
    const epoch = window.enamelSessionEpoch,
      pid = patientId;
    show(title, html, async (data) => {
      if (epoch !== window.enamelSessionEpoch || pid !== patientId)
        throw Error("The selected patient or session changed. Reopen this form.");
      return save(data);
    });
    $("#dialog").classList.toggle("work-wide", wide);
    $("#form button[type=submit]").textContent = submit;
  }
  $("#dialog").addEventListener("close", () => {
    if ($("#dialog").open) return;
    $("#dialog").classList.remove("work-wide");
    $("#form button[type=submit]").textContent = "Save changes";
  });
  function select(name, label, choices, value = "", extra = "") {
    return `<label>${esc(label)}<select name="${esc(name)}" ${extra}>${choices
      .map((choice) => {
        const [key, title] = Array.isArray(choice) ? choice : [choice, choice];
        return `<option value="${esc(key)}" ${String(key) === String(value) ? "selected" : ""}>${esc(title)}</option>`;
      })
      .join("")}</select></label>`;
  }
  function notice(message) {
    return `<div class="work-note">${esc(message)}</div>`;
  }
  function facts(data) {
    return `<dl class="work-facts">${Object.entries(data)
      .filter(([, value]) => value !== null && value !== undefined && value !== "")
      .map(([label, value]) => `<div><dt>${esc(label)}</dt><dd>${esc(value)}</dd></div>`)
      .join("")}</dl>`;
  }
  function cents(input, limit = 100000000) {
    const parts = /^(\d+)(?:\.(\d{1,2}))?$/.exec(input);
    if (!parts) throw Error("Use dollars and up to two decimal places.");
    const amount = Number(parts[1]) * 100 + Number((parts[2] || "").padEnd(2, "0"));
    if (!Number.isSafeInteger(amount) || amount > limit)
      throw Error("Use an amount up to " + money(limit) + ".");
    return amount;
  }
  function events(item) {
    return (item.events || [])
      .map(
        (e) =>
          `<div class="work-event">${badge(e.status)} <span class="muted">${esc(date(e.recorded_at))} · ${esc(e.recorded_by?.name || "System")}</span><p>${esc(e.note)}</p></div>`,
      )
      .join("");
  }

  function requestId() {
    return Array.from(crypto.getRandomValues(new Uint8Array(16)), (n) =>
      n.toString(16).padStart(2, "0"),
    ).join("");
  }
  const paperView = document.createElement("dialog");
  paperView.id = "work-paper";
  document.body.append(paperView);
  let beforePrint = null;
  function clearPaper() {
    beforePrint = null;
    document.body.classList.remove("paper-active");
    paperView.replaceChildren();
    if (paperView.open) paperView.close();
  }
  function paper(title, html, actions = "", checkCurrent = null) {
    beforePrint = checkCurrent;
    paperView.setAttribute("aria-label", title);
    paperView.innerHTML = `<div class="paper-controls"><strong>${esc(title)}</strong><div class="actions">${actions}${button("Print", "print", "")}${button("Close preview", "close-paper")}</div></div><div class="paper-pages">${html}</div>`;
    window.enamelOffice?.letterhead(paperView);
    document.body.classList.add("paper-active");
    paperView.showModal();
    paperView.scrollTop = 0;
  }
  action("close-paper", clearPaper);
  paperView.addEventListener("close", clearPaper);
  window.addEventListener("enamel-logout", clearPaper);
  window.addEventListener("pagehide", clearPaper);
  async function download(name, data, format = "json") {
    if (!/^[a-zA-Z0-9_-]{1,100}$/.test(name) || !["json", "csv", "edi"].includes(format))
      throw Error("Choose a valid export name.");
    if (
      format === "edi" &&
      (typeof data !== "string" || !data.startsWith("ISA*") || data.slice(102, 104) !== "T*")
    )
      throw Error("Choose a test-mode interchange.");
    const content =
      format === "edi"
        ? data
        : format === "json"
          ? JSON.stringify(data, null, 2) + "\n"
          : data
              .map((row) =>
                row
                  .map((value) => {
                    const text = String(value ?? ""),
                      cell =
                        typeof value !== "number" && /^\s*[=+\-@]/.test(text) ? "'" + text : text;
                    return `"${cell.replaceAll('"', '""')}"`;
                  })
                  .join(","),
              )
              .join("\r\n") + "\r\n";
    if (window.__TAURI__?.core?.invoke) {
      try {
        const path = await window.__TAURI__.core.invoke("save_practice_export", {
          name,
          format,
          content,
          sessionToken: window.enamelSessionToken,
        });
        notify(path ? `Saved to ${path}` : "Save cancelled.");
      } catch (e) {
        throw Error(e?.message || String(e));
      }
      return;
    }
    const link = document.createElement("a");
    link.href = URL.createObjectURL(
      new Blob([content], {
        type:
          format === "edi"
            ? "application/EDI-X12"
            : format === "json"
              ? "application/json"
              : "text/csv;charset=utf-8",
      }),
    );
    link.download = `enamel-${name}.${format}`;
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
  }

  let requestIndex = 0;
  // Render only into the original panel for this session. Switching sections
  // or logging out while a response is in flight discards the result.
  function remote(path, display, body) {
    const id = "work-response-" + ++requestIndex,
      epoch = window.enamelSessionEpoch;
    queueMicrotask(async () => {
      const box = document.getElementById(id);
      if (!box || epoch !== window.enamelSessionEpoch) return;
      try {
        if (body !== undefined) {
          const data = await api(path, body);
          if (box.isConnected && epoch === window.enamelSessionEpoch) box.innerHTML = display(data);
          return;
        }
        const response = await fetch("/api/" + path);
        if (!response.ok) {
          const details = await response.text();
          let error;
          try {
            error = JSON.parse(details).error;
          } catch {}
          throw Error(error || "Unable to load the selected view.");
        }
        const data = await response.json();
        if (box.isConnected && epoch === window.enamelSessionEpoch) box.innerHTML = display(data);
      } catch (error) {
        if (box.isConnected && epoch === window.enamelSessionEpoch)
          box.innerHTML = notice(error.message);
      }
    });
    return `<div id="${id}" aria-live="polite">${notice("Loading…")}</div>`;
  }
  const records = (collection) => state[collection] || [];
  const byId = (collection, key) => records(collection).find((row) => row.id === Number(key));
  const check = (name, title, attrs = "") =>
    `<label class="work-check"><input type="checkbox" name="${esc(name)}" ${attrs}>${esc(title)}</label>`;
  const confirm = (title) => `<div class="wide">${check("confirm", title, "required")}</div>`;
  const note = (title) => `<div class="wide">${notice(title)}</div>`;
  const actions = (...buttons) => `<div class="actions">${buttons.join("")}</div>`;
  const summary = (metrics) =>
    `<div class="rcm-summary">${metrics.map(([title, value, context]) => `<div><small>${esc(title)}</small><b>${esc(value)}</b><span>${esc(context || "")}</span></div>`).join("")}</div>`;
  return {
    remote,
    records,
    byId,
    check,
    confirm,
    note,
    actions,
    summary,
    role,
    section,
    addTab,
    canSee,
    destinations,
    button,
    action,
    go,
    draw,
    dialog,
    select,
    notice,
    facts,
    cents,
    download,
    paper,
    requestId,
    events,
  };
})();
window.enamelWorkspace = workspace;
(() => {
  const menu = $("#menu-toggle");
  function setMenu(open) {
    menu.setAttribute("aria-expanded", String(open));
    $("aside").classList.toggle("expanded-menu", open);
  }
  menu.addEventListener("click", () => setMenu(menu.getAttribute("aria-expanded") !== "true"));
  $("nav").addEventListener("click", (event) => {
    if (event.target.closest("[data-tab]")) setMenu(false);
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && menu.getAttribute("aria-expanded") === "true") {
      setMenu(false);
      menu.focus();
    }
  });
  window.addEventListener("enamel-logout", () => setMenu(false));
  const phone = matchMedia("(max-width:650px)");
  function labelRows() {
    if (!phone.matches) return;
    // Give simple data tables an explicit cell label on narrow displays.
    // Measurement grids and printable documents keep their original structure.
    for (const t of document.querySelectorAll(
      ":is(#content, #fields [data-phone-rows]) .table-wrap > table:not(.phone-rows)",
    )) {
      const header = t.tHead?.rows[0];
      if (
        !header ||
        !t.tBodies[0] ||
        header.cells.length < 3 ||
        header.cells.length > 8 ||
        t.closest("#clinical-print-document,[data-provider-time-editor],.perio-grid")
      )
        continue;
      const labels = Array.from(header.cells, (cell) => cell.textContent);
      const lines = Array.from(t.tBodies[0].rows);
      if (lines.some((line) => line.cells.length !== labels.length)) continue;
      for (const line of lines)
        Array.from(line.cells).forEach((cell, index) => {
          cell.dataset.caption = labels[index];
        });
      t.classList.add("phone-rows");
    }
  }
  phone.addEventListener("change", labelRows);
  const tables = new MutationObserver(labelRows);
  for (const host of [$("#content"), $("#fields")]) {
    if (host) tables.observe(host, { childList: true, subtree: true });
  }
})();

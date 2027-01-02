"use strict";
(() => {
  const { go, destinations } = workspace,
    { routeIndex, search } = window.enamelSearchModel;
  const card = $("#patient-card"),
    trigger = $("#finder-open"),
    box = document.createElement("dialog");
  box.id = "finder";
  box.setAttribute("aria-label", "Search patients and workspaces");
  document.body.append(box);
  card.setAttribute("role", "button");
  card.setAttribute("tabindex", "0");
  card.setAttribute("aria-label", "Open selected patient overview");
  card.title = "Open patient overview";
  const overview = () => {
    if (current()) go("Patients", "Overview", patientId);
  };
  card.addEventListener("click", overview);
  card.addEventListener("keydown", (e) => {
    if (["Enter", " "].includes(e.key)) {
      e.preventDefault();
      overview();
    }
  });
  const mac = /Mac|iPad|iPhone/i.test(navigator.platform);
  trigger.querySelector("kbd").textContent = mac ? "⌘K" : "Ctrl K";
  let recent = [],
    favorites = [],
    index = [],
    items = [],
    selected = 0,
    epoch = 0;
  function remember(id) {
    window.enamelDirectory.refresh();
    if (window.enamelStaff && patient(id))
      recent = [id, ...recent.filter((i) => i !== id)].slice(0, 10);
  }
  const storage = () => `enamel.workspace-pins.${window.enamelStaff.id}.${window.enamelStaff.role}`;
  function clear() {
    box.replaceChildren();
    index = [];
    items = [];
    favorites = [];
    selected = 0;
  }
  window.addEventListener("enamel-logout", () => {
    recent = [];
    if (box.open) box.close();
    clear();
  });
  window.addEventListener("pagehide", () => {
    if (box.open) box.close();
    recent = [];
    clear();
  });
  box.addEventListener("close", () => {
    if (!box.open) clear();
  });
  box.addEventListener("click", (e) => {
    const b = e.target.closest("[data-find]");
    if (!b) {
      if (e.target === box || e.target.closest("[data-find-close]")) box.close();
      return;
    }
    if (b.dataset.find === "pin") toggle(Number(b.dataset.i));
    else choose(Number(b.dataset.i));
  });
  function toggle(i) {
    const item = items[i];
    if (item?.kind !== "route") return;
    favorites = favorites.includes(item.key)
      ? favorites.filter((k) => k !== item.key)
      : [item.key, ...favorites].slice(0, 12);
    try {
      localStorage.setItem(storage(), JSON.stringify(favorites));
    } catch {}
    show();
    const found = items.findIndex((r) => r.key === item.key);
    if (found >= 0) mark(found);
    $("#find-query").focus();
  }
  function choose(i) {
    const item = items[i];
    if (!item || epoch !== window.enamelSessionEpoch || !window.enamelStaff) return;
    if (
      item.kind === "patient" &&
      (patient(item.person.id) !== item.person || state.duplicate_charts?.[item.person.id])
    ) {
      box.close();
      notify("The patient list changed. Search again.");
      return;
    }
    if (item.kind === "route" && !destinations().some((r) => r.key === item.key)) return;
    box.close();
    $("#menu-toggle").setAttribute("aria-expanded", "false");
    $("aside").classList.remove("expanded-menu");
    if (item.kind === "patient") go("Patients", "Overview", item.person.id);
    else go(item.tab, item.label, patientId);
    const h = $("#title");
    h.tabIndex = -1;
    h.focus({ preventScroll: true });
  }
  function mark(i) {
    const node = box.querySelector(`[data-find="go"][data-i="${i}"]`);
    if (!node) return;
    const prior = box.querySelector("[aria-current=true]");
    prior?.removeAttribute("aria-current");
    node.setAttribute("aria-current", "true");
    selected = i;
    node.scrollIntoView({ block: "nearest", inline: "nearest" });
    $("#find-live").textContent =
      `${i + 1} of ${items.length} · ${node.getAttribute("aria-label")}`;
  }
  const star = (filled) =>
    `<svg width="17" height="17" viewBox="0 0 24 24" fill="${filled ? "currentColor" : "none"}" stroke="currentColor" stroke-width="1.75" stroke-linejoin="round" aria-hidden="true"><path d="m12 3 2.8 5.8 6.4.9-4.6 4.5 1.1 6.4-5.7-3-5.7 3 1.1-6.4-4.6-4.5 6.4-.9z"/></svg>`;
  function option(item) {
    const i = items.push(item) - 1;
    const p = item.person,
      pin = favorites.includes(item.key);
    const info = p
      ? [
          p.preferred_name,
          `#${p.id}`,
          p.dob,
          p.mobile_phone || p.phone,
          p.status === "active" ? "" : p.status,
        ]
          .filter(Boolean)
          .join(" · ")
      : item.primary
        ? `${item.tab} · ${item.label === item.tab ? "Workspace" : item.label}`
        : item.tab;
    const title = p ? `${p.name} · Patient #${p.id}` : `${item.tab} · ${item.label}`;
    return `<div class="find-option">
       <button type="button" data-find="go" data-i="${i}" aria-label="${esc(title)}">
       ${
         p
           ? `<span class="avatar">${esc(
               p.name
                 .split(/\s/)
                 .map((s) => s[0])
                 .filter(Boolean)
                 .slice(0, 2)
                 .join(""),
             )}</span>`
           : '<span class="find-jump" aria-hidden="true">↗</span>'
       }
       <span><strong>${esc(item.heading)}</strong><small>${esc(info)}</small></span></button>
       ${p ? "" : `<button type="button" data-i="${i}" data-find="pin" title="${pin ? "Unpin" : "Pin"}" aria-label="${pin ? "Unpin" : "Pin"} ${esc(title)}" aria-pressed="${pin}">${star(pin)}</button>`}</div>`;
  }
  function show() {
    selected = 0;
    items = [];
    const q = $("#find-query").value.trim(),
      result = $("#find-results"),
      pages = index.filter((r) => r.kind === "route");
    const group = (label, records) =>
      records.length ? `<h3>${esc(label)}</h3>${records.map(option).join("")}` : "";
    if (q) {
      const matches = search(index, q);
      result.innerHTML =
        group("Matches", matches) ||
        `<p class="find-empty">No matches. Try a last name, phone, patient number or workspace.</p>`;
    } else {
      const pinned = favorites.map((k) => pages.find((r) => r.key === k)).filter(Boolean);
      result.innerHTML =
        group("Pinned", pinned) +
        group(
          "Recent patients",
          recent.map((id) => index.find((p) => p.person?.id === id)).filter(Boolean),
        ) +
        group(
          "Workspaces",
          pages.filter((p) => !favorites.includes(p.key)),
        );
    }
    result.scrollTop = 0;
    if (items.length) mark(0);
    else $("#find-live").textContent = "No matches";
  }
  function open() {
    if (
      box.open ||
      !window.enamelStaff ||
      document.querySelector("dialog[open]") ||
      document.body.classList.contains("chart-enlarged")
    )
      return;
    epoch = window.enamelSessionEpoch;
    index = [...window.enamelDirectory.patients().index, ...destinations().map(routeIndex)];
    try {
      const list = JSON.parse(localStorage.getItem(storage()) || "[]");
      favorites = Array.isArray(list)
        ? [...new Set(list.filter((s) => typeof s === "string"))].slice(0, 12)
        : [];
    } catch {
      favorites = [];
    }
    box.innerHTML = `<div class="find-body"><div class="find-header"><input type="search" id="find-query" aria-label="Find a patient or workspace" aria-controls="find-results" placeholder="Patient, phone, record # or workspace" autocomplete="off" spellcheck="false" maxlength="160"><button type="button" data-find-close aria-label="Close search">Esc</button></div><div id="find-results"></div><div class="find-foot"><span>↑ ↓ Move</span><span>↵ Open</span><span>${star(false)} Pin a workspace</span></div><div id="find-live" class="find-sr" role="status"></div></div>`;
    const q = $("#find-query");
    q.addEventListener("input", show);
    q.addEventListener("keydown", (e) => {
      if (e.isComposing) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        box.close();
        return;
      }
      if (["ArrowDown", "ArrowUp"].includes(e.key) && items.length) {
        e.preventDefault();
        mark((selected + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length);
      } else if (e.key === "Enter") {
        e.preventDefault();
        choose(selected);
      }
    });
    box.showModal();
    show();
    q.focus();
  }
  trigger.addEventListener("click", open);
  document.addEventListener("keydown", (e) => {
    if (!window.enamelStaff || e.defaultPrevented || e.isComposing) return;
    if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (box.open) box.close();
      else open();
    }
  });
  // Keep long section lists on one line while preserving native button focus
  // and keyboard access. Only the section strip scrolls horizontally.
  let activeStrip;
  const resize = new ResizeObserver(() => measure(true));
  function measure(center = false) {
    const strip = activeStrip;
    if (!strip || !strip.isConnected) return;
    const tabs = strip.querySelector(".work-sections"),
      arrows = strip.querySelectorAll("[data-shift]"),
      current = tabs.querySelector("[aria-pressed=true]");
    const last = tabs.lastElementChild,
      first = tabs.firstElementChild;
    if (!first || !last) return;
    const launcher = strip.querySelector(".sd-trigger");
    const available = strip.clientWidth - (launcher ? launcher.offsetWidth + 6 : 0);
    const overflow = last.offsetLeft + last.offsetWidth - first.offsetLeft > available + 1;
    for (const arrow of arrows) arrow.hidden = !overflow;
    if (!overflow) return;
    if (center && current) {
      const t = tabs.getBoundingClientRect(),
        r = current.getBoundingClientRect();
      if (r.right > t.right || r.left < t.left)
        tabs.scrollLeft += r.left - t.left - (t.width - r.width) / 2;
    }
    arrows[0].disabled = tabs.scrollLeft < 1;
    arrows[1].disabled = tabs.scrollWidth - tabs.clientWidth - tabs.scrollLeft < 1;
  }
  new MutationObserver(() => {
    const node = $("#content .find-strip");
    if (node === activeStrip) return;
    resize.disconnect();
    activeStrip = node;
    if (!node) return;
    const tabs = node.querySelector(".work-sections");
    tabs.addEventListener("scroll", () => measure(), { passive: true });
    node.addEventListener("click", (e) => {
      const b = e.target.closest("[data-shift]");
      if (!b) return;
      tabs.scrollLeft += Math.max(140, tabs.clientWidth * 0.75) * Number(b.dataset.shift);
    });
    measure(true);
    resize.observe(node);
  }).observe($("#content"), { childList: true });
  window.enamelFinder = { remember };
})();

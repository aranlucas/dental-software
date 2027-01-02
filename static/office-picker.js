"use strict";
(() => {
  const {
    records: rows,
    byId: get,
    action,
    role,
    button: b,
    check,
    note,
    select,
    dialog,
    requestId,
  } = workspace;
  const sites = () => rows("office_sites"),
    site = (id) => get("office_sites", id);
  const enabled = (id) => (site(id)?.active ? Number(id) : null);
  const editable = () =>
    !role("read_only") && !state.my_permissions?.blocked?.some((x) => x.key === "patient");
  const choices = () =>
    sites()
      .filter((s) => s.active)
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((s) => [s.id, `${s.code} · ${s.name}`]);
  const pair = (id) => (id ? { id: Number(id), revision: site(id)?.revision } : null);
  let currentOffice = null,
    directory = "",
    user = null;
  const saved = () => enabled(state.my_office?.site_id);
  function choose(id) {
    currentOffice = enabled(id);
    directory = String(currentOffice || "");
    window.enamelOffice.setScope(directory);
  }
  function display() {
    const actor = window.enamelStaff?.id;
    if (!actor) return;
    if (actor !== user) {
      user = actor;
      choose(saved());
    } else if (currentOffice && !enabled(currentOffice)) {
      choose(null);
      notify("The selected office closed. All locations are visible.");
    }
    const label = $("aside .practice span");
    let mobile = $("#op-mobile");
    if (!sites().length) {
      if (label) label.textContent = "Local workspace";
      mobile?.remove();
      return;
    }
    const office = site(currentOffice);
    const text = office ? office.name : "All locations";
    if (label) {
      label.innerHTML = b(
        text,
        "op-switch",
        "op-toggle",
        `aria-label="Switch office, ${esc(text)}"`,
      );
    }
    if (!mobile) {
      $("#eyebrow")?.insertAdjacentHTML(
        "afterend",
        b("Offices", "op-switch", "op-toggle", 'id="op-mobile"'),
      );
      mobile = $("#op-mobile");
    }
    if (mobile) {
      mobile.textContent = office?.code || "All locations";
      mobile.setAttribute("aria-label", `Switch office, ${text}`);
    }
  }
  function open() {
    const data = state.my_office;
    const initial = site(saved());
    const last = data?.id || null;
    const epoch = window.enamelSessionEpoch;
    const options = [["", "All locations"], ...choices()];
    const snapshots = new Map(sites().map((s) => [s.id, s.revision]));
    const status =
      data?.site_id && !initial ? "Previous default is closed" : initial?.name || "All locations";
    dialog(
      "Switch office",
      select("working", "Working location", options, currentOffice || "") +
        note(
          `Sign-in default · ${status}. This changes the schedule and directory filters and suggests a home office for new charts. Existing records, staff access and fee schedules stay the same.`,
        ) +
        (role("read_only")
          ? ""
          : `<div class="wide">${check("save", "Use this location at my next sign-in")}</div>`),
      async (d) => {
        const id = Number(d.working) || null;
        if (id && (!enabled(id) || site(id).revision !== snapshots.get(id)))
          throw Error("The office changed. Reopen the switcher.");
        const persist = !!d.save && id !== (data?.site_id ?? null);
        if (persist)
          await api("office/preference", {
            site_id: id,
            site_revision: id ? snapshots.get(id) : null,
            last_id: last,
            confirm: true,
            request_id: requestId(),
          });
        if (epoch === window.enamelSessionEpoch) {
          choose(id);
          if (!persist) render();
        }
        return { skipReload: !persist };
      },
      "Use location",
    );
  }
  action("op-switch", open);
  function reset() {
    user = currentOffice = null;
    directory = "";
    $("#op-mobile")?.remove();
    const label = $("aside .practice span");
    if (label) label.textContent = "Local workspace";
  }
  window.addEventListener("enamel-logout", reset);
  function filter() {
    if (!sites().length) return "";
    const options = [
      ["", "All locations"],
      ["none", "Unassigned"],
      ...sites().map((r) => [r.id, r.name + (r.active ? "" : " (closed)")]),
    ];
    return select(
      "directory_office",
      "Home office filter",
      options,
      directory,
      'id="op-directory"',
    );
  }
  function directoryView() {
    const homes = new Map(rows("patient_sites").map((r) => [r.patient_id, r.site_id]));
    const labels = new Map(sites().map((s) => [s.id, s.name]));
    return {
      filter: filter(),
      choice: directory,
      matches: (p) => !directory || String(homes.get(p.id) || "none") === directory,
      badge: (p) =>
        labels.has(homes.get(p.id)) ? `<small>${esc(labels.get(homes.get(p.id)))}</small>` : "",
    };
  }
  document.addEventListener("change", (event) => {
    if (event.target.id === "op-directory") {
      directory = event.target.value;
      render();
    }
  });
  const defaultID = (pid) =>
    enabled(pid ? window.enamelOffice.home(Number(pid))?.site_id : null) || currentOffice;
  function registration(id = currentOffice) {
    if (!choices().length || !editable()) return "";
    return select(
      "registration_location",
      "Home office for new charts",
      [["", "Unassigned"], ...choices()],
      id || "",
    );
  }
  function register(data) {
    const { registration_location: loc, ...p } = data;
    if (loc) p.registration_office = pair(loc);
    return p;
  }
  function attach() {
    const head = $("#fields [name=guarantor_id]"),
      loc = $("#fields [name=registration_location]");
    if (!head || !loc) return;
    let manual = false;
    loc.addEventListener("change", () => {
      manual = true;
    });
    head.addEventListener("change", () => {
      if (!manual) loc.value = String(defaultID(head.value) || "");
    });
  }
  window.enamelOfficePicker = {
    selected: () => currentOffice,
    directoryView,
    clearDirectory: () => {
      directory = "";
    },
    display,
    registration,
    register,
    defaultID,
    attach,
    shortcut: () => (sites().length ? b("Switch office", "op-switch") : ""),
  };
})();

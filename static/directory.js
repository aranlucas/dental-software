"use strict";
(() => {
  const { button: b, actions, action, select, notice } = workspace;
  const model = window.enamelSearchModel;
  const pageSizes = [25, 50, 100];
  const defaults = () => ({
    page: 0,
    size: 25,
    order: "record",
    provider: "",
    born: "",
    household: false,
    signature: "",
  });
  let view = defaults(),
    cache = null,
    head = null,
    roster = null,
    recent = [];
  function clear() {
    cache = head = roster = null;
    view = defaults();
    recent = [];
  }
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  function lookup(id) {
    const source = state.patients;
    if (!source) return;
    if (roster?.source !== source) {
      roster = { source, byNumber: new Map(source.map((p) => [p.id, p])) };
      cache = null;
    }
    return roster.byNumber.get(Number(id));
  }
  function patients() {
    if (cache?.source !== state) {
      const index = (state.patients || [])
        .filter((p) => !state.duplicate_charts?.[p.id])
        .map(model.patientIndex);
      const byProvider = [
        ...new Set(
          index
            .flatMap((r) => [r.person.primary_provider, r.person.secondary_provider])
            .filter(Boolean),
        ),
      ].sort((a, b) => a.localeCompare(b));
      cache = { source: state, index, byProvider };
    }
    return cache;
  }
  const key = (p) => p.guarantor_id || p.id;
  const large = () => state.patients?.length > 250;
  function refresh() {
    const currentId = patientId,
      all = state.patients || [];
    const el = $("#patient-select");
    if (head?.source === state && head.id === currentId && el.value === String(currentId)) return;
    if (currentId && !state.duplicate_charts?.[currentId])
      recent = [currentId, ...recent.filter((id) => id !== currentId)].slice(0, 10);
    const option = (p) =>
      `<option value="${p.id}"${state.duplicate_charts?.[p.id] ? " hidden disabled" : ""}>${esc(p.name)}${state.duplicate_charts?.[p.id] ? " · archived duplicate" : ""}</option>`;
    if (!large()) {
      if (head?.source !== state) el.innerHTML = all.map(option).join("");
    } else {
      const selected = current();
      const visible = (p) => p && !state.duplicate_charts?.[p.id];
      const family = selected
        ? all
            .filter((p) => visible(p) && p.id !== currentId && key(p) === key(selected))
            .slice(0, 20)
        : [];
      const other = recent
        .filter((id) => id !== currentId && !family.some((p) => p.id === id))
        .map((id) => patient(id))
        .filter(visible);
      const group = (label, items) =>
        items.length ? `<optgroup label="${label}">${items.map(option).join("")}</optgroup>` : "";
      el.innerHTML =
        (selected ? option(selected) : "") +
        `<option value="find">Search all patients…</option>` +
        group("Family", family) +
        group("Recent patients", other);
    }
    el.value = String(currentId);
    head = { source: state, id: currentId };
  }
  document.addEventListener(
    "change",
    (e) => {
      if (e.target.id !== "patient-select" || e.target.value !== "find") return;
      e.stopImmediatePropagation();
      e.target.value = String(patientId);
      $("#finder-open").click();
    },
    true,
  );
  const statuses = ["all", "active", "inactive", "archived", "deceased", "prospective"];
  const sorters = {
    record: (a, b) => a.person.id - b.person.id,
    name: (a, b) => a.heading.localeCompare(b.heading) || a.person.id - b.person.id,
    birth: (a, b) =>
      (a.person.dob || "9999").localeCompare(b.person.dob || "9999") || a.person.id - b.person.id,
    recent: (a, b) => b.person.id - a.person.id,
  };
  function options() {
    const { byProvider } = patients();
    if (view.provider && !byProvider.includes(view.provider)) view.provider = "";
    return `<div class="rcm-filters" id="directory-options">
     <label>Search patients<input type="search" class="search" id="search" maxlength="160" aria-label="Search patients" autocomplete="off" aria-controls="directory-results" placeholder="Name, phone, DOB, email or #chart" value="${esc(filter)}"></label>
     ${select(
       "patient_status",
       "Patient status",
       statuses.map((s) => [s, s === "all" ? "All statuses" : s]),
       patientStatus,
       'id="patient-status-filter"',
     )}
     ${window.enamelOfficePicker?.directoryView().filter || ""}
     ${byProvider.length ? select("directory_provider", "Assigned provider", [["", "All providers"], ...byProvider], view.provider) : ""}
     ${select(
       "directory_sort",
       "Sort by",
       [
         ["record", "Record number"],
         ["name", "Name A–Z"],
         ["birth", "Birth date"],
         ["recent", "Newest charts"],
       ],
       view.order,
     )}
     ${b("Clear filters", "directory-clear")}
    </div>
    <details class="dir-advanced" ${view.born || view.household ? "open" : ""}><summary>Additional filters</summary><div class="rcm-filters">
    ${field("directory_dob", "Exact birth date", "date", view.born)}
    ${workspace.check("directory_family", "Only the selected patient’s household", view.household ? "checked" : "")}
    </div></details>`;
  }
  function list() {
    const { index } = patients();
    const offices = window.enamelOfficePicker?.directoryView();
    const sig = JSON.stringify([
      filter,
      patientStatus,
      view.born,
      view.provider,
      view.household,
      view.household ? patientId : 0,
      view.order,
      view.size,
      offices?.choice,
    ]);
    if (sig !== view.signature) {
      view.page = 0;
      view.signature = sig;
    }
    const member = current();
    const match = model.matches(filter);
    const visible = index.filter((item) => {
      const p = item.person;
      if (offices && !offices.matches(p)) return false;
      if (view.household && (!member || key(p) !== key(member))) return false;
      if (view.born && p.dob !== view.born) return false;
      if (
        view.provider &&
        p.primary_provider !== view.provider &&
        p.secondary_provider !== view.provider
      )
        return false;
      return (patientStatus === "all" || (p.status || "active") === patientStatus) && match(item);
    });
    if (sorters[view.order] && view.order !== "record") visible.sort(sorters[view.order]);
    const total = visible.length;
    const pages = Math.max(1, Math.ceil(total / view.size));
    view.page = Math.min(pages - 1, Math.max(0, view.page));
    const first = view.page * view.size,
      end = Math.min(first + view.size, total);
    const count = total
      ? `${first + 1}–${end} of ${total.toLocaleString()} patients`
      : "No matching patients";
    const pager =
      total > pageSizes[0]
        ? `<div class="dir-pages">
      ${select(
        "directory_size",
        "Rows",
        pageSizes.map((n) => [n, String(n)]),
        view.size,
      )}
      ${pages > 1 ? actions(b("Previous patients", "dir-move:-1", "secondary", view.page === 0 ? "disabled" : ""), `<label>Page<input type="number" inputmode="numeric" min="1" max="${pages}" step="1" name="dir_page" value="${view.page + 1}"></label><span>of ${pages}</span>`, b("Next patients", "dir-move:1", "secondary", view.page + 1 >= pages ? "disabled" : "")) : ""}
      </div>`
        : "";
    const body = total
      ? table(
          ["Patient", "Status", "Date of birth", "Contact", "Medical alerts", ""],
          visible
            .slice(first, end)
            .map(({ person: p }) =>
              row([
                person(p) +
                  `<small class="stock-sub">#${p.id}${p.primary_provider ? " · " + esc(p.primary_provider) : ""}</small>` +
                  (offices?.badge(p) || ""),
                badge(p.status || "active"),
                esc(p.dob),
                esc(p.phone) + `<small>${esc(p.email)}</small>`,
                esc(window.enamelMedical?.alertText(p) || p.medical_alerts || "None recorded"),
                btn("Open chart", `patient:${p.id}`, "secondary"),
              ]),
            ),
        )
      : notice("Check spelling, try a chart number such as #1, or clear the filters.");
    return (
      `<div class="dir-range"><strong aria-live="polite" id="directory-count">${esc(count)}</strong>${pager}</div>` +
      body
    );
  }
  function search() {
    const output = $("#directory-results");
    if (output) output.innerHTML = list();
  }
  function move(n) {
    if (!Number.isInteger(n)) return;
    view.page = n;
    search();
    $("#directory-results")?.scrollIntoView({ block: "nearest" });
  }
  action("dir-move", (i) => {
    const n = Number(i);
    move(view.page + n);
    document
      .querySelector(`#directory-results button[data-work="dir-move:${n}"]:not(:disabled)`)
      ?.focus({ preventScroll: true });
  });
  action("directory-clear", () => {
    view = defaults();
    filter = "";
    patientStatus = "all";
    window.enamelOfficePicker?.clearDirectory();
    render();
    $("#search")?.focus();
  });
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (!el.closest?.("#directory")) return;
    if (el.name === "directory_sort") view.order = el.value;
    else if (el.name === "directory_size") view.size = Number(el.value);
    else if (el.name === "directory_dob") view.born = el.value;
    else if (el.name === "directory_provider") view.provider = el.value;
    else if (el.name === "directory_family") view.household = el.checked;
    else if (el.name === "dir_page") {
      move(Math.floor(Number(el.value)) - 1);
      return;
    } else return;
    search();
  });
  document.addEventListener("keydown", (e) => {
    if (e.target.name === "dir_page" && e.key === "Enter") {
      e.preventDefault();
      move(Math.floor(Number(e.target.value)) - 1);
    }
  });
  function draw() {
    return `<div id="directory">${toolbar("Patient directory", `${patients().index.length.toLocaleString()} patients in your practice`, (window.enamelHouseholds?.shortcut() || "") + btn("+ Add patient", "patient"))}
    <div class="panel">${options()}</div><div class="panel" id="directory-results">${list()}</div></div>`;
  }
  window.enamelDirectory = { draw, refresh, patients, search, lookup };
})();

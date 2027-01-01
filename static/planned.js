"use strict";
(() => {
  const {
    role,
    records,
    section,
    select,
    summary,
    button: b,
    actions,
    action,
    notice,
    paper,
    download,
  } = workspace;
  const { pending, handoff, timeline, plans, completedDay } = window.enamelSequences;
  const title = "Planned visits";
  const clinical = () => role("admin", "clinician", "read_only");
  const book = () => role("admin", "clinician", "receptionist");
  const defaults = () => ({
    search: "",
    provider: "",
    home: "",
    state: "all",
    sort: "target",
    from: "",
    to: "",
    basis: "created",
    minimum: "",
    maximum: "",
  });
  let filters = defaults(),
    data = [],
    page = 0;
  const limit = 40;
  function clear() {
    filters = defaults();
    data = [];
    page = 0;
  }
  window.addEventListener("enamel-logout", clear);
  function list() {
    const staff = window.enamelOffice,
      days = localDate();
    const patients = new Map(records("patients").map((p) => [p.id, p]));
    const services = new Map((clinical() ? records("procedures") : []).map((p) => [p.id, p]));
    const seq = new Map();
    for (const group of plans().filter((s) => s.status === "active")) {
      const items = timeline(group);
      let before = false;
      for (const item of items.filter((x) => pending(x.q))) {
        seq.set(item.q.id, {
          ...item,
          next: !before,
          title: group.name,
          changed: item.entry.queue_revision !== item.q.revision,
        });
        before = true;
      }
    }
    const rows = [];
    for (const q of records("appointment_queue").filter(pending)) {
      const p = patients.get(q.patient_id);
      if (!p || p.status !== "active") continue;
      const info = seq.get(q.id) || {
        q,
        patient_id: p.id,
        next: true,
        title: "",
        target: "",
        position: 0,
        warnings: [],
        changed: false,
      };
      const when = info.target || days;
      const office = { operatory: q.operatory, start: when };
      if (!staff.matches(office)) continue;
      const home = staff.home(p.id)?.site_id;
      const remaining = q.treatment_progress?.remaining_procedure_ids || q.procedure_ids || [];
      const codes = remaining
        .map((id) => services.get(id))
        .filter((s) => s && s.patient_id === p.id)
        .map((s) => s.code);
      const warnings = [...info.warnings];
      if (!info.next) warnings.push("Earlier visit awaiting booking");
      if (info.changed) warnings.push("Queue changed since handoff");
      if (!info.title && q.treatment_progress?.unavailable) warnings.push("Review linked care");
      rows.push({
        ...info,
        name: p.name,
        office: staff.siteName(staff.location(office)),
        home,
        homeName: staff.siteName(home),
        created: completedDay(q.created_at),
        warnings,
        codes,
      });
    }
    return rows;
  }
  const statuses = [
    ["all", "All pending"],
    ["next", "First to book"],
    ["blocked", "Later in sequence"],
    ["planned", "Planned"],
    ["unscheduled", "Unscheduled"],
    ["asap", "ASAP"],
    ["sequenced", "Part of a sequence"],
    ["standalone", "No sequence"],
    ["past", "Past target"],
    ["changed", "Changed since handoff"],
    ["review", "Needs review"],
  ];
  const sorts = [
    ["target", "Target date"],
    ["patient", "Patient and visit order"],
    ["oldest", "Created · oldest first"],
    ["newest", "Created · newest first"],
    ["provider", "Provider"],
    ["priority", "ASAP first"],
    ["status", "Queue status"],
  ];
  function controls() {
    const providers = Array.from(
      new Set(data.flatMap((v) => [v.q.provider, v.q.secondary_provider]).filter(Boolean)),
    ).sort();
    const homes = records("office_sites");
    const f = filters;
    const choices = (key, name, options) => select("pvisit_" + key, name, options, f[key]);
    const input = (key, name, type = "search") =>
      field("pvisit_" + key, name, type, f[key], 'autocomplete="off"');
    return `<div id="pvisit-filters" class="rcm-filters">${input("search", "Search planned visits")}${choices("state", "Visit status", statuses)}${choices("sort", "Sort visits", sorts)}
   ${choices("provider", "Provider", [["", "All providers"], ...Array.from(new Set([...providers, f.provider].filter(Boolean)))])}
    ${window.enamelOffice.locationSelect()}
   ${homes.length ? choices("home", "Patient home office", [["", "Any home office"], ["none", "Unassigned"], ...homes.map((s) => [s.id, s.name])]) : ""}
   ${choices("basis", "Date filter", [
     ["created", "Created"],
     ["target", "Target date"],
   ])}${input("from", "From", "date")}${input("to", "Through", "date")}
   ${clinical() ? input("minimum", "First procedure code") + input("maximum", "Last procedure code") : ""}
   ${b("Reset filters", "pvisit-clear")}</div>`;
  }
  function selected() {
    return plannedVisits.subset(data, filters, localDate());
  }
  function report(items, print = false) {
    const headers = ["Patient & visit", "Dates", "Team", "Scheduling"];
    return table(
      headers,
      items.map((v) => {
        const q = v.q;
        const actionsForItem = print
          ? ""
          : handoff(v, true) +
            actions(
              b("Overview", `jump:Patients:${v.patient_id}:Overview`),
              clinical()
                ? b("Visit sequences", `jump:Treatment:${v.patient_id}:Visit sequences`)
                : "",
              book()
                ? b("Add task", `task-edit::${v.patient_id}`) +
                    b("Edit visit", `sq-queue:${q.id}:edit`) +
                    b("Close visit", `sq-queue:${q.id}:close`)
                : "",
            );
        return row([
          `<strong>${esc(v.name)}</strong><small>Chart #${v.patient_id} · Queue #${q.id}</small><p>${esc(q.reason)}</p>
       ${v.title ? `<small>${esc(v.title)} · Visit ${v.position}</small>` : ""}${v.codes.length ? `<small>${v.codes.map(esc).join(", ")}</small>` : ""}`,
          `${v.target ? `<b>${esc(v.target)}</b>` : "No target"}<small>Created ${esc(v.created || "—")}</small><small>${q.duration_minutes} min</small>`,
          `${esc([q.provider, q.secondary_provider].filter(Boolean).join(" · "))}<small>${esc(q.operatory)}</small><small>${esc(v.office)}</small>`,
          `${badge(q.status)} ${q.priority === "asap" ? badge("ASAP") : ""}${v.next ? '<small class="pvisit-next">First to book</small>' : ""}
       ${v.warnings.length ? `<small class="pvisit-review">${esc(v.warnings.join(" · "))}</small>` : ""}${actionsForItem}`,
        ]);
      }),
    );
  }
  function results() {
    const error = plannedVisits.explain(filters);
    if (error) return notice(error);
    const items = selected();
    const count = (f) => items.filter(f).length;
    if (!items.length) return notice("No planned visits match the filters.");
    const people = new Set(items.map((v) => v.patient_id)).size;
    const name = items.length === 1 ? "visit" : "visits";
    const start = page * limit;
    const slice = items.slice(start, start + limit);
    return (
      summary([
        ["Waiting", items.length, `${people} ${people === 1 ? "patient" : "patients"}`],
        ["First to book", count((v) => v.next), "Includes standalone visits"],
        ["Past target", count((v) => v.target && v.target < localDate()), "Outstanding visits"],
        ["Unscheduled", count((v) => v.q.status === "unscheduled"), "Returned to queue"],
      ]) +
      panel(
        `${items.length} ${name}`,
        report(slice) +
          `<div class="body">${actions(start ? b("Previous", "pvisit-page:-1") : "", `<small>${start + 1}–${start + slice.length} of ${items.length}</small>`, start + limit < items.length ? b("Next", "pvisit-page:1") : "")}</div>`,
        actions(b("Print list", "pvisit-print"), b("Export CSV", "pvisit-csv")),
      )
    );
  }
  function draw() {
    data = list();
    page = 0;
    return `<div id="pvisit-work">${toolbar(title, "Unbooked appointments for active patients. Room locations use the target date, or today when no target is set.", actions(b("Refresh", "refresh"), clinical() && current() ? b("Current sequence", `jump:Treatment:${patientId}:Visit sequences`) : ""))}
    ${controls()}<div id="pvisit-results">${results()}</div></div>`;
  }
  section("Schedule", "Appointments", title, draw, () => book() || role("read_only"));
  function refresh() {
    if ($("#pvisit-results")) $("#pvisit-results").innerHTML = results();
  }
  document.addEventListener("input", (event) => {
    const field = event.target;
    if (!field.closest?.("#pvisit-filters") || !field.name?.startsWith("pvisit_")) return;
    filters[field.name.slice("pvisit_".length)] = field.value;
    page = 0;
    refresh();
  });
  action("pvisit-page", (direction) => {
    page = Math.max(0, page + Number(direction));
    refresh();
    $("#pvisit-results").scrollIntoView({ block: "start" });
  });
  action("pvisit-clear", () => {
    clear();
    window.enamelOffice.clearScope();
    render();
  });
  action("pvisit-csv", () =>
    download("planned-visits-" + localDate(), plannedVisits.csv(selected(), clinical()), "csv"),
  );
  action("pvisit-print", () =>
    paper(
      title,
      `<article><h2>${title}</h2><p>${esc(localDate())} · Staff reference · Refresh before scheduling.</p>${report(selected(), true)}</article>`,
    ),
  );
})();

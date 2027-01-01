"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    actions,
    select,
    records,
    notice,
    summary,
    download,
    paper,
  } = workspace;
  let last = "",
    request = 0,
    result = null,
    criteria = {},
    offset = 0,
    order = "newest",
    limit = 50;
  function opened(name, selected, pid) {
    const view = name === "Patients" && selected === "Overview" ? "Overview" : name,
      key = `${view}:${pid}`;
    if (last === key) return;
    last = key;
    if (
      !pid ||
      !window.enamelStaff ||
      !["Overview", "Chart", "Imaging", "Forms", "Account", "Treatment"].includes(view)
    )
      return;
    const epoch = window.enamelSessionEpoch;
    api("activity/section", { section: view, patient_id: pid }).catch(() => {
      if (epoch === window.enamelSessionEpoch && last === key) {
        last = "";
        notify("The chart view could not be recorded. Check the connection before continuing.");
      }
    });
  }
  window.enamelActivity = { opened };
  const words = (s) => String(s || "").replaceAll("_", " ");
  const initial = () => {
    request++;
    last = "";
    result = null;
    criteria = {};
    offset = 0;
    order = "newest";
    limit = 50;
  };
  window.addEventListener("enamel-logout", initial);
  const htmlOptions = (values) => values.map((k) => [k, words(k)]);
  const ownName = (r) =>
    r.actor_name || (r.actor_id === 0 ? "Patient portal" : "System or unknown");
  const who = (r) =>
    r.patient_name
      ? `${r.patient_name} · #${r.patient_id}`
      : r.patient_id
        ? `Patient #${r.patient_id}`
        : "";
  const when = (r) =>
    new Date(r.created_at).toLocaleString([], { dateStyle: "medium", timeStyle: "medium" });
  const groups = [
    ["staff", "Staff & permissions"],
    ["reads", "Views & reads"],
    ["exports", "Exports & recovery"],
    ["portal", "Patient portal"],
    ["finance", "Billing"],
    ["visits", "Appointments & recall"],
  ];
  const toOptions = (people) =>
    people.map((p) => [p.id, `${p.name} · #${p.id}${p.active === false ? " (inactive)" : ""}`]);
  function filterBox() {
    const opts = result.options;
    const pick = (k, label, records) =>
      select(k, label, [["", "All"], ...records], criteria[k] ?? "");
    return panel(
      "Search activity",
      `<div class="body">
 <div class="ah-fields">
 ${field("start", "From date", "date", criteria.start || "")}
 ${field("end", "Through date", "date", criteria.end || "")}
 ${pick("group", "Activity group", groups)}
 ${pick("actor_id", "Performed by", [[-1, "System or unknown"], [0, "Patient portal"], ...toOptions(opts.staff)])}
 ${pick("patient_id", "Patient chart", toOptions([...records("patients")].sort((a, b) => a.name.localeCompare(b.name))))}
 ${pick("station", "Workstation", opts.station)}
 </div><details class="ah-extra" ${["entity", "action", "entity_id", "actor_role"].some((k) => criteria[k] !== undefined) ? "open" : ""}>
 <summary>Action, role and record number</summary><div class="ah-fields">
 ${pick("actor_role", "Role at time of event", htmlOptions(opts.actor_role))}
 ${pick("action", "Recorded action", htmlOptions(opts.action))}
 ${pick("entity", "Record type", htmlOptions(opts.entity))}
 ${field("entity_id", "Record number", "number", criteria.entity_id ?? "", 'min="0" step="1"')}
 </div></details>
 <div class="ah-commands">
 ${actions(b("Search activity", "ah-run", ""), b("Reset search", "ah-reset"), current() ? b("Current chart", "ah-current") : "")}
 ${select(
   "order",
   "Event order",
   [
     ["newest", "Newest first"],
     ["oldest", "Oldest first"],
   ],
   order,
 )}
 ${select("limit", "Page size", [25, 50, 100, 200], limit)}
 </div></div>`,
    );
  }
  function events(print = false) {
    if (!result.rows.length) return notice("No activity matched the current filters.");
    return table(
      ["Time & event", "Performed by", "Action", "Record", "Patient"],
      result.rows.map((r) => {
        const entity = `${words(r.entity)} #${r.entity_id}`;
        return row([
          `${esc(when(r))}<small>Event #${r.id}</small>`,
          `<strong>${esc(ownName(r))}</strong><small>${esc(words(r.actor_role))}${r.station ? " · " + esc(r.station) : ""}</small>`,
          esc(words(r.action)),
          print ? esc(entity) : b(entity, `ah-same:${r.id}`, "ah-link"),
          !r.patient_id
            ? "—"
            : print
              ? esc(who(r))
              : b(who(r), `ah-patient:${r.patient_id}`, "ah-link"),
        ]);
      }),
    );
  }
  function renderResults() {
    const v = result;
    const range = v.total ? `${offset + 1}–${offset + v.rows.length} of ${v.total}` : "No events";
    const scope = criteria.patient_id
      ? patient(criteria.patient_id)?.name || `Patient #${criteria.patient_id}`
      : "All patients";
    const pageBar = () =>
      `<div class="ah-commands">${actions(b("Previous events", "ah-page:-1", "secondary", offset ? "" : "disabled"), b("Next events", "ah-page:1", "secondary", offset + limit < v.total ? "" : "disabled"))}<span>${esc(range)} · through event #${v.as_of}</span></div>`;
    return (
      filterBox() +
      `<div id="ah-result">
 ${summary([
   ["Matching events", v.total, scope],
   ["Patient charts", v.patients, "Individual chart links"],
   ["Staff", v.staff, "Unique staff accounts"],
   [
     "Page",
     v.total ? Math.floor(offset / limit) + 1 : 0,
     `${Math.ceil(v.total / limit)} in this search`,
   ],
 ])}
 ${panel("Activity history", `<div class="body">${pageBar()}<small>Choose a record or patient to see its history across all dates. Search again to include newer events.</small></div>` + events() + (v.rows.length > 10 ? `<div class="body">${pageBar()}</div>` : ""), v.rows.length ? actions(b("Save audit CSV", "ah-csv"), b("Print page", "ah-print")) : "")}
 <details class="ah-help"><summary>What is recorded</summary><p>Staff actions, selected chart views, file and form reads, sign-ins, permission denials and recovery events. Chart views are reported by this workstation. Dedicated reads are recorded by the server. An entry does not establish who read a screen or received an export.</p><p>Patient links cover individual records and use the current patient name. A batch can appear without a chart link. Roles and workstation names may be unavailable for older actions. All event times in the table use this workstation’s clock settings.</p></details></div>`
    );
  }
  async function run(as_of = null) {
    const id = ++request,
      epoch = window.enamelSessionEpoch,
      root = $("#ah-root");
    if (!root) return;
    result = null;
    root.innerHTML = notice("Loading activity…");
    try {
      const v = await api("activity/search", { filters: criteria, order, limit, offset, as_of });
      if (epoch !== window.enamelSessionEpoch || id !== request || !root.isConnected) return;
      result = v;
      root.innerHTML = renderResults();
    } catch (e) {
      if (root.isConnected && id === request)
        root.innerHTML = notice(e.message) + b("Reset search", "ah-reset");
    }
  }
  section(
    "Manage",
    "Practice setup",
    "Audit trail",
    () => {
      offset = 0;
      queueMicrotask(() => run());
      return `<div id="ah-page">${toolbar("Audit trail", "Practice activity by staff member, workstation, chart and record.")}<div id="ah-root" aria-live="polite"></div></div>`;
    },
    () => role("admin"),
  );
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#ah-page") || !e.target.name) return;
    if ($("#ah-result"))
      $("#ah-result").innerHTML = notice("Choose Search activity to apply your changes.");
  });
  action("ah-run", () => {
    const values = Object.fromEntries(
      [...document.querySelectorAll("#ah-root [name]")]
        .filter((n) => n.value !== "")
        .map((n) => [n.name, n.name.endsWith("_id") ? Number(n.value) : n.value]),
    );
    const { order: newOrder, limit: newLimit, ...filters } = values;
    if (filters.start && filters.end && filters.start > filters.end)
      throw Error("Choose a start date on or before the end date.");
    if (
      filters.entity_id !== undefined &&
      (!Number.isSafeInteger(filters.entity_id) || filters.entity_id < 0)
    )
      throw Error("Choose a valid whole record number.");
    order = newOrder;
    limit = Number(newLimit);
    criteria = filters;
    offset = 0;
    return run();
  });
  action("ah-reset", () => {
    initial();
    return run();
  });
  action("ah-current", () => {
    criteria = { patient_id: patientId };
    offset = 0;
    return run();
  });
  action("ah-patient", (id) => {
    criteria = { patient_id: Number(id) };
    offset = 0;
    return run();
  });
  action("ah-same", (id) => {
    const r = result.rows.find((x) => x.id === +id);
    criteria = { entity: r.entity, entity_id: r.entity_id };
    offset = 0;
    return run();
  });
  action("ah-page", async (n) => {
    offset += limit * Number(n);
    await run(result.as_of);
    $("#ah-result")?.scrollIntoView({ block: "start" });
  });
  action("ah-csv", async () => {
    const epoch = window.enamelSessionEpoch,
      previous = result;
    const { rows } = await api("activity/search", {
      export: true,
      filters: criteria,
      order,
      limit,
      offset: 0,
      as_of: previous.as_of,
    });
    if (epoch !== window.enamelSessionEpoch || previous !== result || !$("#ah-result")) return;
    await download(
      "activity-" + previous.as_of,
      [
        [
          "Event",
          "Recorded UTC",
          "Action",
          "Record type",
          "Record #",
          "Staff #",
          "Attribution",
          "Role at event",
          "Workstation",
          "Patient #",
          "Current name",
        ],
        ...rows.map((r) => [
          r.id,
          r.created_at,
          r.action,
          r.entity,
          r.entity_id,
          r.actor_id,
          ownName(r),
          r.actor_role,
          r.station,
          r.patient_id,
          r.patient_name,
        ]),
      ],
      "csv",
    );
  });
  action("ah-print", () =>
    paper(
      "Audit trail",
      `<article><h2>Activity history</h2><p>Events ${offset + 1}–${offset + result.rows.length} of ${result.total} matched through event #${result.as_of}. Times are local.</p><p>${esc(
        Object.entries(criteria)
          .map(([k, v]) => words(k) + " " + v)
          .join(" · ") || "All activity",
      )}</p>${events(true)}</article>`,
    ),
  );
})();

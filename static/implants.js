"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    note,
    notice,
    summary,
    actions,
    requestId,
    facts,
    download,
    paper,
    confirm,
    records: rows,
    byId: get,
  } = workspace;
  const kinds = {
    fixture: "Fixture",
    abutment: "Abutment",
    crown: "Crown",
    screw: "Screw",
    membrane: "Membrane",
    graft: "Graft",
    other: "Other component",
  };
  const labels = {
    register: "Placement",
    review: "Review",
    restore: "Restoration",
    failure: "Failure",
    remove: "Removal",
  };
  const statuses = {
    placed: "Placed",
    restored: "Restored",
    failed: "Failure recorded",
    removed: "Removed",
    void: "Voided",
  };
  const devices = "implant_devices",
    events = "implant_events";
  const writable = () => role("admin", "clinician");
  const live = (d) => !["void", "removed"].includes(d.status);
  const due = (d) => live(d) && d.next_date && d.next_date <= localDate();
  const hold = (d) =>
    d.item_id &&
    rows("supply_holds").findLast(
      (h) => h.item_id === d.item_id && h.batch.toLowerCase() === d.batch.toLowerCase(),
    )?.held;
  const device = (id) => related(devices).find((d) => d.id === Number(id));
  const records = (d) =>
    related(events)
      .filter((e) => e.device_id === d.id)
      .reverse();
  const empty = () => ({
    q: "",
    kind: "",
    stage: "",
    from: "",
    to: "",
    key: "placed_on",
    provider: "",
  });
  let register = false,
    filters = empty(),
    site = "",
    showVoid = false;
  window.addEventListener("enamel-logout", () => {
    register = false;
    filters = empty();
    site = "";
    showVoid = false;
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "patient-select") {
      site = "";
      showVoid = false;
      if ($("#imp-board") || $("#imp-list")) {
        register = false;
        render();
      }
    }
  });
  const fixtureList = (tooth) =>
    related(devices).filter(
      (d) => d.component === "fixture" && live(d) && (!tooth || d.tooth === tooth),
    );
  function inspector(tooth) {
    const list = related(devices).filter((d) => d.tooth === tooth && d.status !== "void");
    return list.length
      ? `<h4>Implants and components</h4><ul class="inspector-list">${list.map((d) => `<li><div><b>${esc(d.system)}</b> · ${esc(kinds[d.component])}<small>${esc(statuses[d.status])} · ${esc(d.batch || d.serial || "ID not recorded")}</small></div></li>`).join("")}</ul>${b("View implants", `imp-back:${patientId}:${tooth}`)}`
      : "";
  }
  window.enamelImplants = { fixtures: fixtureList, inspector };
  function product(d) {
    return facts({
      Manufacturer: d.manufacturer,
      Product: d.system,
      Reference: d.reference,
      Lot: d.batch,
      Serial: d.serial,
      "Device identifier": d.udi,
      Diameter: d.diameter && `${d.diameter} mm`,
      Length: d.length && `${d.length} mm`,
      Expiry: d.expiry,
      Supplier: d.supplier,
      "Stock use": d.use_id && `#${d.use_id} · ${d.sku} · ${d.location}`,
      Fixture: d.fixture_id && `#${d.fixture_id}`,
      "Specialty record": d.legacy_id && `#${d.legacy_id}`,
    });
  }
  function timeline(d) {
    const list = records(d),
      old = new Set(list.map((i) => i.supersedes_id));
    return list
      .map((e) => {
        const outdated = old.has(e.id);
        return `<details class="imp-event"><summary><span>${esc(date(e.service_date))} · ${esc(labels[e.action])}</span> ${e.void ? badge("Voided") : outdated ? badge("Replaced") : e.supersedes_id ? badge("Corrected") : ""}<span>#${e.id} · ${esc(e.recorded_by?.name)}</span></summary>
        ${!e.void && e.action === "register" ? product(e) : ""}
        ${facts({ Provider: e.provider, "Clinical notes": e.notes, "Next review": e.next_date, Procedure: e.procedure_id && `#${e.procedure_id} · ${e.code}`, Appointment: e.appointment_id && `#${e.appointment_id}`, Document: e.document_id && `#${e.document_id} · ${e.document_name}`, Corrects: e.supersedes_id && `#${e.supersedes_id}`, Reason: e.reason, Recorded: date(e.created_at) })}
        ${writable() && !outdated && !e.void && d.status !== "void" ? actions(b("Correct entry", `imp-correct:${d.id}:${e.id}`), b("Void entry", `imp-void:${d.id}:${e.id}`)) : ""}
        </details>`;
      })
      .join("");
  }
  const warning = (title) => `<span class="badge imp-warning">${esc(title)}</span>`;
  const stateBadge = (d) =>
    d.status === "failed"
      ? warning(statuses[d.status])
      : ["removed", "void"].includes(d.status)
        ? `<span class="badge gray">${esc(statuses[d.status])}</span>`
        : badge(statuses[d.status]);
  function card(d) {
    const active = live(d) && writable();
    const productTitle = [d.manufacturer, d.system].join(" · ");
    return `<article class="panel imp-card" data-device="${d.id}">
      <div class="imp-head"><div class="imp-tooth"><small>TOOTH</small><b>${esc(d.tooth)}</b></div>
      <div class="imp-id"><span>${esc(kinds[d.component])} #${d.id} ${d.fixture_id ? `· Fixture #${d.fixture_id}` : ""}${d.source === "outside" ? " · Outside placement" : ""}</span><h3>${esc(productTitle)}</h3><p>${esc(date(d.placed_on))} · ${esc(d.placed_by)}</p></div>
      <div class="imp-state">${stateBadge(d)}${hold(d) ? warning("Lot on hold") : ""}${d.next_date ? `<span class="${due(d) ? "imp-due" : ""}">Review ${esc(date(d.next_date))}</span>` : ""}</div></div>
      <div class="imp-keys">${
        [
          ["Reference", d.reference],
          ["Lot", d.batch],
          ["Serial", d.serial],
          ["Size", d.diameter && d.length ? `${d.diameter} × ${d.length} mm` : ""],
        ]
          .filter((x) => x[1])
          .map(([k, v]) => `<span>${esc(k)} <b>${esc(v)}</b></span>`)
          .join("") || "No product identifiers recorded"
      }</div>
      ${window.enamelNotices?.links(d) || ""}
      <div class="imp-actions"><div>${b("Device details", `imp-detail:${d.id}`)}${active ? b("Schedule review", `imp-book:${d.id}`) : ""}</div>
      ${active ? actions(d.component === "fixture" ? b("Add component", `imp-add:${d.id}`) : "", b("Record event", `imp-event:${d.id}`, "")) : ""}</div>
      <details class="imp-history"><summary>Signed history · ${records(d).length}</summary>${timeline(d)}</details>
      </article>`;
  }
  function passportEntry(d) {
    return `<section class="imp-paper"><h3>Tooth ${esc(d.tooth)} · ${esc(kinds[d.component])} #${d.id} · ${esc(statuses[d.status])}</h3>
    ${facts({ Manufacturer: d.manufacturer, Product: d.system, Reference: d.reference, Lot: d.batch, Serial: d.serial, "Device identifier": d.udi, "Diameter (mm)": d.diameter, "Length (mm)": d.length, Supplier: d.supplier, Expiry: d.expiry, Placement: d.placed_on, "Placing provider": d.placed_by, Source: d.source === "outside" ? "Outside care" : "This practice", "Parent fixture": d.fixture_id, Restored: d.restored_on, "Failure recorded": d.failed_on, Removal: d.removed_on, "Next review": d.next_date })}</section>`;
  }
  function draw() {
    if (register) return registry();
    const all = related(devices).sort(
      (a, b) => a.tooth.localeCompare(b.tooth, undefined, { numeric: true }) || a.id - b.id,
    );
    const available = all.filter((d) => d.status !== "void"),
      visible = all.filter((d) => (showVoid || d.status !== "void") && (!site || d.tooth === site));
    const top = toolbar(
      "Implants",
      current()
        ? `${esc(current().name)} · Device and component history`
        : "Select a patient to view implants.",
      b("Practice register", "imp-list") +
        (available.length ? b("Print passport", "imp-passport") : "") +
        (current() && writable() ? b("Register device", "imp-add", "") : ""),
    );
    if (!current()) return top;
    const older = related("specialty_records").filter(
      (x) =>
        x.record_type === "Implant" &&
        !available.some((d) => d.legacy_id === x.id) &&
        !related("specialty_records").some((s) => s.supersedes_id === x.id),
    );
    const banner = older.length
      ? panel(
          "Earlier implant records",
          table(
            ["Tooth", "Recorded", "Description", ""],
            older.map((x) =>
              row([
                esc(x.tooth),
                esc(x.service_date),
                esc(x.description),
                writable() ? b("Register from record", `imp-add::${x.id}`) : "",
              ]),
            ),
          ),
        )
      : "";
    const controls =
      site || all.length !== available.length
        ? actions(
            site ? b(`Tooth ${site} · Show all`, "imp-back") : "",
            all.length !== available.length
              ? b(showVoid ? "Hide voids" : "Show voids", "imp-inactive")
              : "",
          )
        : "";
    return (
      top +
      `<div id="imp-board">${controls}` +
      (visible.length
        ? visible.map(card).join("")
        : notice(
            "No devices to display. Register a fixture or component, or record details from an outside placement.",
          )) +
      banner +
      "</div>"
    );
  }
  section("Chart", "Chart & history", "Implants", draw, () =>
    role("admin", "clinician", "read_only"),
  );
  action("imp-inactive", () => {
    showVoid = !showVoid;
    render();
  });
  action("imp-back", (pid, tooth) => {
    register = false;
    site = tooth || "";
    showVoid = false;
    go("Chart", "Implants", Number(pid) || patientId);
  });
  action("imp-list", () => {
    register = true;
    render();
  });
  action("imp-passport", () => {
    const list = related(devices)
      .filter((d) => d.status !== "void")
      .sort((a, b) => a.tooth.localeCompare(b.tooth, undefined, { numeric: true }) || a.id - b.id);
    paper(
      "Implant passport",
      `<article><h2>Implant passport</h2><p>${esc(current().name)} · Born ${esc(current().dob || "—")} · Printed ${esc(date(localDate()))}</p><p>${list.length} registered devices and components, including any removals.</p>${list.map(passportEntry).join("")}</article>`,
    );
  });
  action("imp-detail", (id) => {
    const d = device(id);
    if (!d) throw Error("Choose an implant for the current patient.");
    paper(
      "Device details",
      `<article><h2>${esc(current().name)} · Tooth ${esc(d.tooth)}</h2><p>${esc(kinds[d.component])} #${d.id} · ${esc(statuses[d.status])}</p>${product(d)}${facts({ Placement: d.placed_on, "Placing provider": d.placed_by, "Last update": d.last_date, "Next review": d.next_date, Restored: d.restored_on, "Failure recorded": d.failed_on, Removed: d.removed_on })}${hold(d) ? notice("This inventory lot is on hold.") : ""}</article>`,
    );
  });
  action("imp-book", async (id) => {
    const d = device(id);
    if (!d || !writable() || !live(d)) return;
    day = d.next_date > localDate() ? d.next_date : localDate();
    go("Schedule", "Appointments");
    await act("appointment");
    if ($("#dialog").open && $("#fields [name=reason]"))
      $("#fields [name=reason]").value = "Implant review";
  });
  function filtered() {
    const needle = filters.q.toLowerCase().trim();
    return rows(devices)
      .filter((d) => {
        if (d.status === "void") return false;
        if (
          (filters.kind && filters.kind !== d.component) ||
          (filters.provider && filters.provider !== d.placed_by)
        )
          return false;
        if (
          filters.stage === "due"
            ? !due(d)
            : filters.stage === "held"
              ? !hold(d)
              : filters.stage === "failure"
                ? !d.failed_on
                : filters.stage && filters.stage !== d.status
        )
          return false;
        const date = d[filters.key];
        if (!date || (filters.from && filters.from > date) || (filters.to && filters.to < date))
          return false;
        return [
          patient(d.patient_id)?.name,
          d.tooth,
          d.system,
          d.manufacturer,
          d.serial,
          d.batch,
          d.udi,
          d.sku,
          d.reference,
          d.supplier,
          d.placed_by,
        ]
          .join(" ")
          .toLowerCase()
          .includes(needle);
      })
      .sort((a, b) => b[filters.key].localeCompare(a[filters.key]) || b.id - a.id);
  }
  function registerResults() {
    if (filters.from && filters.to && filters.from > filters.to)
      return notice("End date must be on or after the start date.");
    const list = filtered(),
      unique = new Set(list.map((d) => d.patient_id)).size,
      failures = list.filter((d) => d.failed_on).length;
    return (
      summary([
        ["Devices", list.length, `${unique} patients`],
        ["Recorded failures", failures, "Includes later removals"],
        ["Removed", list.filter((d) => d.status === "removed").length, "On record"],
        ["Follow-up due", list.filter(due).length, "Open devices"],
      ]) +
      panel(
        "Matching devices",
        list.length
          ? trace(list)
          : notice("No devices match. Clear a filter to broaden the search."),
        list.length ? actions(b("Print register", "imp-print"), b("Export CSV", "imp-export")) : "",
      )
    );
  }
  function trace(list, printing = false) {
    const headings = [
      "Patient & site",
      "Device",
      "Lot & serial",
      "Placement",
      "Status",
      "Follow-up",
    ];
    if (!printing) headings.push("");
    return table(
      headings,
      list.map((d) => {
        const cells = [
          `<b>${esc(patient(d.patient_id)?.name)}</b><small>Tooth ${esc(d.tooth)} · #${d.id}</small>`,
          `${esc(d.system)}<small>${esc(d.manufacturer)} · ${esc(kinds[d.component])}</small>`,
          `${esc(d.batch || "—")}<small>${esc(d.serial || "")}</small>${hold(d) ? warning("Lot on hold") : ""}`,
          `${esc(date(d.placed_on))}<small>${esc(d.placed_by)}</small>`,
          `${stateBadge(d)}<small>${esc(d.removed_on || d.failed_on || "")}</small>`,
          due(d)
            ? `<strong class="imp-due">${esc(date(d.next_date))}</strong>`
            : esc(date(d.next_date)),
        ];
        if (!printing) cells.push(b("Open site", `imp-back:${d.patient_id}:${d.tooth}`));
        return row(cells);
      }),
    );
  }
  function registry() {
    const providers = [
      ...new Set(
        rows(devices)
          .filter((d) => d.status !== "void")
          .map((d) => d.placed_by),
      ),
    ].sort();
    return (
      toolbar(
        "Implant register",
        "Search devices across the practice, including historical placements and removals.",
        b("Patient devices", "imp-back"),
      ) +
      `<div class="imp-filters" id="imp-list">
      ${field("q", "Patient, lot, serial or device", "search", filters.q)}
      ${select("kind", "Component", [["", "All components"], ...Object.entries(kinds)], filters.kind)}
      ${select("stage", "Status", [["", "All records"], ["due", "Follow-up due"], ["held", "Lot on hold"], ["failure", "Any failure"], ...Object.entries(statuses).filter(([k]) => k !== "void")], filters.stage)}
      ${select("provider", "Placed by", [["", "All providers"], ...providers], filters.provider)}
      ${select(
        "key",
        "Date to match",
        [
          ["placed_on", "Placement"],
          ["removed_on", "Removal"],
          ["failed_on", "Failure"],
          ["restored_on", "Restoration"],
          ["next_date", "Next review"],
        ],
        filters.key,
      )}
      ${field("from", "From", "date", filters.from)}${field("to", "Through", "date", filters.to)}
      ${b("Reset filters", "imp-reset")}</div><div id="imp-results" aria-live="polite">${registerResults()}</div>`
    );
  }
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#imp-list")) return;
    filters[e.target.name] = e.target.value;
    $("#imp-results").innerHTML = registerResults();
  });
  action("imp-reset", () => {
    filters = empty();
    render();
  });
  action("imp-print", () =>
    paper(
      "Implant register",
      `<article><h2>Implant register</h2><p>${esc(localDate())} · ${filtered().length} devices</p>${trace(filtered(), true)}</article>`,
    ),
  );
  action("imp-export", () => {
    const keys = [
      "id",
      "patient_id",
      "tooth",
      "component",
      "fixture_id",
      "manufacturer",
      "system",
      "reference",
      "serial",
      "batch",
      "udi",
      "length",
      "diameter",
      "sku",
      "supplier",
      "expiry",
      "use_id",
      "source",
      "placed_by",
      "placed_on",
      "status",
      "restored_on",
      "failed_on",
      "removed_on",
      "last_date",
      "next_date",
    ];
    return download(
      `implant-register-${localDate()}`,
      [
        ["Patient", ...keys, "Lot on hold"],
        ...filtered().map((d) => [
          patient(d.patient_id)?.name,
          ...keys.map((k) => d[k]),
          hold(d) ? "Yes" : "",
        ]),
      ],
      "csv",
    );
  });
  const number = (x) => (x ? Number(x) : null);
  function links(e) {
    return (
      select(
        "appointment_id",
        "Appointment",
        [
          ["", "None"],
          ...related("appointments")
            .filter((a) => !["cancelled", "broken"].includes(a.status))
            .map((a) => [a.id, `#${a.id} · ${date(a.start)} · ${a.provider}`]),
        ],
        e.appointment_id,
      ) +
      select(
        "procedure_id",
        "Procedure",
        [
          ["", "None"],
          ...related("procedures")
            .filter((p) => ["planned", "accepted", "completed"].includes(p.status))
            .map((p) => [
              p.id,
              `#${p.id} · ${p.code} ${p.tooth ? `· Tooth ${p.tooth}` : ""} · ${p.status}`,
            ]),
        ],
        e.procedure_id,
      ) +
      select(
        "document_id",
        "Document or label image",
        [["", "None"], ...related("documents").map((d) => [d.id, `#${d.id} · ${d.name}`])],
        e.document_id,
      )
    );
  }
  function basics(e, defaults = {}) {
    return (
      field(
        "service_date",
        "Event date",
        "date",
        e.service_date || defaults.service_date || localDate(),
        `required max="${localDate()}"`,
      ) +
      field(
        "provider",
        "Provider",
        "text",
        e.provider || defaults.provider || "",
        "required maxlength=200",
      ) +
      links(e) +
      field("next_date", "Follow-up date", "date", e.next_date || "") +
      field("notes", "Clinical notes", "textarea", e.notes || defaults.notes || "", "required") +
      (e.id ? field("reason", "Correction reason", "textarea", "", "required") : "") +
      confirm("I checked this patient, device and event and am signing the entry.")
    );
  }
  function body(d, e, input, id) {
    return {
      patient_id: patientId,
      device_id: d.id || null,
      revision: d.revision || 0,
      supersedes_id: e.id || null,
      action: e.action || input.action || "register",
      service_date: input.service_date,
      provider: input.provider,
      notes: input.notes,
      next_date: input.next_date || "",
      appointment_id: number(input.appointment_id),
      document_id: number(input.document_id),
      procedure_id: number(input.procedure_id),
      reason: input.reason || "",
      confirm: Boolean(input.confirm),
      request_id: id,
    };
  }
  function usageChoices() {
    const list = related("supply_moves").filter(
      (m) =>
        m.kind === "use" &&
        -m.change > related(devices).filter((d) => d.use_id === m.id && d.status !== "void").length,
    );
    return [
      ["", "Choose a prior use"],
      ...list.map((m) => [m.id, `#${m.id} · ${m.name} · ${m.batch} · ${date(m.created_at)}`]),
    ];
  }
  function lotChoices() {
    return [
      ["", "Choose an available lot"],
      ...rows("supply_lots")
        .filter(
          (l) =>
            l.quantity &&
            (!l.expiry || l.expiry >= localDate()) &&
            !hold(l) &&
            get("supply_items", l.item_id)?.active,
        )
        .map((l) => [
          l.id,
          `${l.sku} · ${l.name} · ${l.batch} · ${l.location} · ${l.quantity} left`,
        ]),
    ];
  }
  function registration(d = {}, e = {}, fixture = {}, old = {}) {
    if (!writable() || !current()) return;
    const request = requestId();
    const legacy = old.id || e.legacy_id,
      linked = e.use_id;
    const currentSite = e.tooth || fixture.tooth || old.tooth || site;
    const components = Object.entries(kinds).filter(([x]) => !fixture.id || x !== "fixture");
    const fields =
      note(
        `${current().name} · Universal tooth identifiers. ${e.id ? "The original and its inventory source stay on file." : old.id ? `From specialty record #${old.id}.` : "Use only details from the device record."}`,
      ) +
      select(
        "tooth",
        "Tooth",
        [["", "Choose site"], ...permanentTeeth, ...primaryTeeth, ...supernumeraryTeeth],
        currentSite,
        "required",
      ) +
      select(
        "component",
        "Component",
        components,
        e.component || (fixture.id ? "abutment" : "fixture"),
      ) +
      select(
        "source",
        "Placement source",
        [
          ["practice", "This practice"],
          ["outside", "Outside care"],
        ],
        e.source || (old.id ? "outside" : "practice"),
      ) +
      select(
        "fixture_id",
        "Parent fixture",
        [
          ["", "No parent"],
          ...related(devices)
            .filter((x) => x.component === "fixture" && x.status !== "void" && x.id !== d.id)
            .map((x) => [x.id, `#${x.id} · Tooth ${x.tooth} · ${x.system}`]),
        ],
        fixture.id || e.fixture_id,
      ) +
      field(
        "manufacturer",
        "Manufacturer",
        "text",
        e.manufacturer || "",
        "required maxlength=200",
      ) +
      field(
        "system",
        "System or model",
        "text",
        e.system || old.description || "",
        "required maxlength=200",
      ) +
      field(
        "reference",
        "Product reference",
        "text",
        e.reference || old.reference || "",
        "maxlength=200",
      ) +
      field("serial", "Serial number", "text", e.serial || "", "maxlength=200") +
      field(
        "diameter",
        "Diameter (mm)",
        "number",
        e.diameter || "",
        "min=0.001 max=9999.999 step=0.001",
      ) +
      field(
        "length",
        "Length (mm)",
        "number",
        e.length || "",
        "min=0.001 max=9999.999 step=0.001",
      ) +
      field(
        "udi",
        "Device identifier",
        "text",
        e.udi || "",
        'maxlength=200 placeholder="Scan or type"',
      ) +
      (e.id
        ? note(
            linked
              ? `Linked to material use #${linked}. Stock information is fixed.`
              : "No material is issued on a correction.",
          )
        : select(
            "stock_kind",
            "Inventory source",
            [
              ["manual", "Enter manually"],
              ["lot", "Issue one unit now"],
              ["use", "Link prior use"],
            ],
            "manual",
          ) + `<div class="wide" id="imp-stock"></div>`) +
      field("batch", "Lot number", "text", e.batch || "", "maxlength=200") +
      field("expiry", "Expiration date", "date", e.expiry || "") +
      field("supplier", "Supplier", "text", e.supplier || "", "maxlength=200") +
      basics(e, { provider: fixture.placed_by, service_date: old.service_date, notes: old.notes });
    dialog(
      e.id
        ? "Correct device registration"
        : fixture.id
          ? "Register component"
          : "Register implant device",
      fields,
      async (input) => {
        const stock =
          input.stock_kind === "lot"
            ? { lot_id: Number(input.lot_id), revision: lotRevisions.get(Number(input.lot_id)) }
            : input.stock_kind === "use"
              ? { use_id: Number(input.use_id) }
              : null;
        const details = { fixture_id: number(input.fixture_id), stock, legacy_id: legacy || null };
        for (const k of [
          "tooth",
          "component",
          "source",
          "manufacturer",
          "system",
          "reference",
          "serial",
          "diameter",
          "length",
          "udi",
          "batch",
          "expiry",
          "supplier",
        ])
          details[k] = input[k] ?? e[k] ?? "";
        const result = await api("implants/record", {
          ...body(d, e, input, request),
          device: details,
        });
        if (site && site !== result.tooth) site = "";
      },
      e.id ? "Sign correction" : "Sign registration",
      true,
    );
    const lotRevisions = new Map(rows("supply_lots").map((l) => [l.id, l.revision]));
    const f = $("#form").elements;
    function stock() {
      const use = f.stock_kind?.value;
      for (const id of ["supplier", "batch", "expiry"]) {
        f[id].disabled = !!linked || use === "lot" || use === "use";
      }
      if (!$("#imp-stock")) return;
      $("#imp-stock").innerHTML =
        use === "lot"
          ? select("lot_id", "Inventory lot", lotChoices(), "", "required") +
            notice(
              "Signing this placement issues one unit today. Lot, supplier and expiry will come from stock.",
            )
          : use === "use"
            ? select("use_id", "Patient material use", usageChoices(), "", "required") +
              notice("Links a unit already issued to this patient without changing inventory.")
            : notice("Enter the package details below. No stock is issued.");
    }
    function source() {
      if (f.stock_kind) {
        if (f.source.value === "outside") f.stock_kind.value = "manual";
        f.stock_kind.disabled = f.source.value === "outside";
      }
      stock();
    }
    function component() {
      const based = f.component.value === "fixture";
      if (based) f.fixture_id.value = "";
      f.fixture_id.disabled = based;
    }
    f.source.addEventListener("change", source);
    f.stock_kind?.addEventListener("change", stock);
    f.component.addEventListener("change", component);
    source();
    component();
  }
  function follow(d, e = {}) {
    if (!writable()) return;
    const request = requestId();
    const steps = ["review"];
    if (d.status === "placed" && d.component === "fixture") steps.push("restore");
    if (d.status !== "failed") steps.push("failure");
    steps.push("remove");
    const choices = (e.id ? [e.action] : steps).map((key) => [key, labels[key]]);
    dialog(
      e.id ? "Correct device event" : "Record implant event",
      note(
        `${current().name} · Tooth ${d.tooth} · ${d.system} #${d.id}. This entry records clinical observations only.`,
      ) +
        select("action", "Event type", choices, e.action) +
        basics(e, { provider: d.placed_by }),
      (input) => api("implants/record", body(d, e, input, request)),
      e.id ? "Sign correction" : "Sign event",
      true,
    );
    const selectEvent = $("#fields [name=action]"),
      next = $("#fields [name=next_date]");
    function changed() {
      next.disabled = selectEvent.value === "remove";
    }
    selectEvent.addEventListener("change", changed);
    changed();
  }
  action("imp-add", (parent, prior) =>
    registration(
      {},
      {},
      device(parent) || {},
      related("specialty_records").find((r) => r.id === Number(prior)) || {},
    ),
  );
  action("imp-event", (id) => {
    const d = device(id);
    if (d && live(d)) follow(d);
  });
  action("imp-correct", (id, entry) => {
    const d = device(id),
      e = d && records(d).find((x) => x.id === Number(entry));
    if (!e) throw Error("Select a current signed entry.");
    if (e.action === "register") registration(d, e);
    else follow(d, e);
  });
  action("imp-void", (id, entry) => {
    const d = device(id),
      e = d && records(d).find((x) => x.id === Number(entry));
    if (!e || !writable()) throw Error("Select a current signed entry.");
    const request_id = requestId();
    dialog(
      "Void implant entry",
      note(
        `${current().name} · ${labels[e.action]} #${e.id} · Tooth ${e.tooth}. The original stays in history. This cannot return stock, reverse a charge or remove a chart finding.`,
      ) +
        field("reason", "Reason for voiding", "textarea", "", "required") +
        confirm("This entry was recorded in error."),
      (input) =>
        api("implants/record", {
          ...input,
          patient_id: patientId,
          device_id: d.id,
          revision: d.revision,
          action: e.action,
          void: true,
          supersedes_id: e.id,
          confirm: Boolean(input.confirm),
          request_id,
        }),
      "Void entry",
    );
  });
})();

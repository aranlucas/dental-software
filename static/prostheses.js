"use strict";
(() => {
  const {
    role,
    section,
    go,
    button: b,
    action,
    dialog,
    select,
    note,
    notice,
    check,
    confirm,
    requestId,
    facts,
    actions,
    summary,
    paper,
    download,
    byId: get,
    records: rows,
  } = workspace;
  const write = () => role("admin", "clinician"),
    read = () => write() || role("read_only");
  const kinds = {
    crown: "Crown",
    bridge: "Fixed bridge",
    complete: "Complete denture",
    partial: "Partial denture",
    overdenture: "Overdenture",
    guard: "Guard",
    retainer: "Retainer",
    other: "Other appliance",
  };
  const verbs = {
    register: "Registration",
    adjust: "Adjustment",
    review: "Review",
    repair: "Repair",
    reline: "Reline",
    rebase: "Rebase",
    send: "Sent for repair",
    return: "Returned to use",
    remove: "Retired",
    lost: "Lost",
  };
  const labels = {
    in_use: "In use",
    at_lab: "At lab",
    removed: "Retired",
    lost: "Lost",
    replaced: "Replaced",
    void: "Voided",
  };
  const arches = { upper: "Upper", lower: "Lower", both: "Both arches" };
  const placements = { initial: "Initial", replacement: "Replacement", unknown: "Unknown" };
  const device = (id) => get("prostheses", id),
    event = (id) => get("prosthetic_events", id);
  const active = (d) => d.status !== "void";
  const successor = (d) => rows("prostheses").find((x) => active(x) && x.previous_id === d.id);
  const status = (d) => (successor(d) ? "replaced" : d.status);
  const currentDevice = (d) => ["in_use", "at_lab"].includes(status(d));
  const due = (d) => currentDevice(d) && d.review_date && d.review_date <= localDate();
  const warranty = (d) => d.warranty_end && d.warranty_end >= localDate();
  const description = (d) => `${kinds[d.kind]} · ${arches[d.arch]} · #${d.id}`;
  const chart = () => related("prostheses").filter(currentDevice);
  const sites = (d) => [...(d.sites || []), ...(d.supports || [])];
  const allTooth = (t) => chart().filter((d) => sites(d).includes(t));
  const actionFor = (d, name) => b(name, "prost-view:" + d.id);
  const history = (d) =>
    rows("prosthetic_events")
      .filter((e) => e.prosthesis_id === d.id)
      .reverse();
  const compact = (a, z) =>
    `<b class="lw-key">${esc(a)}</b><small class="lw-sub">${esc(z)}</small>`;
  const legacy = () => {
    const list = related("specialty_records").filter((s) => s.record_type === "Prosthesis");
    return list.filter(
      (s) =>
        !list.some((r) => r.supersedes_id === s.id) &&
        !related("prostheses").some((d) => active(d) && d.legacy_id === s.id),
    );
  };
  let focus = 0,
    practice = false,
    filter = "active",
    search = "",
    kind = "";
  function reset() {
    focus = 0;
    practice = false;
    search = "";
    kind = "";
    filter = "active";
  }
  window.addEventListener("enamel-logout", reset);
  const numbers = (s = "") =>
    s
      .toUpperCase()
      .split(/[\s,]+/)
      .filter(Boolean);
  function coverage(d, editing = false, primary = false, mode = "sites") {
    const extra = sites(d).filter((t) => supernumeraryTeeth.includes(t));
    const arch = (name) => {
      const ids = archSequence(primary, name === "upper");
      const cells = ids
        .map((t) => {
          const value = d.sites?.includes(t) ? "sites" : d.supports?.includes(t) ? "supports" : "";
          const css = `prost-tooth ${value ? "prost-" + value : !editing && !sites(d).length ? "prost-full" : ""}`;
          return editing
            ? b(
                t,
                "prost-site:" + t,
                css,
                `aria-label="Tooth ${esc(t)}" aria-pressed="${mode === value}"`,
              )
            : `<span class="${css}">${esc(t)}</span>`;
        })
        .join("");
      return `<div class="prost-arch ${primary ? "prost-primary" : ""}">${cells}</div>`;
    };
    return (
      `<div class="prost-range">${["upper", "lower"]
        .filter((a) => d.arch === "both" || a === d.arch)
        .map(arch)
        .join("")}</div>` +
      (extra.length ? `<small>Additional sites · ${esc(extra.join(", "))}</small>` : "")
    );
  }
  function map(d) {
    if (d.status === "void")
      return notice("This registration was voided. Earlier versions appear below.");
    const primary = sites(d).some((t) => /^[A-T]$/.test(t)),
      permanent = sites(d).some((t) => /^\d+$/.test(t));
    return `<div class="prost-chart">${!primary || permanent ? coverage(d) : ""}${primary ? coverage(d, false, true) : ""}
     <div class="prost-key"><span>${esc(d.coverage)}</span>${sites(d).length ? '<span class="prost-swatch">Site</span><span class="prost-swatch prost-support">Support</span>' : ""}</div></div>`;
  }
  function list() {
    const q = search.trim().toLowerCase();
    return (practice ? rows("prostheses") : related("prostheses"))
      .filter(
        (d) =>
          (!kind || kind === d.kind) &&
          (!q ||
            [
              d.id,
              d.label,
              d.serial,
              d.provider,
              d.laboratory,
              d.maker,
              d.reference,
              d.coverage,
              patient(d.patient_id)?.name,
            ].some((s) =>
              String(s || "")
                .toLowerCase()
                .includes(q),
            )) &&
          (filter === "all" ||
            (filter === "active" && currentDevice(d)) ||
            (filter === "due" && due(d)) ||
            (filter === "warranty" && currentDevice(d) && warranty(d)) ||
            filter === status(d)),
      )
      .sort(
        (a, z) =>
          Number(!!due(z)) - Number(!!due(a)) ||
          String(a.review_date || "z").localeCompare(z.review_date || "z") ||
          z.id - a.id,
      );
  }
  function results() {
    const matches = list();
    return matches.length
      ? table(
          [
            practice ? "Patient" : "Device",
            practice ? "Device" : "Placement",
            "Extent",
            "Status",
            "Next review",
            "",
          ],
          matches.map((d) =>
            row([
              practice ? esc(patient(d.patient_id)?.name) : compact(d.label, description(d)),
              practice
                ? compact(d.label, description(d))
                : compact(d.placed_on || "Unknown", placements[d.placement]),
              esc(d.coverage),
              badge(labels[status(d)]),
              currentDevice(d) ? esc(d.review_date || "—") + (due(d) ? badge("Due") : "") : "—",
              actionFor(d, "Open device"),
            ]),
          ),
        )
      : notice("No devices match. Register a device or change the filters.");
  }
  function draw() {
    if (!current() && !practice) return notice("Select a patient to review prostheses.");
    const d = device(focus);
    if (d && d.patient_id === patientId) return detail(d);
    focus = 0;
    const items = practice ? rows("prostheses") : related("prostheses"),
      live = items.filter(currentDevice),
      old = practice ? [] : legacy();
    return (
      toolbar(
        practice ? "Prosthesis register" : "Prostheses",
        practice
          ? "Search devices, warranty dates and reviews across the practice."
          : `${esc(current()?.name)} · Fixed, removable and other appliances`,
        actions(
          b(practice ? "Patient record" : "Practice register", "prost-toggle"),
          b("Export CSV", "prost-export"),
          !practice && write() ? b("Register device", "prost-register", "") : "",
        ),
      ) +
      summary([
        ["Active", live.length, "Includes devices at lab"],
        ["Reviews due", live.filter(due).length, "Today and overdue"],
        ["At lab", live.filter((d) => d.status === "at_lab").length, "Awaiting return"],
        ["In warranty", live.filter(warranty).length, "Recorded end dates"],
      ]) +
      panel(
        "Device records",
        `<div id="prost-filters" class="rcm-filters">${field("search", "Find a record", "search", search)}${select("kind", "Device type", [["", "All types"], ...Object.entries(kinds)], kind)}${select("show", "Show", [["active", "Active devices"], ["due", "Reviews due"], ["warranty", "In warranty"], ...Object.entries(labels), ["all", "All records"]], filter)}</div><div id="prost-results">${results()}</div>`,
      ) +
      (old.length
        ? panel(
            "Earlier specialty records",
            table(
              ["Date", "Description", "Reference", ""],
              old.map((e) =>
                row([
                  esc(e.service_date),
                  esc(e.description),
                  esc(e.reference),
                  write() ? b("Link registration", "prost-legacy:" + e.id) : "",
                ]),
              ),
            ),
          )
        : "")
    );
  }
  section("Chart", "Chart & history", "Prostheses", draw, read);
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#prost-filters")) return;
    const { value, name } = e.target;
    if (name === "search") search = value;
    if (name === "kind") kind = value;
    if (name === "show") filter = value;
    $("#prost-results").innerHTML = results();
  });
  action("prost-toggle", () => {
    const before = practice;
    reset();
    practice = !before;
    render();
  });
  action("prost-open", () => {
    reset();
    go("Chart", "Prostheses");
  });
  action("prost-back", () => {
    focus = 0;
    go("Chart", "Prostheses");
  });
  action("prost-view", (id) => {
    const d = device(id);
    focus = d.id;
    go("Chart", "Prostheses", d.patient_id);
  });
  action("prost-export", () =>
    download(
      "prostheses-" + localDate(),
      [
        [
          "Patient",
          "Device",
          "Type",
          "Arch",
          "Area",
          "Placement",
          "Date",
          "Manufacturer",
          "Serial",
          "Warranty end",
          "State",
          "Last service",
          "Next review",
          "Lab",
          "Order",
        ],
        ...list().map((d) => [
          patient(d.patient_id)?.name,
          d.label,
          kinds[d.kind],
          arches[d.arch],
          d.coverage,
          placements[d.placement],
          d.placed_on,
          d.maker,
          d.serial,
          d.warranty_end,
          labels[status(d)],
          d.last_date,
          currentDevice(d) ? d.review_date : "",
          d.laboratory,
          d.lab_case_id,
        ]),
      ],
      "csv",
    ),
  );
  function registrationFacts(r) {
    return facts({
      Device: r.label,
      Type: kinds[r.kind],
      Arch: arches[r.arch],
      Extent: r.coverage,
      Source: r.source === "office" ? "Practice" : r.source === "outside" ? "Outside record" : "",
      Placement: placements[r.placement],
      Placed: r.placed_on || "Date unknown",
      "Original placement": r.placement === "replacement" ? r.prior_date || "Unknown" : "",
      "Earlier device": r.previous_id && "#" + r.previous_id,
      "Reason for replacement": r.replacement_reason,
      Manufacturer: r.maker,
      Reference: r.reference,
      Material: r.material,
      Shade: r.shade,
      Serial: r.serial,
      "Warranty ends": r.warranty_end,
      "Specialty record": r.legacy_id && "#" + r.legacy_id,
      "Linked fixtures": r.fixture_details
        ?.map((f) => `#${f.id} at ${f.tooth} · ${f.manufacturer} · ${f.serial || f.reference}`)
        .join(" / "),
    });
  }
  function eventFacts(e) {
    return facts({
      Provider: e.provider,
      Notes: e.notes,
      "Next review": e.review_date,
      Visit: e.visit_start?.replace("T", " "),
      Treatment: e.code,
      Document: e.document_name,
      Laboratory: e.laboratory,
      "Lab case": e.lab_case_id && "#" + e.lab_case_id,
      Order: e.order_id && "#" + e.order_id,
      "Signed by": e.recorded_by?.name,
      Recorded: date(e.created_at),
      "Corrects entry": e.supersedes_id && "#" + e.supersedes_id,
      Reason: e.reason,
    });
  }
  function events(d, print = false) {
    const all = history(d),
      superseded = new Set(all.map((e) => e.supersedes_id));
    return all
      .map((e) => {
        const previous = superseded.has(e.id),
          edit = write() && !previous && !e.void && active(d);
        const heading = `${esc(e.service_date)} · ${esc(verbs[e.action])} · #${e.id} ${previous ? badge("Superseded") : e.void ? badge("Voided") : e.supersedes_id ? badge("Correction") : ""}`;
        const details =
          (e.action === "register" && !e.void && previous ? registrationFacts(e) : "") +
          eventFacts(e);
        if (print) return `<section class="prost-event"><h4>${heading}</h4>${details}</section>`;
        return `<details class="prost-event" ${d.last_event_id === e.id ? "open" : ""}><summary>${heading}</summary>${details}${actions(
          e.lab_case_id ? b("Open lab case", `stock-lab-open:${e.lab_case_id}`) : "",
          e.document_id ? b("Documents", `jump:Imaging:${patientId}`) : "",
          edit
            ? b("Correct entry", `prost-edit:${e.id}`) + b("Void entry", `prost-void:${e.id}`)
            : "",
        )}</details>`;
      })
      .join("");
  }
  function detail(d) {
    const later = successor(d),
      prev = device(d.previous_id),
      first = event(d.registration_id);
    const alerts =
      d.fixture_details?.filter((f) => {
        const fixture = get("implant_devices", f.id);
        return (
          fixture?.registered_id !== f.registration_id ||
          !["placed", "restored"].includes(fixture?.status)
        );
      }) || [];
    return (
      toolbar(
        esc(d.label),
        `${esc(current().name)} · ${esc(description(d))}`,
        actions(
          b("Back to register", "prost-back"),
          b("Print record", `prost-print:${d.id}`),
          write() && active(d) && !later && d.status !== "at_lab"
            ? b("Register replacement", `prost-replace:${d.id}`)
            : "",
          write() && currentDevice(d) ? b("Record service", `prost-add:${d.id}`, "") : "",
        ),
      ) +
      panel(
        "Device details",
        `<div class="prost-body">${map(d)}
       ${alerts.length ? notice("A linked fixture has changed since registration. Compare its current chart with the saved details.") : ""}
       ${registrationFacts(d)}${facts({ "Registered by": d.provider, "Last service": d.last_date, "Next review": currentDevice(d) ? d.review_date : "" })}
       ${actions(
         prev ? actionFor(prev, "Earlier device") : "",
         later ? actionFor(later, "Open replacement") : "",
         first.lab_case_id ? b("Linked lab case", `stock-lab-open:${first.lab_case_id}`) : "",
         d.implant_ids?.length ? b("Implant register", "imp-back") : "",
       )}</div>`,
        badge(labels[status(d)]),
      ) +
      panel("Signed history", events(d))
    );
  }
  action("prost-print", (id) => {
    const d = device(id);
    paper(
      "Prosthesis record",
      `<article><small>Fictional record · Patient #${d.patient_id} · Device #${d.id}</small><h2>${esc(current().name)} · ${esc(d.label)}</h2><p>${esc(labels[status(d)])}</p>${map(d)}${registrationFacts(d)}<h3>Signed history</h3>${events(d, true)}</article>`,
    );
  });
  function links(e) {
    const visits = related("appointments").filter(
      (a) => !["cancelled", "broken"].includes(a.status),
    );
    const procedures = related("procedures").filter((p) =>
      ["planned", "accepted", "completed"].includes(p.status),
    );
    const labs = related("lab_cases").filter((c) => c.status === "delivered");
    const choices = (list) => [["", "None"], ...list];
    return (
      select(
        "appointment_id",
        "Linked visit",
        choices(visits.map((a) => [a.id, a.start.replace("T", " ") + " · " + a.reason])),
        e.appointment_id,
      ) +
      select(
        "document_id",
        "Linked document",
        choices(related("documents").map((d) => [d.id, d.name])),
        e.document_id,
      ) +
      select(
        "lab_case_id",
        "Delivered lab case",
        choices(labs.map((c) => [c.id, `#${c.id} · ${c.description}`])),
        e.lab_case_id,
      ) +
      `<details class="wide prost-links" ${e.procedure_ids?.length ? "open" : ""}><summary>Treatment links</summary>${procedures.map((p) => check("pd_procedure", `#${p.id} · ${p.code} · ${p.tooth ? "Tooth " + p.tooth + " · " : ""}${p.description} · ${p.status}`, `value="${p.id}" ${e.procedure_ids?.includes(p.id) ? "checked" : ""}`)).join("") || notice("No current treatment for this patient.")}</details>`
    );
  }
  const readId = (d) => Number(d) || null;
  const input = (name, title, value = "", req = false) =>
    field(name, title, "text", value, `maxlength=200 ${req ? "required" : ""}`);
  function detailsForm(e, d) {
    const earlier = related("prostheses").filter(
      (x) =>
        active(x) &&
        x.status !== "at_lab" &&
        (!d.id || x.id < d.id) &&
        (!successor(x) || x.id === e.previous_id),
    );
    const fixtures = related("implant_devices").filter(
      (x) =>
        x.component === "fixture" &&
        (["placed", "restored"].includes(x.status) || e.implant_ids?.includes(x.id)),
    );
    return (
      input("label", "Device label", e.label, true) +
      select("kind", "Appliance", Object.entries(kinds), e.kind || "crown") +
      select("arch", "Arch", Object.entries(arches), e.arch || "upper") +
      `<div class="prost-editor wide"><div class="prost-buttons">${select("target", "Mark as", [
        ["sites", "Site"],
        ["supports", "Support"],
      ])}${select(
        "dentition",
        "Show teeth",
        [
          ["permanent", "Permanent"],
          ["primary", "Primary"],
        ],
        sites(e).some((t) => /^[A-T]$/.test(t)) ? "primary" : "permanent",
      )}
       ${b("Clear sites", "prost-clear")}</div><div id="prost-map"></div>
       <div class="prost-fields">${input("sites", "Sites", e.sites?.join(", "))}${input("supports", "Supports", e.supports?.join(", "))}</div><p class="lw-guide" id="prost-hint"></p></div>` +
      select(
        "source",
        "Placement source",
        [
          ["office", "Placed in practice"],
          ["outside", "Outside history"],
        ],
        e.source || "office",
      ) +
      field(
        "placed_on",
        "Placement date",
        "date",
        e.placed_on ?? localDate(),
        `max="${localDate()}"`,
      ) +
      select("placement", "Placement type", Object.entries(placements), e.placement || "initial") +
      `<div class="prost-fields wide" id="prost-replaces">${select("previous_id", "Earlier device", [["", "No linked record"], ...earlier.map((x) => [x.id, `#${x.id} · ${x.label} · ${x.placed_on || "date unknown"}`])], e.previous_id)}
      ${field("prior_date", "Prior placement date", "date", e.prior_date || "", `max="${localDate()}"`)}
      ${field("replacement_reason", "Reason for replacement", "textarea", e.replacement_reason || "")}</div>` +
      input("maker", "Manufacturer", e.maker) +
      input("reference", "Model or reference", e.reference) +
      input("material", "Material", e.material) +
      input("shade", "Shade", e.shade) +
      input("serial", "Serial or lot", e.serial) +
      field("warranty_end", "Warranty ends", "date", e.warranty_end || "") +
      (fixtures.length
        ? `<details class="wide prost-links" ${e.implant_ids?.length ? "open" : ""}><summary>Implant supports</summary>${fixtures.map((f) => check("pd_implant", `#${f.id} · Tooth ${f.tooth} · ${f.manufacturer} · ${f.reference}`, `value="${f.id}" ${e.implant_ids?.includes(f.id) ? "checked" : ""}`)).join("")}</details>`
        : "")
    );
  }
  function collect(d, legacy_id) {
    const replacement = d.placement === "replacement",
      previous = replacement ? device(d.previous_id) : null;
    return {
      label: d.label,
      kind: d.kind,
      arch: d.arch,
      sites: numbers(d.sites),
      supports: numbers(d.supports),
      source: d.source,
      placed_on: d.placed_on || "",
      placement: d.placement,
      previous_id: previous?.id || null,
      previous_revision: previous?.revision || null,
      prior_date: replacement ? d.prior_date || "" : "",
      replacement_reason: replacement ? d.replacement_reason : "",
      material: d.material,
      maker: d.maker,
      shade: d.shade,
      reference: d.reference,
      serial: d.serial,
      warranty_end: d.warranty_end,
      implant_ids: checkedIds("pd_implant"),
      legacy_id: legacy_id || null,
    };
  }
  const control = (n) => $("#fields").querySelector(`[name="${n}"]`);
  const hints = {
    crown: "Select one crown site.",
    bridge: "Select pontic sites, then choose Support to mark the abutments.",
    partial: "Select replaced sites. Record support teeth separately when known.",
    complete: "Choose one arch. Leave the site and support fields blank.",
    overdenture: "Choose the arch and any support sites. Link fixtures below when applicable.",
  };
  function sketch() {
    const d = {
      sites: numbers(control("sites").value),
      supports: numbers(control("supports").value),
      arch: control("arch").value,
    };
    const show = control("kind").value !== "complete";
    $("#prost-map").innerHTML = show
      ? coverage(d, true, control("dentition").value === "primary", control("target").value)
      : "";
    $("#prost-hint").textContent =
      (hints[control("kind").value] || "Use an arch or mark individual sites.") +
      (show ? " Type additional Universal identifiers in the fields." : "");
  }
  function sync(name = "") {
    const office = control("source").value === "office";
    if (office) control("placed_on").value = control("service_date").value;
    else if (name === "source") control("placed_on").value = "";
    control("placed_on").readOnly = office;
    const prev = device(control("previous_id").value);
    const replace = control("placement").value === "replacement";
    $("#prost-replaces").hidden = !replace;
    if (prev && replace) control("prior_date").value = prev.placed_on;
    control("prior_date").readOnly = !!prev;
    control("replacement_reason").required = replace;
    sketch();
  }
  action("prost-site", (tooth) => {
    const target = control("target").value;
    for (const k of ["sites", "supports"]) {
      const values = new Set(numbers(control(k).value));
      if (target === k && !values.has(tooth)) values.add(tooth);
      else values.delete(tooth);
      control(k).value = [...values].join(", ");
    }
    sketch();
    $(`#prost-map [data-work="prost-site:${tooth}"]`)?.focus({ preventScroll: true });
  });
  action("prost-clear", () => {
    control("sites").value = "";
    control("supports").value = "";
    sketch();
  });
  function editor(d = {}, e = {}, registration = true) {
    const correction = !!e.id,
      epoch = window.enamelSessionEpoch,
      pid = patientId,
      key = requestId();
    const options = correction
      ? [e.action]
      : d.status === "at_lab"
        ? ["return", "review", "remove", "lost"]
        : ["review", "adjust", "repair", "reline", "rebase", "send", "remove", "lost"];
    const title = correction
      ? "Correct prosthesis entry"
      : registration
        ? "Register prosthesis"
        : "Record prosthesis service";
    dialog(
      title,
      note(
        `${current().name} · ${registration ? "Record an appliance or restoration and its placement history." : d.label} This entry does not change the patient account.`,
      ) +
        (registration
          ? ""
          : select(
              "action",
              "Service",
              options.map((k) => [k, verbs[k]]),
              e.action,
            )) +
        field(
          "service_date",
          "Service date",
          "date",
          e.service_date || localDate(),
          `max="${localDate()}" required`,
        ) +
        input("provider", "Provider", e.provider || d.last_provider, true) +
        (registration ? detailsForm(e, d) : "") +
        links(e) +
        field("review_date", "Next review", "date", e.review_date || "") +
        field("notes", "Service notes", "textarea", e.notes || "", "required") +
        (correction ? field("reason", "Correction reason", "textarea", "", "required") : "") +
        confirm("I verified the device, service, dates and chart links."),
      async (data) => {
        const saved = await api("prostheses/record", {
          patient_id: pid,
          prosthesis_id: d.id || null,
          revision: d.revision || 0,
          action: registration ? "register" : data.action,
          service_date: data.service_date,
          provider: data.provider,
          notes: data.notes,
          review_date: data.review_date,
          details: registration ? collect(data, e.legacy_id) : null,
          lab_case_id: readId(data.lab_case_id),
          procedure_ids: checkedIds("pd_procedure"),
          appointment_id: readId(data.appointment_id),
          document_id: readId(data.document_id),
          supersedes_id: e.id || null,
          reason: data.reason || "",
          request_id: key,
          confirm: !!data.confirm,
        });
        if (epoch === window.enamelSessionEpoch && pid === patientId) focus = saved.prosthesis_id;
      },
      correction ? "Sign correction" : registration ? "Sign registration" : "Sign service",
      true,
    );
    if (registration) {
      for (const name of [
        "kind",
        "arch",
        "sites",
        "supports",
        "target",
        "dentition",
        "source",
        "placement",
        "previous_id",
        "service_date",
      ]) {
        control(name).addEventListener("input", () => sync(name));
      }
      sync();
    }
  }
  action("prost-register", () => editor());
  action("prost-legacy", (id) => {
    const old = legacy().find((e) => e.id === Number(id));
    if (!old) throw Error("Review current specialty records.");
    const tooth = old.tooth || "";
    editor(
      {},
      {
        legacy_id: old.id,
        label: old.description,
        reference: old.reference,
        notes: old.notes,
        service_date: old.service_date,
        source: "outside",
        placement: "unknown",
        placed_on: "",
        kind: "other",
        arch: tooth && !toothInfo(tooth).upper ? "lower" : "upper",
        sites: tooth ? [tooth] : [],
      },
    );
  });
  action("prost-replace", (id) => {
    const prev = device(id);
    editor(
      {},
      {
        placement: "replacement",
        label: prev.label,
        kind: prev.kind,
        arch: prev.arch,
        sites: prev.sites,
        supports: prev.supports,
        previous_id: prev.id,
        prior_date: prev.placed_on,
      },
    );
  });
  action("prost-add", (id) => editor(device(id), {}, false));
  action("prost-edit", (id) => {
    const old = event(id);
    editor(device(old.prosthesis_id), old, old.action === "register");
  });
  action("prost-void", (id) => {
    const old = event(id),
      d = device(old.prosthesis_id),
      key = requestId();
    dialog(
      "Void prosthesis entry",
      note(
        `${old.service_date} · ${d.label} · ${verbs[old.action]}. The original record is retained.`,
      ) +
        field("reason", "Reason for void", "textarea", "", "required") +
        confirm("I verified the entry and reviewed later service records."),
      (data) =>
        api("prostheses/record", {
          patient_id: patientId,
          prosthesis_id: d.id,
          revision: d.revision,
          supersedes_id: old.id,
          action: old.action,
          void: true,
          reason: data.reason,
          confirm: !!data.confirm,
          request_id: key,
        }),
      "Sign void",
    );
  });
  function inspector(t) {
    const items = allTooth(t);
    if (!items.length) return "";
    return (
      "<h4>Prostheses</h4>" +
      items
        .map(
          (d) =>
            `<p>${esc(d.label)} · ${d.supports.includes(t) ? "Support" : d.kind === "bridge" ? "Pontic" : "Site"} ${actionFor(d, "Details")}</p>`,
        )
        .join("")
    );
  }
  window.enamelProstheses = {
    chart,
    inspector,
    teeth: () => chart().flatMap((d) => sites(d).map((tooth) => ({ tooth }))),
  };
})();

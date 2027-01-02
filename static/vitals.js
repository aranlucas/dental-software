"use strict";
(() => {
  const {
    section,
    role,
    button: b,
    action,
    dialog,
    select,
    notice,
    facts,
    requestId,
    paper,
    summary,
    note,
    confirm,
    download,
    actions,
  } = workspace;
  const access = () => role("admin", "clinician", "read_only"),
    write = () => role("admin", "clinician");
  const contexts = [
    "Before visit",
    "During visit",
    "After visit",
    "Office reading",
    "Outside record",
    "Patient reported",
  ];
  const catalog = () => state.vital_measures || [];
  const metrics = () => [
    { key: "pressure", title: "Blood pressure", units: ["mmHg"] },
    ...catalog().filter((m) => !["systolic", "diastolic"].includes(m.key)),
    { key: "bmi", title: "BMI (calculated)", units: ["kg/m²"] },
  ];
  const title = (k) => metrics().find((m) => m.key === k)?.title || k;
  const rows = () => related("vital_signs");
  const currentSets = () => vitalModel.effective(rows());
  const timeOf = (r) => `${r.service_date} · ${r.time || "time unknown"}`;
  let selection = 0,
    from = "",
    to = "",
    measure = "",
    focus = 0,
    showHistory = false,
    visit = "",
    query = "";
  function reset() {
    selection = patientId;
    from = "";
    to = "";
    measure = "";
    focus = 0;
    showHistory = false;
    visit = "";
    query = "";
  }
  window.addEventListener("enamel-logout", reset);
  function interval(list) {
    return list.filter(
      (r) =>
        (!from || r.service_date >= from) &&
        (!to || r.service_date <= to) &&
        (!visit || r.appointment_id === Number(visit)) &&
        [r.provider, r.notes, r.measurements, r.context, r.follow_up, r.reason]
          .join(" ")
          .toLowerCase()
          .includes(query.toLowerCase().trim()),
    );
  }
  const has = (r, key) => (key === "pressure" ? r.readings?.systolic : r.readings?.[key]);
  function value(r, key) {
    const v = has(r, key);
    if (!v) return "—";
    return `${v.value}${key === "pressure" ? "/" + r.readings.diastolic.value : ""} ${v.unit}`;
  }
  const compact = (v) => Number(v.toFixed(3)).toLocaleString("en-US", { maximumFractionDigits: 3 });
  const chartInfo = (g, i) => {
    const p = g.points[i];
    const amount = p.values.map(compact).join("/") + " " + g.unit;
    return `<div class="vs-readout" aria-live="polite"><div><small>${esc(p.stamp)} · #${p.id}</small><b>${esc(amount)}</b></div>${amount !== p.original ? `<div><small>As entered</small><b>${esc(p.original)}</b></div>` : ""}<div class="actions">${b("Previous reading", `vs-point:${i - 1}`, "secondary", i === 0 ? "disabled" : "")}${b("Next reading", `vs-point:${i + 1}`, "secondary", i === g.points.length - 1 ? "disabled" : "")}</div></div>`;
  };
  function graph(g, printing = false, caption = title(measure), width = 720) {
    const idx = g.points.findIndex((p) => p.id === focus),
      selected = idx === -1 ? g.points.length - 1 : idx;
    const colors = ["#09685d", "#995025"];
    const start = 56,
      end = width - 30,
      top = 22,
      bottom = 176;
    const x = (p) => start + (end - start) * p.x;
    const y = (p, col) => top + (bottom - top) * p.y[col];
    const grid = Array.from({ length: g.ticks + 1 }, (_, i) => i / g.ticks)
      .map(
        (a) =>
          `<g transform="translate(0 ${top + a * (bottom - top)})"><line x1="${start}" x2="${end}" y1="0" y2="0" stroke="#dde8e4"/><text x="${start - 7}" y="4" text-anchor="end">${esc(compact(g.top - (g.top - g.bottom) * a))}</text></g>`,
      )
      .join("");
    const lines = g.keys
      .map(
        (_, i) =>
          `<polyline fill="none" stroke="${colors[i]}" stroke-width="2.5" stroke-linejoin="round" points="${g.points.map((p) => `${x(p)},${y(p, i)}`).join(" ")}" />`,
      )
      .join("");
    const markers = g.points
      .map(
        (p, i) =>
          `<g ${printing ? "" : `data-index="${i}" class="vs-point"`}><title>${esc(p.stamp)} · ${esc(p.original)}</title>${g.keys.map((_, k) => `<circle cx="${x(p)}" cy="${y(p, k)}" r="5" fill="${colors[k]}" stroke="#fff" stroke-width="1.5"/>`).join("")}</g>`,
      )
      .join("");
    const label = (p, pos, anchor) =>
      `<text x="${pos}" y="206" text-anchor="${anchor}">${esc(g.points[0].stamp.slice(0, 10) === g.points.at(-1).stamp.slice(0, 10) ? p.stamp : p.stamp.slice(0, 10))}</text>`;
    const axis =
      g.points.length === 1
        ? label(g.points[0], x(g.points[0]), "middle")
        : label(g.points[0], start, "start") + label(g.points.at(-1), end, "end");
    return `<div class="vs-chart"><div class="vs-legend"><b>${esc(caption)} · ${esc(g.unit)}</b><span>${g.points.length} ${g.points.length === 1 ? "reading" : "readings"}</span>${g.keys.length === 2 ? "<strong>Systolic</strong><strong>Diastolic</strong>" : ""}</div>
      ${g.points.some((p) => p.stamp.includes("unknown")) ? "<p class=muted>Readings with unknown times appear at the start of their date.</p>" : ""}<div class="vs-canvas"><svg viewBox="0 0 ${width} 216" role="img" aria-label="${esc(caption)} over time in ${esc(g.unit)}">${grid}${printing ? "" : `<line id="vs-guide" stroke="#667c75" stroke-dasharray="4 4" x1="${x(g.points[selected])}" x2="${x(g.points[selected])}" y1="10" y2="187"/>`}${lines}${markers}${axis}</svg></div>
    ${printing ? "" : chartInfo(g, selected)}</div>`;
  }
  function display(r) {
    const keyList = metrics().filter((m) => has(r, m.key));
    return (
      `<div class="vs-values">${keyList.map((m) => `<div><small>${esc(m.title)}</small><b>${esc(value(r, m.key))}</b></div>`).join("")}</div>` +
      facts({
        Visit: r.appointment_start?.replace("T", " "),
        "Source document": r.document_name,
        "Specialty record": r.legacy_id,
        Position: r.position,
        Arm: r.arm,
        "Temperature site": r.route,
        Notes: r.notes,
        "Follow-up": r.follow_up,
        "Replaces entry": r.supersedes_id,
        Reason: r.reason,
      })
    );
  }
  function history(list, printing = false) {
    const replaced = new Map(rows().map((r) => [r.supersedes_id, r.id]));
    return (
      list
        .map((r) => {
          const active = !replaced.has(r.id) && r.status === "signed";
          const status = active
            ? "Signed"
            : r.status === "void"
              ? "Voided"
              : `Replaced by #${replaced.get(r.id)}`;
          return `<article class="vs-entry"><header><div><h3>${esc(timeOf(r))} · ${esc(r.context || "Void entry")}</h3><small>#${r.id} · ${esc(r.provider || r.recorded_by.name)} · ${esc(status)}${active && r.supersedes_id ? " correction" : ""}</small></div>${write() && active && !printing ? actions(b("Repeat", `vs-repeat:${r.id}`), b("Correct", `vs-correct:${r.id}`), b("Void", `vs-void:${r.id}`)) : ""}</header>${display(r)}<small>Recorded by ${esc(r.recorded_by.name)} · ${esc(date(r.created_at))}</small></article>`;
        })
        .join("") || notice("No reading sets match the current filters.")
    );
  }
  const options = (list) => list.map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.provider}`]);
  const readingList = () =>
    interval(showHistory ? rows().slice().sort(vitalModel.byTime) : currentSets());
  function body() {
    if (from && to && to < from) return notice("Choose an end date on or after the start date.");
    const list = interval(currentSets()),
      all = readingList(),
      available = metrics().filter((m) => list.some((r) => has(r, m.key)));
    if (!available.some((m) => m.key === measure)) {
      measure = available[0]?.key || "";
      focus = 0;
    }
    const keyStats = available.slice(0, 4).map(({ key: k }) => {
      const r = list.find((v) => has(v, k));
      return [title(k), value(r, k), timeOf(r)];
    });
    return (
      (list.length
        ? summary(keyStats) +
          panel(
            "Trends",
            `<div id="vs-graph">${graph(vitalModel.trends(list, measure))}</div>`,
            select(
              "measure",
              "Measurement",
              available.map((m) => [m.key, m.title]),
              measure,
              'id="vs-metric"',
            ),
          )
        : "") +
      panel(
        `Recorded sets · ${all.length}`,
        history(all),
        b(showHistory ? "Current sets only" : "Include corrections", "vs-history"),
      )
    );
  }
  function earlier() {
    const older = related("specialty_records").filter((r) => r.record_type === "Vital signs");
    const previous = new Set(older.map((r) => r.supersedes_id)),
      transcribed = new Set(currentSets().map((r) => r.legacy_id));
    const list = older.filter((r) => !previous.has(r.id) && !transcribed.has(r.id));
    return list.length
      ? panel(
          "Earlier vital sign notes",
          table(
            ["Date", "Description", "Reference", ""],
            list.map((r) =>
              row([
                esc(r.service_date),
                esc(r.description),
                esc(r.reference),
                write() ? b("Transcribe", `vs-legacy:${r.id}`) : "",
              ]),
            ),
          ),
        )
      : "";
  }
  function draw() {
    if (!current()) return notice("Select a patient to see vital signs.");
    if (selection !== patientId) reset();
    const hasData = rows().length > 0;
    return (
      toolbar(
        "Vital signs",
        `${esc(current().name)} · Previously recorded values, without clinical interpretation.`,
        (hasData ? b("Print readings", "vs-print") + b("Export CSV", "vs-export") : "") +
          (write() ? b("Record readings", "vs-new", "") : ""),
      ) +
      (hasData
        ? `<div id="vs-filters" class="rcm-filters">${field("from", "From", "date", from)}${field("to", "Through", "date", to)}${select("visit", "Linked visit", [["", "All readings"], ...options(related("appointments"))], visit)}${field("query", "Find readings", "search", query)}${b("Clear", "vs-clear")}</div><div id="vs-results">${body()}</div>`
        : panel(
            "Reading history",
            notice(
              "No structured readings recorded yet. Add a set of measurements or enter a dated reading from an earlier note.",
            ),
          )) +
      earlier()
    );
  }
  section("Chart", "Chart & history", "Vital signs", draw, access);
  function refresh() {
    const root = $("#vs-results");
    if (root) root.innerHTML = body();
  }
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#vs-filters")) return;
    if (e.target.name === "from") from = e.target.value;
    if (e.target.name === "to") to = e.target.value;
    if (e.target.name === "visit") visit = e.target.value;
    if (e.target.name === "query") query = e.target.value;
    focus = 0;
    refresh();
  });
  document.addEventListener("change", (e) => {
    if (e.target.id !== "vs-metric") return;
    measure = e.target.value;
    focus = 0;
    $("#vs-graph").innerHTML = graph(vitalModel.trends(interval(currentSets()), measure));
  });
  action("vs-clear", () => {
    reset();
    render();
  });
  action("vs-history", () => {
    showHistory = !showHistory;
    refresh();
  });
  function point(index) {
    const group = vitalModel.trends(interval(currentSets()), measure);
    if (!group?.points[index]) return;
    focus = group.points[index].id;
    $("#vs-graph").innerHTML = graph(group);
  }
  action("vs-point", (i) => point(Number(i)));
  document.addEventListener("click", (e) => {
    const p = e.target.closest("#vs-graph [data-index]");
    if (p) point(Number(p.dataset.index));
  });
  function input(m, record, units) {
    const u = units[m.key]?.unit || m.units[0];
    const selectUnit =
      m.units.length === 1
        ? `<span>${esc(u)}</span>`
        : `<select aria-label="${esc(m.title)} unit" name="unit_${m.key}">${m.units.map((v) => `<option ${v === u ? "selected" : ""}>${esc(v)}</option>`).join("")}</select>`;
    return `<div class="vs-metric"><label for="vs-input-${m.key}">${esc(m.title)}</label><div><input name="value_${m.key}" id="vs-input-${m.key}" type="text" inputmode="${m.precision ? "decimal" : "numeric"}" autocomplete="off" maxlength="9" value="${esc(record[m.key]?.value || "")}">${selectUnit}</div></div>`;
  }
  function edit({ original = {}, repeat = {}, legacy = {} } = {}) {
    const pid = patientId,
      epoch = window.enamelSessionEpoch,
      request_id = requestId();
    const previous = original.id ? original : repeat;
    const dt = original.service_date || legacy.service_date || localDate();
    const previousVisit =
      original.appointment_id || (repeat.service_date === dt ? repeat.appointment_id : null);
    const choices = (d) => [
      ["", "No appointment"],
      ...options(
        related("appointments").filter(
          (a) => !["cancelled", "broken"].includes(a.status) && a.start.startsWith(d + "T"),
        ),
      ),
    ];
    const now = new Date();
    const group = (key) =>
      catalog()
        .filter((m) => m.group === key)
        .map((m) => input(m, original.readings || {}, previous.readings || {}))
        .join("");
    const additional = catalog().some(
      (m) => m.group === "Additional readings" && original.readings?.[m.key],
    );
    const location = (name, label, choices) =>
      select(name, label, [["", "Unspecified"], ...choices], previous[name]);
    dialog(
      original.id ? "Correct vital signs" : repeat.id ? "Repeat readings" : "Record vital signs",
      note(
        `${current().name} · Leave unmeasured fields blank. Outside and patient-reported readings can omit an unknown time.`,
      ) +
        (legacy.id
          ? note(`Specialty note #${legacy.id} · ${legacy.description} · ${legacy.notes || ""}`)
          : "") +
        field(
          "service_date",
          "Reading date",
          "date",
          dt,
          `required max="${localDate()}" ${legacy.id ? "readonly" : ""}`,
        ) +
        field(
          "time",
          "Local time",
          "time",
          original.time ?? (legacy.id ? "" : now.toTimeString().slice(0, 5)),
          "",
        ) +
        select(
          "context",
          "Context",
          contexts,
          previous.context || (legacy.id ? "Outside record" : "Office reading"),
        ) +
        field(
          "provider",
          "Provider or source",
          "text",
          previous.provider || (legacy.id ? "" : window.enamelStaff.display_name),
          "required maxlength=200",
        ) +
        select("appointment_id", "Linked visit", choices(dt), previousVisit || "") +
        select(
          "document_id",
          "Source document",
          [["", "No document"], ...related("documents").map((d) => [d.id, d.name])],
          original.document_id || "",
        ) +
        `<div class="vs-inputs wide">${group("Chairside")}</div>` +
        `<div class="vs-inputs wide">${location("position", "Patient position", ["Seated", "Standing", "Reclined", "Supine", "Other"])}${location("arm", "Blood pressure arm", ["Left", "Right", "Other"])}${location("route", "Temperature site", ["Oral", "Ear", "Temporal", "Axillary", "Other"])}</div>` +
        `<div class="vs-inputs wide vs-size">${group("Height and weight")}<small>BMI is calculated only when height and weight are entered together.</small></div>` +
        `<details class="wide vs-extra" ${additional ? "open" : ""}><summary>Additional readings</summary><div class="vs-inputs">${group("Additional readings")}</div></details>` +
        field("notes", "Notes", "textarea", original.notes || "") +
        field("follow_up", "Follow-up", "textarea", original.follow_up || "") +
        (original.id ? field("reason", "Reason for correction", "textarea", "", "required") : "") +
        confirm("I reviewed the values, units and time for this patient."),
      async (d) => {
        const readings = {};
        for (const m of catalog()) {
          const value = d["value_" + m.key]?.trim();
          if (value) readings[m.key] = { value, unit: d["unit_" + m.key] || m.units[0] };
        }
        const body = {
          readings,
          patient_id: pid,
          legacy_id: original.legacy_id || legacy.id || null,
          document_id: Number(d.document_id) || null,
          appointment_id: Number(d.appointment_id) || null,
          confirm: !!d.confirm,
          request_id,
        };
        for (const key of [
          "service_date",
          "time",
          "provider",
          "context",
          "arm",
          "position",
          "route",
          "notes",
          "follow_up",
        ])
          body[key] = d[key];
        if (original.id) {
          body.supersedes_id = original.id;
          body.reason = d.reason;
        }
        const out = await api("vitals/record", body);
        if (epoch === window.enamelSessionEpoch && patientId === pid) {
          reset();
          focus = out.id;
        }
      },
      original.id ? "Sign correction" : "Sign readings",
      true,
    );
    const form = $("#form");
    const timeRule = () => {
      form.elements.time.required = !["Outside record", "Patient reported"].includes(
        form.elements.context.value,
      );
    };
    form.elements.context.addEventListener("change", timeRule);
    timeRule();
    form.elements.service_date.addEventListener("change", () => {
      form.elements.appointment_id.replaceChildren(
        ...choices(form.elements.service_date.value).map(([id, title]) => new Option(title, id)),
      );
    });
    function sites() {
      for (const [metric, place] of [
        ["systolic", "arm"],
        ["temperature", "route"],
      ]) {
        const enabled = !!form.elements["value_" + metric].value.trim();
        form.elements[place].disabled = !enabled;
      }
    }
    for (const key of ["systolic", "temperature"])
      form.elements["value_" + key].addEventListener("input", sites);
    sites();
  }
  const reading = (id) => currentSets().find((r) => r.id === Number(id));
  action("vs-new", () => edit());
  action("vs-show", () => workspace.go("Chart", "Vital signs"));
  action("vs-repeat", (id) => edit({ repeat: reading(id) }));
  action("vs-legacy", (id) =>
    edit({ legacy: related("specialty_records").find((r) => r.id === Number(id)) }),
  );
  action("vs-correct", (id) => edit({ original: reading(id) }));
  action("vs-void", (id) => {
    const r = reading(id),
      request_id = requestId();
    dialog(
      "Void vital signs",
      note(`${timeOf(r)} · ${r.measurements}`) +
        field("reason", "Reason for voiding", "textarea", "", "required") +
        confirm("Remove this set from trends and retain it in the signed history."),
      (d) =>
        api("vitals/record", {
          patient_id: patientId,
          supersedes_id: r.id,
          reason: d.reason,
          void: true,
          confirm: !!d.confirm,
          request_id,
        }),
      "Void readings",
    );
  });
  action("vs-print", () => {
    const group = measure ? vitalModel.trends(interval(currentSets()), measure) : null;
    paper(
      "Vital signs history",
      `<article><h2>${esc(current().name)} · Vital signs</h2><p>Chart #${patientId} · ${esc(localDate())} · ${showHistory ? "With corrections" : "Current sets only"}</p>${facts({ From: from, Through: to, Search: query, Appointment: visit })}${group ? graph(group, true) : ""}${history(readingList(), true)}</article>`,
    );
  });
  action("vs-export", () => {
    const fields = [...catalog(), { key: "bmi", title: "BMI (calculated)" }],
      replaced = new Map(rows().map((r) => [r.supersedes_id, r.id]));
    return download(
      `vitals-${patientId}-${localDate()}`,
      [
        [
          "Chart",
          "Entry",
          "Date",
          "Local time",
          "Context",
          "Provider",
          "Status",
          "Replaced by",
          "Corrects",
          "Reason",
          "Appointment",
          "Document",
          "Specialty note",
          "Position",
          "Arm",
          "Temperature site",
          ...fields.flatMap((m) => [m.title, `${m.title} unit`]),
          "Notes",
          "Follow-up",
          "Recorded by",
          "Recorded at",
        ],
        ...readingList().map((r) => [
          r.patient_id,
          r.id,
          r.service_date,
          r.time,
          r.context,
          r.provider,
          replaced.has(r.id) ? "superseded" : r.status,
          replaced.get(r.id),
          r.supersedes_id,
          r.reason,
          r.appointment_id,
          r.document_id,
          r.legacy_id,
          r.position,
          r.arm,
          r.route,
          ...fields.flatMap((m) => [r.readings?.[m.key]?.value, r.readings?.[m.key]?.unit]),
          r.notes,
          r.follow_up,
          r.recorded_by.name,
          r.created_at,
        ]),
      ],
      "csv",
    );
  });
  window.enamelVitals = {
    input,
    plot: (g, caption, width) => graph(g, true, caption, width),
    select() {
      const list = currentSets();
      return list.length
        ? select("vital_id", "Vital signs at signing", [
            ["", "No linked readings"],
            ...list.map((r) => [r.id, `${timeOf(r)} · #${r.id} · ${r.measurements}`]),
          ])
        : "";
    },
    panel() {
      const r = currentSets()[0];
      return panel(
        "Vital signs",
        r
          ? `<div class="body"><small>${esc(timeOf(r))} · ${esc(r.context)} · ${esc(r.provider)}</small><p class="vs-latest">${esc(r.measurements)}</p></div>`
          : notice("No signed readings on file."),
        b("View vital signs", "vs-show"),
      );
    },
  };
})();

"use strict";
(() => {
  const surgery = window.enamelSurgery;
  const { find, write } = surgery;
  const { extensions, editable, effective, base, revision, timeField, nowButton, time, fmt } =
    surgery.timeline;
  const { button: b, action, dialog, select, confirm, note, facts, download } = workspace;
  const catalog = () => state.operative_measures || [];
  const metrics = () => [
    { key: "pressure", title: "Blood pressure" },
    ...catalog().filter((m) => !["systolic", "diastolic"].includes(m.key)),
  ];
  const available = (list) =>
    metrics().filter((m) =>
      list.some((r) => r.readings[m.key === "pressure" ? "systolic" : m.key]),
    );
  const observations = (c) => effective(c).filter((r) => r.action === "observation");
  const from = (r, k) => (r?.readings[k] ? `${r.readings[k].value} ${r.readings[k].unit}` : "");
  function value(r, key) {
    if (key === "pressure")
      return r?.readings.systolic
        ? `${r.readings.systolic.value}/${r.readings.diastolic.value} mmHg`
        : "";
    return from(r, key);
  }
  function series(list, m, print = false) {
    const g = vitalModel.trends(list, m.key);
    return window.enamelVitals.plot(
      g,
      m.title,
      !print && window.matchMedia("(max-width: 650px)").matches ? 440 : 720,
    );
  }
  function comparison(c, list, index = 0) {
    const current = available(list);
    const choice = current[index] || current[0];
    const selected = list.filter((r) => value(r, choice.key));
    const latest = selected.at(-1);
    return `<div class="surgery-series">${series(list, choice)}<div class="surgery-exact"><small>Last recorded · ${esc(time(c, latest.at))}</small><b>${esc(value(latest, choice.key))}</b></div>
    <p class="muted">Each point is a recorded set. Lines connect observations across gaps. The values below use the original units.</p>
    <div class="surgery-data" tabindex="0" aria-label="Original measurements by time">
    <table><thead><tr><th>Time</th>${selected.map((r) => `<th scope="col">${esc(time(c, r.at))}</th>`).join("")}</tr></thead>
    <tbody><tr><th scope="row">${esc(choice.title)}</th>${selected.map((r) => `<td>${esc(value(r, choice.key))}</td>`).join("")}</tr></tbody></table></div></div>`;
  }
  function summary(c, list, print) {
    const sets = list.filter((r) => r.action === "observation");
    if (!sets.length) return "";
    const metrics = available(sets);
    if (print)
      return (
        `<h3>Measurements by local time</h3>` + metrics.map((m) => series(sets, m, true)).join("")
      );
    return `<section class="surgery-observations"><div class="surgery-choices">
   ${select(
     "surgery_measure",
     "Graph measurement",
     metrics.map((m, i) => [i, m.title]),
     0,
     `data-surgery-metric="${c.id}"`,
   )}${b("Readings CSV", "surgery-extract:" + c.id)}
   </div>${comparison(c, sets)}</section>`;
  }
  document.addEventListener("change", (event) => {
    const field = event.target.closest("[data-surgery-metric]");
    if (!field) return;
    const c = find(field.dataset.surgeryMetric);
    if (c)
      field.closest(".surgery-observations").querySelector(".surgery-series").outerHTML =
        comparison(c, observations(c), Number(field.value));
  });
  function edit(c, previous) {
    if (!c || !editable(c)) return;
    const q = base(c, previous),
      list = observations(c);
    const r = previous?.readings || {};
    const units = Object.assign({}, ...list.map((i) => i.readings), r);
    const fields = catalog();
    dialog(
      previous ? "Correct measurements" : "Record measurements",
      note(
        `${current().name} · ${c.procedure} · Time out ${fmt(c.timing.timeout)}. Leave unmeasured fields empty. This is a fictional log with no live monitoring or alerts.`,
      ) +
        timeField(c, "at", "Measurement time", previous?.at) +
        field(
          "source",
          "Measurement source",
          "text",
          previous?.source || "",
          "required maxlength=200",
        ) +
        nowButton(c, "at") +
        `<div class="vs-inputs wide">${fields.map((m) => window.enamelVitals.input(m, r, units)).join("")}</div>` +
        field("rhythm", "Recorded rhythm", "text", previous?.rhythm || "", "maxlength=300") +
        field(
          "responsiveness",
          "Responsiveness",
          "text",
          previous?.responsiveness || "",
          "maxlength=500",
        ) +
        field("airway", "Airway and breathing", "text", previous?.airway || "", "maxlength=1000") +
        field(
          "support",
          "Support or intervention",
          "text",
          previous?.support || "",
          "maxlength=1000",
        ) +
        field("notes", "Observation notes", "textarea", previous?.notes || "", "maxlength=2000") +
        revision(previous) +
        confirm("I reviewed the time, measured values and units. Sign these readings."),
      async (d) => {
        const readings = {};
        for (const m of fields) {
          const v = d["value_" + m.key].trim();
          if (v) readings[m.key] = { value: v, unit: d["unit_" + m.key] || m.units[0] };
        }
        await api("surgery/observation", {
          ...q,
          action: "observation",
          readings,
          at: d.at,
          source: d.source,
          airway: d.airway,
          rhythm: d.rhythm,
          support: d.support,
          responsiveness: d.responsiveness,
          notes: d.notes,
          reason: d.reason || "",
          confirm: !!d.confirm,
        });
      },
      previous ? "Sign correction" : "Sign measurements",
      true,
    );
  }
  action("surgery-measure", (id, key) => {
    const c = find(id);
    if (!write() || !c) return;
    const old = key && observations(c).find((r) => r.id === Number(key));
    if (!key || old) edit(c, old);
  });
  action("surgery-extract", (id) => {
    const c = find(id);
    const list = c && observations(c);
    if (!list?.length) return;
    const cols = catalog().filter((m) => list.some((r) => r.readings[m.key]));
    download(
      "operative-measurements",
      [
        ["Case", "Entry", "Local time", ...cols.flatMap((m) => [m.title, `${m.title} unit`])],
        ...list.map((r) => [
          c.id,
          r.id,
          r.at,
          ...cols.flatMap((m) => [r.readings[m.key]?.value ?? "", r.readings[m.key]?.unit ?? ""]),
        ]),
      ],
      "csv",
    );
  });
  extensions.observation = {
    summary,
    catalog,
    observations,
    tools: (c) => b("Record measurements", `surgery-measure:${c.id}`),
    button: (c, r) => b("Correct measurements", `surgery-measure:${c.id}:${r.id}`),
    line: (c, r) =>
      `<p>${esc(r.measurements)}</p>${facts({ Source: r.source, Import: r.batch_id ? "Report " + workspace.byId("surgery_measurement_imports", r.batch_id)?.reference + " · Data row " + r.import_row : "", Rhythm: r.rhythm, Responsiveness: r.responsiveness, "Airway and breathing": r.airway, Support: r.support })}`,
  };
})();

"use strict";
(() => {
  const { button: b, action, dialog, check, confirm, note, select, notice } = workspace;
  const { find } = window.enamelSurgery;
  const { editable, base, extensions, fmt } = window.enamelSurgery.timeline;
  const { catalog } = extensions.observation;
  let draft = null;
  const matches = (d) =>
    !!d &&
    d === draft &&
    d.element.isConnected &&
    $("#dialog").open &&
    d.epoch === window.enamelSessionEpoch &&
    patientId === d.case.patient_id;
  const clear = () => {
    if (draft) {
      if (draft.element?.isConnected) {
        draft.element.replaceChildren();
        $("#surgery-data-input")?.replaceChildren();
      }
      draft.data = null;
      draft.query = null;
      draft.seen = null;
      draft = null;
    }
  };
  window.addEventListener("enamel-logout", clear);
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) clear();
  });
  function reset(d) {
    d.version++;
    d.query = d.seen = null;
    d.element.innerHTML = "";
    $("#form-error").textContent = "";
    $("#form button[type=submit]").disabled = true;
  }
  function map(data) {
    const fields = [
      ["", "Ignore"],
      ["at", "Local time"],
      ["name", "Patient name"],
      ["dob", "Date of birth"],
      ...catalog().map((m) => [m.key, m.title]),
    ];
    return (
      `<h3>Map source columns</h3>${notice("Only selected columns are used. Choose the source units as printed. Map patient name and birth date when available to check every row against the chart.")}` +
      data.headers
        .map(
          (name, i) => `<div class="surgery-map">
    <div>${select("column_" + i, "Field for " + name, fields, "", `data-map-measure="${i}"`)}
    <small>Sample · ${esc((data.lines.find((r) => r[i].trim())?.[i] || "No value").slice(0, 80))}</small></div><div id="surgery-unit-${i}"></div></div>`,
        )
        .join("") +
      `<p class="muted">${data.lines.length} data rows · One set per minute</p>${b("Preview readings", "surgery-grid-review")}`
    );
  }
  function query(ctx, v) {
    const data = ctx.data;
    if (!data) throw Error("Read the source columns first.");
    const used = [];
    data.headers.forEach((name, i) => {
      const key = v["column_" + i];
      const identity = name.toLowerCase().replace(/[\s_.-]/g, "");
      if (["patientname", "patientfullname"].includes(identity) && key !== "name")
        throw Error("Map the patient name column before reviewing this report.");
      if (
        ["dob", "dateofbirth", "birthdate", "patientdob", "patientdateofbirth"].includes(
          identity,
        ) &&
        key !== "dob"
      )
        throw Error("Map the birth date column before reviewing this report.");
      if (key) used.push({ i, col: { key, column: name, unit: v["unit_" + i] || "" } });
    });
    const { patient_id, identity, case_id, revision, evaluation_id } = ctx.base;
    return {
      patient_id,
      identity,
      case_id,
      revision,
      evaluation_id,
      source: v.source.trim(),
      reference: v.reference.trim(),
      format: v.format,
      day: v.format === "time" ? v.day : "",
      columns: used.map((r) => r.col),
      rows: data.lines.map((row) => used.map((r) => row[r.i])),
    };
  }
  action("surgery-grid", (id) => {
    const c = find(id);
    if (!c || !editable(c)) return;
    clear();
    const ctx = { case: c, version: 0, epoch: window.enamelSessionEpoch, base: base(c) };
    dialog(
      "Import recorded measurements",
      note(
        `${current().name} · ${current().dob || "Birth date unavailable"} · Visit ${c.visit_date} · Time out ${fmt(c.timing.timeout)}. Import one fictional device report. No live connection or alerts.`,
      ) +
        `<div id="surgery-data-input" class="wide">
   ${field("source", "Source or device", "text", "", "required maxlength=150")}
   ${field("reference", "Unique report reference", "text", "", "required maxlength=100")}
   ${select("format", "Time format", [
     ["time", "HH:MM · single date"],
     ["datetime", "YYYY-MM-DD HH:MM · date on every row"],
   ])}
   ${field("day", "Date of readings", "date", c.visit_date, `required min="${c.visit_date}" max="${dayOffset(c.visit_date, 1)}"`)}
   <label class="wide">Measurements file<input type="file" required id="surgery-upload" accept=".csv,.tsv,.txt"></label>
   <div class="wide"><small>UTF-8 CSV or TSV · header row and 1–240 rows · 24-hour times · dot decimals · blank cells for missing measurements</small></div>
   <div class="wide">${b("Read columns", "surgery-grid-columns")}</div>
   <div class="wide" id="surgery-mapping"></div></div><div class="wide" id="surgery-grid-preview" aria-live="polite"></div>`,
      async (d) => {
        if (!matches(ctx) || !ctx.seen || ctx.query !== JSON.stringify(query(ctx, d)))
          throw Error("Preview the current file and selected fields first.");
        await api("surgery/measurements/import", {
          query: JSON.parse(ctx.query),
          digest: ctx.seen.digest,
          patient_match: !!d.patient_match,
          confirm: !!d.confirm,
          request_id: ctx.base.request_id,
        });
      },
      "Sign imported readings",
      true,
    );
    draft = ctx;
    ctx.element = $("#surgery-grid-preview");
    reset(ctx);
    const marker = $("#surgery-data-input");
    marker.addEventListener("input", () => reset(ctx));
    marker.addEventListener("change", (event) => {
      const el = event.target;
      reset(ctx);
      if (el.name === "format") {
        const f = $("#form").elements.day;
        f.disabled = el.value !== "time";
        f.closest("label").hidden = f.disabled;
      }
      if (el.id === "surgery-upload") {
        ctx.data = null;
        $("#surgery-mapping").innerHTML = "";
      }
      if (el.matches("[data-map-measure]")) {
        const i = Number(el.dataset.mapMeasure);
        const m = catalog().find((x) => x.key === el.value);
        $("#surgery-unit-" + i).innerHTML = m
          ? select(
              "unit_" + i,
              "Unit for " + ctx.data.headers[i],
              [["", "Select unit"], ...m.units],
              "",
              "required",
            )
          : "";
      }
    });
  });
  action("surgery-grid-columns", async () => {
    const ctx = draft;
    if (!matches(ctx)) return;
    reset(ctx);
    const version = ctx.version;
    const result = await window.enamelMigration.fileData($("#surgery-upload"), 240);
    if (!matches(ctx) || version !== ctx.version) return;
    ctx.data = result.data;
    $("#surgery-mapping").innerHTML = map(ctx.data);
    $("#surgery-mapping").scrollIntoView();
  });
  action("surgery-grid-review", async () => {
    const ctx = draft;
    if (!matches(ctx)) return;
    reset(ctx);
    for (const el of $("#surgery-data-input").querySelectorAll("input,select"))
      if (!el.reportValidity()) return;
    const q = query(ctx, Object.fromEntries(new FormData($("#form")))),
      version = ctx.version;
    const result = await api("surgery/measurements/preview", q);
    if (!matches(ctx) || version !== ctx.version) return;
    ctx.query = JSON.stringify(q);
    ctx.seen = result;
    ctx.element.innerHTML = `<h3>Review ${result.rows.length} measurement sets</h3>
  ${notice(`${q.source} · ${q.reference} · ${fmt(result.first)} to ${fmt(result.last)}`)}
  ${["name", "dob"].every((k) => q.columns.some((x) => x.key === k)) ? notice("The selected name and birth date matched the chart on every row.") : notice("The selected data lacks a full name and date of birth check. Compare every row to the original patient report.")}
  <div class="surgery-preview" tabindex="0" aria-label="Measurement rows">${table(
    ["Row", "Local time", "Recorded values"],
    result.rows.map((r) => row([r.row, esc(fmt(r.at)), esc(r.measurements)])),
  )}</div>
  ${check("patient_match", `I matched the report to ${q.identity.name}, ${q.identity.dob || "birth date unrecorded"}, and this visit.`, "required")}
  ${confirm("I checked every selected field, time and unit. Sign the entire import.")}`;
    $("#form button[type=submit]").disabled = false;
    ctx.element.scrollIntoView({ block: "start" });
  });
  extensions.imported = { tools: (c) => b("Import readings", `surgery-grid:${c.id}`) };
})();

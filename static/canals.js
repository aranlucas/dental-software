"use strict";
(() => {
  const { extensions, active } = window.enamelEndo;
  const { facts, select, notice } = workspace;
  const labels = {
    located: "Located",
    measured: "Measured",
    prepared: "Prepared",
    filled: "Filled",
    deferred: "Deferred",
  };
  const approaches = {
    initial: "Initial care",
    retreatment: "Retreatment",
    other: "Other approach",
  };
  const instruments = {
    reference: "Reference point",
    working_length: "Working length (mm)",
    working_method: "Measurement method",
    length_file: "Measuring file",
  };
  const prep = {
    instrument: "Instrument or system",
    size: "Final size",
    taper: "Taper",
    preparation: "Preparation notes",
  };
  const fill = {
    fill_length: "Obturation length (mm)",
    material: "Obturation material",
    sealer: "Sealer",
    technique: "Obturation technique",
  };
  const description = {
    isolation: "Isolation",
    access: "Access",
    anesthesia: "Anesthesia",
    irrigation: "Irrigation",
    medication: "Medicament",
    restoration: "Coronal restoration",
    complications: "Complications",
  };
  const key = (r) => r.name.toUpperCase();
  const previous = (c, until = Infinity) => {
    const latest = new Map();
    for (const e of active(c)) {
      if (e.sequence >= until) break;
      for (const r of e.treatment?.canals || []) latest.set(key(r), { e, r });
    }
    return latest;
  };
  const mm = (value) => (value ? `${value} mm` : "—");
  function canalDetails(r) {
    const values = Object.fromEntries(
      Object.entries({
        pulp: "Pulp status",
        ...instruments,
        ...prep,
        ...fill,
        notes: "Canal observations",
      }).map(([k, label]) => [label, r[k]]),
    );
    return `<section class="canal-record"><strong>${esc(r.name)} · ${esc(labels[r.status])}</strong>
 ${r.previous_id ? `<span>${r.carried ? "Measurements carried from" : "Prior entry"} #${r.previous_id}</span>` : ""}${facts(values)}</section>`;
  }
  function details(e) {
    return `<p><strong>${esc(approaches[e.treatment.approach])}</strong></p><p>${esc(e.endo_details)}</p>${e.treatment.canals.map(canalDetails).join("") || `<p>${esc(e.canal_summary)}</p>`}`;
  }
  function summary(c) {
    const current = previous(c);
    if (!current.size) return "";
    const rows = [...current.values()].sort((a, b) =>
      a.r.name.localeCompare(b.r.name, undefined, { numeric: true }),
    );
    const revised = (c.canals || [])
      .filter((r) => r.source_corrected)
      .map((r) => r.name + " at entry #" + r.review_event_id);
    return `<section class="canal-current"><h4>Latest canal entries</h4>
 ${revised.length ? notice(`Earlier records changed for ${revised.join(", ")}. Review the prior signed measurements against the current record.`) : ""}
 ${table(
   ["Canal", "Visit", "Working length", "Reference", "Preparation", "Obturation"],
   rows.map(({ e, r }) =>
     row([
       `<strong>${esc(r.name)}</strong><br>${esc(labels[r.status])}`,
       `${esc(e.service_date)}<br>#${e.id}`,
       `<strong>${esc(mm(r.working_length))}</strong><br>${esc(r.working_method || "")}`,
       esc(r.reference || "—"),
       esc([r.instrument, r.size, r.taper].filter(Boolean).join(" · ") || "—"),
       esc(
         [r.material, r.sealer, r.fill_length && mm(r.fill_length)].filter(Boolean).join(" · ") ||
           "—",
       ),
     ]),
   ),
 )}</section>`;
  }
  const lengthKeys = Object.keys(instruments);
  function block(index, source, row = {}) {
    const text = (k, label, limit = 150, extra = "") =>
      field(`${k}_${index}`, label, "text", row[k] || "", `maxlength="${limit}" ${extra}`);
    const group = (spec) =>
      Object.entries(spec)
        .map(([k, label]) =>
          k.endsWith("_length")
            ? field(
                `${k}_${index}`,
                label,
                "number",
                row[k] || "",
                'inputmode="decimal" step="0.01" min="0.01" max="999.99"',
              )
            : text(k, label, k === "preparation" ? 1000 : 150),
        )
        .join("");
    return `<fieldset class="canal-editor" data-index="${index}" data-source="${esc(source?.r.name || "")}">
 <legend>${source ? esc(source.r.name) : `Canal ${index}`}</legend>
 ${
   source
     ? `<div class="canal-reference">
 <span>Visit #${source.e.id} · ${esc(source.e.service_date)} · ${esc(labels[source.r.status])}</span>
 <p><strong>${esc(mm(source.r.working_length))}</strong> · ${esc([source.r.reference, source.r.working_method, source.r.length_file].filter(Boolean).join(" · ") || "No measurement details")}</p>
 ${source.r.working_length ? `<button type="button" class="secondary" data-carry="${index}">Use prior measurement</button>` : ""}
 ${row.previous_id && row.previous_id !== source.e.id ? notice(`Original source #${row.previous_id} changed. Review the length against the corrected record above.`) : ""}
 </div>`
     : ""
 }
 <div class="endo-pairs">
 ${text("name", "Canal name", 32, source ? "readonly" : "required")}
 ${select(`status_${index}`, "Canal status", [["", "Choose a status"], ...Object.entries(labels)], row.status, "required")}
 ${text("pulp", "Pulp status")}</div>
 <div class="canal-fields"><h4>Working length</h4><p data-measuring aria-live="polite"></p><div class="endo-pairs">${group(instruments)}</div></div>
 <div class="canal-fields"><h4>Preparation</h4><div class="endo-pairs">${group(prep)}</div></div>
 <div class="canal-fields" data-obturation><h4>Obturation</h4><div class="endo-pairs">${group(fill)}</div></div>
 ${text("notes", "Canal observations or reason for deferral", 1000)}
 <button type="button" class="secondary" data-remove="${index}">Remove from this visit</button>
 </fieldset>`;
  }
  function editor(old, c) {
    const t = old?.treatment || {},
      prior = previous(c, old?.sequence);
    return (
      select(
        "approach",
        "Treatment type",
        [["", "Choose type"], ...Object.entries(approaches)],
        t.approach,
        "required",
      ) +
      field(
        "procedure",
        "Care at this visit",
        "textarea",
        t.procedure,
        'required maxlength="3000"',
      ) +
      `<details class="work-details wide" ${old ? "open" : ""}><summary>Access, isolation, medications and restoration</summary><div class="endo-pairs">${Object.entries(
        description,
      )
        .map(([k, label]) => field(k, label, "text", t[k], 'maxlength="1000"'))
        .join("")}</div></details>` +
      `<section class="canal-entries wide"><h3>Canal entries</h3>
 <p>Choose the canals addressed at this visit. Earlier measurements stay in the history unless you explicitly carry them forward.</p>
 <div class="canal-choose">${[...prior.values()].map(({ r }) => `<button type="button" class="secondary" data-start="${esc(key(r))}">Record ${esc(r.name)}</button>`).join("")}
 <button type="button" class="secondary" id="new-canal">Add new canal</button></div>
 <div id="canal-rows" data-until="${old?.sequence || ""}">${(t.canals || []).map((r, i) => block(i + 1, prior.get(key(r)), r)).join("")}</div>
 <div id="no-canals">${field("no_canals_reason", "Reason for no canal entries", "text", t.no_canals_reason, 'required maxlength="500"')}</div></section>`
    );
  }
  function setup(form, c, old) {
    const prior = previous(c, old?.sequence);
    const holder = $("#canal-rows"),
      add = $("#new-canal");
    const recorded = old?.treatment.canals || [];
    const update = () => {
      const present = [...holder.children].map((el) => el.dataset.source.toUpperCase());
      $(".canal-choose")
        .querySelectorAll("[data-start]")
        .forEach(
          (el) => (el.disabled = present.includes(el.dataset.start) || present.length >= 16),
        );
      add.disabled = present.length >= 16;
      $("#no-canals").hidden = present.length > 0;
      form.elements.no_canals_reason.disabled = present.length > 0;
    };
    function init(el, carried = false) {
      const i = el.dataset.index;
      const source = prior.get(el.dataset.source.toUpperCase());
      const input = (k) => form.elements[`${k}_${i}`];
      const state = () => {
        const filling = input("status").value === "filled",
          measured = ["measured", "prepared", "filled"].includes(input("status").value);
        const length = input("working_length").value;
        el.querySelector("[data-obturation]").hidden = !filling;
        for (const k of Object.keys(fill)) {
          input(k).disabled = !filling;
          input(k).required = filling && k !== "fill_length";
        }
        input("working_length").required = measured;
        input("reference").required = measured || !!length;
        input("working_method").required = measured || !!length;
        input("notes").required = input("status").value === "deferred";
        const identical =
          source?.r.working_length &&
          lengthKeys.every((k) => input(k).value === (source.r[k] || ""));
        if (!identical) carried = false;
        el.dataset.carried = String(!!carried);
        el.querySelector("[data-measuring]").textContent = carried
          ? `Using the signed measurement from visit #${source.e.id}. Changing any measurement field records a new value.`
          : "";
      };
      el.querySelector("[data-remove]").addEventListener("click", () => {
        el.remove();
        update();
        add.focus();
      });
      el.querySelector("[data-carry]")?.addEventListener("click", () => {
        for (const k of lengthKeys) input(k).value = source.r[k] || "";
        carried = true;
        state();
        input("working_length").focus();
      });
      input("status").addEventListener("change", state);
      lengthKeys.forEach((k) => input(k).addEventListener("input", state));
      state();
    }
    function append(reference) {
      if (holder.children.length >= 16) return;
      let index = 1;
      while (holder.querySelector(`[data-index="${index}"]`)) index++;
      holder.insertAdjacentHTML(
        "beforeend",
        block(index, reference, reference ? { name: reference.r.name } : {}),
      );
      init(holder.lastElementChild);
      update();
      form.elements[`${reference ? "status" : "name"}_${index}`].focus();
    }
    [...holder.children].forEach((el, i) => {
      const r = recorded[i];
      init(el, r.carried && r.previous_id === prior.get(key(r))?.e.id);
    });
    $(".canal-choose")
      .querySelectorAll("[data-start]")
      .forEach((el) => el.addEventListener("click", () => append(prior.get(el.dataset.start))));
    add.addEventListener("click", () => append(undefined));
    update();
  }
  function collect(d, c) {
    const treatment = {
      approach: d.approach,
      procedure: d.procedure,
      no_canals_reason: d.no_canals_reason || "",
    };
    const before = previous(c, Number($("#canal-rows").dataset.until) || Infinity);
    for (const k of Object.keys(description)) treatment[k] = d[k];
    treatment.canals = [...$("#canal-rows").children].map((el) => {
      const i = el.dataset.index;
      const row = {
        previous_id: before.get(el.dataset.source.toUpperCase())?.e.id || null,
        carried: el.dataset.carried === "true",
      };
      for (const k of [
        "name",
        "pulp",
        "status",
        ...lengthKeys,
        ...Object.keys(prep),
        ...Object.keys(fill),
        "notes",
      ]) {
        row[k] = (d[`${k}_${i}`] || "").trim();
      }
      return row;
    });
    return { treatment };
  }
  extensions.treatment = {
    label: "Treatment",
    button: "Record treatment",
    defaultStage: "treating",
    stages: ["treating", "planned", "monitor", "referred", "closed"],
    editor,
    setup,
    collect,
    details,
    summary,
  };
})();

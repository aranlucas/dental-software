"use strict";
(() => {
  const { select, check, note, notice } = workspace;
  const places = [
    ["11", "11 · Office"],
    ["19", "19 · Off-campus outpatient hospital"],
    ["21", "21 · Inpatient hospital"],
    ["22", "22 · On-campus outpatient hospital"],
    ["24", "24 · Ambulatory surgical center"],
    ["49", "49 · Independent clinic"],
    ["50", "50 · Federally qualified health center"],
    ["72", "72 · Rural health clinic"],
  ];
  const referral = [
    ["given", "Referring provider first name", 35],
    ["family", "Referring provider last name", 60],
    ["npi", "Referring NPI", 10],
  ];
  const facility = [
    ["name", "Service facility", 60],
    ["npi", "Facility NPI", 10],
    ["street", "Facility street", 55],
    ["city", "Facility city", 30],
    ["region", "Facility state", 2],
    ["zip", "Facility ZIP", 9],
  ];
  const label = (p) => (p?.format === "837P" ? "837P" : "837D");
  function providerFields(v, key, title, definitions) {
    const current = v?.[key];
    return `<div class="wide px-provider">${check(`px_${key}`, title, current ? "checked" : "")}<div class="px-details">${definitions.map(([k, label, max]) => field(`px_${key}_${k}`, label, "text", current?.[k] || "", `required maxlength="${max}" ${k === "npi" ? 'inputmode="numeric" pattern="[0-9]{10}"' : ""}`)).join("")}</div></div>`;
  }
  function context(p, values) {
    const v = values.professional;
    return (
      `<div class="wide px-lead"><h3>Professional services · 837P</h3><p>Use fictional test values. Review codes and units for the existing charge. The original treatment and fee stay on file.</p></div>` +
      select("px_place", "Place of service", places, v?.place || "11", "required") +
      field(
        "px_onset",
        "Onset date (optional)",
        "date",
        v?.onset || "",
        `min="${esc(p.dob)}" max="${esc(p.service_date)}"`,
      ) +
      providerFields(v, "referring", "Include a referring provider", referral) +
      providerFields(v, "facility", "Service location differs from the billing office", facility)
    );
  }
  function bind() {
    const place = $("#fields [name=px_place]"),
      facility = $("#fields [name=px_facility]");
    function sync() {
      if (place.value !== "11") facility.checked = true;
      for (const wrapper of $("#fields").querySelectorAll(".px-provider")) {
        const enabled = wrapper.querySelector("input[type=checkbox]").checked;
        const details = wrapper.querySelector(".px-details");
        details.hidden = !enabled;
        for (const input of details.querySelectorAll("input")) input.disabled = !enabled;
      }
    }
    for (const item of [place, facility, $("#fields [name=px_referring]")])
      item.addEventListener("change", sync);
    for (const section of $("#fields").querySelectorAll(".px-line")) {
      const input = section.querySelector("[data-px-original]"),
        reason = section.querySelector("textarea");
      const update = () => {
        reason.required = input.value.trim().toUpperCase() !== input.dataset.pxOriginal;
      };
      input.addEventListener("input", update);
      update();
    }
    sync();
  }
  function service(line, i, saved) {
    const pos = i + 1,
      active = /^[A-Z0-9]{5}$/.test(line.medical_code || "");
    return `<fieldset class="wide px-line"><legend>Service ${pos} · ${esc(line.code)} · ${money(line.fee_cents)}</legend>
    <p>Procedure #${line.procedure_id} · ${esc(line.description)}${line.tooth ? ` · Tooth ${esc(line.tooth)}` : ""}${line.provider ? ` · ${esc(line.provider)}` : ""}<br>Medical cross-code on file · ${esc(line.medical_code || "None")}</p>
    <div class="px-details">
      ${field(`px_code_${i}`, `Medical code ${pos}`, "text", saved?.code || (active ? line.medical_code : ""), `required maxlength="5" pattern="[A-Za-z0-9]{5}" autocapitalize="characters" data-px-original="${esc(line.medical_code || "")}"`)}
      ${field(`px_units_${i}`, `Service units ${pos}`, "number", saved?.units || 1, 'required min="1" max="999" step="1"')}
      <div class="wide">${field(`px_modifiers_${i}`, `Modifiers ${pos} (optional)`, "text", saved?.modifiers?.join(" ") || "", 'maxlength="24" placeholder="Up to four, separated by spaces"')}</div>
      ${field(`px_reason_${i}`, `Reason for a new or different code ${pos}`, "textarea", saved?.reason || "", 'maxlength="300" rows="2" placeholder="Internal review only"')}
    </div><small>Units describe this service. The line total remains ${money(line.fee_cents)}.</small></fieldset>`;
  }
  function details(d) {
    function read(key, fields) {
      if (!d[`px_${key}`]) return null;
      return Object.fromEntries(fields.map(([k]) => [k, d[`px_${key}_${k}`].trim()]));
    }
    return {
      place: d.px_place,
      onset: d.px_onset,
      referring: read("referring", referral),
      facility: read("facility", facility),
    };
  }
  function line(d, l, i) {
    return {
      procedure_id: l.procedure_id,
      code: d[`px_code_${i}`].toUpperCase().trim(),
      modifiers: d[`px_modifiers_${i}`]
        .toUpperCase()
        .split(/[\s,]+/)
        .filter(Boolean),
      units: Number(d[`px_units_${i}`]),
      reason: d[`px_reason_${i}`].trim(),
    };
  }
  function summary(item, review) {
    const {
        values: v,
        source: { packet: p },
      } = item,
      m = v.professional;
    const codes = v.codes.map((code, i) => {
      const src = p.lines[i],
        reason = review?.codes?.find((x) => x.procedure_id === code.procedure_id)?.reason;
      return `<p><b>${esc([code.code, ...code.modifiers].join(" · "))}</b> · ${code.units} ${code.units === 1 ? "unit" : "units"} · ${money(src.fee_cents)}
       <small>#${code.procedure_id} · ${esc(src.code)} · ${esc(src.coding.codes.join(", "))}</small>${reason ? `<small>Internal reason · ${esc(reason)}</small>` : ""}</p>`;
    });
    const provider = m.referring,
      location = m.facility;
    return `<div class="px-summary">${codes.join("")}<small>${esc(places.find(([k]) => k === m.place)?.[1])}${m.onset ? ` · Onset ${esc(m.onset)}` : ""}</small>
    ${provider ? `<small>Referral · ${esc(provider.given)} ${esc(provider.family)} · ${esc(provider.npi)}</small>` : ""}
    ${location ? `<small>${esc([location.name, location.npi, location.street, location.city, location.region, location.zip].join(" · "))}</small>` : ""}</div>`;
  }
  function diagnosisHint(p) {
    const missing = p.lines.filter((l) => !l.coding?.codes?.length);
    return missing.length
      ? note(
          `A clinical review is required for ${missing.map((l) => `#${l.procedure_id}`).join(", ")}. Use Chart → Diagnosis coding before saving.`,
        )
      : notice(
          "Include the first signed diagnosis for each service and choose one of those as principal. The file uses these claim positions in each service’s original order.",
        );
  }

  function paymentLabel(line) {
    const p = line.professional;
    return p
      ? [line.code, ...p.modifiers, `${p.units} ${p.units === 1 ? "unit" : "units"}`].join(" · ")
      : line.code;
  }
  window.enamelProfessional = {
    paymentLabel,
    label,
    context,
    bind,
    service,
    details,
    line,
    summary,
    diagnosisHint,
  };
})();

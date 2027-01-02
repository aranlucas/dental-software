"use strict";
(() => {
  const {
    role,
    section,
    go,
    action,
    button: b,
    select,
    dialog,
    note,
    notice,
    check,
    confirm,
    requestId,
    summary,
    actions,
    paper,
    byId: get,
  } = workspace;
  const names = {
    present: "Present",
    missing: "Missing",
    unerupted: "Unerupted",
    implant: "Implant",
    extraction_planned: "Planned extraction",
    extracted: "Extracted",
    undetermined: "Unknown",
  };
  const tags = {
    present: "P",
    missing: "M",
    unerupted: "U",
    implant: "I",
    extraction_planned: "E",
    extracted: "X",
    undetermined: "?",
  };
  const write = () => role("admin", "clinician"),
    read = () => write() || role("read_only");
  let owner = 0;
  const selected = new Set();
  const ordered = () => [...permanentTeeth, ...primaryTeeth, ...supernumeraryTeeth];
  const orderIndex = (tooth) => ordered().indexOf(tooth);
  const byTooth = (a, z) => orderIndex(a) - orderIndex(z);
  const records = () => currentFindings().filter((f) => Object.hasOwn(names, f.finding));
  function group() {
    const by = new Map();
    for (const f of records()) {
      if (!by.has(f.tooth)) by.set(f.tooth, []);
      by.get(f.tooth).push(f);
    }
    return by;
  }
  function currentStatus(f) {
    if (!f) return "";
    return f.finding === "missing" && f.status_procedure_id ? "extracted" : f.finding;
  }
  function conflict(list) {
    if (list.length > 1) return true;
    const f = list[0];
    if (f?.finding !== "extraction_planned") return false;
    const proc = get("procedures", f.status_procedure_id);
    return (
      proc?.patient_id !== patientId ||
      proc.tooth !== f.tooth ||
      !["planned", "accepted"].includes(proc.status)
    );
  }
  function label(list) {
    if (!list.length) return "Unrecorded";
    const description = list.map((f) => names[currentStatus(f)]).join(", ");
    return conflict(list) ? `Review · ${description}` : description;
  }
  function cell(t, list) {
    const state = conflict(list) ? "review" : currentStatus(list[0]);
    const description = `Tooth ${t} · ${label(list)}`;
    return `<button type="button" class="dt-tooth ${esc(state)}" data-work="dt-pick:${t}" aria-label="${esc(description)}" title="${esc(description)}" aria-pressed="${selected.has(t)}" data-dt="${t}"><b>${t}</b><span>${state === "review" ? "!" : tags[state] || "·"}</span></button>`;
  }
  function grid(list, map, title, index) {
    const half = list.length / 2;
    const range = (ids, side) =>
      `<div class="dt-side"><small>Patient’s ${side}</small><div style="--dt-count:${ids.length}">${ids.map((t) => cell(t, map.get(t) || [])).join("")}</div></div>`;
    return `<div class="dt-arch"><div class="dt-heading"><strong>${title}</strong>${b(`Toggle ${title.toLowerCase()}`, `dt-range:${index}`, "secondary")}</div><div class="dt-pair">${range(list.slice(0, half), "right")}${range(list.slice(half), "left")}</div></div>`;
  }
  function arches() {
    const base = [
      archSequence(false, true),
      archSequence(false, false),
      archSequence(true, true),
      archSequence(true, false),
    ];
    return [
      ...base,
      ...base.map((group) =>
        group.map((t) => (/^\d+$/.test(t) ? String(50 + Number(t)) : t + "S")),
      ),
    ];
  }
  function tableFor(map, print = false) {
    const list = [...map.keys()].sort(byTooth);
    const editable = !print && write();
    return !list.length
      ? notice("No tooth statuses recorded yet.")
      : table(
          [
            "Tooth",
            "Current observation",
            "Date",
            "Treatment",
            "Claim review",
            ...(editable ? [""] : []),
          ],
          list.map((t) => {
            const items = map.get(t);
            const procedures = items
              .map((f) => f.status_procedure_id && get("procedures", f.status_procedure_id))
              .filter((p) => p && p.patient_id === patientId);
            const eligible = items.some((f) =>
              ["missing", "extraction_planned"].includes(f.finding),
            );
            return row([
              esc(t),
              `<b>${esc(label(items))}</b>${items.map((f) => `<small>${esc(f.note || "")}</small>`).join("")}`,
              items.map((f) => esc(f.observed_date)).join("<br>"),
              procedures.map((p) => `#${p.id} · ${esc(p.code)} · ${esc(p.status)}`).join("<br>") ||
                "—",
              conflict(items)
                ? "Resolve first"
                : eligible
                  ? items[0].exclude_claim
                    ? "Excluded"
                    : "For review"
                  : "—",
              ...(editable ? [b("Update " + t, "dt-update:" + t)] : []),
            ]);
          }),
        );
  }
  function past() {
    const saved = related("dentition_reviews").toReversed();
    return saved.length
      ? saved
          .map(
            (r) =>
              `<details class="work-details"><summary>${esc(r.observed_date)} · ${esc(r.provider)} · ${r.entries.length} ${r.entries.length === 1 ? "tooth" : "teeth"} · #${r.id}</summary><p>${esc(r.note || "No note")}</p><p>Signed by ${esc(r.recorded_by?.name)} · ${esc(date(r.created_at))}</p>${table(
                ["Tooth", "Recorded", "Finding", "Replaced", "Treatment", "Excluded"],
                r.entries.map((e) =>
                  row([
                    esc(e.tooth),
                    esc(names[e.status]),
                    `#${e.finding_id}`,
                    e.prior_ids.map((id) => `#${id}`).join(", ") || "—",
                    e.procedure_id ? "#" + e.procedure_id : "—",
                    e.exclude_claim ? "Yes" : "—",
                  ]),
                ),
              )}</details>`,
          )
          .join("")
      : notice("Signed group reviews will appear here.");
  }
  function draw() {
    if (owner !== patientId) {
      selected.clear();
      owner = patientId;
    }
    if (!current()) return notice("Select a patient to review dentition.");
    const map = group(),
      list = [...map.values()],
      count = (...types) =>
        list.filter((a) => !conflict(a) && types.includes(currentStatus(a[0]))).length;
    const titles = ["Upper permanent", "Lower permanent", "Upper primary", "Lower primary"];
    const blocks = arches().map((teeth, i) =>
      grid(teeth, map, (i >= 4 ? "Additional " : "") + titles[i % 4], i),
    );
    const legend = Object.entries(tags)
      .map(([k, v]) => `<span><b>${v}</b> ${names[k]}</span>`)
      .join("");
    const extended = [...map.keys(), ...selected].some((t) => supernumeraryTeeth.includes(t));
    const selectedControls = `<div class="dt-selection" role="group" aria-label="Selected teeth"><strong id="dt-count" aria-live="polite">${selected.size} selected</strong>${actions(b("Clear", "dt-clear"), b("Find notes", "dt-notes", "secondary", selected.size ? "" : "disabled"), b("View history", "dt-history", "secondary", selected.size ? "" : "disabled"), write() ? b("Note on selection", "dt-note", "secondary", selected.size ? "" : "disabled") : "", write() ? b("Review statuses", "dt-sign", "", selected.size ? "" : "disabled") : "")}</div>`;
    return `<div class="dt-area">${toolbar("Dentition", esc(`${current().name} · Universal numbering`), actions(b("Print review", "dt-print"), b("Open tooth chart", "dt-chart"), write() ? b("Start perio exam", "dt-exam") : ""))}
    ${summary([
      ["Recorded", map.size, "All tooth identities"],
      ["Missing", count("missing", "extracted"), "Includes extractions"],
      ["Unerupted", count("unerupted"), "Separate from missing"],
      ["Review", list.filter(conflict).length, "Overlapping or changed"],
    ])}
    ${panel("Tooth status", `<div class="body"><p>${write() ? "Choose individual teeth or an arch. Review the status of each before signing." : "Read-only dentition record."} A dot means the status has not been recorded.</p><div class="dt-legend">${legend}<span><b>!</b> Review</span></div>${selectedControls}${blocks.slice(0, 4).join("")}<details class="work-details" ${extended ? "open" : ""}><summary>Additional teeth · Universal 51–82 and AS–TS</summary>${blocks.slice(4).join("")}</details></div>`)}
    ${panel("Current observations", `<div class="body">${tableFor(map)}</div>`)}
    ${panel("Signed reviews", `<div class="body">${past()}</div>`)}</div>`;
  }
  section("Chart", "Chart & history", "Dentition", draw, read);
  function sync() {
    const count = $("#dt-count");
    if (!count) return;
    count.textContent = `${selected.size} selected`;
    for (const key of ["dt-notes", "dt-note", "dt-history"]) {
      const button = document.querySelector('[data-work="' + key + '"]');
      if (button) button.disabled = !selected.size;
    }
    const submit = $('[data-work="dt-sign"]');
    if (submit) submit.disabled = !selected.size;
    document
      .querySelectorAll("[data-dt]")
      .forEach((btn) => btn.setAttribute("aria-pressed", String(selected.has(btn.dataset.dt))));
  }
  action("dt-history", () =>
    window.enamelChartHistory.open(owner === patientId ? [...selected] : []),
  );
  action("dt-notes", () => window.enamelNotes.openTeeth(owner === patientId ? [...selected] : []));
  action("dt-note", () =>
    window.enamelNotes.openTeeth(owner === patientId ? [...selected] : [], true),
  );
  function toggle(list) {
    const remove = list.every((t) => selected.has(t));
    list.forEach((t) => (remove ? selected.delete(t) : selected.add(t)));
    sync();
  }
  action("dt-range", (i) => toggle(arches()[Number(i)]));
  action("dt-pick", (t) => toggle([t]));
  action("dt-clear", () => {
    selected.clear();
    sync();
  });
  action("dt-chart", () => go("Chart", "Chart & history"));
  action("dt-exam", () => window.enamelPerio.create());
  action("dt-print", () =>
    paper(
      "Dentition",
      `<article><h2>Tooth status · ${esc(current().name)}</h2><p>Record #${patientId} · ${esc(localDate())} · Universal numbering</p>${tableFor(group(), true)}</article>`,
    ),
  );
  function open(t) {
    selected.clear();
    owner = patientId;
    if (t) selected.add(t);
    go("Chart", "Dentition");
  }
  action("dt-open", open);
  function inspector(t) {
    if (!read()) return "";
    const list = group().get(t) || [];
    return `<h4>Dentition</h4><p>${esc(label(list))}</p>${b("Review dentition", `dt-open:${t}`)}`;
  }
  const choices = Object.entries(names);
  function control(t, list) {
    const first = list[0],
      available = choices.filter(([key]) => key !== "undetermined" || list.length);
    const options = select(
      `status_${t}`,
      `Status for ${t}`,
      [["", "Choose status"], ...available],
      "",
      "required",
    );
    const procedure = (planned) => {
      const procs = related("procedures").filter(
        (p) =>
          p.tooth === t &&
          (planned ? ["accepted", "planned"].includes(p.status) : p.status === "completed"),
      );
      const empty = `No ${planned ? "planned" : "completed"} treatment here`;
      return select(
        `${planned ? "future" : "completed"}_${t}`,
        `Treatment for ${t}`,
        [
          ["", procs.length ? "Review treatment" : empty],
          ...procs.map((p) => [p.id, `#${p.id} · ${p.code} · ${p.description}`]),
        ],
        first?.status_procedure_id || "",
        "required",
      );
    };
    return `<div class="dt-control wide" data-tooth="${t}"><div><b>Tooth ${t}</b><p>${esc(label(list))}${list.length ? ` · ${list.map((f) => `#${f.id} (${esc(f.observed_date)})`).join(", ")}` : ""}</p>
        ${list.map((f) => (f.note ? `<p>${esc(f.note)}</p>` : "")).join("")}</div>${options}
        <div class="wide" data-show="extraction_planned" hidden>${procedure(true)}</div>
        <div class="wide" data-show="extracted" hidden>${procedure(false)}</div>
        <div class="wide" data-show="missing,extracted,extraction_planned" hidden>${check(`exclude_${t}`, `Exclude ${t} from claim review`, first?.exclude_claim ? "checked" : "")}</div></div>`;
  }
  function review(teeth) {
    if (!current() || !write() || owner !== patientId || !teeth.length)
      throw Error("Select teeth on the active patient.");
    const map = group();
    const existing = teeth.some((t) => map.has(t));
    const req = requestId();
    const bulk =
      teeth.length > 1
        ? `<div class="dt-bulk wide">${select("group_status", "Set all selected teeth", [["", "Choose a status"], ...choices.filter(([k]) => !["extraction_planned", "extracted", "undetermined"].includes(k))])}${b("Apply to selection", "dt-apply")}</div>`
        : "";
    dialog(
      "Review tooth statuses",
      note(
        `${current().name} · ${teeth.length} selected. Each entry replaces the listed status findings. Other observations, treatment and charges stay unchanged.`,
      ) +
        catalogField("providers", "provider", "Recording provider") +
        field(
          "observed_date",
          "Observation date",
          "date",
          localDate(),
          `required max="${localDate()}"`,
        ) +
        bulk +
        teeth.map((t) => control(t, map.get(t) || [])).join("") +
        field(
          "note",
          existing ? "Reason for status changes" : "Review note",
          "textarea",
          "",
          `maxlength="2000" ${existing ? "required" : ""}`,
        ) +
        confirm("I reviewed each tooth, its earlier findings and any treatment links."),
      async (d) => {
        const entries = teeth.map((t) => {
          const status = d["status_" + t];
          const id =
            status === "extraction_planned"
              ? d["future_" + t]
              : status === "extracted"
                ? d["completed_" + t]
                : null;
          return {
            tooth: t,
            status,
            prior_ids: (map.get(t) || []).map((f) => f.id),
            procedure_id: id ? Number(id) : null,
            exclude_claim: !!d["exclude_" + t],
          };
        });
        await api("dentition/sign", {
          patient_id: patientId,
          provider: d.provider,
          observed_date: d.observed_date,
          note: d.note,
          entries,
          confirm: !!d.confirm,
          request_id: req,
        });
        selected.clear();
      },
      "Sign review",
      true,
    );
    document.querySelectorAll("#fields .dt-control").forEach((root) => {
      const status = root.querySelector('[name^="status_"]');
      function refresh() {
        root.querySelectorAll("[data-show]").forEach((wrapper) => {
          wrapper.hidden = !wrapper.dataset.show.split(",").includes(status.value);
          wrapper
            .querySelectorAll("select,input")
            .forEach((input) => (input.disabled = wrapper.hidden));
        });
      }
      status.addEventListener("change", refresh);
      refresh();
    });
  }
  action("dt-sign", () => review([...selected].sort(byTooth)));
  action("dt-update", (t) => review([t]));
  action("dt-apply", () => {
    const value = $('#fields [name="group_status"]').value;
    if (!value) throw Error("Choose one status for the selected teeth.");
    document.querySelectorAll('#fields [name^="status_"]').forEach((select) => {
      select.value = value;
      select.dispatchEvent(new Event("change"));
    });
    $("#form-error").textContent = "";
  });
  function periodontics() {
    const options = [...group().entries()]
      .sort(([a], [z]) => byTooth(a, z))
      .filter(
        ([t, items]) =>
          permanentTeeth.includes(t) &&
          items.length === 1 &&
          ["missing", "unerupted"].includes(items[0].finding) &&
          !related("implant_devices").some(
            (i) =>
              i.component === "fixture" && i.tooth === t && !["removed", "void"].includes(i.status),
          ),
      )
      .map(([, v]) => v[0]);
    return options.length
      ? `<fieldset class="dt-carry wide"><legend>Start with chart observations</legend><p>Confirm which teeth to mark missing or skip as unerupted. These draft entries can be changed.</p><div>${options.map((f) => check(`carry_${f.id}`, `Tooth ${f.tooth} · ${names[f.finding]} · ${f.observed_date}`, `data-status-id="${f.id}" data-observed="${esc(f.observed_date)}"`)).join("")}</div></fieldset>`
      : "";
  }
  function synchronize() {
    const date = $('#fields [name="exam_date"]');
    if (!date) return;
    function update() {
      document.querySelectorAll("#fields [data-status-id]").forEach((control) => {
        const later = control.dataset.observed > date.value;
        control.disabled = later;
        if (later) control.checked = false;
      });
    }
    date.addEventListener("input", update);
    update();
  }
  function carry(data) {
    const keys = Object.keys(data)
      .filter((k) => /^carry_\d+$/.test(k))
      .map((k) => Number(k.slice(6)));
    return keys.length ? { chart_status_ids: keys } : {};
  }
  const evidence = (exam) =>
    exam.initial_statuses?.length
      ? notice(
          "Initial chart observations · " +
            exam.initial_statuses
              .map((x) => `${x.tooth} ${names[x.finding]} (#${x.finding_id})`)
              .join(", "),
        )
      : "";
  window.enamelDentition = { periodontics, synchronize, carry, evidence, inspector, open };
  window.addEventListener("enamel-logout", () => {
    selected.clear();
    owner = 0;
  });
})();

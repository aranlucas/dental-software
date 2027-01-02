"use strict";
(() => {
  const {
    button: b,
    section,
    requestId,
    check,
    action,
    confirm,
    facts,
    note,
    notice,
    select,
    dialog,
    paper,
    byId: get,
    go,
    actions,
  } = workspace;
  const { available, groups } = window.enamelTissueTerms;
  const map = window.enamelTissueMap;
  const { area, areas } = map;
  const { read, write, appointmentName } = window.enamelSurgery;
  const title = "Soft tissue";
  const extensions = {};
  const exams = () => (read() ? related("tissue_exams") : []);
  const find = (id) => exams().find((x) => x.id === Number(id));
  const versions = () => {
    const changes = new Map(
      exams()
        .filter((e) => e.supersedes_id)
        .map((e) => [e.supersedes_id, e.id]),
    );
    return exams()
      .map((e) => ({ ...e, replaced: changes.get(e.id) }))
      .sort((a, b) => b.service_date.localeCompare(a.service_date) || b.id - a.id);
  };
  const active = () => versions().filter((e) => !e.replaced && !e.void);
  const date = (value) => new Date(value).toLocaleString();
  const measurements = (m) =>
    [
      ["length", "L"],
      ["width", "W"],
      ["depth", "D"],
    ]
      .filter(([k]) => m?.[k])
      .map(([k, l]) => `${l} ${m[k]} mm`)
      .concat(m?.angle != null ? [`${m.angle}°`] : [])
      .join(" · ");
  const photos = () =>
    related("documents").filter((d) => ["image/png", "image/jpeg"].includes(d.media_type));
  const visits = () =>
    related("appointments")
      .filter(
        (a) =>
          !["cancelled", "broken"].includes(a.status) &&
          (a.arrived_at || a.seated_at || a.status === "completed") &&
          a.start.slice(0, 10) <= localDate(),
      )
      .sort((a, b) => b.start.localeCompare(a.start));
  const label = (f) =>
    `#${f.number} · ${area(f.region).name} · ${f.scope === "spot" ? "Spot" : "Entire region"}`;
  const photoStatus = (d) => {
    const source = get("documents", d.document_id);
    return source && source.patient_id === patientId && source.revision === d.revision;
  };
  let selected = null;
  const currentExam = () => active().find((e) => e.id === selected) || active()[0];
  const visual = (exam) => `<div class="tissue-diagram">${map.draw(exam)}${map.legend()}</div>`;
  const summaryText = (exam) => `<div class="tissue-summary">
   <p><b>Examined without a finding</b><br>${exam.reviewed.map((id) => esc(area(id).name)).join(", ") || "No areas marked"}</p>
   <p><b>Examination</b><br>${esc(exam.notes)}</p>
   ${exam.plan ? `<p><b>Plan</b><br>${esc(exam.plan)}</p>` : ""}
   ${exam.next_date ? `<p>Review due <strong>${esc(exam.next_date)}</strong></p>` : ""}</div>`;
  const itemCard = (f, editing = false) => `<section class="tissue-finding">
    <strong>${esc(label(f))}</strong>
    <h4>${esc(f.name)}</h4>
    ${f.term?.description ? `<small>${esc(f.term.description)}</small>` : ""}
    ${f.location ? `<p>${esc(f.location)}</p>` : ""}
    <p>${esc(f.detail)}</p>
    <b>${esc(measurements(f.measurements))}</b>
    ${f.photo_id ? `<small>Image #${f.photo_id}</small>` : ""}
    ${editing ? actions(b("Edit finding", `ts-edit:${f.number}`), b("Remove", `ts-remove:${f.number}`)) : ""}
 </section>`;
  const cards = (exam) =>
    exam.findings.map((f) => itemCard(f)).join("") || notice("No findings recorded for this exam.");
  function gallery(exam) {
    if (!exam.photos.length) return "";
    return `<div class="tissue-images">${exam.photos.map((d) => `<figure>${photoStatus(d) ? `<img data-enamel-image="${d.document_id}" alt="Exam image #${d.document_id}">` : notice("File changed since the examination. Review the original in Imaging.")}<figcaption>#${d.document_id} · ${esc(d.name)} · v${d.revision}</figcaption></figure>`).join("")}</div>`;
  }
  function view(e) {
    const changed = e.visit ? get("appointments", e.appointment_id) : null;
    const status =
      e.visit &&
      (!changed ||
        changed.patient_id !== patientId ||
        ["cancelled", "broken"].includes(changed.status) ||
        e.visit.start !== changed.start ||
        e.visit.provider !== changed.provider)
        ? notice("The linked appointment changed. Original details shown.")
        : "";
    return `${status}<div class="tissue-summary">${facts({ Provider: e.provider, Signed: e.recorded_by.name, Recorded: date(e.created_at), Visit: e.visit ? `#${e.visit.id} · ${e.visit.start.replace("T", " ")}` : null, "Correction of": e.supersedes_id ? `Exam #${e.supersedes_id} · ${e.reason}` : null })}</div>
     <div class="tissue-layout"><div>${visual(e)}${summaryText(e)}</div><div>${cards(e)}</div></div>${gallery(e)}`;
  }
  function timeline() {
    const entries = versions();
    if (!entries.length) return "";
    return panel(
      "Signed history",
      table(
        ["Exam", "Status", "Author", "Details", ""],
        entries.map((e) =>
          row([
            `#${e.id} · ${esc(e.service_date)}`,
            e.replaced
              ? `Superseded by #${e.replaced}`
              : e.void
                ? "Retracted"
                : e.original_id
                  ? "Corrected"
                  : "Signed",
            esc(e.recorded_by?.name),
            esc(e.reason || e.title),
            e.void
              ? ""
              : actions(
                  !e.replaced ? b("View", "ts-view:" + e.id) : "",
                  b("Print record", "ts-paper:" + e.id),
                ),
          ]),
        ),
      ),
    );
  }
  function chart() {
    const live = active();
    const e = currentExam();
    const filters =
      live.length > 1
        ? select(
            "ts-day",
            "View examination",
            live.map((item) => [item.id, `${item.service_date} · ${item.provider} · #${item.id}`]),
            e.id,
          )
        : "";
    return (
      toolbar(
        title,
        "Signed examinations, findings and linked images.",
        (extensions.nav?.() || "") +
          b("Finding terms", "ts-terms") +
          (write() ? b("New exam", "ts-new", "") : ""),
      ) +
      (filters ? `<div class="rcm-filters">${filters}</div>` : "") +
      (e
        ? panel(
            `Exam · ${esc(e.service_date)} · #${e.id}`,
            `<div class="body">${view(e)}${extensions.more?.(e) || ""}</div>`,
            actions(
              b("Print exam", "ts-paper:" + e.id),
              write()
                ? b("Correct exam", "ts-correct:" + e.id) + b("Retract", "ts-void:" + e.id)
                : "",
            ),
          )
        : panel(
            "Oral and extraoral regions",
            `<div class="body tissue-opening">${visual({})}${notice("No active examination for this patient. Start an exam to select an area on the diagram or choose it by name.")}</div>`,
          )) +
      (extensions.tracks?.() || "") +
      timeline()
    );
  }
  function navigate(id, pid = patientId) {
    selected = Number(id);
    go("Chart", title, pid);
  }
  action("ts-view", (id) => navigate(id));
  document.addEventListener("change", (e) => {
    if (e.target.name === "ts-day") navigate(e.target.value);
  });
  section("Chart", "Chart & history", title, chart, read);
  action("ts-terms", () => go("Manage", "Finding terms"));
  action("ts-paper", (id) => {
    const e = versions().find((v) => v.id === Number(id));
    if (!e || e.void) return;
    const subject = e.patient_id;
    const verify = async () => {
      const fresh = await api("state", undefined, "GET");
      const changed = fresh.tissue_exams?.find((r) => r.supersedes_id === e.id);
      if (
        patientId !== subject ||
        !fresh.tissue_exams?.some((r) => r.id === e.id) ||
        e.replaced !== changed?.id ||
        e.photos.some(
          (d) =>
            photoStatus(d) &&
            !fresh.documents?.some(
              (p) =>
                p.patient_id === subject && p.id === d.document_id && p.revision === d.revision,
            ),
        )
      )
        throw Error("The exam or its linked photos changed. Reopen the chart before printing.");
      if (
        [...document.querySelectorAll("#work-paper .tissue-images img")].some(
          (el) => !el.complete || !el.naturalWidth,
        )
      )
        throw Error("Wait for the selected images to finish loading before printing.");
    };
    paper(
      "Soft tissue exam",
      `<article class="tissue-print"><header><div><h1>Soft tissue exam #${e.id} · ${esc(e.service_date)}</h1>
      <p>${esc(e.identity.name)} · DOB ${esc(e.identity.dob || "—")} · Chart #${e.patient_id} · ${e.replaced ? `Superseded by #${e.replaced}` : "Signed"}</p></div></header><div class="tissue-print-body"><div>${view(e)}
      <small>Schematic locations · Measurements entered in millimeters · Fictional records</small></div></div></article>`,
      "",
      verify,
    );
  });
  const signature = () => ({
    patient_id: patientId,
    identity: { name: current().name, dob: current().dob ?? null },
    request_id: requestId(),
    confirm: true,
  });
  action("ts-void", (id) => {
    const e = active().find((r) => r.id === Number(id));
    if (!e || !write()) return;
    const key = signature();
    dialog(
      "Retract soft tissue exam",
      note(
        `${key.identity.name} · ${e.service_date} · #${id}. Keep the original findings and record a retraction.`,
      ) +
        field("reason", "Reason", "textarea", "", "required maxlength=1000") +
        confirm("Retract this exam and keep the signed history."),
      (d) =>
        api("tissue/sign", {
          ...key,
          action: "retract",
          supersedes_id: e.id,
          service_date: e.service_date,
          reason: d.reason,
        }),
      "Sign retraction",
    );
  });
  let session = null;
  const clear = () => {
    session = null;
  };
  window.addEventListener("enamel-logout", () => {
    clear();
    selected = null;
  });
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) clear();
  });
  const here = () => session && session.pid === patientId && $("#dialog").open && $("#ts-editor");
  const photoName = (d) => `#${d.id} · ${d.name} · v${d.revision}`;
  const order = () => session.entries.map((f, i) => ({ ...f, number: i + 1 }));
  const data = () => ({ findings: order(), reviewed: [...session.reviewed] });
  const fail = (message) => {
    if ($("#ts-error")) $("#ts-error").textContent = message;
  };
  const refreshMap = () => {
    updateClear();
    const r = session.active;
    $("#ts-graphic").innerHTML = map.draw(data(), {
      interactive: true,
      focus: r?.region,
      active: r,
      zoom: session.zoom ? r?.region : null,
    });
    $("#ts-count").textContent =
      `${session.entries.length} finding${session.entries.length === 1 ? "" : "s"} · ${session.reviewed.size} area${session.reviewed.size === 1 ? "" : "s"} without a finding`;
    $("#ts-clear-list").innerHTML = [...session.reviewed]
      .map((id) => b(area(id).name + " ×", "ts-clear:" + id))
      .join("");
    if ($("#ts-point"))
      $("#ts-point").textContent = r?.point
        ? `Spot ${r.point.x}, ${r.point.y} · Arrow keys move the marker.`
        : "Entire region";
  };
  function drawEntries() {
    $("#ts-list").innerHTML = order()
      .map((f) => itemCard(f, true))
      .join("");
    $("#ts-add").disabled = session.entries.length >= 40;
  }
  function editor() {
    const f = session.active;
    const index = session.index;
    const fieldset = $("#ts-edit");
    $("#ts-compose").hidden = !!f;
    if (!f) {
      fieldset.innerHTML = "";
      return;
    }
    const files = session.photos.map((p) => [p.id, photoName(p)]);
    const terms = available().map((t) => [t.id, t.name + " · " + groups[t.group]]);
    if (f.term && !terms.some(([id]) => id === f.term.id))
      terms.push([f.term.id, f.name + " · Previous version"]);
    fieldset.innerHTML = `<div class="tissue-finding-editor">
       <h3>${index === null ? "New finding" : "Edit finding #" + (index + 1)}</h3>
       ${select("ts_region", "Area", [["", "Choose an area"], ...areas().map((r) => [r.id, r.name])], f.region)}
       <div class="tissue-pair">
       ${select(
         "ts_scope",
         "Extent",
         [
           ["spot", "Selected spot"],
           ["region", "Whole region"],
         ],
         f.scope,
       )}
       ${b(session.zoom ? "Full chart" : "Zoom to area", "ts-zoom", "secondary", 'id="ts-zoom"')}
       </div>
       <div id="ts-point"></div>
       ${select("ts_term", "Saved term", [["", "Enter a description"], ...terms], f.term?.id || "")}
       ${field("ts_name", "Finding name", "text", f.name, "maxlength=100")}
       ${field("ts_place", "Location detail", "text", f.location, "maxlength=240")}
       <div class="tissue-sizes">${["length", "width", "depth"].map((k, i) => field("ts_" + k, ["Length (mm)", "Width (mm)", "Depth (mm)"][i], "number", f.measurements?.[k] || "", "min=0.1 max=999.9 step=0.1")).join("")}
       ${field("ts_angle", "Angle (°)", "number", f.measurements?.angle ?? "", "min=0 max=359 step=1")}</div>
       ${field("ts_detail", "Observed details", "textarea", f.detail, "maxlength=2000")}
       ${select("ts_photo", "Finding photo", [["", "No photo"], ...files], f.photo_id || "")}
       <div id="ts-sample"></div>
       <p id="ts-error" role="alert"></p>
       ${actions(b("Discard entry", "ts-cancel"), b(index === null ? "Add finding" : "Update finding", "ts-keep", ""))}</div>`;
    syncFields();
  }
  function syncFields() {
    if (!session.active) return;
    const r = session.active;
    const f = $("#form").elements;
    f.ts_scope.value = r.scope;
    f.ts_region.value = r.region;
    f.ts_angle.disabled = r.scope !== "spot";
    f.ts_name.readOnly = !!f.ts_term.value;
    $("#ts-zoom").disabled = !r.region;
    $("#ts-zoom").textContent = session.zoom ? "Full chart" : "Zoom to area";
    const d = session.photos.find((p) => p.id === Number(f.ts_photo.value));
    $("#ts-sample").innerHTML = d
      ? `<img data-enamel-image="${d.id}" alt="Finding photo #${d.id}">`
      : "";
  }
  function startFinding(index = null, id = "", p = null) {
    if (!here() || session.active) return;
    const original = index === null ? null : session.entries[index];
    session.active = original
      ? structuredClone(original)
      : { name: "", location: "", detail: "", scope: "spot", region: id, point: p };
    session.active.angle = original?.measurements?.angle;
    session.index = index;
    session.zoom = false;
    session.mode = "find";
    syncMode();
    editor();
    refreshMap();
    const input = $("#form").elements[id ? "ts_name" : "ts_region"];
    if (!id || innerWidth < 800) input.focus();
  }
  function cancel() {
    session.active = null;
    session.index = null;
    session.zoom = false;
    editor();
    drawEntries();
    refreshMap();
  }
  function choose(id, coords) {
    if (!here() || !area(id)) return;
    if (!session.active && session.mode === "clear") {
      if (session.entries.some((f) => f.region === id))
        throw Error("This area has a finding. Review it before marking the area clear.");
      if (session.reviewed.has(id)) session.reviewed.delete(id);
      else session.reviewed.add(id);
      refreshMap();
    } else if (!session.active) {
      if (session.entries.length >= 40) throw Error("Each exam can have up to 40 findings.");
      startFinding(null, id, coords);
    } else {
      const r = session.active;
      r.region = id;
      r.point = r.scope === "region" ? null : coords;
      syncFields();
      refreshMap();
    }
  }
  function syncMode() {
    const f = session.active;
    $("#ts-mode").innerHTML = f
      ? "Select the location on the diagram, or choose an area and extent."
      : actions(
          b("Finding", "ts-mode:find", "secondary", `aria-pressed="${session.mode === "find"}"`),
          b(
            "Examined, no finding",
            "ts-mode:clear",
            "secondary",
            `aria-pressed="${session.mode === "clear"}"`,
          ),
        );
  }
  function place(target, e) {
    const r = area(target.dataset.region);
    const p = e ? map.point(target.closest("svg"), e.clientX, e.clientY, r) : map.centre(r);
    $("#form-error").textContent = "";
    try {
      choose(r.id, p);
    } catch (err) {
      $("#form-error").textContent = err.message;
    }
  }
  document.addEventListener("click", (e) => {
    const zone = e.target.closest("#ts-graphic [data-region]");
    if (zone && here()) place(zone, e);
  });
  document.addEventListener("keydown", (e) => {
    if (!here()) return;
    const zone = e.target.closest("#ts-graphic [data-region]");
    if (!zone) return;
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      place(zone);
    } else {
      const delta = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0] }[
        e.key
      ];
      const f = session.active;
      if (!delta || !f?.point || f.region !== zone.dataset.region) return;
      e.preventDefault();
      const step = e.shiftKey ? 1 : 4;
      const p = { x: f.point.x + delta[0] * step, y: f.point.y + delta[1] * step };
      if (map.inside(area(f.region), p)) {
        f.point = p;
        refreshMap();
      }
    }
    document
      .querySelector(`#ts-graphic [data-region="${zone.dataset.region}"]`)
      ?.focus({ preventScroll: true });
  });
  document.addEventListener("change", (e) => {
    if (!here()) return;
    const item = e.target;
    const v = item.value;
    const f = session.active;
    const inputs = $("#form").elements;
    if (item.name === "appointment_id" && v) {
      const a = session.visits.find((r) => r.id === Number(v));
      if (a) {
        inputs.service_date.value = a.start.slice(0, 10);
        inputs.provider.value = a.provider;
      }
      return;
    }
    if (!f) return;
    if (item.name === "ts_region") {
      f.region = v;
      f.point = v && f.scope === "spot" ? map.centre(area(v)) : null;
      if (!v) session.zoom = false;
    } else if (item.name === "ts_scope") {
      f.scope = v;
      f.point = f.region && v === "spot" ? map.centre(area(f.region)) : null;
      if (v === "region") {
        inputs.ts_angle.value = "";
        f.angle = null;
      }
    } else if (item.name === "ts_term") {
      const t =
        available().find((t) => t.id === Number(v)) || (Number(v) === f.term?.id ? f.term : null);
      inputs.ts_name.value = t?.name || "";
      if (!t) inputs.ts_name.readOnly = false;
    } else if (item.name === "ts_angle") {
      f.angle = v ? Number(v) : null;
    } else if (item.name !== "ts_photo") return;
    syncFields();
    refreshMap();
  });
  action("ts-mode", (mode) => {
    if (!here() || session.active) return;
    session.mode = mode;
    syncMode();
  });
  action("ts-clear", (id) => {
    if (!here()) return;
    session.reviewed.delete(id);
    refreshMap();
  });
  action("ts-add", () => startFinding());
  action("ts-zoom", () => {
    if (!here() || !session.active?.region) return;
    session.zoom = !session.zoom;
    syncFields();
    refreshMap();
    $("#ts-graphic").scrollIntoView({ block: "nearest" });
  });
  action("ts-edit", (id) => {
    if (session.active) throw Error("Finish the current finding first.");
    startFinding(Number(id) - 1);
  });
  action("ts-remove", (id) => {
    if (!here()) return;
    if (session.active) throw Error("Finish the current finding first.");
    session.entries.splice(Number(id) - 1, 1);
    drawEntries();
    refreshMap();
  });
  action("ts-cancel", () => {
    if (!here()) return;
    cancel();
    syncMode();
  });
  action("ts-keep", () => {
    if (!here() || !session.active) return;
    const d = Object.fromEntries(new FormData($("#form")));
    const f = session.active;
    if (!f.region || (!f.point && f.scope === "spot"))
      return fail("Choose an area on the diagram or select it from the list.");
    if (!d.ts_name.trim() || !d.ts_detail.trim())
      return fail("Enter the name and observed details of the finding.");
    if (f.region === "other" && !d.ts_place.trim()) return fail("Identify the other location.");
    for (const field of $("#ts-edit").querySelectorAll("input"))
      if (!field.reportValidity()) return;
    const file = session.photos.find((p) => p.id === Number(d.ts_photo));
    const measures = {};
    for (const k of ["length", "width", "depth"]) if (d["ts_" + k]) measures[k] = d["ts_" + k];
    if (d.ts_angle) measures.angle = Number(d.ts_angle);
    const saved = {
      name: d.ts_name,
      detail: d.ts_detail,
      location: d.ts_place,
      term: d.ts_term ? get("tissue_term_versions", d.ts_term) : null,
      region: f.region,
      scope: f.scope,
      point: f.point,
      photo_id: file?.id || null,
      measurements: measures,
    };
    if (file) $("#form").elements["ts_photo_" + file.id].checked = true;
    if (session.index === null) session.entries.push(saved);
    else session.entries[session.index] = saved;
    session.reviewed.delete(f.region);
    cancel();
    syncMode();
    $("#ts-list").lastElementChild?.scrollIntoView({ block: "nearest" });
  });
  function form(e) {
    if (!write()) return;
    const key = signature();
    const images = photos().slice().reverse();
    const options = visits().filter((v) => !e || v.start.slice(0, 10) === e.service_date);
    const start = e?.service_date || localDate();
    const health = related("health_reviews").at(-1);
    const snapshot = window.enamelMedical.snapshot(patientId);
    const original = e?.visit;
    const linked =
      original &&
      options.find(
        (v) =>
          v.id === original.id && v.provider === original.provider && v.start === original.start,
      );
    const missing = original && !linked;
    const previous = e?.photos || [];
    const changed = previous.filter((d) => !photoStatus(d));
    const choices = [
      ...(missing ? [["", "Review visit link"]] : []),
      ["none", "No visit selected"],
      ...options.map((a) => [a.id, appointmentName(a)]),
    ];
    const files = images.length
      ? `<details id="ts-files" class="wide"><summary>Attach chart photos · ${images.length} available</summary><div>${images.map((p) => check("ts_photo_" + p.id, photoName(p), previous.some((d) => d.document_id === p.id && photoStatus(d)) ? "checked" : "")).join("")}</div></details>`
      : "";
    const s = {
      pid: patientId,
      photos: images,
      visits: options,
      reviewed: new Set(e?.reviewed || []),
      entries: e?.findings?.map((r) => structuredClone(r)) || [],
      active: null,
      index: null,
      mode: "find",
      zoom: false,
    };
    session = s;
    dialog(
      e ? "Correct soft tissue exam" : "New soft tissue exam",
      note(
        `${key.identity.name} · ${key.identity.dob || "No DOB"} · Chart #${patientId}. Unmarked areas remain unassessed.`,
      ) +
        `<div class="wide tissue-metadata">` +
        field(
          "service_date",
          "Exam date",
          "date",
          start,
          `required max="${localDate()}" ${e ? "readonly" : ""}`,
        ) +
        field("provider", "Examiner", "text", e?.provider || "", "required maxlength=150") +
        select(
          "appointment_id",
          "Attended visit",
          choices,
          linked?.id || (missing ? "" : "none"),
          "required",
        ) +
        "</div>" +
        (changed.length
          ? note(
              `Recheck changed chart photos before including them · ${changed.map((d) => "#" + d.document_id).join(", ")}`,
            )
          : "") +
        `<div class="wide tissue-layout" id="ts-editor">
        <div>
        <div id="ts-mode"></div><div id="ts-graphic"></div>
        ${map.legend()}
        <div id="ts-count" aria-live="polite"></div><div class="actions" id="ts-clear-list"></div>
        </div>
        <div class="tissue-side"><div id="ts-compose"><h3>Findings</h3>
        <p>Select a spot on the diagram or choose an area by name.</p>
        ${actions(b("Choose area", "ts-add", "", 'id="ts-add"'), b("Review areas", "ts-review"))}
        </div><div id="ts-edit"></div><div id="ts-list"></div></div>
       </div>
       <details id="ts-regions" class="wide"><summary>Examined areas without a finding</summary><div id="ts-options"></div></details>` +
        files +
        window.enamelMedical.evidence(snapshot) +
        field("notes", "Exam note", "textarea", e?.notes || "", "required maxlength=4000") +
        field("plan", "Follow-up plan", "textarea", e?.plan || "", "maxlength=2500") +
        field("next_date", "Review due", "date", e?.next_date || "", `min="${start}"`) +
        (e
          ? field("reason", "Reason for correction", "textarea", "", "required maxlength=1000")
          : "") +
        confirm("I reviewed the patient, findings, image links and current medical history."),
      async (d) => {
        if (!here() || session !== s) throw Error("Reopen the current examination.");
        if (s.active) throw Error("Add or discard the open finding before signing.");
        const selectedPhotos = images.filter((r) => d["ts_photo_" + r.id]);
        if (s.entries.some((r) => r.photo_id && !selectedPhotos.some((d) => d.id === r.photo_id)))
          throw Error("Check each photo linked to a finding or remove its link.");
        const a = options.find((v) => v.id === Number(d.appointment_id));
        const findings = s.entries.map((r) => ({
          region: r.region,
          point: r.point,
          scope: r.scope,
          name: r.name,
          term_id: r.term?.id || null,
          photo_id: r.photo_id || null,
          location: r.location,
          detail: r.detail,
          ...r.measurements,
        }));
        const receipt = await api("tissue/sign", {
          ...key,
          action: "exam",
          service_date: d.service_date,
          provider: d.provider,
          appointment_id: a?.id || null,
          visit: a ? window.enamelClinicalLinks.appointment(a) : null,
          supersedes_id: e?.id || null,
          reason: d.reason || "",
          notes: d.notes,
          plan: d.plan,
          next_date: d.next_date,
          health_review_id: health?.id ?? null,
          medical_snapshot: snapshot,
          photos: selectedPhotos.map((r) => ({ document_id: r.id, revision: r.revision })),
          reviewed: [...s.reviewed],
          findings,
        });
        selected = receipt.id;
        return receipt;
      },
      e ? "Sign correction" : "Sign exam",
      true,
    );
    syncMode();
    drawEntries();
    refreshMap();
    const f = $("#form").elements;
    $("#ts-regions").addEventListener("toggle", () => {
      if (here()) updateClear();
    });
    f.service_date.addEventListener("change", () => {
      f.next_date.min = f.service_date.value;
    });
    f.appointment_id.addEventListener("change", () => {
      if (f.appointment_id.value !== "none") {
        const a = options.find((a) => a.id === Number(f.appointment_id.value));
        if (a) f.next_date.min = a.start.slice(0, 10);
      }
    });
  }
  function updateClear() {
    if (!$("#ts-regions")?.open) return;
    $("#ts-options").innerHTML = areas()
      .map((r) =>
        check(
          "area_" + r.id,
          r.name,
          `data-ts-clear="${r.id}" ${session.reviewed.has(r.id) ? "checked" : ""} ${session.entries.some((f) => f.region === r.id) ? "disabled" : ""}`,
        ),
      )
      .join("");
  }
  document.addEventListener("change", (e) => {
    const key = e.target.dataset.tsClear;
    if (!key || !here()) return;
    if (e.target.checked) session.reviewed.add(key);
    else session.reviewed.delete(key);
    refreshMap();
    document.querySelector(`[data-ts-clear="${key}"]`)?.focus({ preventScroll: true });
  });
  action("ts-review", () => {
    const review = $("#ts-regions");
    if (!review) return;
    review.open = true;
    updateClear();
    review.scrollIntoView({ block: "center" });
  });
  action("ts-new", () => form(null));
  action("ts-correct", (id) => {
    const e = active().find((r) => r.id === Number(id));
    if (e) form(e);
  });
  window.enamelTissue = {
    chart,
    active,
    versions,
    find,
    view,
    form,
    visual,
    navigate,
    extensions,
    measurements,
    read,
    write,
    photoStatus,
    gallery,
    itemCard,
  };
})();

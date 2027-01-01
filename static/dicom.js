"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    actions,
    dialog,
    note,
    notice,
    summary,
    requestId,
    confirm,
    go,
    facts,
    select,
  } = workspace;
  const canRead = () => role("admin", "clinician", "read_only");
  const canWrite = () => role("admin", "clinician");
  const fileById = (id) => related("documents").find((d) => d.id === Number(id));
  const ins = () => related("dicom_instances").toReversed();
  const imageLabel = (x) => `${x.modality} · ${x.columns} × ${x.rows} · ${x.bits_stored} bit`;
  const uidTail = (uid) => "…" + uid.slice(-12);
  const caution =
    "Fictional images only. Display copies use an 8-bit grayscale window and are for review in this demo. Keep the source for full sample values.";
  const readFile = (f) =>
    new Promise((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(r.result.split(",")[1]);
      r.onerror = r.onabort = () => reject(Error("Could not read the selected file."));
      r.readAsDataURL(f);
    });
  function reviewForm(result) {
    const x = result.image,
      date = x.image_date;
    return `<div class="dc-review wide">
     <div class="dc-film"><img alt="DICOM grayscale preview" src="data:image/png;base64,${result.thumbnail}"><small>Preview · ${esc(imageLabel(x))}</small></div>
     <div><h3>Check patient identity</h3>${facts({
       Chart: result.chart_name,
       "Chart birth date": result.chart_birth || "Missing",
       "In file": result.file_name || "Missing",
       "File birth date": result.file_birth || "Missing",
       "External ID": result.external_id || "Missing",
       "Study date": x.study_date || "Missing",
       "Pixel data": x.photometric,
       "Window · center / width": `${x.center} / ${x.width}`,
     })}</div></div>
     ${result.manual_id ? notice("Only one demographic matched. Compare the source record with this chart and type the external patient identifier to proceed.") + field("verified_id", "Verify external patient ID", "text", "", "required autocomplete=off") : ""}
     ${field("label", "Image label", "text", x.modality + " " + (date || localDate()), 'required maxlength="140"')}
     ${field("service_date", "Image date", "date", date, `required max="${localDate()}" ${date ? "readonly" : ""}`)}
     ${field("tooth", "Tooth (optional)", "text", "", "maxlength=3")}
     <details class="wide dc-ids"><summary>Source identifiers</summary>${identifiers(x)}</details>
     ${confirm("I checked this image, file identity and assignment to this fictional patient. Save the original and the display copy.")}`;
  }
  function identifiers(x) {
    return facts({
      "Study UID": x.study_uid,
      "Series UID": x.series_uid,
      "SOP instance UID": x.instance_uid,
      "SOP class UID": x.sop_class,
      "Transfer syntax": x.explicit ? "Explicit VR little endian" : "Implicit VR little endian",
      "Original SHA-256": x.file_sha256,
    });
  }
  function choose() {
    const pid = patientId,
      epoch = window.enamelSessionEpoch,
      key = requestId();
    let review = null;
    dialog(
      "Import a DICOM image",
      note(
        `${current().name} · Choose a single-frame IO, DX or CR file up to 5 MiB. Use uncompressed little-endian grayscale pixels.`,
      ) +
        `<label class="wide">DICOM file<input id="dc-file" type="file" accept=".dcm,.dicom,application/dicom" required></label><div class="wide dc-fields" id="dc-preview" aria-live="polite">${notice(caution)}</div>`,
      async (data) => {
        if (!review || review.file !== input.files[0])
          throw Error("Choose a file and review its preview first.");
        const { body, result } = review;
        return api("dicom/import", {
          ...body,
          service_date: data.service_date,
          label: data.label,
          tooth: data.tooth,
          verified_id: data.verified_id,
          digest: result.digest,
          confirm: data.confirm === "on",
          request_id: key,
        });
      },
      "Import image",
      true,
    );
    const input = $("#dc-file"),
      box = $("#dc-preview"),
      modal = $("#dialog");
    const live = () =>
      pid === patientId && epoch === window.enamelSessionEpoch && modal.open && input.isConnected;
    const clear = () => {
      review = null;
      input.value = "";
      box.replaceChildren();
      window.removeEventListener("enamel-logout", clear);
    };
    modal.addEventListener("close", clear, { once: true });
    window.addEventListener("enamel-logout", clear, { once: true });
    input.addEventListener("change", async () => {
      review = null;
      const file = input.files[0];
      $("#form-error").textContent = "";
      box.innerHTML = notice("Reading the file and checking chart identity…");
      try {
        if (!file?.size || file.size > 5 * 1024 * 1024)
          throw Error("Choose one DICOM file up to 5 MiB.");
        const body = { patient_id: pid, content_base64: await readFile(file) };
        if (!live() || file !== input.files[0]) return;
        const result = await api("dicom/preview", body);
        if (!live() || file !== input.files[0]) return;
        box.innerHTML = reviewForm(result);
        review = { file, body, result };
      } catch (e) {
        if (live() && file === input.files[0])
          box.innerHTML = `<div class="wide" role="alert">${notice(e.message)}</div>`;
      }
    });
  }
  action("dc-open", choose);
  action("dc-series", () => go("Imaging", "Image series"));
  const download = (d) =>
    `<a data-document="${d.id}" href="/api/documents/${d.id}/file" data-filename="${esc(d.name)}">Download DICOM</a>`;

  function saved(r) {
    const views = related("dicom_views")
      .filter((v) => v.instance_id === r.id)
      .toReversed();
    if (!views.length) return "";
    return `<details open class="dc-ids"><summary>Saved windows · ${views.length}</summary>${views.map((v) => `<div class="dc-saved"><div><b>${esc(v.label)}</b><small>${v.center} / ${v.width} · ${v.invert ? "Reversed" : "Original polarity"} · ${esc(v.recorded_by.name)}</small></div>${actions(b("Adjust saved view", `dc-window:${r.id}:${v.id}`), b("Compare with initial", `ov-open:${r.display_id}:${v.display_id}`))}</div>`).join("")}</details>`;
  }
  function card(r) {
    const x = r.image,
      d = fileById(r.display_id),
      raw = fileById(r.original_id);
    if (!d || !raw) return notice("The source or display document is unavailable.");
    return `<article class="dc-card"><div class="dc-film"><img data-enamel-image="${d.id}" alt="${esc(d.name)}"></div><div class="dc-meta">
       <h3>${esc(d.name)}</h3><small>${esc(imageLabel(x))} · ${esc(r.service_date)}${d.tooth ? ` · Tooth ${esc(d.tooth)}` : ""}</small>
       ${facts({
         Window: `${x.center} / ${x.width}`,
         "Source size": Math.ceil(x.source_bytes / 1024) + " KiB",
         "Identity check": r.manual_id ? "Manual ID" : "Name & DOB",
         "Imported by": r.recorded_by.name,
       })}
       ${actions(btn("View image", `image-view:${d.id}`, "secondary"), b("Measure", "ov-open:" + d.id), b("Window image", "dc-window:" + r.id), download(raw))}
       <details class="dc-ids"><summary>Study and source details</summary>${identifiers(x)}${facts({ "Display SHA-256": r.display_sha256 })}</details>${saved(r)}</div></article>`;
  }
  let choice = "",
    owner = 0;
  function draw() {
    if (!current()) return notice("Select a patient to see studies.");
    if (owner !== patientId) {
      choice = "";
      owner = patientId;
    }
    const rows = ins().sort((a, b) => b.service_date.localeCompare(a.service_date)),
      groups = new Map();
    for (const r of rows) {
      const x = r.image;
      if (!groups.has(x.study_uid)) groups.set(x.study_uid, []);
      groups.get(x.study_uid).push(r);
    }
    const list = [...groups].sort(([, a], [, b]) =>
      b[0].service_date.localeCompare(a[0].service_date),
    );
    const title = ([uid, rr]) =>
      `${rr[0].image.study_date || rr[0].service_date} · ${[...new Set(rr.map((r) => r.image.modality))].join(", ")} · ${uidTail(uid)}`;
    if (!groups.has(choice)) choice = "";
    return (
      toolbar(
        "DICOM studies",
        `${esc(current().name)} · Source files and linked display copies.`,
        actions(
          rows.length ? b("Open image series", "dc-series") : "",
          canWrite() ? b("Import DICOM", "dc-open", "") : "",
        ),
      ) +
      notice(caution) +
      (rows.length
        ? summary([
            ["Studies", groups.size, "Distinct study IDs"],
            ["Series", new Set(rows.map((r) => r.image.series_uid)).size, "Source series"],
            ["Images", rows.length, "Paired with originals"],
            ["Latest date", list[0][1][0].service_date, "On file"],
          ])
        : panel(
            "No studies yet",
            `<p>Bring a single-frame dental X-ray into this chart. The review checks patient details, series identifiers and pixel format before saving either file.</p>`,
          )) +
      (list.length > 1
        ? `<div class="rcm-filters">${select("dc-study", "Filter by study", [["", "All studies"], ...list.map((pair) => [pair[0], title(pair)])], choice, 'id="dc-study"')}</div>`
        : "") +
      list
        .filter(([k]) => !choice || k === choice)
        .map((pair) =>
          panel(
            esc(title(pair)),
            `<div class="dc-list">${pair[1].map(card).join("")}</div>`,
            actions(
              canWrite() ? b("Arrange study", `is-study:${pair[1][0].id}:arrange`) : "",
              role("admin") ? b("Copy study files", `is-study:${pair[1][0].id}:copy`) : "",
            ),
          ),
        )
        .join("")
    );
  }
  document.addEventListener("change", (event) => {
    if (event.target.id === "dc-study") {
      choice = event.target.value;
      render();
    }
  });
  window.addEventListener("enamel-logout", () => {
    choice = "";
    owner = 0;
  });
  section("Imaging", "Gallery", "DICOM studies", draw, canRead);
})();

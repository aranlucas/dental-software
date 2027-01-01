"use strict";
(() => {
  const { action, role, button: b, actions, notice, note, check, select, dialog } = workspace;
  const writable = () => role("admin", "clinician");
  const doc = (id) => related("documents").find((f) => f.id === Number(id));
  const sameStudy = (id) => {
    const rows = related("dicom_instances");
    const first = rows.find((x) => x.id === +id);
    if (!first) throw Error("Choose a current study.");
    return rows.filter((r) => r.image.study_uid === first.image.study_uid);
  };
  const format = (r) => `${r.service_date} · ${r.image.modality} · ${r.image.bits_stored} bit`;
  function card(r, copy) {
    const d = doc(r.display_id);
    const views = related("dicom_views").filter((v) => v.instance_id === r.id);
    const options = [
      [d.id, "Initial display"],
      ...views.map((v) => [v.display_id, `${v.label} · ${v.center} / ${v.width}`]),
    ];
    return `<div class="is-item" data-study-image="${r.id}">
        <div class="dc-film"><img alt="${esc(d.name)}" data-enamel-image="${d.id}"></div>
        <div class="is-pick">${check("take_" + r.id, d.name, "data-is-take checked")}
        <small>${esc(format(r))}${d.tooth ? ` · Tooth ${esc(d.tooth)}` : ""}</small>
        ${select("file_" + r.id, "Display image", options, d.id, "data-is-display")}
        ${copy ? check("raw_" + r.id, "Include DICOM source and its headers", "data-is-raw") : ""}
        </div>
      </div>`;
  }
  function choose(id, mode) {
    const copy = mode === "copy";
    if (copy ? !role("admin") : !writable()) return;
    const study = sameStudy(id),
      pid = patientId,
      epoch = window.enamelSessionEpoch;
    const groups = new Map();
    for (const r of study) {
      const k = r.image.series_uid;
      if (!groups.has(k)) groups.set(k, []);
      groups.get(k).push(r);
    }
    const rows = [...groups.values()].flat();
    const mounts = window.enamelMounts.list();
    const options = [
      ["auto", "Fit one position per selection"],
      ...mounts.map((m, i) => [String(i), `${m.title} · ${m.labels.length} positions`]),
    ];
    dialog(
      copy ? "Prepare a study copy" : "Arrange a study",
      note(
        `${current().name} · ${study[0].image.study_date || "Undated study"} · ${study.length} images. Choose display copies and adjust the selection for each series.`,
      ) +
        (copy
          ? note(
              "Only checked files carry over to Record copies. Raw DICOM files may include additional patient details. Check their headers before release. No chart sections are selected automatically.",
            )
          : select("mount", "Destination mount", options, "auto", 'class="is-mount"')) +
        `<div class="is-tools wide"><strong id="is-count" role="status"></strong>${actions(b("Select all", "is-pick:all"), b("Clear all", "is-pick:none"))}</div>
       <div id="is-study" class="wide">${[...groups]
         .map(
           ([uid, items], i) => `<section data-study-group="${i}">
         <div class="is-tools"><div><b>Series ${i + 1} · ${items.length} ${items.length === 1 ? "image" : "images"}</b><small>${esc(uid)}</small></div>
         ${actions(b("Select series", `is-pick:all:${i}`), b("Clear series", `is-pick:none:${i}`))}</div>
         ${items.map((r) => card(r, copy)).join("")}</section>`,
         )
         .join("")}</div>` +
        (copy
          ? notice(
              "Select a display image to include its source. The recipient and final selection are reviewed on the next screen.",
            )
          : note(
              "The selected files start in the order shown. Check positions and orientation before saving.",
            )),
      (data) => {
        const chosen = rows.filter((r) => data["take_" + r.id]);
        const ids = chosen.map((r) => +data["file_" + r.id]);
        if (!ids.length) throw Error("Select at least one image.");
        for (const [i, r] of chosen.entries()) {
          if (
            !doc(ids[i]) ||
            (ids[i] !== r.display_id &&
              !related("dicom_views").some(
                (v) => v.instance_id === r.id && v.display_id === ids[i],
              ))
          )
            throw Error("Check each display image against this study.");
          if (copy && data["raw_" + r.id]) ids.push(r.original_id);
        }
        if (copy) {
          if (
            ids.length > 100 ||
            ids.reduce((sum, i) => sum + doc(i).byte_count, 0) > 48 * 1024 * 1024
          )
            throw Error("Select up to 100 files and 48 MiB for a copy.");
        } else if (ids.length > 24) throw Error("Select up to 24 images per mount.");
        const mount = data.mount === "auto" ? null : mounts[+data.mount];
        if (mount && mount.labels.length < ids.length)
          throw Error("Choose a mount with enough positions or select fewer images.");
        const day = chosen
          .map((r) => r.service_date)
          .sort()
          .at(-1);
        setTimeout(() => {
          if (
            epoch !== window.enamelSessionEpoch ||
            pid !== patientId ||
            tab !== "Imaging" ||
            $("#dialog").open
          )
            return;
          try {
            if (copy) window.enamelCopies.files(pid, ids);
            else window.enamelMounts.arrange(pid, ids, day, mount);
          } catch (e) {
            notify(e);
          }
        }, 0);
        return { skipReload: true };
      },
      copy ? "Review selected files" : "Review arrangement",
      true,
    );
    const root = $("#is-study");
    const update = () => {
      $("#form-error").textContent = "";
      let count = 0,
        total = 0,
        n = 0;
      for (const el of root.querySelectorAll("[data-study-image]")) {
        const selected = el.querySelector("[data-is-take]").checked,
          file = el.querySelector("[data-is-display]"),
          raw = el.querySelector("[data-is-raw]");
        file.disabled = !selected;
        if (raw) {
          if (!selected) raw.checked = false;
          raw.disabled = !selected;
        }
        el.classList.toggle("is-off", !selected);
        const img = el.querySelector("img");
        if (img.dataset.enamelImage !== file.value) {
          const replacement = document.createElement("img");
          replacement.dataset.enamelImage = file.value;
          replacement.alt = doc(file.value).name;
          img.replaceWith(replacement);
        }
        if (!selected) continue;
        count++;
        n++;
        total += doc(file.value).byte_count;
        if (raw?.checked) {
          n++;
          const r = rows.find((r) => r.id === +el.dataset.studyImage);
          total += doc(r.original_id).byte_count;
        }
      }
      $("#is-count").textContent = copy
        ? `${n} files · ${(total / 1048576).toFixed(2)} MiB`
        : `${count} of ${rows.length} selected`;
    };
    root.addEventListener("change", update);
    $("#dialog .is-mount")?.addEventListener("change", update);
    update();
  }
  action("is-study", choose);
  action("is-pick", (value, i) => {
    const scope = i === undefined ? $("#is-study") : $(`[data-study-group="${i}"]`);
    if (!scope) return;
    for (const control of scope.querySelectorAll("[data-is-take]"))
      control.checked = value === "all";
    $("#is-study").dispatchEvent(new Event("change"));
  });
  action("is-files", (id) => {
    const s = related("image_series").find((r) => r.id === +id);
    if (!role("admin") || !s || s.status === "void") return;
    const ids = s.slots.filter((r) => r.document_id).map((r) => r.document_id);
    if (!ids.length) throw Error("Choose a series with images.");
    window.enamelCopies.files(patientId, ids);
  });
})();

"use strict";
(() => {
  const { dialog, check, action, note, confirm, byId: get, role } = workspace;
  const latest = (id) => related("image_overlays").findLast((o) => o.document_id === id);
  function selection(series, root) {
    const markups = root.querySelector("[name=marks]").checked;
    const labels = root.querySelector("[name=labels]").checked;
    const files = series.slots.flatMap((slot, i) =>
      !slot.document_id || !root.querySelector(`[name=slot_${i}]`).checked
        ? []
        : [
            {
              slot: i,
              document_id: slot.document_id,
              overlay_id: markups ? latest(slot.document_id)?.id || null : null,
            },
          ],
    );
    if (!files.length) throw Error("Choose one or more assigned positions.");
    return {
      series_id: series.id,
      patient_id: series.patient_id,
      markups,
      labels,
      files,
      confirm: true,
    };
  }
  function stamp(ctx, label, x, y, w, h, font) {
    ctx.save();
    ctx.fillStyle = "#e1f3f0";
    ctx.font = font + "px sans-serif";
    ctx.textBaseline = "middle";
    ctx.fillText(label, x + 12, y + h / 2, w - 24);
    ctx.restore();
  }
  async function renderSheet(series, sel, valid) {
    const cols = series.columns,
      rows = Math.ceil(series.slots.length / cols);
    const size = Math.min(
      1100,
      Math.floor(Math.sqrt(4_300_000 / (cols * rows))),
      Math.floor(7700 / Math.max(cols, rows)),
    );
    const canvas = document.createElement("canvas"),
      small = Math.min(34, Math.max(15, Math.round(size / 26))),
      header = Math.floor(small * 2.4);
    canvas.width = size * cols;
    canvas.height = size * rows + header;
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = "#081b21";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    const status = series.status === "draft" ? "DRAFT" : "Signed";
    stamp(
      ctx,
      `Enamel  /  Series ${series.id}  /  v${series.version} · ${status}  /  Demo only`,
      0,
      0,
      canvas.width,
      header,
      small,
    );
    const captions = Math.round(small * 1.8);
    const position = document.createElement("canvas");
    position.width = size - 14;
    position.height = size - 14 - captions;
    for (let i = 0; i < series.slots.length; i++) {
      const slot = series.slots[i],
        file = sel.files.find((f) => f.slot === i);
      const x = (i % cols) * size,
        y = header + Math.floor(i / cols) * size;
      ctx.fillStyle = file ? "#173338" : "#0e2429";
      ctx.fillRect(x + 2, y + 2, size - 4, size - 4);
      if (!file) {
        stamp(
          ctx,
          `${i + 1}  /  ${slot.document_id ? "Omitted" : "Unassigned"}`,
          x,
          y,
          size,
          captions,
          small,
        );
        continue;
      }
      if (!valid()) return;
      const d = get("documents", file.document_id);
      if (!d || d.patient_id !== series.patient_id)
        throw Error("Select current images for this chart.");
      const url = await window.enamelImages.source(d);
      if (!valid()) return;
      const img = new Image();
      img.src = url;
      await img.decode();
      if (!valid()) return;
      const layer = file.overlay_id ? get("image_overlays", file.overlay_id) : null;
      if (
        file.overlay_id &&
        (!layer || layer.patient_id !== d.patient_id || layer.document_id !== d.id)
      )
        throw Error("Check the selected saved annotations.");
      window.enamelRenderSlot(img, position, slot, layer);
      ctx.drawImage(position, x + 7, y + 7 + captions);
      const legend = [
        i + 1,
        sel.labels ? slot.label : "",
        slot.rotation + "°",
        slot.flip_x ? "Mirrored" : "",
        layer ? "Layer v" + layer.version : "",
      ]
        .filter(Boolean)
        .join(" · ");
      stamp(ctx, legend, x, y, size, captions, small);
    }
    position.width = 0;
    return canvas;
  }
  function open(id) {
    const series = related("image_series").find((s) => s.id === +id);
    if (!series || series.status === "void" || !role("admin", "clinician", "read_only"))
      throw Error("Reopen a current image series.");
    const pid = patientId,
      epoch = window.enamelSessionEpoch;
    let current = null,
      turn = 0,
      timer = null;
    dialog(
      "Export a mounted image",
      note(
        `${series.title} · v${series.version} · ${series.status === "draft" ? "Draft" : "Signed"}. The PNG uses the recorded rotation and mirror settings. Personal and report details are omitted. Check for identifiers already visible in images, labels or markings.`,
      ) +
        `<div class="wide" id="sheet-options"><div class="sheet-grid">${series.slots.map((slot, i) => (slot.document_id ? check("slot_" + i, `${i + 1} · ${slot.label}`, "checked") : "")).join("")}</div>` +
        check("labels", "Show position labels") +
        check("marks", "Include latest saved markings, measurements and annotation text") +
        `<small>Manual references and measurements are unverified. Unsaved edits and display filters are excluded.</small></div>
        <div class="wide" id="sheet-preview" aria-live="polite"></div>` +
        confirm("I checked all positions and the visible details in this fictional preview."),
      async (data) => {
        if (
          !current ||
          !live() ||
          !data.confirm ||
          JSON.stringify(selection(series, options)) !== JSON.stringify(current.selection)
        )
          throw Error("Wait for the current preview and confirm it before saving.");
        const output = current;
        const check = () =>
          live() && output === current && options.querySelectorAll(":checked").length > 0;
        if (window.__TAURI__) {
          const path = await window.__TAURI__.core
            .invoke("save_series_sheet", {
              selection: output.selection,
              contentBase64: output.canvas.toDataURL("image/png").split(",")[1],
              sessionToken: window.enamelSessionToken || null,
            })
            .catch((e) => {
              throw Error(e.message || e);
            });
          if (check()) notify(path ? `Saved to ${path}` : "Save cancelled.");
          return { skipReload: true };
        }
        const blob = await new Promise((resolve) => output.canvas.toBlob(resolve, "image/png"));
        if (!check() || !blob) throw Error("Refresh and review the selected positions.");
        const approved = await api("care/images/sheet", output.selection);
        if (!check()) throw Error("Check the current selection.");
        const url = URL.createObjectURL(blob),
          link = document.createElement("a");
        link.href = url;
        link.download = `enamel-series-${approved.series_id}-v${approved.version}.png`;
        link.click();
        setTimeout(() => URL.revokeObjectURL(url), 1200);
        return { skipReload: true };
      },
      "Download PNG",
      true,
    );
    const modal = $("#dialog"),
      options = $("#sheet-options"),
      target = $("#sheet-preview"),
      ok = $("#fields [name=confirm]");
    const live = () =>
      modal.open &&
      target.isConnected &&
      epoch === window.enamelSessionEpoch &&
      pid === patientId &&
      tab === "Imaging";
    function clear() {
      clearTimeout(timer);
      turn++;
      if (current) current.canvas.width = 0;
      target.replaceChildren();
      current = null;
      ok.checked = false;
      ok.disabled = true;
    }
    const refresh = () => {
      clear();
      const generation = turn;
      const valid = () => live() && generation === turn;
      $("#form-error").textContent = "";
      target.textContent = "Preparing selected positions…";
      timer = setTimeout(async () => {
        try {
          const body = selection(series, options);
          const canvas = await renderSheet(series, body, valid);
          if (!valid() || !canvas) return;
          target.replaceChildren(canvas);
          const size = document.createElement("small");
          const marks = body.files.filter((f) => f.overlay_id).length;
          size.textContent = `${body.files.length} ${body.files.length === 1 ? "image" : "images"} · ${marks} marked · ${canvas.width} × ${canvas.height} pixels`;
          target.append(size);
          current = { canvas, selection: body };
          ok.disabled = false;
        } catch (e) {
          if (valid()) target.textContent = e.message;
        }
      }, 80);
    };
    options.addEventListener("change", refresh);
    modal.addEventListener("close", clear, { once: true });
    refresh();
  }
  action("im-sheet", open);
})();

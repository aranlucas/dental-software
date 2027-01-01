"use strict";
(() => {
  const { role, action, byId: get, dialog, select, check, confirm, requestId } = workspace;
  const range = (label, key, min, max, v) => `<div class="dw-value"><label>${esc(label)}
      <input type="number" step="any" min="${min}" max="${max}" name="${key}" id="dw-${key}" value="${v}" required></label>
      <input type="range" id="dw-${key}-slider" aria-label="${esc(label)} slider" step="1" min="${min}" max="${max}" value="${v}"></div>`;
  function open(id, priorId) {
    const item = get("dicom_instances", id),
      prior = priorId ? get("dicom_views", priorId) : null;
    if (!item || item.patient_id !== patientId || (priorId && prior?.instance_id !== item.id))
      throw Error("Reopen this study for the selected patient.");
    const x = item.image,
      original = get("documents", item.display_id);
    if (!original || original.patient_id !== patientId)
      throw Error("No display image for this patient.");
    const limit = 2 ** x.bits_stored,
      start = prior || x,
      recorded = x.windows.map((p, i) => [String(i), `File ${i + 1} · ${p.center} / ${p.width}`]),
      save = role("admin", "clinician"),
      pid = patientId,
      epoch = window.enamelSessionEpoch,
      abort = new AbortController();
    let view = null,
      pixels = null,
      drag = null,
      frame = null;
    let request = null;
    const options = [
      ["custom", "Custom values"],
      ["default", "Initial display"],
      ["full", "Full sample range"],
      ["observed", "Fit observed values"],
      ...recorded,
      ...(prior ? [["saved", "Saved window"]] : []),
    ];
    dialog(
      "Adjust image window",
      `<div class="dw-layout wide">
        <div class="dw-frame"><div class="dw-title"><b>${esc(current().name)}</b><span>${esc(item.service_date)} · ${x.bits_stored} bits</span></div>
        <div class="dw-screen"><canvas id="dw-canvas" tabindex="0" aria-label="Window preview. Drag to change width and center or use the value fields."></canvas>
        <span role="status" id="dw-status">Opening original samples…</span></div>
        <p id="dw-probe">Move over a pixel to read its stored value.</p></div>
        <div class="dw-tools"><strong>${esc(original.name)}</strong>
        ${select("preset", "Grayscale window", options, prior ? "saved" : "default", 'id="dw-preset"')}
        <canvas id="dw-histogram" width="512" height="108" role="img" aria-label="Stored sample frequency and selected range"></canvas>
        <div id="dw-span"></div>
        ${range("Window center", "center", -1000000, 1000000, start.center)}
        ${range("Window width", "width", 1, 1000000, start.width)}
        ${check("invert", "Reverse display polarity", `id="dw-invert" ${prior?.invert ? "checked" : ""}`)}
        <small>Drag right to widen the window and up to increase its center. Display only. Source values stay unchanged.</small>
        </div>
      </div>` +
        (save
          ? field(
              "label",
              "New view name",
              "text",
              prior ? prior.label + " revision" : "",
              'required maxlength="140"',
            ) + confirm("Save this window as a separate image for this fictional patient.")
          : ""),
      async (data) => {
        if (!save) return { skipReload: true };
        if (!view) throw Error("Wait for the source pixels to load.");
        const settings = params();
        const body = {
          patient_id: pid,
          instance_id: item.id,
          file_sha256: x.file_sha256,
          ...settings,
          label: data.label,
          confirm: data.confirm === "on",
        };
        const signature = JSON.stringify(body);
        if (!request || request.signature !== signature) request = { signature, key: requestId() };
        return api("dicom/view", { ...body, request_id: request.key });
      },
      save ? "Save window" : "Done",
      true,
    );
    const modal = $("#dialog"),
      canvas = $("#dw-canvas"),
      status = $("#dw-status"),
      hist = $("#dw-histogram"),
      preset = $("#dw-preset"),
      probe = $("#dw-probe"),
      toggle = $("#dw-invert");
    modal.classList.add("dc-adjust");
    const ctx = canvas.getContext("2d");
    const fields = ["center", "width"];
    const values = Object.fromEntries(fields.map((k) => [k, $("#dw-" + k)]));
    const sliders = Object.fromEntries(fields.map((k) => [k, $("#dw-" + k + "-slider")]));
    const live = () =>
      !abort.signal.aborted &&
      epoch === window.enamelSessionEpoch &&
      pid === patientId &&
      modal.open &&
      canvas.isConnected;
    const params = () => ({
      width: values.width.valueAsNumber,
      center: values.center.valueAsNumber,
      invert: toggle.checked,
    });
    function release() {
      abort.abort();
      modal.classList.remove("dc-adjust");
      if (frame) cancelAnimationFrame(frame);
      view = null;
      pixels = null;
      canvas.width = hist.width = 0;
      window.removeEventListener("enamel-logout", release);
      window.removeEventListener("enamel-image-context", release);
      if (modal.open && canvas.isConnected) modal.close();
    }
    modal.addEventListener("close", release, { once: true });
    window.addEventListener("enamel-logout", release, { once: true });
    window.addEventListener("enamel-image-context", release, { once: true });
    function chart({ center, width }) {
      const g = hist.getContext("2d"),
        h = hist.height,
        w = hist.width;
      g.fillStyle = "#102d33";
      g.fillRect(0, 0, w, h);
      g.fillStyle = "#316361";
      g.fillRect(((center - width / 2) * w) / limit, 0, (width * w) / limit, h);
      g.fillStyle = "#cff5e7";
      const height = Math.log1p(Math.max(...view.bins));
      view.bins.forEach((n, i) => {
        if (n) g.fillRect(i * 2, h, 2, -Math.max(1, ((h - 8) * Math.log1p(n)) / height));
      });
      g.fillStyle = "#fbc985";
      g.fillRect((center * w) / limit - 1, 0, 2, h);
    }
    function paint() {
      frame = null;
      if (!view || !live()) return;
      if (!values.center.validity.valid || !values.width.validity.valid) {
        status.textContent = "Check the window values.";
        status.hidden = false;
        return;
      }
      const p = params();
      dicomWindow.paint(view, x.photometric === "MONOCHROME1", p, pixels.data);
      ctx.putImageData(pixels, 0, 0);
      chart(p);
      status.hidden = true;
      canvas.dataset.ready = "true";
      for (const key of fields) {
        const input = sliders[key];
        input.min = key === "width" ? 1 : Math.min(0, Math.floor(p.center));
        input.max = Math.max(limit, Math.ceil(p[key]));
        input.value = p[key];
      }
    }
    function schedule() {
      if (!frame) frame = requestAnimationFrame(paint);
    }
    function set(p) {
      for (const k of fields) values[k].value = p[k];
      toggle.checked = !!p.invert;
      schedule();
    }
    for (const key of fields) {
      values[key].addEventListener("input", () => {
        preset.value = "custom";
        schedule();
      });
      sliders[key].addEventListener("input", () => {
        values[key].value = sliders[key].value;
        preset.value = "custom";
        schedule();
      });
    }
    toggle.addEventListener("change", () => {
      preset.value = "custom";
      schedule();
    });
    preset.addEventListener("change", () => {
      if (!view || preset.value === "custom") return;
      const choices = {
        default: x,
        saved: prior,
        full: dicomWindow.stretch(0, limit - 1),
        observed: dicomWindow.stretch(view.low, view.high),
      };
      set(choices[preset.value] || x.windows[+preset.value]);
    });
    canvas.addEventListener("pointerdown", (e) => {
      if (!view || e.button !== 0 || !values.width.validity.valid || !values.center.validity.valid)
        return;
      drag = { ...params(), x: e.clientX, y: e.clientY, id: e.pointerId };
      canvas.setPointerCapture(e.pointerId);
    });
    canvas.addEventListener("pointermove", (e) => {
      if (!live() || !view) return;
      const rect = canvas.getBoundingClientRect();
      const col = Math.floor(((e.clientX - rect.left) * x.columns) / rect.width),
        row = Math.floor(((e.clientY - rect.top) * x.rows) / rect.height);
      if (col >= 0 && col < x.columns && row >= 0 && row < x.rows) {
        probe.textContent = `Column ${col + 1} · Row ${row + 1} · Stored value ${view.samples[row * x.columns + col]}`;
      }
      if (drag && drag.id === e.pointerId) {
        preset.value = "custom";
        set({
          ...drag,
          width: Math.round(
            Math.min(
              1000000,
              Math.max(1, drag.width + (limit * (e.clientX - drag.x)) / rect.width),
            ),
          ),
          center: Math.round(
            Math.min(
              1000000,
              Math.max(-1000000, drag.center - (limit * (e.clientY - drag.y)) / rect.height),
            ),
          ),
        });
      }
    });
    canvas.addEventListener("lostpointercapture", () => {
      drag = null;
    });
    canvas.addEventListener("keydown", (e) => {
      if (!["ArrowUp", "ArrowDown", "ArrowRight", "ArrowLeft"].includes(e.key) || !view) return;
      e.preventDefault();
      const p = params(),
        by = e.shiftKey ? 1 : Math.max(1, Math.floor(limit / 100));
      if (!Number.isFinite(p.width) || !Number.isFinite(p.center)) return;
      const step = ["ArrowUp", "ArrowRight"].includes(e.key) ? by : -by;
      if (["ArrowUp", "ArrowDown"].includes(e.key))
        p.center = Math.min(1000000, Math.max(-1000000, p.center + step));
      else p.width = Math.min(1000000, Math.max(1, p.width + step));
      preset.value = "custom";
      set(p);
    });
    preset.disabled = true;
    (async () => {
      try {
        const response = await fetch(`/api/dicom/${pid}/${item.id}/samples`, {
          signal: abort.signal,
        });
        if (!response.ok) throw Error("The source samples could not be verified or opened.");
        const bytes = await response.arrayBuffer();
        if (!live()) return;
        view = dicomWindow.read(x, bytes);
        canvas.width = x.columns;
        canvas.height = x.rows;
        pixels = ctx.createImageData(x.columns, x.rows);
        $("#dw-span").textContent =
          `Stored range ${view.low}–${view.high} · ${x.columns} × ${x.rows}`;
        preset.disabled = false;
        paint();
      } catch (e) {
        if (live()) {
          status.textContent = e.message;
          status.hidden = false;
        }
      }
    })();
  }
  action("dc-window", open);
})();

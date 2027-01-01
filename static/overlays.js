"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    paper,
    actions,
    confirm,
    note,
    notice,
    requestId,
  } = workspace;
  const G = imageGeometry,
    allowed = () => role("admin", "clinician", "read_only"),
    write = () => role("admin", "clinician");
  const images = () =>
    related("documents")
      .filter((d) => ["image/png", "image/jpeg"].includes(d.media_type))
      .toReversed();
  const doc = (id) => images().find((d) => d.id === +id);
  const history = (id) => related("image_overlays").filter((x) => x.document_id === id);
  const latest = (id) => history(id).at(-1);
  const colors = { gold: "#ffdb56", aqua: "#52f6e7", rose: "#ff919c", white: "#fff" };
  const tools = {
    pan: ["Pan", "Drag to move the image. Use the wheel over a pane to zoom."],
    distance: ["Distance", "Choose two endpoints on the original."],
    path: ["Path", "Select consecutive points, then finish the path."],
    angle: ["Angle", "Choose an endpoint, the vertex and another endpoint."],
    pin: ["Label", "Choose a point for a label."],
    arrow: ["Arrow", "Select the tail and then the tip."],
    reference: ["Set scale", "Choose both ends of a known reference on this image."],
  };
  const buffers = new Map(),
    choices = new Map();
  let focusedPatient = 0,
    linked = true,
    active = 0,
    tool = "pan",
    color = "gold",
    drag,
    renderNumber = 0;
  const raw = (record) => ({
    marks: structuredClone(record?.request.marks || []),
    reference: structuredClone(record?.reference || null),
  });
  function pane(id) {
    const d = doc(id);
    if (!d) return null;
    const recent = latest(d.id),
      prior = buffers.get(d.id);
    if (prior && (prior.dirty || prior.previous_id === (recent?.id || null))) return prior;
    const v = {
      id: d.id,
      pid: patientId,
      previous_id: recent?.id || null,
      documentRevision: d.revision || 1,
      layer: raw(recent),
      dirty: false,
      undo: [],
      redo: [],
      view: prior?.view || G.neutral(),
      points: [],
      show: true,
      brightness: 100,
      contrast: 100,
      invert: false,
      gray: false,
      loading: true,
    };
    buffers.set(id, v);
    return v;
  }
  const ids = () => choices.get(patientId) || [];
  const selected = (i) => pane(ids()[i]);
  const currentPane = () => selected(active);
  const canvas = (i) => document.querySelector(`canvas[data-ov-canvas="${i}"]`);
  const attached = () => !!$("#ov-board") && focusedPatient === patientId;
  function requireImage(edit = false) {
    const v = currentPane();
    if (!attached() || !v || !v.image || v.loading) throw Error("Wait for this image to load.");
    if (edit && !write()) throw Error("Clinical access is required to change images.");
    return v;
  }
  const size = (v) => ({ width: v.image.naturalWidth, height: v.image.naturalHeight });
  const value = (v, m) => G.value(m, size(v), v.layer.reference);
  const heading = (v, m) => [m.label || "", G.label(value(v, m))].filter(Boolean).join(" · ");
  function details(v) {
    const ref = v.layer.reference;
    return (
      (ref
        ? `Manual scale · ${ref.length_mm} mm across ${G.distance(...ref.points, size(v)).toFixed(1)} source px`
        : "Source pixels · no scale") +
      ` · ${size(v).width} × ${size(v).height} · ${v.view.zoom.toFixed(2)}× · ${v.view.rotation}°${v.view.mirror ? " · Mirrored" : ""}`
    );
  }
  const chooseBtn = (label, cmd, on) => b(label, cmd, "secondary", `aria-pressed="${on}"`);
  function controls() {
    const v = currentPane();
    if (!v?.image || v.loading) return notice("Opening the selected image…");
    const options = Object.entries(tools)
      .filter(([name]) => write() || name === "pan")
      .map(([name, [label]]) => chooseBtn(label, `ov-tool:${name}`, tool === name))
      .join("");
    return `<div class="ov-tools">${options}${write() ? select("ov_color", "Color", Object.keys(colors), color, 'id="ov-color"') : ""}${ids()[1] ? chooseBtn("Link views", "ov-link", linked) : ""}</div><div class="ov-status"><span>${esc(tools[tool][1])} ${v.points.length ? `${v.points.length} points selected` : ""}</span>${actions(v.points.length ? b("Cancel points", "ov-cancel") : "", tool === "path" && v.points.length > 1 ? b("Finish path", "ov-finish", "") : "")}</div>`;
  }
  function inspector() {
    const v = currentPane();
    if (!v?.image || v.loading) return "";
    const d = doc(v.id),
      rc = latest(v.id),
      previous = history(v.id);
    const list = v.layer.marks.map((m, i) =>
      row([
        `<b>${i + 1}</b> · ${esc(tools[m.kind][0])}`,
        esc(m.label || "—"),
        esc(G.label(value(v, m)) || "—"),
        write() ? actions(b("Edit label", `ov-name:${i}`), b("Remove", `ov-drop:${i}`)) : "",
      ]),
    );
    const stale = v.documentRevision !== d.revision || v.previous_id !== (rc?.id || null);
    const alerts = stale
      ? notice(
          "A later image or overlay version exists. Export unsaved readings and reload the latest version before editing.",
        )
      : "";
    const versions = previous.length
      ? `<details class="work-details"><summary>Saved overlays · ${previous.length}</summary>${table(
          ["Version", "Recorded by", "Reason", ""],
          previous
            .toReversed()
            .map((x) =>
              row([
                `${x.version} · ${esc(date(x.created_at))}`,
                esc(x.recorded_by?.name),
                esc(x.note),
                actions(
                  b("Preview", `ov-preview:${x.id}`),
                  write() ? b("Use version", `ov-use:${x.id}`) : "",
                ),
              ]),
            ),
        )}</details>`
      : "";
    return panel(
      `${esc(d.name)} · ${v.dirty ? "Unsaved marks" : rc ? "Overlay v" + rc.version : "Original"}`,
      alerts +
        `<div class="ov-settings">${["brightness", "contrast"].map((k) => `<label>${k === "brightness" ? "Brightness" : "Contrast"}<input type="range" min="20" max="240" step="5" value="${v[k]}" data-ov-range="${k}"></label>`).join("")}${chooseBtn("Invert", "ov-invert", v.invert)}${chooseBtn("Grayscale", "ov-gray", v.gray)}${chooseBtn("Show marks", "ov-show", v.show)}${b("Reset view", "ov-reset")}</div>` +
        (list.length
          ? table(["Mark", "Label", "Reading", ""], list)
          : notice("This image has no marks.")) +
        versions,
      actions(
        write() && v.layer.reference ? b("Remove scale", "ov-clear-scale") : "",
        v.dirty || stale ? b("Reload latest", "ov-revert") : "",
        write() && v.dirty && !stale ? b("Save overlay", "ov-save", "") : "",
      ),
    );
  }
  function paneHtml(i) {
    const v = selected(i);
    const fileChoices = images().map((d) => [
      d.id,
      `${d.name} · #${d.id}${d.tooth ? ` · Tooth ${d.tooth}` : ""}`,
    ]);
    const options =
      i === 0
        ? fileChoices
        : [["", "No comparison"], ...fileChoices.filter(([key]) => key !== ids()[0])];
    const combo = select(
      "ov_file_" + i,
      i === 0 ? "Original image" : "Comparison image",
      options,
      v?.id || "",
      `data-ov-file="${i}"`,
    );
    return v
      ? `<section data-ov-pane="${i}" class="ov-pane ${active === i ? "ov-focused" : ""}"><div class="ov-bar">${combo}${chooseBtn(i === 0 ? "Left" : "Right", `ov-focus:${i}`, active === i)}</div><canvas tabindex="0" data-ov-canvas="${i}" aria-label="${i === 0 ? "Primary" : "Comparison"} image surface"></canvas><div class="ov-meta">Opening…</div></section>`
      : combo;
  }
  function page() {
    if (!current()) return notice("Choose a patient to review images.");
    const photos = images();
    if (!photos.length)
      return (
        toolbar("Compare & measure", esc(current().name), b("Open documents", "ov-files")) +
        notice("Import a PNG or JPEG to use this viewer.")
      );
    if (focusedPatient !== patientId) {
      for (const v of buffers.values())
        if (v.pid !== patientId) {
          v.image = null;
          v.loading = true;
          v.points = [];
        }
      focusedPatient = patientId;
      active = 0;
      drag = null;
      tool = "pan";
    }
    if (!doc(ids()[0])) choices.set(patientId, [photos[0].id, null]);
    if (!selected(active)) active = 0;
    const generation = ++renderNumber;
    const dual = !!ids()[1];
    for (const [id, item] of buffers)
      if (!ids().includes(id)) {
        item.image = null;
        item.loading = true;
        if (!item.dirty) buffers.delete(id);
      }
    const work = toolbar(
      "Compare & measure",
      `${esc(current().name)} · Only for fictional images. Manual references are unverified.`,
      actions(b("Print view", "ov-print"), b("Export PNG", "ov-export")),
    );
    const body = `<div id="ov-board">${dual ? "" : `<div class="ov-single">${paneHtml(1)}</div>`}<div id="ov-tools">${controls()}</div><div class="ov-view ${dual ? "ov-both" : ""}">${paneHtml(0)}${dual ? paneHtml(1) : ""}</div><div class="ov-actions">${actions(b("Zoom out", "ov-zoom:out"), b("Fit", "ov-fit"), b("Zoom in", "ov-zoom:in"), b("Rotate", "ov-rotate"), b("Mirror", "ov-mirror"), write() ? b("Undo", "ov-undo") : "", write() ? b("Redo", "ov-redo") : "")}</div><div id="ov-editor">${inspector()}</div></div>`;
    queueMicrotask(() => connect(generation));
    return work + body;
  }
  section("Imaging", "Gallery", "Compare & measure", page, allowed);
  action("ov-files", () => go("Imaging", "Documents"));
  action("ov-open", (id, compare) => {
    if (!doc(id) || (compare && (!doc(compare) || +compare === +id)))
      throw Error("Reopen images for this patient.");
    choices.set(patientId, [+id, compare ? +compare : null]);
    active = 0;
    go("Imaging", "Compare & measure");
  });
  function markPath(ctx, coords, text, kind, stroke, ratio, occupied = []) {
    if (!coords.length) return;
    ctx.save();
    ctx.scale(ratio, ratio);
    const p = coords.map((p) => ({ x: p.x / ratio, y: p.y / ratio }));
    ctx.lineWidth = 2.1;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.strokeStyle = ctx.fillStyle = stroke;
    if (kind === "reference") ctx.setLineDash([7, 4]);
    ctx.beginPath();
    ctx.moveTo(p[0].x, p[0].y);
    p.slice(1).forEach((n) => ctx.lineTo(n.x, n.y));
    ctx.stroke();
    ctx.setLineDash([]);
    for (const a of p) {
      ctx.beginPath();
      ctx.arc(a.x, a.y, 3.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.save();
      ctx.lineWidth = 1;
      ctx.strokeStyle = "#121c1c";
      ctx.stroke();
      ctx.restore();
    }
    if (kind === "arrow" && p.length === 2) {
      const a = p[1],
        angle = Math.atan2(a.y - p[0].y, a.x - p[0].x);
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      for (const d of [-0.47, 0.47])
        ctx.lineTo(a.x - 16 * Math.cos(angle + d), a.y - 16 * Math.sin(angle + d));
      ctx.closePath();
      ctx.fill();
    }
    if (text) {
      const anchor = kind === "angle" ? p[1] || p[0] : p.at(-1);
      ctx.font = "600 12px system-ui";
      ctx.textBaseline = "middle";
      const max = ctx.canvas.width / ratio,
        high = ctx.canvas.height / ratio;
      if (anchor.x < 0 || anchor.x > max || anchor.y < 0 || anchor.y > high) {
        ctx.restore();
        return;
      }
      const shown = text.length > 36 ? text.slice(0, 34) + "…" : text;
      const w = Math.min(Math.max(8, max - 10), ctx.measureText(shown).width + 13);
      const positions = [
        [anchor.x + 7, anchor.y - 24],
        [anchor.x + 7, anchor.y + 6],
        [anchor.x - w - 7, anchor.y - 24],
        [anchor.x - w - 7, anchor.y + 6],
      ].map(([x, y]) => ({
        x: Math.max(4, Math.min(x, max - w - 5)),
        y: Math.max(3, Math.min(y, high - 25)),
        w,
      }));
      const { x, y } =
        positions.find((p) =>
          occupied.every(
            (a) => a.x + a.w + 3 < p.x || p.x + p.w + 3 < a.x || a.y + 25 < p.y || p.y + 25 < a.y,
          ),
        ) || positions[0];
      occupied.push({ x, y, w });
      ctx.fillStyle = "rgba(9,21,20,.9)";
      ctx.fillRect(x, y, w, 22);
      ctx.fillStyle = stroke;
      ctx.fillText(shown, x + 6, y + 11, w - 10);
    }
    ctx.restore();
  }
  function paint(v, el, ratio) {
    const w = el.width,
      h = el.height,
      img = v.image;
    const map = G.mapping({ width: w, height: h }, size(v), v.view);
    const ctx = el.getContext("2d");
    ctx.fillStyle = "#14201f";
    ctx.fillRect(0, 0, w, h);
    ctx.save();
    map.transform(ctx);
    if ("filter" in ctx)
      ctx.filter = `brightness(${v.brightness}%) contrast(${v.contrast}%) invert(${v.invert ? 1 : 0}) grayscale(${v.gray ? 1 : 0})`;
    ctx.drawImage(img, 0, 0, img.naturalWidth, img.naturalHeight);
    ctx.restore();
    if (!("filter" in ctx) && (v.gray || v.invert || v.brightness !== 100 || v.contrast !== 100)) {
      const pixels = ctx.getImageData(0, 0, w, h),
        a = pixels.data;
      const channel = (x) => {
        const y = (((x * v.brightness) / 100 - 127.5) * v.contrast) / 100 + 127.5;
        return v.invert ? 255 - y : y;
      };
      for (let i = 0; i < a.length; i += 4) {
        const mono = a[i] * 0.2126 + a[i + 1] * 0.7152 + a[i + 2] * 0.0722;
        for (let j = 0; j < 3; j++) a[i + j] = channel(v.gray ? mono : a[i + j]);
      }
      ctx.putImageData(pixels, 0, 0);
    }
    if (v.show) {
      const ref = v.layer.reference,
        occupied = [];
      if (ref)
        markPath(
          ctx,
          ref.points.map(map.apply),
          `Ref ${ref.length_mm} mm`,
          "reference",
          "#e0f9ff",
          ratio,
          occupied,
        );
      v.layer.marks.forEach((m, i) =>
        markPath(
          ctx,
          m.points.map(map.apply),
          [`#${i + 1}`, heading(v, m)].filter(Boolean).join(" · "),
          m.kind,
          colors[m.color],
          ratio,
          occupied,
        ),
      );
    }
    if (v.points.length) markPath(ctx, v.points.map(map.apply), "", tool, colors[color], ratio);
    return map;
  }

  // A sheet uses the report's orientation and the selected saved overlay.
  // Ignore active viewport transforms and uncommitted editing buffers.
  window.enamelRenderSlot = (image, canvas, slot, overlay) => {
    if (
      overlay &&
      (overlay.request.width !== image.naturalWidth ||
        overlay.request.height !== image.naturalHeight)
    )
      throw Error("Saved marks do not match the image dimensions.");
    const view = { ...G.neutral(), rotation: slot.rotation, mirror: slot.flip_x };
    paint(
      {
        image,
        layer: raw(overlay),
        show: !!overlay,
        view,
        points: [],
        brightness: 100,
        contrast: 100,
        gray: false,
        invert: false,
      },
      canvas,
      Math.max(0.85, canvas.width / 690),
    );
  };
  function renderPane(i) {
    const el = canvas(i),
      v = selected(i);
    if (!el || !v?.image || v.loading) return;
    const pixel = Math.min(2, window.devicePixelRatio || 1);
    el.width = Math.max(1, Math.round(el.clientWidth * pixel));
    el.height = Math.max(1, Math.round(el.clientHeight * pixel));
    v.map = paint(v, el, pixel);
    el.parentNode.querySelector(".ov-meta").textContent = details(v);
    el.dataset.ready = "yes";
    el.style.cursor = tool === "pan" ? "grab" : "crosshair";
  }
  function update(inspect = true) {
    if (!attached()) return;
    const pane = currentPane();
    document.querySelectorAll("[data-ov-pane]").forEach((el) => {
      const here = +el.dataset.ovPane === active;
      el.classList.toggle("ov-focused", here);
      el.querySelector('[data-work^="ov-focus:"]').setAttribute("aria-pressed", String(here));
    });
    $("#ov-tools").innerHTML = controls();
    if (inspect) $("#ov-editor").innerHTML = inspector();
    if (pane) renderPane(active);
  }
  const resize = new ResizeObserver((entries) => {
    entries.forEach((e) => {
      if (e.target.isConnected && attached()) renderPane(+e.target.dataset.ovCanvas);
    });
  });
  async function attach(i, el, v, generation) {
    const pid = patientId,
      epoch = window.enamelSessionEpoch;
    try {
      const source = await window.enamelImages.source(doc(v.id)),
        image = new Image();
      image.src = source;
      await image.decode();
      if (
        !el.isConnected ||
        generation !== renderNumber ||
        epoch !== window.enamelSessionEpoch ||
        pid !== patientId
      )
        return;
      const prior = latest(v.id);
      if (prior && (prior.width !== image.naturalWidth || prior.height !== image.naturalHeight))
        throw Error("Original dimensions differ from the stored overlay.");
      v.image = image;
      v.loading = false;
      resize.observe(el);
      renderPane(i);
      if (i === active) update();
    } catch (error) {
      if (el.isConnected && epoch === window.enamelSessionEpoch) {
        el.parentNode.querySelector(".ov-meta").textContent =
          error.message || "Image not available";
        if (i === active)
          $("#ov-tools").innerHTML = notice("Unable to load that image. Try another original.");
      }
    }
  }
  function connect(generation) {
    resize.disconnect();
    if (!attached() || generation !== renderNumber) return;
    for (const i of [0, 1]) {
      const el = canvas(i),
        v = selected(i);
      if (el && v) attach(i, el, v, generation);
    }
  }
  function activate(i) {
    if (active === i) return;
    currentPane().points = [];
    active = i;
    update();
  }
  function paired(fn) {
    const v = requireImage();
    fn(v);
    if (linked && selected(1 - active)) {
      const other = selected(1 - active);
      other.view = { ...v.view };
      renderPane(1 - active);
    }
    renderPane(active);
  }
  function snapshot(v, layer) {
    v.undo.push(v.layer);
    if (v.undo.length > 100) v.undo.shift();
    v.redo = [];
    v.layer = layer;
    v.dirty = true;
    v.points = [];
    v.show = true;
    update();
  }
  function addMark(v, m) {
    if (v.layer.marks.length >= 60) throw Error("Use up to 60 marks.");
    if (["angle", "path", "distance"].includes(m.kind) && !value(v, m))
      throw Error("Select distinct points.");
    snapshot(v, { ...v.layer, marks: [...v.layer.marks, m] });
  }
  function finish(v) {
    const points = v.points;
    if (tool === "path" && points.length < 2) throw Error("Select at least two points.");
    if (tool === "reference") {
      if (G.distance(points[0], points[1], size(v)) < 1) {
        v.points = [];
        update();
        throw Error("Select a reference at least one pixel long.");
      }
      v.points = [];
      update();
      dialog(
        "Set a manual reference",
        note(
          "This scale belongs to the selected image. Changing it recalculates displayed lengths on the working copy. Use fictional examples only.",
        ) +
          field(
            "length",
            "Known length in mm",
            "number",
            "",
            "required min=0.01 max=1000 step=0.01",
          ) +
          confirm("I reviewed both endpoints and the reference length."),
        (d) => {
          snapshot(v, { ...v.layer, reference: { length_mm: +d.length, points } });
          tool = "distance";
          update();
          return { skipReload: true };
        },
        "Apply scale",
      );
      return;
    }
    const mark = { kind: tool, points, color, label: "" };
    if (tool === "pin") {
      v.points = [];
      update();
      dialog(
        "Label this point",
        field("title", "Label text", "text", "", "required maxlength=160"),
        (d) => {
          addMark(v, { ...mark, label: d.title.trim() });
          return { skipReload: true };
        },
        "Add label",
      );
      return;
    }
    addMark(v, mark);
  }
  function location(el, event) {
    const r = el.getBoundingClientRect();
    return {
      x: ((event.clientX - r.left) * el.width) / r.width,
      y: ((event.clientY - r.top) * el.height) / r.height,
    };
  }
  document.addEventListener("pointerdown", (e) => {
    const el = e.target.closest("[data-ov-canvas]");
    if (!el || e.button !== 0 || !e.isPrimary || !el.dataset.ready) return;
    try {
      activate(+el.dataset.ovCanvas);
      notify("");
      const v = requireImage(tool !== "pan"),
        pos = location(el, e);
      if (tool === "pan") {
        el.setPointerCapture(e.pointerId);
        drag = { start: pos, map: v.map, el, pointer: e.pointerId };
        return;
      }
      const point = v.map.reverse(pos);
      if (!point) throw Error("Choose a point within the image.");
      if (v.points.length && G.distance(v.points.at(-1), point, size(v)) < 0.01)
        throw Error("Separate adjacent points.");
      if (v.points.length >= 48) throw Error("Finish this path before starting another.");
      v.points.push(point);
      if (v.points.length === { pin: 1, arrow: 2, angle: 3, distance: 2, reference: 2 }[tool])
        finish(v);
      else update(false);
    } catch (error) {
      notify(error);
    }
  });
  document.addEventListener("pointermove", (e) => {
    if (!drag || drag.el !== e.target || drag.pointer !== e.pointerId || !attached()) return;
    const p = location(e.target, e);
    paired((v) => {
      v.view = drag.map.center(drag.start, p);
    });
  });
  for (const type of ["lostpointercapture", "pointerup", "pointercancel"])
    document.addEventListener(type, () => {
      drag = null;
    });
  document.addEventListener(
    "wheel",
    (e) => {
      const el = e.target.closest("[data-ov-canvas]");
      if (!el?.dataset.ready || e.ctrlKey) return;
      e.preventDefault();
      activate(+el.dataset.ovCanvas);
      paired((v) => {
        v.view = v.map.zoomAt(location(el, e), v.view.zoom * (e.deltaY < 0 ? 1.15 : 1 / 1.15));
      });
    },
    { passive: false },
  );
  document.addEventListener("change", (e) => {
    if (e.target.id === "ov-color") {
      color = e.target.value;
      return;
    }
    if (!e.target.hasAttribute("data-ov-file")) return;
    const next = [...ids()],
      i = +e.target.dataset.ovFile;
    next[i] = +e.target.value || null;
    if (next[0] === next[1]) next[1] = null;
    const v = selected(i);
    if (v) v.points = [];
    choices.set(patientId, next);
    active = next[i] ? i : 0;
    if (linked && next[1]) selected(i).view = { ...selected(1 - i).view };
    drag = null;
    render();
  });
  document.addEventListener("input", (e) => {
    if (!e.target.hasAttribute("data-ov-range")) return;
    const v = requireImage();
    v[e.target.dataset.ovRange] = +e.target.value;
    renderPane(active);
  });
  action("ov-tool", (name) => {
    const v = requireImage(name !== "pan");
    tool = name;
    v.points = [];
    v.show = true;
    update();
  });
  action("ov-link", () => {
    linked = !linked;
    paired(() => {});
    update(false);
  });
  action("ov-focus", (i) => activate(+i));
  action("ov-cancel", () => {
    requireImage().points = [];
    update(false);
  });
  action("ov-finish", () => finish(requireImage(true)));
  action("ov-zoom", (dir) =>
    paired((v) => {
      const el = canvas(active);
      v.view = v.map.zoomAt(
        { x: el.width / 2, y: el.height / 2 },
        v.view.zoom * (dir === "in" ? 1.4 : 1 / 1.4),
      );
    }),
  );
  action("ov-fit", () =>
    paired((v) => {
      v.view = { ...v.view, cx: 0.5, cy: 0.5, zoom: 1 };
    }),
  );
  action("ov-rotate", () =>
    paired((v) => {
      v.view.rotation = (v.view.rotation + 90) % 360;
    }),
  );
  action("ov-mirror", () =>
    paired((v) => {
      v.view.mirror = !v.view.mirror;
    }),
  );
  for (const flag of ["invert", "gray", "show"])
    action("ov-" + flag, () => {
      const v = requireImage();
      v[flag] = !v[flag];
      update();
    });
  action("ov-reset", () => {
    paired((v) => {
      v.view = G.neutral();
      v.brightness = v.contrast = 100;
      v.invert = v.gray = false;
      v.show = true;
      v.points = [];
    });
    update();
  });
  for (const key of ["undo", "redo"])
    action("ov-" + key, () => {
      const v = requireImage(true),
        from = v[key];
      if (v.points.length) {
        v.points.pop();
        update(false);
        return;
      }
      if (!from.length) return;
      v[key === "undo" ? "redo" : "undo"].push(v.layer);
      v.layer = from.pop();
      v.dirty = JSON.stringify(v.layer) !== JSON.stringify(raw(latest(v.id)));
      update();
    });
  action("ov-clear-scale", () => {
    const v = requireImage(true);
    snapshot(v, { ...v.layer, reference: null });
  });
  action("ov-drop", (i) => {
    const v = requireImage(true);
    snapshot(v, { ...v.layer, marks: v.layer.marks.filter((_, j) => j !== +i) });
  });
  action("ov-name", (i) => {
    const v = requireImage(true),
      m = v.layer.marks[+i];
    dialog(
      "Edit label",
      field(
        "label",
        "Label text",
        "text",
        m.label,
        `maxlength="160" ${m.kind === "pin" ? "required" : ""}`,
      ),
      (d) => {
        snapshot(v, {
          ...v.layer,
          marks: v.layer.marks.map((m, j) => (j === +i ? { ...m, label: d.label.trim() } : m)),
        });
        return { skipReload: true };
      },
      "Apply label",
    );
  });
  action("ov-revert", () => {
    const v = requireImage();
    dialog(
      "Reload latest",
      note("Unsaved marks for this image will be discarded. Other image drafts are unaffected.") +
        confirm("Discard changes to this image."),
      () => {
        buffers.delete(v.id);
      },
      "Reload latest",
    );
  });
  function ready() {
    const v = requireImage();
    if (v.points.length) throw Error("Finish drawing or cancel the selected points first.");
    return v;
  }
  action("ov-save", () => {
    const v = ready();
    if (!write() || !v.dirty) throw Error("Make a change before saving.");
    const key = requestId(),
      d = doc(v.id);
    dialog(
      "Save overlay version",
      note(`${current().name} · ${d.name} · ${v.layer.marks.length} marks · ${details(v)}`) +
        note(
          "This preserves the reference, marks and labels. Zoom and display filters are temporary. The original file is unchanged.",
        ) +
        field("note", "Reason or description", "textarea", "", "required") +
        confirm("I reviewed these fictional marks and any manually entered scale."),
      async (data) => {
        const epoch = window.enamelSessionEpoch;
        const saved = await api("care/images/overlays", {
          patient_id: patientId,
          request_id: key,
          previous_id: v.previous_id,
          document_id: d.id,
          document_revision: v.documentRevision,
          ...size(v),
          ...v.layer,
          note: data.note,
          attest: true,
        });
        if (epoch === window.enamelSessionEpoch)
          Object.assign(v, {
            previous_id: saved.id,
            documentRevision: saved.document_revision,
            layer: raw(saved),
            dirty: false,
            undo: [],
            redo: [],
          });
      },
      "Save version",
    );
  });
  function printable(v, image, title) {
    return `<section class="ov-print"><h3>${esc(doc(v.id).name)} · ${esc(title)}</h3><p>${esc(details(v))}${v.show ? "" : " · Marks hidden"}</p><img alt="Image view" src="${image}">${
      v.show && v.layer.marks.length
        ? table(
            ["#", "Type", "Label", "Reading"],
            v.layer.marks.map((m, i) =>
              row([
                String(i + 1),
                esc(tools[m.kind][0]),
                esc(m.label),
                esc(G.label(value(v, m)) || "—"),
              ]),
            ),
          )
        : ""
    }</section>`;
  }
  function printViews(content) {
    paper(
      "Image review",
      `<article><h2>${esc(current().name)} · Image review</h2><p>Record #${patientId} · Manual references are unverified. Fictional images only.</p>${content}</article>`,
    );
  }
  action("ov-print", () => {
    ready();
    const data = ids()
      .map((id, i) => {
        if (!id) return "";
        const v = selected(i);
        if (!v.image || v.loading || v.points.length)
          throw Error("Wait for all images and finish drawing before printing.");
        return printable(
          v,
          canvas(i).toDataURL("image/png"),
          v.dirty
            ? "Unsaved view"
            : latest(id)
              ? `Overlay v${latest(id).version}`
              : "Original view",
        );
      })
      .join("");
    printViews(data);
  });
  function past(v, id) {
    const item = history(v.id).find((x) => x.id === +id);
    if (!item) throw Error("Select an overlay for this image.");
    return item;
  }
  action("ov-preview", (id) => {
    const v = ready(),
      before = past(v, id),
      copy = {
        ...v,
        layer: raw(before),
        show: true,
        view: G.neutral(),
        points: [],
        brightness: 100,
        contrast: 100,
        gray: false,
        invert: false,
      };
    const el = document.createElement("canvas");
    el.width = 1550;
    el.height = 1150;
    paint(copy, el, 1.7);
    printViews(
      printable(copy, el.toDataURL(), `Overlay v${before.version}`) +
        `<p>${esc(before.note)} · ${esc(before.recorded_by?.name)} · ${esc(date(before.created_at))}</p>`,
    );
  });
  action("ov-use", (id) => {
    const v = requireImage(true);
    snapshot(v, raw(past(v, id)));
  });
  action("ov-export", async () => {
    const v = ready(),
      el = canvas(active);
    if (window.__TAURI__) {
      const path = await window.__TAURI__.core.invoke("save_rendered_image", {
        id: v.id,
        contentBase64: el.toDataURL("image/png").split(",")[1],
        sessionToken: window.enamelSessionToken || null,
      });
      notify(path ? `Image saved to ${path}` : "Save cancelled.");
      return;
    }
    const data = await new Promise((resolve) => el.toBlob(resolve, "image/png"));
    if (!data || v.pid !== patientId || !attached()) return;
    const url = URL.createObjectURL(data),
      link = document.createElement("a");
    link.href = url;
    link.download = `enamel-view-${v.id}-${v.dirty ? "draft" : "review"}.png`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1200);
  });
  window.addEventListener("beforeunload", (e) => {
    if ([...buffers.values()].some((v) => v.dirty)) {
      e.preventDefault();
      e.returnValue = true;
    }
  });
  window.addEventListener("enamel-image-context", () => {
    resize.disconnect();
    drag = null;
    for (const [id, item] of buffers) {
      item.image = null;
      item.loading = true;
      item.points = [];
      if (!item.dirty) buffers.delete(id);
    }
  });
  window.addEventListener("enamel-logout", () => {
    renderNumber++;
    buffers.clear();
    choices.clear();
    resize.disconnect();
    drag = null;
    focusedPatient = 0;
    active = 0;
    linked = true;
    tool = "pan";
    color = "gold";
  });
})();

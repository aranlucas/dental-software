"use strict";
(() => {
  const { section, role, action, go, actions, button: b, notice } = workspace;
  const G = dentalGeometry,
    R = dentalRaster,
    N = window.enamelNotation;
  const title = "3D chart",
    allowed = () => role("admin", "clinician", "read_only");
  const presets = {
    front: ["Front", 0, 0, "both"],
    right: ["Patient’s right", 75, 4, "both"],
    left: ["Patient’s left", -75, 4, "both"],
    inner: ["Lingual", 180, -10, "both"],
    upper: ["Upper arch", 0, -86, "upper"],
    lower: ["Lower arch", 0, 86, "lower"],
  };
  const surfaces = {
    M: "Mesial",
    O: "Occlusal",
    D: "Distal",
    B: "Buccal",
    L: "Lingual",
    F: "Facial",
    I: "Incisal",
  };
  const layers = {
    findings: "Findings",
    planned: "Planned",
    existing: "Existing",
    completed: "Completed",
    referred: "Referred",
  };
  const labelColors = {
    caries: "Caries",
    restoration: "Restoration",
    fracture: "Fracture",
    extraction_planned: "Planned extraction",
    other: "Other finding",
    planned: "Planned",
    existing: "Existing",
    completed: "Completed",
    referred: "Referred",
    unerupted: "Unerupted",
    implant: "Implant",
  };
  const color = (value) => "#" + value.toString(16).padStart(6, "0");
  const names = Object.fromEntries(
    Object.entries(labelColors).map(([key, text]) => [G.paint[key], text]),
  );
  const fit = (n, a, b) => Math.min(b, Math.max(a, n));
  const rotate = (y) => (((y % 360) + 540) % 360) - 180;
  const clean = () => ({ yaw: 19, pitch: 8, zoom: 1, dx: 0, dy: 0 });
  const byTooth = (t) => teeth.find((x) => x.tooth === t);
  let detach = null,
    view = null,
    teeth = [],
    root = null,
    canvas = null,
    model = null,
    last = null,
    resize = null,
    raf = 0,
    version = 0;
  function fresh() {
    return {
      pid: patientId,
      epoch: window.enamelSessionEpoch,
      primary: defaultDentition(current()) === "primary",
      selected: "",
      site: "",
      arch: "both",
      roots: false,
      isolated: false,
      gap: 7,
      active: "",
      enabled: new Set(Object.keys(layers)),
      ...clean(),
    };
  }
  function active() {
    return (
      allowed() &&
      view != null &&
      view.pid === patientId &&
      view.epoch === window.enamelSessionEpoch &&
      root?.isConnected &&
      canvas?.isConnected
    );
  }
  function dispose() {
    version++;
    detach?.disconnect();
    detach = null;
    resize?.disconnect();
    resize = null;
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    model = canvas = last = root = null;
    teeth = [];
  }
  function forget() {
    dispose();
    view = null;
  }
  window.addEventListener("enamel-logout", forget);
  window.addEventListener("pagehide", (e) => {
    if (!e.persisted) forget();
  });
  const visible = (t) => view.arch === "both" || t.upper === (view.arch === "upper");
  function clinical(id, opts = {}) {
    const t = toothInfo(id),
      r = toothRecord(id),
      surfaces = {};
    let accent = 0;
    const list = r.state === "implant" ? [G.paint.implant] : [];
    function mark(item, key) {
      const tint = Object.hasOwn(labelColors, key) && G.paint[key];
      if (!tint) return;
      if (item.surfaces) {
        for (const letter of item.surfaces) {
          const n = G.codes.indexOf(letter);
          if (n > 0) surfaces[n === 6 ? 4 : n === 7 ? 2 : n] = tint;
        }
      } else accent = tint;
      if (!list.includes(tint)) list.push(tint);
    }
    function open() {
      if (opts.withoutOpen) return;
      for (const key of ["referred", "planned"])
        if (view.enabled.has(key)) {
          for (const p of r.procedures)
            if (procedureLayer(p.status) === key && (!opts.ids?.length || opts.ids.includes(p.id)))
              mark(p, key);
        }
    }
    for (const key of ["existing", "completed"]) {
      if (view.enabled.has(key))
        for (const p of r.procedures) if (procedureLayer(p.status) === key) mark(p, key);
    }
    if (!opts.openFirst) open();
    if (view.enabled.has("findings"))
      for (const f of r.findings) {
        if (!["implant", "unerupted"].includes(f.finding)) mark(f, f.finding);
      }
    if (opts.openFirst) open();
    if (!accent && r.state === "implant") accent = G.paint.implant;
    return {
      ...t,
      findings: r.findings,
      procedures: r.procedures,
      surfaces,
      accent,
      colors: list,
      hidden: !!toothVisibility(id)?.hidden,
      state: r.state,
      pose: opts.standard ? {} : toothPosition(id)?.position || {},
    };
  }
  function scene(opts) {
    if (!active()) return [];
    const items = opts ? teeth.map((t) => clinical(t.tooth, opts)) : teeth;
    const rows = items.filter(visible);
    return view.isolated
      ? rows.map((t) => (t.tooth === view.selected ? t : { ...t, hidden: true }))
      : rows;
  }
  function sync() {
    teeth = [...archSequence(view.primary, true), ...archSequence(view.primary, false)].map((id) =>
      clinical(id),
    );
    const t = byTooth(view.selected);
    if (!t || !visible(t) || t.hidden || t.state === "missing") {
      view.isolated = false;
      view.site = "";
    }
  }
  const swatch = (hex) => `<i class="mc-dot" style="--swatch:${color(hex)}"></i>`;
  function legend() {
    const colors = [
      ...new Set(
        teeth
          .filter(
            (t) =>
              visible(t) &&
              (!view.isolated || view.selected === t.tooth) &&
              !t.hidden &&
              t.state !== "missing",
          )
          .flatMap((t) => (t.state === "unerupted" ? [...t.colors, G.paint.unerupted] : t.colors)),
      ),
    ];
    return colors.length
      ? colors.map((v) => `<span>${swatch(v)}${esc(names[v])}</span>`).join("")
      : `<span>Current layers have no surface or band colors.</span>`;
  }
  function rail() {
    const each = (t) => {
      const selected = t.tooth === view.selected;
      const state = t.hidden ? "mc-hidden" : t.state;
      return b(
        N.code(t.tooth),
        "mc-tooth:" + t.tooth,
        `mc-id ${esc(state)} ${t.colors.length ? "mc-marked" : ""}`,
        `title="${esc(t.name + " · " + N.report(t.tooth))}" aria-label="${esc(N.full(t.tooth))}" aria-pressed="${selected}" style="--status:${t.colors.length ? color(t.colors.at(-1)) : "#b4c6bf"}"`,
      );
    };
    return [true, false]
      .map(
        (upper) =>
          `<div class="mc-teeth ${view.primary ? "mc-milk" : ""}" aria-label="${upper ? "Upper" : "Lower"} teeth" role="group">${teeth
            .filter((t) => t.upper === upper)
            .map(each)
            .join("")}</div>`,
      )
      .join("");
  }
  function entry(t) {
    if (!t)
      return `<div class="mc-idle"><span class="mc-kicker">Tooth detail</span><h3>Choose a tooth</h3><p>Select a crown or use the numbers to inspect findings and treatment. The numbers stay available for missing and hidden teeth.</p></div>`;
    const ref = esc(N.report(t.tooth)),
      status = t.hidden
        ? "Anatomy hidden"
        : t.state === "missing"
          ? "Marked missing"
          : t.state === "implant"
            ? "Implant site"
            : t.state === "unerupted"
              ? "Unerupted"
              : "";
    const note = status ? `<div class="mc-state">${esc(status)}</div>` : "";
    const site = view.site
      ? `<p class="mc-region"><b>${esc(view.site)}</b> ${esc(surfaces[view.site])} · Selected surface</p>`
      : "";
    const findings = t.findings
      .map(
        (f) =>
          `<li><b>${esc(f.finding.replaceAll("_", " "))} ${esc(f.surfaces || "")}</b><small>${esc(f.observed_date || "")}</small></li>`,
      )
      .join("");
    const treatment = t.procedures
      .map(
        (p) =>
          `<li><b>${esc(p.code || "Service")} ${esc(p.surfaces || "")}</b> · ${esc(p.status)}<small>${esc(p.description || "")}</small></li>`,
      )
      .join("");
    return `<span class="mc-kicker">${ref}</span><h3>${esc(t.name)}</h3>${note}${site}
    <div class="mc-links">${!t.hidden && t.state !== "missing" ? b(view.isolated ? "Show full arch" : "Isolate tooth", "mc-isolate") : ""}${window.enamelChairside?.surface(t.tooth, view.site) || ""}${b("Open tooth", "mc-open", "")}${window.enamelChairside?.tooth(t.tooth) || ""}${window.enamelChartHistory?.inspector(t.tooth) || ""}</div>
    <h4>Current findings</h4>${findings ? `<ul>${findings}</ul>` : "<p>None recorded</p>"}
    <h4>Treatment</h4>${treatment ? `<ul>${treatment}</ul>` : "<p>None recorded</p>"}
    ${Object.keys(t.pose).some((k) => t.pose[k]) ? "<p>Position adjusted in the chart.</p>" : ""}`;
  }
  const pressed = (state) => `aria-pressed="${!!state}"`;
  function draw() {
    dispose();
    if (!allowed()) return "";
    if (!current()) return notice("Choose a patient to open the 3D chart.");
    if (view?.pid !== patientId || view.epoch !== window.enamelSessionEpoch) view = fresh();
    sync();
    const generation = version;
    queueMicrotask(() => {
      if (generation === version) mount();
    });
    return `<section id="mc-model">
    ${toolbar("3D chart", `${esc(current().name)} · #${patientId} · Schematic only. No scan or diagnostic measurements.`, actions(b("Back to chart", "mc-return"), b("Reset view", "mc-reset")))}
    <div class="mc-main"><div class="mc-panel">
      <div class="mc-presets">${Object.entries(presets)
        .map(([key, [name]]) =>
          b(name, "mc-view:" + key, "secondary", pressed(view.active === key)),
        )
        .join("")}</div>
      <div class="mc-scene">
        <canvas tabindex="0" role="img" aria-label="Three-dimensional schematic tooth model" aria-describedby="mc-help"></canvas>
        <div class="mc-coordinates" aria-hidden="true"><span class="mc-orientation"></span><span class="mc-scale"></span></div>
        <div class="mc-hover" hidden></div>
        <div class="mc-steps">${b("−", "mc-zoom:-1", "secondary", 'aria-label="Zoom out"')}${b("+", "mc-zoom:1", "secondary", 'aria-label="Zoom in"')}${b("Fit", "mc-fit")}</div>
      </div>
      <p id="mc-help">Drag to rotate. Shift-drag to pan. Use arrow keys to turn the model, + and − to zoom, and Home to reset.</p>
      <div class="mc-tuning">${b("Permanent", "mc-type:permanent", "secondary", pressed(!view.primary))}${b("Primary", "mc-type:primary", "secondary", pressed(view.primary))}${b("Show roots", "mc-roots", "secondary", pressed(view.roots))}
        <label>Opening <input id="mc-gap" type="range" min="0" max="22" step="1" value="${view.gap}"></label>
      </div>
      <div class="mc-label"><span>Patient’s right</span><b>${esc(N.title())}</b><span>Patient’s left</span></div>
      <div id="mc-rail">${rail()}</div>
    </div><div id="mc-detail" role="region" aria-label="Selected tooth detail" aria-live="polite">${entry(byTooth(view.selected))}</div></div>
    <div class="mc-panel mc-foot"><div class="mc-layers"><strong>Show on model</strong>${Object.entries(
      layers,
    )
      .map(([key, name]) => b(name, "mc-layer:" + key, "secondary", pressed(view.enabled.has(key))))
      .join("")}</div>
    <div class="mc-legend">${legend()}</div>
    <p>Whole-tooth entries use a band. Overlapping colors show one layer at a time, with findings above treatment. Missing and hidden teeth remain in the selector. Inspect the full record for additional teeth, concurrent entries and prior versions.</p></div>
    ${window.enamelPresentation?.panel() || ""}</section>`;
  }
  function paint(fast = false) {
    if (!active() || !model) return;
    const rect = canvas.getBoundingClientRect();
    if (rect.width < 2 || rect.height < 2) return;
    const resolution = fast
      ? Math.min(1, 620 / rect.width)
      : Math.min(
          2,
          Math.max(1.35, window.devicePixelRatio || 1),
          1550 / rect.width,
          1040 / rect.height,
        );
    const width = Math.max(2, Math.round(resolution * rect.width)),
      height = Math.max(2, Math.round(resolution * rect.height));
    if (width !== canvas.width || height !== canvas.height) {
      canvas.width = width;
      canvas.height = height;
    }
    const ctx = canvas.getContext("2d");
    last = R.render(model, width, height, { ...view, quick: fast }, last);
    ctx.putImageData(new ImageData(last.buffer, width, height), 0, 0);
    const degrees = (d) => Math.round(d) + "°";
    root.querySelector(".mc-orientation").textContent =
      `${view.arch === "both" ? "Both arches" : view.arch === "upper" ? "Upper" : "Lower"} · ${degrees(view.yaw)} / ${degrees(view.pitch)}`;
    root.querySelector(".mc-scale").textContent = Math.round(view.zoom * 100) + "%";
  }
  function rebuild() {
    if (!active()) return;
    model = G.geometry(scene(), { roots: view.roots, gap: view.gap, gums: !view.isolated });
    window.enamelPresentation?.mount();
    paint();
    root.querySelector(".mc-legend").innerHTML = legend();
  }
  function request(fast) {
    if (raf) cancelAnimationFrame(raf);
    raf = requestAnimationFrame(() => {
      raf = 0;
      paint(fast);
    });
  }
  function choose(tooth, site = 0, touch = false) {
    const t = byTooth(tooth);
    if (!active() || !t) return;
    const restore = !visible(t),
      isolated = view.isolated;
    if (restore || t.hidden || t.state === "missing") view.isolated = false;
    view.selected = tooth;
    view.site = G.codes[site] || "";
    root.querySelector(".mc-hover").hidden = true;
    if (restore) {
      view.arch = "both";
      view.active = "";
      Object.assign(view, clean());
    }
    for (const button of root.querySelectorAll(".mc-id"))
      button.setAttribute("aria-pressed", String(button.dataset.work === "mc-tooth:" + tooth));
    root.querySelector("#mc-detail").innerHTML = entry(t);
    if (restore || isolated) {
      if (restore) presetsOff();
      rebuild();
    } else paint();
    if (touch && window.innerWidth < 780)
      root.querySelector("#mc-detail").scrollIntoView({ block: "nearest" });
  }
  function hit(e) {
    if (!last || !active()) return null;
    const r = canvas.getBoundingClientRect();
    return R.at(
      model,
      last,
      ((e.clientX - r.left) * last.width) / r.width,
      ((e.clientY - r.top) * last.height) / r.height,
    );
  }
  function presetsOff() {
    if (!active()) return;
    view.active = "";
    for (const btn of root.querySelectorAll(".mc-presets button"))
      btn.setAttribute("aria-pressed", "false");
  }
  function fitModel() {
    Object.assign(view, { zoom: 1, dx: 0, dy: 0 });
  }
  function turn(yaw, pitch) {
    view.yaw = rotate(yaw);
    view.pitch = fit(pitch, -90, 90);
    presetsOff();
  }
  function zoom(step) {
    if (!active()) return;
    view.zoom = fit(view.zoom * (step > 0 ? 1.25 : 0.8), 0.55, 4);
    request(false);
  }
  function mount() {
    root = $("#mc-model");
    canvas = root?.querySelector("canvas");
    if (!active()) return;
    const own = canvas;
    const hover = root.querySelector(".mc-hover");
    let start = null;
    const reset = () => {
      start = null;
      hover.hidden = true;
      own.classList.remove("mc-dragging");
      if (active()) request(false);
    };
    own.addEventListener("pointerdown", (e) => {
      if (!active() || !e.isPrimary || e.button !== 0) return;
      hover.hidden = true;
      own.setPointerCapture(e.pointerId);
      const bounds = own.getBoundingClientRect();
      start = {
        x: e.clientX,
        y: e.clientY,
        id: e.pointerId,
        w: bounds.width,
        h: bounds.height,
        yaw: view.yaw,
        pitch: view.pitch,
        dx: view.dx,
        dy: view.dy,
        pan: e.shiftKey,
      };
    });
    own.addEventListener("pointermove", (e) => {
      if (!active() || !e.isPrimary) return;
      if (start) {
        if (e.pointerId !== start.id) return;
        const x = e.clientX - start.x,
          y = e.clientY - start.y;
        if (!start.moving && Math.hypot(x, y) < 4) return;
        start.moving = true;
        own.classList.add("mc-dragging");
        if (start.pan) {
          view.dx = fit(start.dx + x / start.w, -0.9, 0.9);
          view.dy = fit(start.dy + y / start.h, -0.9, 0.9);
        } else turn(start.yaw + (x * 210) / start.w, start.pitch + (y * 144) / start.h);
        request(true);
      } else if (e.pointerType === "mouse") {
        const picked = hit(e);
        hover.hidden = !picked;
        if (!picked) return;
        const rect = own.getBoundingClientRect();
        hover.textContent =
          N.report(picked.tooth) + (picked.site ? " · " + surfaces[G.codes[picked.site]] : "");
        hover.style.left =
          fit(e.clientX - rect.left + 10, 4, rect.width - hover.offsetWidth - 5) + "px";
        hover.style.top = fit(e.clientY - rect.top - 40, 7, rect.height - 50) + "px";
      }
    });
    own.addEventListener("pointerup", (e) => {
      if (!start || start.id !== e.pointerId) return;
      const picked = start.moving ? null : hit(e);
      reset();
      if (picked) choose(picked.tooth, picked.site, true);
    });
    own.addEventListener("pointercancel", reset);
    own.addEventListener("lostpointercapture", () => {
      if (start) reset();
    });
    own.addEventListener("pointerleave", () => {
      hover.hidden = true;
    });
    own.addEventListener("keydown", (e) => {
      if (!active() || e.altKey || e.ctrlKey || e.metaKey) return;
      const step = e.shiftKey ? 3 : 12;
      if (e.key === "ArrowLeft") turn(view.yaw - step, view.pitch);
      else if (e.key === "ArrowRight") turn(view.yaw + step, view.pitch);
      else if (e.key === "ArrowUp") turn(view.yaw, view.pitch - step);
      else if (e.key === "ArrowDown") turn(view.yaw, view.pitch + step);
      else if (e.key === "+" || e.key === "=") zoom(1);
      else if (e.key === "-") zoom(-1);
      else if (e.key === "Home") {
        Object.assign(view, clean());
        presetsOff();
      } else return;
      e.preventDefault();
      request(false);
    });
    let delayed = 0;
    root.querySelector("#mc-gap").addEventListener("input", (e) => {
      if (own !== canvas || !active()) return;
      view.gap = fit(+e.target.value, 0, 22);
      if (delayed) cancelAnimationFrame(delayed);
      delayed = requestAnimationFrame(() => {
        if (own === canvas) rebuild();
      });
    });
    root.querySelector("#mc-rail").addEventListener("keydown", (e) => {
      const button = e.target.closest(".mc-id");
      if (!button || !["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.key)) return;
      const all = [...root.querySelectorAll(".mc-id")],
        i = all.indexOf(button),
        n = all.length / 2;
      const pos =
        e.key === "ArrowUp"
          ? i % n
          : e.key === "ArrowDown"
            ? (i % n) + n
            : fit(i + (e.key === "ArrowLeft" ? -1 : 1), 0, all.length - 1);
      e.preventDefault();
      all[pos].focus();
    });
    resize = new ResizeObserver(() => {
      if (own === canvas && active()) request(false);
    });
    resize.observe(own);
    detach = new MutationObserver(() => {
      if (own === canvas && !own.isConnected) dispose();
    });
    detach.observe($("#content"), { childList: true });
    rebuild();
  }
  action("mc-reset", () => {
    if (active()) {
      const primary = view.primary;
      view = fresh();
      view.primary = primary;
      render();
    }
  });
  action("mc-return", () => {
    if (active()) go("Chart", "Chart & history");
  });
  action("mc-view", (key) => {
    if (!active() || !Object.hasOwn(presets, key)) return;
    const [, yaw, pitch, arch] = presets[key];
    Object.assign(view, { yaw, pitch, arch, active: key });
    fitModel();
    if (view.selected && !visible(byTooth(view.selected))) {
      view.isolated = false;
      view.selected = "";
      view.site = "";
    }
    root.querySelector("#mc-detail").innerHTML = entry(byTooth(view.selected));
    root.querySelector("#mc-rail").innerHTML = rail();
    for (const b of root.querySelectorAll(".mc-presets button"))
      b.setAttribute("aria-pressed", String(b.dataset.work === "mc-view:" + key));
    rebuild();
  });
  action("mc-zoom", (value) => zoom(+value));
  action("mc-fit", () => {
    if (active()) {
      fitModel();
      request(false);
    }
  });
  action("mc-tooth", (id) => choose(id));
  action("mc-type", (key) => {
    if (!active() || view.primary === (key === "primary")) return;
    view.primary = key === "primary";
    view.selected = "";
    view.site = "";
    fitModel();
    render();
  });
  action("mc-roots", () => {
    if (!active()) return;
    view.roots = !view.roots;
    root.querySelector('[data-work="mc-roots"]').setAttribute("aria-pressed", String(view.roots));
    rebuild();
  });
  action("mc-layer", (key) => {
    if (!active() || !Object.hasOwn(layers, key)) return;
    if (view.enabled.has(key)) view.enabled.delete(key);
    else view.enabled.add(key);
    root
      .querySelector(`[data-work="mc-layer:${key}"]`)
      .setAttribute("aria-pressed", String(view.enabled.has(key)));
    sync();
    root.querySelector("#mc-rail").innerHTML = rail();
    rebuild();
  });
  action("mc-isolate", () => {
    if (!active()) return;
    const t = byTooth(view.selected);
    if (!t || t.hidden || t.state === "missing") return;
    view.isolated = !view.isolated;
    fitModel();
    root.querySelector("#mc-detail").innerHTML = entry(t);
    rebuild();
  });
  action("mc-open", () => {
    if (!active() || !view.selected) return;
    const id = view.selected;
    go("Chart", "Chart & history");
    act("tooth-select:" + id);
  });
  action("mc-start", (tooth) => {
    if (!allowed() || !current()) return;
    view = fresh();
    if (tooth && [...permanentTeeth, ...primaryTeeth].includes(tooth)) {
      view.primary = toothInfo(tooth).primary;
      view.selected = tooth;
    } else
      view.primary =
        chartPatient === patientId
          ? chartDentition === "primary"
          : defaultDentition(current()) === "primary";
    go("Chart", title);
  });
  section("Chart", "Chart & history", title, draw, allowed);
  window.enamelModel = {
    scene,
    view: () => (active() ? { ...view, generation: version, layers: [...view.enabled] } : null),
    restore: (f) => {
      if (!active()) return;
      const {
        primary,
        roots,
        arch,
        isolated,
        selected,
        surface,
        gap,
        yaw,
        pitch,
        zoom,
        dx,
        dy,
        layers,
      } = f;
      view = {
        ...fresh(),
        primary,
        roots,
        arch,
        isolated,
        selected,
        site: surface,
        gap,
        yaw: yaw / 100,
        pitch: pitch / 100,
        zoom: zoom / 1000,
        dx: dx / 1000,
        dy: dy / 1000,
        enabled: new Set(layers),
      };
      render();
    },
    open: (tooth) =>
      allowed() && current() ? b("Open 3D model", "mc-start:" + (tooth || "")) : "",
  };
})();

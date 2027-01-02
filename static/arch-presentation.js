"use strict";
(() => {
  const {
    role,
    action,
    dialog,
    select,
    button: b,
    check,
    confirm,
    requestId,
    note,
    paper,
    actions,
  } = workspace;
  const M = window.enamelModel,
    N = window.enamelNotation,
    G = dentalGeometry,
    R = dentalRaster;
  const editable = () => role("admin", "clinician");
  const allowed = () => editable() || role("read_only");
  const dims = [1280, 800];
  const formats = [
    ["single", "Current model"],
    ["care", "Recorded and proposed care"],
    ["movement", "Standard and adjusted positions"],
  ];
  const title = (mode) => formats.find((f) => f[0] === mode)?.[1] || "Chart illustration";
  const allowedIds = () =>
    related("procedures").filter(
      (p) =>
        ["accepted", "planned", "referred"].includes(p.status) &&
        [...permanentTeeth, ...primaryTeeth].includes(p.tooth),
    );
  const settings = () => M.view();
  const recordFor = (id) => related("arch_presentations").find((d) => d.id === +id);
  const sources = {
    tooth_findings: [
      "id",
      "tooth",
      "finding",
      "surfaces",
      "observed_date",
      "supersedes_id",
      "additional_status_ids",
    ],
    tooth_positions: ["id", "tooth", "revision", "position"],
    tooth_visibility: ["id", "tooth", "revision", "hidden"],
    procedures: ["id", "tooth", "surfaces", "code", "description", "status"],
    prior_care: ["id", "record_type", "tooth", "surfaces", "code", "description"],
    prior_reviews: ["id", "prior_id", "status", "display_on_chart"],
    implant_devices: ["id", "tooth", "component", "status"],
  };
  function source() {
    const p = current(),
      out = { patient: [p.id, p.name, p.dob ?? null] };
    for (const [kind, keys] of Object.entries(sources))
      out[kind] = related(kind)
        .slice()
        .sort((a, b) => a.id - b.id)
        .map((row) => keys.map((key) => row[key] ?? null));
    return out;
  }
  function frame(view, mode, ids) {
    const {
      primary,
      roots,
      arch,
      isolated,
      selected,
      site,
      gap,
      yaw,
      pitch,
      zoom,
      dx,
      dy,
      layers,
    } = view;
    return {
      primary,
      roots,
      arch,
      isolated,
      selected,
      surface: site,
      gap,
      mode,
      layers,
      numbering: N.system(),
      procedure_ids: ids,
      yaw: Math.round(yaw * 100),
      pitch: Math.round(pitch * 100),
      zoom: Math.round(zoom * 1000),
      dx: Math.round(dx * 1000),
      dy: Math.round(dy * 1000),
    };
  }
  function bitmap(w, h) {
    const node = document.createElement("canvas");
    node.width = w;
    node.height = h;
    return node;
  }
  function scene(view, mode, ids, first) {
    const teeth = M.scene({
      withoutOpen: mode === "care" && first,
      openFirst: mode === "care" && !first,
      standard: mode === "movement" && first,
      ids,
    });
    return G.geometry(teeth, { roots: view.roots, gums: !view.isolated, gap: view.gap });
  }
  function label(ctx, text, x, y, size, color, weight = 500, max = 1190) {
    ctx.font = `${weight} ${size}px system-ui,sans-serif`;
    ctx.fillStyle = color;
    ctx.fillText(text, x, y, max);
  }
  function illustrate(view, mode, ids) {
    const pair = mode !== "single",
      camera = { ...view },
      outputs = pair ? [true, false] : [false];
    const out = bitmap(...dims),
      ctx = out.getContext("2d", { willReadFrequently: true });
    ctx.fillStyle = "#f3f7f5";
    ctx.fillRect(0, 0, ...dims);
    label(ctx, "ENAMEL    /    3D CHART", 38, 45, 19, "#0c6e5b", 750);
    label(ctx, title(mode), 36, 95, 37, "#173b35", 700);
    ctx.textAlign = "right";
    label(ctx, "SCHEMATIC ONLY", 1240, 43, 19, "#77561d", 750);
    label(ctx, "No scan or diagnostic measurements", 1240, 76, 20, "#4b615c");
    ctx.textAlign = "left";
    const width = pair ? 594 : 1204,
      height = 494;
    const models = outputs.map((first) => scene(view, mode, ids, first));
    const fit = R.bounds(models, camera);
    for (const [index, g] of models.entries()) {
      const left = 38 + index * 610;
      const pixels = R.render(g, width, height, { ...camera, fit });
      if (!pixels.pick.some((pixel) => pixel !== 0))
        throw Error(
          "No teeth are visible in this view. Choose Fit or change the arch before presenting.",
        );
      const sprite = bitmap(width, height);
      sprite.getContext("2d").putImageData(new ImageData(pixels.buffer, width, height), 0, 0);
      const background = ctx.createRadialGradient(
        left + width / 2,
        402,
        12,
        left + width / 2,
        402,
        width * 0.65,
      );
      background.addColorStop(0, "#245454");
      background.addColorStop(1, "#123035");
      ctx.fillStyle = background;
      ctx.beginPath();
      ctx.roundRect(left, 150, width, height, 18);
      ctx.fill();
      ctx.drawImage(sprite, left, 150);
      const caption =
        mode === "movement"
          ? ["Standard positions", "Recorded positions"][index]
          : mode === "care"
            ? ["Recorded care and findings", "With selected treatment highlighted"][index]
            : "Displayed layers";
      label(ctx, caption, left, 135, 20, "#345950", 650);
    }
    const heading = [
      view.primary ? "Primary" : "Permanent",
      view.arch === "both" ? "Both arches" : view.arch === "upper" ? "Upper arch" : "Lower arch",
      view.roots ? "Roots shown" : "Crowns",
      view.selected ? N.report(view.selected) + (view.site ? " " + view.site : "") : "",
      view.isolated ? "Isolated tooth" : "",
    ]
      .filter(Boolean)
      .join("  ·  ");
    label(ctx, heading, 38, 688, 24, "#183932", 680);
    const chosen = view.layers.length
      ? view.layers.map((k) => ({ planned: "planned / accepted" })[k] || k).join(", ")
      : "anatomy only";
    label(
      ctx,
      `Layers · ${chosen}${ids.length ? "   |   " + ids.length + (ids.length === 1 ? " selected entry" : " selected entries") : ""}`,
      38,
      729,
      21,
      "#325850",
    );
    const message =
      mode === "care"
        ? "Treatment colors mark proposed sites. They do not predict an outcome."
        : mode === "movement"
          ? "Position changes use schematic chart units. They do not show measured movement."
          : "Colors show the top visible layer. Check the chart for the full record.";
    label(ctx, message, 38, 769, 19, "#526a62");
    return out;
  }
  function pack(canvas) {
    const rgba = canvas.getContext("2d").getImageData(0, 0, ...dims).data;
    const rgb = new Uint8Array(dims[0] * dims[1] * 3);
    for (let src = 0, dst = 0; src < rgba.length; src += 4) {
      rgb[dst++] = rgba[src];
      rgb[dst++] = rgba[src + 1];
      rgb[dst++] = rgba[src + 2];
    }
    const bits = [];
    for (let i = 0; i < rgb.length; i += 24576)
      bits.push(String.fromCharCode(...rgb.subarray(i, i + 24576)));
    return btoa(bits.join(""));
  }
  function showOriginal(item, d, url) {
    const f = item.frame;
    paper(
      "Filed chart illustration",
      `<article class="mp-page"><h2>${esc(current().name)} · #${patientId}</h2>
      <p>${esc(date(item.created_at))} · ${esc(item.recorded_by?.name)} · Original #${d.id}</p>
      <img src="${esc(url)}" alt="${esc(title(f.mode))}" />
      <p>${esc(item.note)}</p><p class="muted">Staff-reviewed schematic. Review the live chart for changes since this image was filed.</p></article>`,
    );
  }
  action("mp-filed", async (id) => {
    if (!allowed() || !current()) return;
    const saved = recordFor(id),
      d = related("documents").find((d) => d.id === saved?.document_id);
    if (!d || !saved) throw Error("The original document is unavailable. Reload this patient.");
    const epoch = window.enamelSessionEpoch,
      pid = patientId;
    const url = await window.enamelImages.source(d);
    if (epoch === window.enamelSessionEpoch && pid === patientId && settings())
      showOriginal(saved, d, url);
  });
  action("mp-restore", (id) => {
    if (!allowed() || !current()) return;
    const saved = recordFor(id);
    if (!saved || !settings()) return;
    M.restore(saved.frame);
    notify("View applied to the current chart. The saved original remains in Imaging.");
  });
  function gallery() {
    if (!allowed() || !current()) return "";
    const items = related("arch_presentations").slice().reverse();
    if (!items.length) return "";
    return (
      `<div class="mc-panel mp-gallery"><h3>Filed illustrations · ${items.length}</h3><p>Open the original image or apply its camera and display layers to today's chart.</p>` +
      items
        .map(
          (entry) =>
            `<div class="mp-row"><div><b>${esc(title(entry.frame.mode))} · #${entry.document_id}</b><small>${esc(date(entry.created_at))} · ${esc(entry.recorded_by?.name)}${entry.frame.selected ? " · Universal " + esc(entry.frame.selected) : ""}</small><span>${esc(entry.note)}</span></div>${actions(b("View original", "mp-filed:" + entry.id), b("Use view", "mp-restore:" + entry.id))}</div>`,
        )
        .join("") +
      "</div>"
    );
  }
  function plans(eligible) {
    const all = [{ name: "All visible open care", ids: [] }];
    const include = (name, list) => {
      const ids = eligible.filter((p) => list.includes(p.id)).map((p) => p.id);
      if (ids.length) all.push({ name: `${name} · ${ids.length}`, ids });
    };
    for (const visit of related("appointments")) {
      if (["cancelled", "broken", "completed"].includes(visit.status)) continue;
      include(
        `Visit #${visit.id} · ${(visit.start || "").slice(0, 10)}`,
        visit.procedure_ids || [],
      );
    }
    for (const item of related("treatment_cases")) {
      if (!["presented", "deferred", "accepted"].includes(item.status)) continue;
      item.options.forEach((opt, index) => {
        if (item.status === "accepted" && item.selected_option !== index) return;
        include(
          `Case #${item.id} · ${opt.name}`,
          opt.lines.map((l) => l.procedure_id),
        );
        const phases = new Set(opt.lines.map((line) => line.phase));
        if (phases.size > 1)
          for (const phase of phases)
            include(
              `Case #${item.id} · ${opt.name} · Phase ${phase}`,
              opt.lines.filter((l) => l.phase === phase).map((l) => l.procedure_id),
            );
      });
    }
    return all;
  }
  function choices(view) {
    const visible = new Set(
      M.scene({ ids: [] })
        .filter((t) => !t.hidden && t.state !== "missing")
        .map((t) => t.tooth),
    );
    return allowedIds().filter(
      (p) => visible.has(p.tooth) && view.layers.includes(procedureLayer(p.status)),
    );
  }
  function panel() {
    if (!allowed() || !current()) return "";
    return `<div class="mc-panel mp-config"><div class="mp-heading"><div><h3>Chart presentation</h3><p>Choose an illustration for review or compare two views at the same scale.</p></div>
       ${actions(b("Present chart", "mp-present"), editable() ? b("Save to Imaging", "mp-review", "") : "")}
    </div><div class="mp-select">${select("mp-mode", "Presentation", formats)}<label>Open treatment<select id="mp-scope"></select></label></div>
    <div class="mp-options" hidden><b>Care to highlight</b><div id="mp-care"></div></div>
    <p id="mp-summary"></p></div>${gallery()}`;
  }
  function mount() {
    const view = settings(),
      scope = $("#mp-scope");
    if (!view || !scope) return;
    const procedures = choices(view),
      groups = plans(procedures);
    const priorScope = scope.selectedOptions[0]?.dataset.key;
    const previous =
      scope.value === "pick"
        ? [...document.querySelectorAll("#mp-care input:checked")].map((box) =>
            Number(box.dataset.mpId),
          )
        : [];
    scope.replaceChildren(
      ...groups.map((g, i) => {
        const option = new Option(g.name, String(i));
        option.dataset.key = g.name;
        return option;
      }),
    );
    scope.disabled = !procedures.length;
    if (procedures.length) scope.add(new Option("Choose individual entries", "pick"));
    if (procedures.length) {
      if (scope.dataset.custom === "true") scope.value = "pick";
      else if (priorScope) {
        const i = groups.findIndex((g) => g.name === priorScope);
        scope.value = i >= 0 ? String(i) : "pick";
      }
    }
    $("#mp-care").innerHTML = procedures
      .map((p) =>
        check(
          "mp-" + p.id,
          [N.report(p.tooth), p.surfaces, p.code, p.description, p.status]
            .filter(Boolean)
            .join(" · "),
          `data-mp-id="${p.id}" ${previous.includes(p.id) ? "checked" : ""}`,
        ),
      )
      .join("");
    function update() {
      const custom = scope.value === "pick";
      scope.dataset.custom = String(custom);
      $(".mp-options").hidden = !custom;
      const count = custom
        ? $("#mp-care").querySelectorAll(":checked").length
        : groups[+scope.value]?.ids.length || procedures.length;
      $("#mp-summary").textContent = procedures.length
        ? `${count} of ${procedures.length} open entries in the displayed dentition, arch and layers. Individual entries remain available in the full chart.`
        : "No open entries on visible teeth in the current layers. Position and single views are still available.";
    }
    scope.onchange = update;
    $("#mp-care").onchange = update;
    update();
  }
  function make() {
    const view = settings();
    if (!allowed() || !current() || !view) throw Error("Return to the active 3D chart.");
    const mode = $("[name=mp-mode]").value;
    const scope = $("#mp-scope").value;
    const procedures = choices(view),
      groups = plans(procedures);
    const ids =
      scope === "pick"
        ? [...document.querySelectorAll("#mp-care input:checked")].map((box) =>
            Number(box.dataset.mpId),
          )
        : groups[+scope]?.ids;
    if (!ids || (scope === "pick" && !ids.length)) throw Error("Choose at least one open entry.");
    if (ids.length > 500) throw Error("Choose up to 500 open entries.");
    if (mode === "care" && !procedures.length)
      throw Error("Choose a view and layers that include planned, accepted or referred care.");
    const image = illustrate(view, mode, ids);
    const included = procedures.filter((p) => !ids.length || ids.includes(p.id));
    const list = included.length
      ? `<div class="mp-services"><b>Included open care</b><ul>${included.map((p) => `<li>${esc([N.report(p.tooth), p.surfaces, p.code, p.description, p.status].filter(Boolean).join(" · "))}</li>`).join("")}</ul></div>`
      : "";
    return { view, image, list, mode, ids };
  }
  action("mp-present", () => {
    const { view, image, list, mode } = make();
    paper(
      title(mode),
      `<article class="mp-page"><h2>${esc(current().name)} · #${patientId}</h2><p>${esc(localDate())} · Live chart presentation</p>
   <div id="mp-output"></div>${list}</article>`,
      "",
      async () => {
        if (
          settings()?.generation !== view.generation ||
          view.pid !== patientId ||
          window.enamelSessionEpoch !== view.epoch
        )
          throw Error("Reopen the chart to present this view.");
      },
    );
    image.setAttribute("role", "img");
    image.setAttribute("aria-label", title(mode));
    $("#mp-output").replaceChildren(image);
  });
  action("mp-review", async () => {
    if (!editable()) return;
    const { view, image, list, ids, mode } = make(),
      pid = patientId;
    const data = {
      patient_id: pid,
      source: source(),
      frame: frame(view, mode, ids),
      pixels: pack(image),
    };
    const check = await api("arch-model/review", data);
    if (
      view.epoch !== window.enamelSessionEpoch ||
      !editable() ||
      pid !== patientId ||
      settings()?.generation !== view.generation
    )
      return;
    if ($("#dialog").open || $("#work-paper")?.open) return;
    const request_id = requestId();
    dialog(
      "Review chart illustration",
      note(`${current().name} · Patient #${pid} · ${title(mode)}`) +
        `<div class="wide mp-review"><div id="mp-proof"></div><button type="button" class="secondary mp-enlarge" aria-pressed="false">Enlarge image</button>${list}</div><label class="wide">Review note<textarea name="note" maxlength="2000" required rows="2"></textarea></label>` +
        confirm(
          "I checked the patient, visible sites, layers and image. File this schematic illustration in Imaging.",
        ),
      async (d) => {
        if (
          view.epoch !== window.enamelSessionEpoch ||
          pid !== patientId ||
          settings()?.generation !== view.generation
        )
          throw Error("The view changed. Reopen the chart and start a new review.");
        await api("arch-model/file", {
          ...data,
          request_id,
          note: d.note.trim(),
          review: check.review,
          confirm: !!d.confirm,
        });
      },
      "File illustration",
      true,
    );
    image.setAttribute("role", "img");
    image.setAttribute("aria-label", title(mode));
    const proof = $("#mp-proof");
    proof.replaceChildren(image);
    const enlarge = $(".mp-enlarge");
    enlarge.addEventListener("click", () => {
      const large = proof.classList.toggle("mp-large");
      enlarge.setAttribute("aria-pressed", String(large));
      enlarge.textContent = large ? "Fit image" : "Enlarge image";
      proof.scrollTo(0, 0);
    });
  });
  window.enamelPresentation = Object.freeze({ mount, panel });
})();

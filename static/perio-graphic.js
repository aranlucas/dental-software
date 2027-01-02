"use strict";
(() => {
  const M = perioModel,
    G = perioGraphicModel;
  const { button: b, select, actions, paper, action, download, notice } = workspace;
  const inks = ["#005e52", "#b94729", "#614297"],
    dashes = ["", "6 4", "1 4"],
    heads = ["Now", "A", "B"];
  const f = (n) => Number(n.toFixed(2));
  const attrs = (x, y) => `x="${x}" y="${f(y)}"`;
  const text = (x, y, value, cls = "") =>
    `<text ${attrs(x, y)} text-anchor="middle" class="${cls}">${esc(value)}</text>`;
  const path = (d, fill, stroke = "#a1b6ba", width = 1.2) =>
    `<path d="${d}" fill="${fill}" stroke="${stroke}" stroke-width="${width}" stroke-linejoin="round"/>`;
  // Original schematic silhouettes. Geometry describes tooth type and chart
  // orientation only. Distances are read off the numbered plot lines.
  function silhouette(n, upper, status) {
    if (status === "Missing" || status === "Skipped") {
      return `<g class="pg-omitted"><rect x="-24" y="-60" width="48" height="77" rx="12" fill="none" stroke="#a5b5b6" stroke-dasharray="3 4"/>${path(status === "Missing" ? "M-10 -34L10 -14M10 -34L-10 -14" : "M-12 -24H12", "none", "#a5b5b6", 2)}</g>`;
    }
    const side = (n - 1) % 16,
      rank = side < 8 ? 8 - side : side - 7;
    const molar = rank >= 6,
      bicuspid = rank === 4 || rank === 5,
      canine = rank === 3;
    const w = molar ? 23 : bicuspid ? 18 : canine ? 16 : rank === 1 ? 17 : 14;
    const shape =
      status === "Implant"
        ? "implant"
        : molar
          ? "molar"
          : bicuspid
            ? "bicuspid"
            : canine
              ? "canine"
              : "incisor";
    const base = "#f5f5ee",
      surface = "#fffdf7",
      ink = "#a8b8bb";
    const roots =
      shape === "implant"
        ? `<g>${path("M-10 0L-10 -54Q-9 -65 0 -66Q9 -65 10 -54L10 0Z", "#d5e0e3", "#94acb3")}${Array.from({ length: 8 }, (_, i) => path(`M-12 ${-8 - i * 6}l24 -4`, "none", "#7f999f", 1.6)).join("")}</g>`
        : molar
          ? path(
              "M-19 0 C-24 -17 -21 -43 -26 -63 Q-26 -76 -19 -68 Q-12 -59 -8 -38 Q-5 -28 -1 -27 Q6 -28 10 -46 Q14 -62 18 -68 Q25 -73 23 -57 C20 -40 25 -22 19 0 Z",
              base,
              ink,
            ) +
            (upper
              ? path("M-7 -26 Q-8 -55 -1 -72 Q3 -78 5 -69 Q9 -51 7 -29 Q0 -18 -7 -26Z", base, ink)
              : "")
          : bicuspid && upper
            ? path(
                "M-15 0 Q-18 -24 -17 -44 Q-16 -61 -10 -69 C-5 -73 -8 -43 -1 -33 C5 -42 8 -72 13 -68 Q19 -63 14 -34 Q17 -17 14 0Z",
                base,
                ink,
              )
            : path(
                `M${-w + 3} 1 Q-${w} -18 -8 -47 Q-5 ${canine ? -78 : -64} 2 ${canine ? -81 : -70} Q7 ${canine ? -84 : -74} 7 -54 C8 -37 ${w} -14 ${w - 3} 1Z`,
                base,
                ink,
              );
    const crown = molar
      ? "M-19 -3 Q-29 6 -23 23 C-19 31 -10 22 -6 24 C0 30 6 28 9 25 C14 22 22 32 24 21 Q29 7 19 -3 Q0 2 -19 -3 Z"
      : bicuspid
        ? "M-15 -3 Q-23 15 -13 22 L-3 27 Q0 30 4 27 L15 21 Q21 11 15 -3 Q2 3 -15 -3 Z"
        : canine
          ? "M-13 -3 C-17 9 -19 19 -10 24 L-3 30 Q0 32 3 30 L11 24 Q19 20 13 -3 Q0 2 -13 -3 Z"
          : `M${-w + 3} -3 C${-w} 5 ${-w - 2} 17 ${-w} 25 Q${-w + 1} 30 ${-w + 5} 30 L${w - 4} 30 Q${w} 30 ${w} 25 Q${w + 2} 10 ${w - 3} -3 Q0 2 ${-w + 3} -3 Z`;
    const grooves = molar ? "M-9 23Q-9 18 -11 13M9 24Q9 20 11 14" : "M-9 17Q-11 11 -9 5";
    return `<g data-shape="${shape}" opacity="${status === "Uncharted" ? 0.54 : 0.96}">${roots}${path(crown, surface, ink)}${path(grooves, "none", "#d3dcd9")}</g>`;
  }
  function symbol(x, y, j) {
    const ink = inks[j];
    if (!j)
      return `<circle cx="${x}" cy="${y}" r="3.2" fill="${ink}" stroke="white" stroke-width="1"/>`;
    return `<g transform="translate(${x},${y})">${path(j === 1 ? "M0 -4L4 3H-4Z" : "M0 -4L4 0L0 4L-4 0Z", "#fff", ink, 1.7)}</g>`;
  }
  function traces(r) {
    return r.series
      .map((segments, j) =>
        segments
          .map((points) => {
            const line =
              points.length > 1
                ? `<polyline points="${points.map((p) => `${p.x},${f(p.y)}`).join(" ")}" stroke="${inks[j]}" stroke-linejoin="round" stroke-linecap="round" fill="none" stroke-dasharray="${dashes[j] || "none"}" stroke-width="${j ? 2 : 2.5}"/>`
                : "";
            return line + points.map((p) => symbol(p.x, f(p.y), j)).join("");
          })
          .join(""),
      )
      .reverse()
      .join("");
  }
  function backdrop(r) {
    const y = r.upper ? 110 : 14;
    return (
      Array.from({ length: 16 }, (_, i) => {
        const p = r.sites[i * 3],
          x = i * 60,
          shape = `<g transform="translate(${x + 30} ${y}) scale(1 ${r.upper ? 0.87 : -0.87})">${silhouette(Number(p.tooth), r.upper, p.status)}</g>`;
        const suffix = { Missing: " ×", Skipped: " –", Implant: " I" }[p.status] || "";
        return `<rect x="${x}" y="-48" width="60" height="${224 + 24 * r.series.length}" fill="${i % 2 ? "#f3f7f8" : "#fcfdfd"}"/>${shape}${text(x + 30, -32, p.tooth + suffix, "pg-tooth")}<line x1="${x}" x2="${x}" y1="-48" y2="${174 + 24 * r.series.length}" stroke="${i === 8 ? "#b5c5c7" : "#d8e4e6"}" stroke-width="${i === 8 ? 2 : 1}"/>`;
      }).join("") +
      r.tickPoints
        .map(
          ({ n, y }) =>
            `<line x1="0" x2="960" y1="${f(y)}" y2="${f(y)}" stroke="${n === 0 ? "#92a9ad" : "#b5c9cb"}" stroke-opacity="${n === 0 ? 0.9 : 0.56}" stroke-dasharray="${n === 0 ? "none" : "2 3"}"/>${text(-19, y + 3.8, n, "pg-tick")}`,
        )
        .join("") +
      text(-19, -32, "mm", "pg-tick")
    );
  }
  function values(r) {
    const labels = r.series
      .map((_, j) => text(-20, 166 + j * 24, heads[j], `pg-read pg-layer${j}`))
      .join("");
    return (
      labels +
      r.sites
        .map(
          (p) =>
            text(p.x, 146, p.site, "pg-site") +
            p.readings
              .map((n, j) => {
                const y = 166 + j * 24,
                  flag = p.flags[j];
                const mark =
                  flag == null
                    ? ""
                    : `<circle cx="${p.x}" cy="${y + 5}" r="2.35" fill="${flag ? inks[j] : "#fff"}" stroke="${inks[j]}" stroke-width="1.2"/>`;
                return text(p.x, y - 2, n ?? "–", `pg-read pg-layer${j}`) + mark;
              })
              .join(""),
        )
        .join("")
    );
  }
  const flagName = (v) => (v == null ? "not recorded" : v ? "yes" : "no");
  function hits(r, model, s) {
    const pos = s.pos,
      selected = r.sites.some((t) => t.tooth === pos.tooth && t.site === pos.site);
    return r.sites
      .map((p, i) => {
        const isActive = p.tooth === pos.tooth && p.site === pos.site;
        const label = `Tooth ${p.tooth} ${p.site} · ${p.status} · ${G.metrics[model.metric]} ${p.readings[0] ?? "not recorded"} · ${G.flags[model.flag]} ${flagName(p.flags[0])}`;
        return `<g role="button" aria-pressed="${isActive}" tabindex="${isActive || (!selected && !i) ? 0 : -1}" data-pg-site="${p.tooth}:${p.site}" aria-label="${esc(label)}"><title>${esc(label)}</title><rect x="${p.x - 10}" y="-26" width="20" height="${180 + 24 * r.series.length}" rx="3"/></g>`;
      })
      .join("");
  }
  function plot(r, model, s, print) {
    const height = 207 + 24 * r.series.length;
    return `<section class="pg-face"><div class="pg-title"><b>${r.heading}</b><span>Patient right → left</span></div><div class="pg-scroll" data-pg-rail="${r.key}"><svg role="${print ? "img" : "group"}" aria-label="${r.heading} · ${G.metrics[model.metric]} in millimeters" viewBox="0 0 1008 ${height}" xmlns="http://www.w3.org/2000/svg"><g transform="translate(42 50)">${backdrop(r)}${traces(r)}${values(r)}${print ? "" : hits(r, model, s)}</g></svg></div></section>`;
  }
  let ctx;
  function initialize(controls) {
    ctx = controls;
  }
  function sources(s) {
    const existing = ctx.exams().filter((e) => G.earlier(s.work, e));
    const first = existing.find((x) => x.id === s.previous);
    const second = first && existing.find((x) => x.id === s.graphic.third && x.id !== first.id);
    return { existing, layers: [s.work, first, second].filter(Boolean) };
  }
  function selectors(s, existing) {
    const opts = (ids) => ids.map((e) => [e.id, ctx.label(e)]);
    const binds = (name, label, choices, value, disabled = false) =>
      select(
        "pg_" + name,
        label,
        choices,
        value,
        `data-pg-select="${name}" ${disabled ? "disabled" : ""}`,
      );
    return `<div class="pg-pickers">${binds("metric", "Graphic measurement", Object.entries(G.metrics), s.graphic.metric)}${binds("flag", "Site markers", Object.entries(G.flags), s.graphic.flag)}${binds("view", "Chart surfaces", [["all", "All surfaces"], ["upper", "Upper arch"], ["lower", "Lower arch"], ...G.sections.map((r) => [r.key, r.heading])], s.graphic.view)}
    ${binds("previous", "Comparison A", [["", "Current exam only"], ...opts(existing)], s.previous || "")}${binds("third", "Comparison B", [["", "No third exam"], ...opts(existing.filter((e) => e.id !== s.previous))], s.graphic.third || "", !s.previous)}</div>`;
  }
  function legend(model, layers) {
    return `<div class="pg-legend">${layers
      .map((e, j) => {
        const k = model.summary[j];
        return `<div class="pg-layer${j}"><div><svg width="39" height="16" aria-hidden="true"><path d="M1 8 H38" stroke-width="2.3" stroke="${inks[j]}" stroke-dasharray="${dashes[j] || "none"}"/>${symbol(19, 8, j)}</svg><strong>${heads[j]} · ${esc(e.exam_date)} · #${e.id}</strong></div><span>${esc(e.provider)} · ${esc(e.status)}${e.corrects_id ? " · Corrects #" + esc(e.corrects_id) : ""}</span>
       <span>${k.readings} sites${j ? ` · ${k.changed} changed of ${k.paired} paired` : ""} · ${G.flags[model.flag]} ${k.trueFlags}/${k.recordedFlags}</span></div>`;
      })
      .join("")}</div>`;
  }
  function reference(model, layers) {
    const legacy =
      ["cal", "gingival_margin_mm"].includes(model.metric) &&
      layers.some((e) => e.margin_convention !== "coronal_positive");
    return `<div class="pg-scale"><b>${G.metrics[model.metric]} · mm</b><span>${model.metric === "gingival_margin_mm" ? "Positive toward crown · recession negative" : model.metric === "cal" ? "Depth minus signed margin" : model.metric === "mgj_mm" ? "MGJ · upper lingual sites excluded" : "Depth from zero"} · ${G.flags[model.flag]} ● yes ○ no · blank marker or dash unrecorded</span><span>Schematic teeth · I implant · × missing · – skipped. Totals cover both arches.</span></div>${legacy ? notice("An earlier margin convention is unknown. Those margin and attachment values are omitted.") : ""}`;
  }
  function detail(s, layers) {
    const p = s.pos,
      g = s.graphic;
    const active = G.value(s.work, p, g.metric);
    const headers = [
      "Exam",
      "Tooth",
      "Depth",
      "Margin",
      "CAL",
      "B",
      "S",
      "P",
      "C",
      "MGJ",
      "Site grade",
      "Δ mm",
    ];
    const lines = layers.map((e, i) => {
      const t = M.find(e, p.tooth);
      const v = G.value(e, p, g.metric);
      const delta = i ? M.delta(v, active) : null;
      const cells = [
        `<b class="pg-layer${i}">${heads[i]}</b>`,
        esc(ctx.status(t)),
        ...[M.keys[0], M.keys[1], "cal", ...M.keys.slice(2)].map((k) => M.name(G.value(e, p, k))),
        delta == null ? "—" : (delta > 0 ? "+" : "") + delta,
      ];
      return `<tr>${cells.map((x) => `<td>${x}</td>`).join("")}</tr>`;
    });
    return `<div class="pg-details" id="pg-details"><div class="pg-title"><strong aria-live="polite">Tooth ${p.tooth} · ${p.site} · ${G.metrics[g.metric]} ${active == null ? "unrecorded" : active + " mm"}</strong>
    <div class="actions">${b(g.expanded ? "Hide readings" : "Show readings", "pg-read", "secondary", 'aria-controls="pg-readings" aria-expanded="' + !!g.expanded + '"')}${b("Previous site", "pg-step:-1")}${b("Next site", "pg-step:1")}${b("Go to chart site", "pg-entry", "")}</div></div>
    <div id="pg-readings" ${g.expanded ? "" : "hidden"}><div class="pg-table"><table><thead><tr>${headers.map((x) => `<th scope="col">${x}</th>`).join("")}</tr></thead><tbody>${lines.join("")}</tbody></table></div>
    <small>B bleeding · S suppuration · P plaque · C calculus · MGJ mucogingival junction · Site grade furcation · Δ current ${G.metrics[g.metric].toLowerCase()} minus earlier at this site.</small></div></div>`;
  }
  function rowsFor(model, view) {
    return model.rows.filter(
      (r) => view === "all" || view === r.key || view === (r.upper ? "upper" : "lower"),
    );
  }
  function draw(s, { info, warn, stale }) {
    const g = s.graphic,
      { existing, layers } = sources(s);
    const model = G.chart(layers, g.metric, g.flag);
    const visible = rowsFor(model, g.view);
    if (
      !visible.some((r) => r.sites.some((p) => p.tooth === s.pos.tooth && p.site === s.pos.site))
    ) {
      const { tooth, site } = visible[0].sites[0];
      s.pos = { tooth, site };
    }
    const header = toolbar(
      "Graphic perio chart",
      info,
      actions(
        b("Back to measurements", "pg-back"),
        b("Export readings", "pg-csv"),
        b("Print graphic", "pg-print", "", stale ? "disabled" : ""),
      ),
    );
    const charts = visible.map((r) => plot(r, model, s, false)).join("");
    return `<div id="pd-chart" class="pg-page" data-id="${s.work.id}">${header}${warn}${selectors(s, existing)}${legend(model, layers)}${reference(model, layers)}${detail(s, layers)}
   <div class="pg-viewport">${charts}</div></div>`;
  }
  function currentGraphic() {
    const s = ctx.focused();
    if (!s.graphic?.visible || !$("#pg-details"))
      throw Error("Reopen the graphic chart for this exam.");
    return s;
  }
  function choose(s, tooth, site, focus) {
    if (!M.order.some((p) => p.tooth === tooth && p.site === site)) return;
    s.pos = { tooth, site };
    ctx.reset(s);
    const { layers } = sources(s);
    $("#pg-details").outerHTML = detail(s, layers);
    for (const rail of document.querySelectorAll(".pg-scroll")) {
      const found = rail.querySelector(`[data-pg-site="${tooth}:${site}"]`);
      const list = [...rail.querySelectorAll("[data-pg-site]")];
      for (const el of list) {
        el.setAttribute("aria-pressed", String(el === found));
        el.setAttribute("tabindex", el === (found || list[0]) ? "0" : "-1");
      }
      if (found && focus) {
        found.focus({ preventScroll: true });
        found.scrollIntoView({ block: "nearest", inline: "nearest" });
      }
    }
  }
  action("pd-picture", () => {
    const s = ctx.focused();
    s.graphic ??= { metric: s.metric || M.keys[0], flag: "bleeding", third: null, view: "all" };
    s.graphic.origin = s.pos;
    s.graphic.visible = true;
    if (!s.previous || s.previous === s.graphic.third) s.graphic.third = null;
    ctx.reset(s);
    render();
    window.scrollTo(0, 0);
  });
  function back(move) {
    const s = currentGraphic();
    s.graphic.visible = false;
    if (move)
      s.key =
        M.keys.includes(s.graphic.metric) && M.allowed(s.pos, s.graphic.metric)
          ? s.graphic.metric
          : M.keys[0];
    else s.pos = s.graphic.origin;
    if (move && s.guide) {
      s.ended = false;
      if (perioPathModel.index(s) < 0 || !perioPathModel.eligible(s, s)) {
        s.guide = null;
        notify("Left guided entry to open this chart site.");
      }
    }
    ctx.refresh(move);
    if (!move) window.scrollTo(0, 0);
  }
  action("pg-back", () => back(false));
  action("pg-entry", () => back(true));
  action("pg-read", () => {
    const s = currentGraphic();
    s.graphic.expanded = !s.graphic.expanded;
    $("#pg-details").outerHTML = detail(s, sources(s).layers);
    document.querySelector('[data-work="pg-read"]').focus({ preventScroll: true });
  });
  function step(direction, focus = true) {
    const s = currentGraphic();
    const all = [...document.querySelectorAll(".pg-viewport [data-pg-site]")];
    const index = all.findIndex((el) => el.getAttribute("aria-pressed") === "true");
    const target = all[index + Number(direction)];
    if (!target) return;
    const [tooth, site] = target.dataset.pgSite.split(":");
    choose(s, tooth, site, focus);
  }
  action("pg-step", (direction) => step(direction));
  document.addEventListener("change", (event) => {
    const key = event.target.dataset?.pgSelect;
    if (!key) return;
    const s = currentGraphic(),
      v = event.target.value;
    if (key === "previous") {
      s.previous = +v || null;
      if (!s.previous || s.previous === s.graphic.third) s.graphic.third = null;
    } else if (key === "third") s.graphic.third = +v || null;
    else if (["metric", "flag", "view"].includes(key)) s.graphic[key] = v;
    render();
    $(`[data-pg-select="${key}"]`)?.focus({ preventScroll: true });
  });
  document.addEventListener("click", (event) => {
    const node = event.target.closest("[data-pg-site]");
    if (!node) return;
    const [tooth, site] = node.dataset.pgSite.split(":");
    choose(currentGraphic(), tooth, site, false);
  });
  document.addEventListener("keydown", (event) => {
    const node = event.target.closest("[data-pg-site]");
    if (!node || event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
    const k = event.key;
    if (!["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp", "Enter", " "].includes(k)) return;
    event.preventDefault();
    const [tooth, site] = node.dataset.pgSite.split(":");
    choose(currentGraphic(), tooth, site, true);
    if (k.startsWith("Arrow"))
      step({ ArrowRight: 1, ArrowLeft: -1, ArrowUp: -48, ArrowDown: 48 }[k]);
  });
  action("pg-csv", () => {
    const s = currentGraphic();
    return download(
      `perio-${patientId}-comparison-${s.work.id}${s.dirty ? "-unsaved" : ""}`,
      M.csv(sources(s).layers),
      "csv",
    );
  });
  action("pg-print", () => {
    const s = currentGraphic(),
      e = s.work;
    if (e.revision !== ctx.saved(e.id)?.revision)
      throw Error("Review the current exam before printing.");
    const { layers } = sources(s);
    const model = G.chart(layers, s.graphic.metric, s.graphic.flag);
    const charts = rowsFor(model, s.graphic.view);
    const groups = [];
    for (let i = 0; i < charts.length; i += 2) {
      groups.push(`<section class="pg-sheet"><h2>${esc(current().name)} · Periodontal chart</h2><p>Patient #${patientId} · DOB ${esc(current().dob || "—")} · Exam #${e.id} · Revision ${e.revision}${s.dirty ? " · Unsaved draft readings" : ""}</p>
       ${legend(model, layers)}${reference(model, layers)}${charts
         .slice(i, i + 2)
         .map((r) => plot(r, model, s, true))
         .join("")}</section>`);
    }
    paper("Graphic perio chart", `<article class="pg-print">${groups.join("")}</article>`);
  });
  window.enamelPerioGraphic = { initialize, draw };
})();

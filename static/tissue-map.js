"use strict";
(() => {
  const areas = () => workspace.records("tissue_regions");
  const area = (id) => areas().find((r) => r.id === id);
  const centre = (r) => ({ x: r.x, y: r.y });
  const tones = {
    lip: ["#f9b8ae", "#eb968e"],
    gum: ["#f5aa9e", "#f7c5b7"],
    light: ["#ffded0", "#fac7bd"],
    pale: ["#ffeddf", "#ffdac6"],
    tongue: ["#f9bcb3", "#f0999d"],
    throat: ["#eab0a9", "#dfa29e"],
    clear: ["#dbf5ea", "#c2eadd"],
    finding: ["#ffeabf", "#fbd797"],
  };
  const inside = (r, { x, y }) => {
    let hit = false;
    const points = r.points;
    for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
      const [a, b] = points[i],
        [c, d] = points[j];
      const cross = (x - a) * (d - b) - (y - b) * (c - a);
      if (
        !cross &&
        x >= Math.min(a, c) &&
        x <= Math.max(a, c) &&
        y >= Math.min(b, d) &&
        y <= Math.max(b, d)
      )
        return true;
      if (b > y !== d > y && cross < 0 === d > b) hit = !hit;
    }
    return hit;
  };
  function point(svg, clientX, clientY, r) {
    const coords = new DOMPoint(clientX, clientY).matrixTransform(svg.getScreenCTM().inverse());
    const p = { x: Math.round(coords.x), y: Math.round(coords.y) };
    if (inside(r, p)) return p;
    const nearest = r.points
      .slice()
      .sort(([a, b], [c, d]) => Math.hypot(a - p.x, b - p.y) - Math.hypot(c - p.x, d - p.y))[0];
    return { x: nearest[0], y: nearest[1] };
  }
  // The only selectable surfaces are the polygons in the versioned region
  // library. Surrounding teeth and landmarks provide visual orientation.
  function contour(points) {
    const mid = ([x, y], [a, b]) => `${(x + a) / 2} ${(y + b) / 2}`;
    return `M${mid(points[0], points.at(-1))}${points.map((p, i) => `Q${p.join(" ")} ${mid(p, points[(i + 1) % points.length])}`).join("")}Z`;
  }
  function landmarks() {
    const teeth = [
      [393, 148, 0],
      [360, 150, -6],
      [329, 157, -18],
      [302, 171, -30],
      [281, 190, -48],
      [267, 207, -55],
      [393, 490, 0],
      [360, 487, 9],
      [328, 481, 16],
      [299, 471, 34],
      [277, 453, 55],
      [265, 429, 68],
    ];
    const crowns = [1, -1]
      .map((side) =>
        teeth
          .map(
            ([x, y, rotation], i) =>
              `<g transform="translate(${side > 0 ? x : 820 - x} ${y}) rotate(${side * rotation})"><rect x="-${i === 0 || i === 6 ? 15 : 13}" y="-7" width="${i === 0 || i === 6 ? 30 : 26}" height="14" rx="5" fill="#fffef8" stroke="#c7ad99" stroke-width="1.4"/></g>`,
          )
          .join(""),
      )
      .join("");
    const ridges = [0, 1, 2, 3]
      .map((i) => `<path d="M${371 + i * 2} ${164 + i * 7}q17 -5 32 0m14 0q18 -5 32 0"/>`)
      .join("");
    return `<g pointer-events="none" aria-hidden="true">${crowns}
      <g fill="none" stroke="#ab5e57" opacity=".33" stroke-width="1.8" stroke-linecap="round">
      ${ridges}<path d="M410 160v49 M410 353q-5 37 0 98 M380 350q30 20 60 0 M349 368q-18 38 7 73 M471 368q18 38 -7 73 M185 179q-35 95 -2 198 M635 179q35 95 2 198"/>
      <path d="M66 182v80 M48 204q-10 52 9 61 M84 204q10 52 -9 61 M726 185q10 -7 20 0 M764 185q10 -7 20 0 M756 188l-6 16 9 2 M733 241q22 14 44 0 M727 302l13 44 M783 302l-13 44"/>
      </g>
      <g class="tissue-caption"><text x="75" y="45">Patient right</text><text x="745" y="45">Patient left</text>
      <text x="65" y="132">Underside</text><text x="755" y="132">External</text></g></g>`;
  }
  function pin(p, index, angle, active) {
    return `<g class="tissue-pin" transform="translate(${p.x} ${p.y})" pointer-events="none">
    ${angle != null ? `<g transform="rotate(${Number(angle)})"><path d="M-22 0h44m-4 -4l4 4-4 4" stroke="#652b18" stroke-width="3.5" fill="none"/></g>` : ""}
    <circle r="${active ? 14 : 12}" stroke="#fff" stroke-width="2.5" fill="${active ? "#0c6758" : "#873b11"}"/>
    <text y="5" font-size="14" font-weight="750" fill="#fff">${index}</text></g>`;
  }
  let uid = 0;
  function draw(exam, { interactive = false, focus = null, active = null, zoom = null } = {}) {
    const stamp = "ts" + ++uid;
    const gradients = Object.entries(tones)
      .map(
        ([id, [from, to]]) =>
          `<linearGradient id="${stamp}-${id}" x1="0%" x2="0%" y1="0%" y2="100%"><stop stop-color="${from}"/><stop offset="1" stop-color="${to}"/></linearGradient>`,
      )
      .join("");
    const regions = areas().filter((r) => !zoom || r.id === zoom);
    const entries = exam.findings || [];
    const pins = entries.map((f, i) => {
      const r = area(f.region);
      const same = entries.slice(0, i).filter((e) => e.region === r.id && !e.point).length;
      return {
        ...(f.point || { x: r.x + same * 17, y: r.y }),
        region: f.region,
        index: f.number || i + 1,
        angle: f.measurements?.angle,
        active: false,
      };
    });
    if (active?.region)
      pins.push({
        ...(active.point || centre(area(active.region))),
        index: "+",
        region: active.region,
        active: true,
        angle: active.angle,
      });
    const zones = regions
      .map((r) => {
        const chosen = r.id === focus;
        const clear = exam.reviewed?.includes(r.id);
        const marked = entries.some((f) => f.region === r.id);
        const whole = entries.some((f) => f.region === r.id && !f.point);
        const tone = whole ? "finding" : clear ? "clear" : r.tone;
        const border = chosen ? "#006756" : marked ? "#ae541c" : clear ? "#23816d" : "#cb8e84";
        return `<g class="tissue-area ${chosen ? "selected" : ""}" ${interactive ? `data-region="${r.id}" role="button" tabindex="0" aria-pressed="${!!(marked || clear)}" aria-label="${esc(r.name)}"` : ""}>
       <title>${esc(r.name)} · ${marked ? "Finding recorded" : clear ? "Examined without a finding" : "No selection"}</title>
       <path d="${contour(r.points)}" fill="url(#${stamp}-${tone})" stroke="${border}" stroke-width="${chosen ? 4 : marked || clear ? 2.6 : 1.5}"/>
       ${interactive ? `<polygon points="${r.points.map((p) => p.join(",")).join(" ")}" fill="transparent"/>` : ""}</g>`;
      })
      .join("");
    const labels = regions
      .map((r) => {
        const side = r.id.includes("lateral_") || r.id.includes("retromolar");
        if (
          pins.some(
            (p) =>
              Math.abs(p.x - r.x) < Math.max(r.label.length * 4.3, 20) && Math.abs(p.y - r.y) < 23,
          )
        )
          return "";
        return `<text class="tissue-zone-text" transform="translate(${r.x} ${r.y}) ${side ? "rotate(-90)" : ""}" y="5" font-size="${side ? 12 : 15}">${esc(r.label)}</text>`;
      })
      .join("");
    let view = "0 0 820 610";
    if (zoom) {
      const points = area(zoom).points;
      const xx = points.map((p) => p[0]),
        yy = points.map((p) => p[1]);
      view = [
        Math.min(...xx) - 24,
        Math.min(...yy) - 24,
        Math.max(...xx) - Math.min(...xx) + 48,
        Math.max(...yy) - Math.min(...yy) + 48,
      ].join(" ");
    }
    return `<svg viewBox="${view}" class="tissue-map" role="${interactive ? "group" : "img"}" aria-label="Soft tissue chart, patient right on the left" xmlns="http://www.w3.org/2000/svg">
      <defs>${gradients}</defs>${zones}${zoom ? "" : landmarks()}
      <g pointer-events="none" text-anchor="middle">${labels}${pins
        .filter((p) => !zoom || p.region === zoom)
        .map((p) => pin(p, p.index, p.angle, p.active))
        .join("")}</g>
      </svg>`;
  }
  const legend = () =>
    `<div class="tissue-legend"><span>Unmarked</span><span>Examined, no finding</span><span>Finding</span></div>`;
  window.enamelTissueMap = { areas, area, centre, inside, point, draw, legend };
})();

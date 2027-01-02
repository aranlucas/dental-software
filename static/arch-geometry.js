"use strict";
// All geometry is local to the schematic. Coordinates are in display units.
const dentalGeometry = (() => {
  const { sin, cos, PI, pow, abs, max, min, sqrt, exp } = Math;
  const rad = (angle) => (angle * PI) / 180;
  const signed = (x, p) => Math.sign(x) * pow(abs(x), p);
  const smooth = (x) => min(1, max(0, x));
  const paint = Object.freeze({
    enamel: 0xfff8e8,
    root: 0xf1d7ac,
    implant: 0x9eb8c6,
    gingiva: 0xd78381,
    unerupted: 0xa9ada9,
    restoration: 0x859bb9,
    caries: 0xa13f44,
    fracture: 0x933885,
    extraction_planned: 0xe19636,
    other: 0x685387,
    planned: 0xd17f26,
    referred: 0xa573c0,
    existing: 0x4a91be,
    completed: 0x209582,
  });
  const codes = ["", "M", "O", "D", "B", "L", "F", "I"];
  function localRotation(p = {}) {
    const x = rad(p.tip_b || 0),
      y = rad(p.rotate || 0),
      z = rad(p.tip_m || 0);
    const sx = sin(x),
      cx = cos(x),
      sy = sin(y),
      cy = cos(y),
      sz = sin(z),
      cz = cos(z);
    return (m, o, b) => {
      const u = m * cz - o * sz,
        v = m * sz + o * cz;
      const w = v * sx + b * cx;
      return [u * cy + w * sy, v * cx - b * sx, -u * sy + w * cy];
    };
  }
  // Arc-length spacing keeps unlike crown widths next to one another.
  function arch(primary, upper, distance, side) {
    const radius = primary ? (upper ? 18 : 15.8) : upper ? 24 : 20.9;
    const a = min(distance / radius, PI * 0.475);
    const straight = max(0, distance - a * radius);
    const archHeight = primary ? 15 : 22;
    const latitude = upper ? 0 : primary ? -2 : -2.2;
    return {
      cx: side * (radius * sin(a) + straight * cos(a)),
      cz: archHeight - radius * (1 - cos(a)) - straight * sin(a) + latitude,
      mx: -side * cos(a),
      mz: sin(a),
      bx: side * sin(a),
      bz: cos(a),
    };
  }
  function basis(t, gap) {
    const side = t.right ? -1 : 1,
      up = t.upper ? 1 : -1;
    const c = arch(t.primary, t.upper, t.distance, side);
    const p = t.pose || {},
      rotate = localRotation(p);
    const height = up * (gap * 0.5 + t.ch * 0.5 + 0.1 * t.position);
    return (m, o, b) => {
      const local = rotate(m, o, b);
      m = local[0] + (p.shift_m || 0) * 0.25;
      o = local[1] + (p.shift_o || 0) * 0.25;
      b = local[2] + (p.shift_b || 0) * 0.25;
      return [c.cx + c.mx * m + c.bx * b, height - up * o, c.cz + c.mz * m + c.bz * b];
    };
  }
  function cusps(t) {
    if (t.kind === "premolar") {
      return t.upper
        ? [
            [0.03, 0.5, 1],
            [0, -0.5, 0.93],
          ]
        : [
            [0, 0.49, 1],
            [0.07, -0.42, t.position === 3 ? 0.55 : 0.8],
          ];
    }
    if (t.kind !== "molar") return [];
    if (t.upper) {
      const peaks = [
        [0.42, 0.48, 0.98],
        [-0.42, 0.43, 0.88],
        [0.36, -0.45, 1],
      ];
      if (t.position !== 7 && !(t.primary && t.position === 3)) peaks.push([-0.43, -0.42, 0.72]);
      return peaks;
    }
    if (t.position === 5 || (t.primary && t.position === 4))
      return [
        [0.55, 0.42, 0.94],
        [-0.06, 0.47, 0.83],
        [-0.62, 0.31, 0.65],
        [0.41, -0.47, 1],
        [-0.35, -0.43, 0.9],
      ];
    return [
      [0.41, 0.46, 0.98],
      [-0.41, 0.46, 0.89],
      [0.42, -0.46, 1],
      [-0.42, -0.46, 0.94],
    ];
  }
  function roots(t) {
    if (t.kind === "molar") {
      return t.upper
        ? [
            [0.37, 0.34, 0.32, 0.31, 0.96],
            [-0.36, 0.34, 0.32, 0.31, 0.88],
            [0.04, -0.39, 0.44, 0.36, 1],
          ]
        : [
            [0.43, 0, 0.34, 0.64, 1],
            [-0.39, 0.02, 0.35, 0.64, 0.93],
          ];
    }
    if (t.kind === "premolar" && t.upper && t.position === 3)
      return [
        [0.01, 0.35, 0.53, 0.35, 1],
        [-0.02, -0.34, 0.53, 0.35, 0.96],
      ];
    return [[0, 0, 0.65, 0.69, 1]];
  }
  function distribute(teeth) {
    const sides = new Map();
    return [...teeth]
      .sort((a, b) => a.position - b.position)
      .map((t) => {
        const key = [t.primary, t.upper, t.right].join("-");
        const offset = sides.get(key) || 0;
        const step = t.md + (t.kind === "molar" ? 0.21 : 0.075);
        sides.set(key, offset + step);
        return { ...t, distance: offset + step / 2 };
      });
  }
  function geometry(teeth, options = {}) {
    const vertices = [],
      normals = [],
      colors = [],
      shades = [],
      patches = [],
      indices = [],
      owners = [],
      sites = [],
      anchors = [];
    const gap = options.gap ?? 7;
    const archTeeth = distribute(teeth);
    let owner = 0;
    function node(point, color, shade = 1) {
      const i = vertices.length / 3;
      vertices.push(...point);
      shades.push(shade);
      normals.push(0, 0, 0);
      colors.push((color >> 16) * shade, ((color >> 8) & 255) * shade, (color & 255) * shade);
      return i;
    }
    function triangle(a, b, c, side) {
      indices.push(a, b, c);
      owners.push(owner);
      sites.push(side);
      const A = 3 * a,
        B = 3 * b,
        C = 3 * c;
      const d = vertices[B] - vertices[A],
        e = vertices[B + 1] - vertices[A + 1],
        f = vertices[B + 2] - vertices[A + 2];
      const g = vertices[C] - vertices[A],
        h = vertices[C + 1] - vertices[A + 1],
        i = vertices[C + 2] - vertices[A + 2];
      const nx = e * i - f * h,
        ny = f * g - d * i,
        nz = d * h - e * g;
      for (const key of [A, B, C]) {
        normals[key] += nx;
        normals[key + 1] += ny;
        normals[key + 2] += nz;
      }
    }
    function stitch(a, b, face = () => 0, patch) {
      const n = a.length;
      for (let i = 0; i < n; i++) {
        const j = (i + 1) % n,
          s = face(i);
        const tint = patch?.(s);
        if (tint) patches.push([indices.length, tint]);
        triangle(a[i], b[i], a[j], s);
        triangle(a[j], b[i], b[j], s);
      }
    }
    const loop = (n, fn) => {
      const points = [];
      for (let i = 0; i < n; i++) {
        const a = (i * PI * 2) / n;
        points.push(fn(cos(a), sin(a), i));
      }
      return points;
    };
    // Roots leave a common cervical trunk. The posterior roots diverge
    // and taper, with a wider spread for the primary molars.
    function root(t, at) {
      const width = t.md / 2,
        depth = t.bl / 2,
        height = t.ch;
      const implant = t.state === "implant",
        multi = roots(t).length > 1;
      const start = -height * 0.42;
      if (implant) {
        const n = 24;
        let last = null;
        for (let ring = 0; ring <= 33; ring++) {
          const r = ring / 33,
            w = (2.25 - r * 0.62) * (ring < 3 ? 0.93 : ring === 33 ? 0.12 : ring % 2 ? 0.85 : 1);
          const points = loop(n, (x, z) =>
            node(at(x * w, start - r * t.rl, z * w), paint.implant, ring % 2 ? 0.85 : 1),
          );
          if (last) stitch(last, points);
          last = points;
        }
        return;
      }
      const def = roots(t);
      if (multi) {
        let last = null;
        for (const [y, size] of [
          [0, 0.74],
          [0.12, 0.75],
          [0.21, 0.69],
          [0.26, 0.6],
          [0.31, 0.32],
          [0.33, 0.008],
        ]) {
          const points = loop(28, (x, z) =>
            node(at(x * width * size, start - y * t.rl, z * depth * size), paint.root, 1 - y * 0.5),
          );
          if (last) stitch(last, points);
          last = points;
        }
      }
      for (const [x, z, w, d, length] of def) {
        let last = null;
        for (const [r, s] of [
          [0, 1],
          [0.14, 1.02],
          [0.3, 0.96],
          [0.5, 0.83],
          [0.72, 0.6],
          [0.89, 0.36],
          [0.96, 0.23],
          [0.99, 0.12],
          [1, 0.003],
        ]) {
          const spread = multi ? 0.55 + pow(r, 0.87) * (t.primary ? 1.85 : 1.02) : 0;
          const centerM = x * spread - 0.16 * pow(r, 3),
            centerB = z * spread + 0.07 * r * r;
          const points = loop(20, (a, b) => {
            const groove = multi ? 1 - 0.12 * Math.pow(a, 8) * Math.sin(PI * r) : 1;
            return node(
              at(
                width * (centerM + w * s * a * groove),
                start - r * length * t.rl,
                depth * (centerB + d * s * b),
              ),
              paint.root,
              0.9 + 0.08 * sin(PI * r),
            );
          });
          if (last) stitch(last, points);
          last = points;
        }
      }
    }
    function crown(t, at) {
      const width = t.md * 0.5,
        depth = t.bl * 0.5,
        height = t.ch;
      const front = t.kind === "incisor" || t.kind === "canine",
        point = t.kind === "canine";
      const n = 48,
        peaks = cusps(t);
      const exponent = t.kind === "molar" ? 0.61 : front ? 0.67 : 0.77;
      const base = t.state === "unerupted" ? paint.unerupted : paint.enamel;
      const surface = (x, z, inside) => {
        if (inside) return front ? 7 : 2;
        if (abs(x) >= abs(z)) return x > 0 ? 1 : 3;
        return z > 0 ? (front ? 6 : 4) : 5;
      };
      function color(side, h) {
        // A cervical band marks a whole-tooth entry. All overlapping
        // entries are also listed separately beside the model.
        const key = side === 4 || side === 6 ? 4 : side === 2 || side === 7 ? 2 : side;
        return t.accent && h >= 0.14 && h <= 0.23 ? t.accent : t.surfaces?.[key];
      }
      let prev = null;
      const rows = front
        ? [
            [0, 0.72, 0.74],
            [0.07, 0.78, 0.87],
            [0.15, 0.86, 0.95],
            [0.22, 0.89, 0.96],
            [0.38, 0.94, 0.89],
            [0.55, 0.98, 0.75],
            [0.74, 1, 0.53],
            [0.85, 0.99, 0.35],
            [0.94, 0.94, 0.21],
            [0.98, 0.85, 0.135],
            [1, 0.64, 0.11],
            [1.005, 0.31, 0.055],
            [1.006, 0.001, 0.001],
          ]
        : [
            [0, 0.74],
            [0.07, 0.81],
            [0.15, 0.89],
            [0.22, 0.94],
            [0.38, 0.992],
            [0.53, 1],
            [0.66, 0.995],
            [0.74, 0.97],
            [0.81, 0.93],
            [0.856, 0.87],
            [0.89, 0.81],
            [0.904, 0.75],
            [0.912, 0.69],
            [0.917, 0.63],
            [0.92, 0.57],
            [0.92, 0.51],
            [0.916, 0.45],
            [0.91, 0.39],
            [0.902, 0.33],
            [0.894, 0.27],
            [0.89, 0.21],
            [0.888, 0.15],
            [0.885, 0.09],
            [0.884, 0.04],
            [0.884, 0.0001],
          ];
      for (const [h, w, d = w] of rows) {
        const inner = front ? h > 0.95 : w <= 0.75 && h > 0.8;
        const ring = loop(n, (u, v) => {
          let x = signed(u, exponent) * w,
            z = signed(v, exponent) * d,
            y = h,
            shade = 1;
          if (front) {
            // A broad incisal edge vs. a single canine cusp. A small
            // palatal hollow separates the marginal ridges.
            x *= 1 + 0.03 * h - (point ? 0.24 : 0.021) * smooth((h - 0.62) * 2.5);
            y -=
              (point ? 0.21 : x < 0 ? 0.087 : 0.047) *
              pow(abs(x), point ? 1.26 : 3.6) *
              smooth((h - 0.58) * 2.38);
            z += (point ? 0.12 : 0.24) * h;
            if (v < 0) z += 0.22 * exp(-22 * (h - 0.55) ** 2) * (1 - x * x);
            if (v > 0) z += (0.013 * cos(x * 3 * PI) + 0.036 * (1 - x * x)) * smooth(h * 3);
          } else {
            const detail = smooth((h - 0.7) / 0.17);
            let relief = 0;
            for (const [m, b, amp] of peaks) {
              relief += amp * exp(-((m - x) ** 2 * (peaks.length > 2 ? 8 : 4) + (b - z) ** 2 * 8));
            }
            const groove =
              exp(-pow(18 * (z + 0.083 * sin(x * 5)), 2)) * smooth((0.85 - abs(x)) * 3.3);
            const cross =
              peaks.length > 2
                ? exp(-pow(18 * (x + 0.071 * sin(z * 6)), 2)) * smooth((0.8 - abs(z)) * 3.3)
                : 0;
            y += detail * (0.17 * (relief - 0.26) - 0.056 * (groove + cross));
            shade -= detail * (0.17 * (groove + cross) + 0.06 * max(0, 1 - relief));
            if (t.upper && t.kind === "molar") x += z * 0.09 * h;
            if (t.kind === "molar" && z < 0) x *= 1 + z * 0.065;
          }
          y -= 0.034 * abs(u) * max(0, 1 - h * 3);
          shade *= 0.9 + 0.1 * smooth(h * 2.5) - 0.055 * pow(abs(x), 7);
          return node(at(x * width, (y - 0.5) * height, z * depth), base, shade);
        });
        if (prev)
          stitch(
            prev,
            ring,
            (i) => {
              const a = (2 * PI * (i + 0.5)) / n;
              return surface(cos(a), sin(a), inner);
            },
            (s) => color(s, h),
          );
        prev = ring;
      }
    }
    // The gingival strip is continuous between teeth. Sampled neighboring
    // crown heights and widths control the contour at each cervical margin.
    function gums(upper) {
      const row = archTeeth
        .filter((t) => t.upper === upper)
        .sort(
          (a, b) => (a.right ? -a.distance : a.distance) - (b.right ? -b.distance : b.distance),
        );
      if (!row.length) return;
      const primary = row[0].primary,
        sign = upper ? 1 : -1;
      const back = row[0].distance + row[0].md * 0.72;
      const count = primary ? 108 : 170;
      const control = [
        [-0.1, 0.27],
        [-0.14, 0.48],
        [-0.12, 0.65],
        [-0.06, 0.78],
        [0.06, 0.83],
        [0.2, 0.89],
        [0.42, 0.96],
        [0.68, 1],
        [0.84, 0.98],
        [0.94, 0.86],
        [1, 0.5],
        [1.02, 0],
      ];
      const profile = [
        ...control
          .slice()
          .reverse()
          .map(([a, b]) => [a, -b]),
        [0, 0],
        ...control.slice(0, -1),
      ];
      let prev = null;
      for (let i = 0; i <= count; i++) {
        const distance = back * ((2 * i) / count - 1);
        const c = arch(primary, upper, abs(distance), distance < 0 ? -1 : 1);
        let w = 0,
          h = 0,
          total = 0,
          f = 0,
          crest = 0;
        for (const t of row) {
          const r = (distance - (t.right ? -1 : 1) * t.distance) / (t.md + 0.26);
          const d = exp(-2.65 * r * r);
          total += d;
          h += d * (t.ch + 0.1 * t.position);
          w += d * t.bl;
          f = max(f, exp(-9 * r * r));
          crest = max(crest, exp(-72 * (abs(r) - 0.5) ** 2));
        }
        const height = h / total;
        const width = (w / total) * 0.5 + 1.33;
        const t = min(i, count - i);
        const round = t > 4 ? 1 : sqrt(1 - ((4 - t) / 4) ** 2);
        const strip = profile.map(([depth, radius]) => {
          const facial = radius > 0;
          const bulge = facial ? 0.25 + 0.13 * sin(abs(distance) * 0.42) : 0.55;
          const extrusion = (primary ? 5.25 : 7.4) * depth - 0.52;
          const outward = (width + f * bulge) * radius * round;
          const y = sign * (gap * 0.5 + height + extrusion - 0.87 * crest * (1 - depth));
          return node(
            [c.cx + c.bx * outward, y, c.cz + c.bz * outward],
            paint.gingiva,
            0.94 + 0.045 * f - 0.12 * max(0, depth),
          );
        });
        if (prev) stitch(prev, strip);
        prev = strip;
      }
    }
    for (const t of archTeeth) {
      const at = basis(t, gap);
      anchors.push({
        tooth: t.tooth,
        center: at(0, 0, 0),
        front: at(0, 0, t.bl * 0.52),
        edge: at(0, t.ch * 0.5, 0),
        upper: t.upper,
      });
      owner = anchors.length;
      if (t.hidden || t.state === "missing") continue;
      if (options.roots) root(t, at);
      crown(t, at);
    }
    owner = 0;
    if (!options.roots && options.gums !== false) for (const upper of [true, false]) gums(upper);
    for (let i = 0; i < normals.length; i += 3) {
      const mag =
        sqrt(
          normals[i] * normals[i] +
            normals[i + 1] * normals[i + 1] +
            normals[i + 2] * normals[i + 2],
        ) || 1;
      normals[i] /= mag;
      normals[i + 1] /= mag;
      normals[i + 2] /= mag;
    }
    // Share normals across a surface boundary but never blend colors from
    // another site. The patch and click map refer to exactly the same faces.
    const copies = new Map();
    for (const [offset, tint] of patches) {
      for (let i = offset; i < offset + 6; i++) {
        const source = indices[i],
          key = source * 0x1000000 + tint;
        if (!copies.has(key)) {
          const p = source * 3;
          const copy = node([vertices[p], vertices[p + 1], vertices[p + 2]], tint, shades[source]);
          normals[3 * copy] = normals[p];
          normals[3 * copy + 1] = normals[p + 1];
          normals[3 * copy + 2] = normals[p + 2];
          copies.set(key, copy);
        }
        indices[i] = copies.get(key);
      }
    }
    return {
      anchors,
      positions: new Float32Array(vertices),
      normals: new Float32Array(normals),
      colors: new Uint8ClampedArray(colors),
      indices: new Uint32Array(indices),
      owners: new Uint8Array(owners),
      sites: new Uint8Array(sites),
    };
  }
  return Object.freeze({
    geometry,
    localRotation,
    cusps,
    roots,
    distribute,
    basis,
    paint,
    codes: Object.freeze(codes),
  });
})();
if (typeof module === "object" && module.exports) module.exports = dentalGeometry;

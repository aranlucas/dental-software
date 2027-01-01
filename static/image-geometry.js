"use strict";
// Coordinates are fractions of the browser-decoded original. The display
// transformation and the measurement scale are independent of each other.
const imageGeometry = (() => {
  const clamp = (v, min = 0, max = 1) => Math.max(min, Math.min(max, v));
  const distance = (a, b, size) => Math.hypot((a.x - b.x) * size.width, (a.y - b.y) * size.height);
  function value(mark, size, reference) {
    const p = mark.points;
    if (mark.kind === "angle" && p.length === 3) {
      const ax = (p[0].x - p[1].x) * size.width,
        ay = (p[0].y - p[1].y) * size.height;
      const bx = (p[2].x - p[1].x) * size.width,
        by = (p[2].y - p[1].y) * size.height;
      if (Math.hypot(ax, ay) < 0.01 || Math.hypot(bx, by) < 0.01) return null;
      return {
        degrees: (Math.atan2(Math.abs(ax * by - ay * bx), ax * bx + ay * by) * 180) / Math.PI,
      };
    }
    if (!["distance", "path"].includes(mark.kind) || p.length < 2) return null;
    const pixels = p.slice(1).reduce((sum, point, i) => sum + distance(point, p[i], size), 0);
    if (pixels < 0.01) return null;
    if (!reference) return { pixels, mm: null };
    const length = distance(reference.points[0], reference.points[1], size);
    if (
      length < 1 ||
      reference.length_mm < 0.01 ||
      reference.length_mm > 1000 ||
      !Number.isFinite(reference.length_mm)
    )
      throw Error("Select two separate reference points and enter a known length.");
    return { pixels, mm: (pixels / length) * reference.length_mm };
  }
  const label = (v) =>
    !v
      ? ""
      : v.degrees != null
        ? `${v.degrees.toFixed(1)}°`
        : v.mm != null
          ? `${v.mm.toFixed(2)} mm`
          : `${v.pixels.toFixed(1)} px`;
  const neutral = () => ({ zoom: 1, cx: 0.5, cy: 0.5, rotation: 0, mirror: false });
  function mapping({ width: w, height: h }, size, v) {
    const { width, height } = size;
    const turn = (v.rotation / 90) % 4,
      swap = turn % 2 !== 0;
    const scale = Math.min(w / (swap ? height : width), h / (swap ? width : height)) * v.zoom;
    const a = [1, 0, -1, 0][turn],
      b = [0, 1, 0, -1][turn],
      f = v.mirror ? -1 : 1;
    const apply = (p) => {
      const x = (p.x - v.cx) * width * f * scale,
        y = (p.y - v.cy) * height * scale;
      return { x: w / 2 + x * a - y * b, y: h / 2 + x * b + y * a };
    };
    const reverse = (p, bounded = true) => {
      const x = p.x - w / 2,
        y = p.y - h / 2;
      const u = v.cx + (f * (a * x + b * y)) / scale / width,
        z = v.cy + (a * y - b * x) / scale / height;
      if (!bounded) return { x: u, y: z };
      return u < -1e-9 || u > 1.000000001 || z < -1e-9 || z > 1.000000001
        ? null
        : { x: clamp(u), y: clamp(z) };
    };
    function transform(ctx) {
      ctx.translate(w / 2, h / 2);
      ctx.rotate((v.rotation * Math.PI) / 180);
      ctx.scale(f * scale, scale);
      ctx.translate(-width * v.cx, -height * v.cy);
    }
    function center(origin, target) {
      const x = reverse(origin, false),
        y = reverse(target, false);
      return { ...v, cx: clamp(v.cx + x.x - y.x), cy: clamp(v.cy + x.y - y.y) };
    }
    function zoomAt(position, z) {
      const point = reverse(position, false),
        zoom = clamp(z, 1, 8),
        ratio = v.zoom / zoom;
      if (zoom === 1) return { ...v, zoom, cx: 0.5, cy: 0.5 };
      return {
        ...v,
        zoom,
        cx: clamp(point.x + (v.cx - point.x) * ratio),
        cy: clamp(point.y + (v.cy - point.y) * ratio),
      };
    }
    return { apply, reverse, scale, transform, center, zoomAt };
  }
  return { distance, value, label, neutral, mapping };
})();
if (typeof module === "object" && module.exports) module.exports = imageGeometry;

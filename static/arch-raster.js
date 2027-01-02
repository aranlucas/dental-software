"use strict";
// Orthographic triangle renderer with a depth buffer and matching pick map.
// No GPU context, remote module, system font or external models are needed.
const dentalRaster = (() => {
  const { cos, sin, PI, max, min, ceil, floor, abs } = Math;
  function rotate(yaw, pitch) {
    const y = (yaw * PI) / 180,
      x = (pitch * PI) / 180;
    const cx = cos(x),
      sx = sin(x),
      cy = cos(y),
      sy = sin(y);
    return [cy, 0, sy, sx * sy, cx, -sx * cy, -cx * sy, sx, cx * cy];
  }
  // A comparison shares the union of both projections so motion cannot
  // be hidden by a different scale or centering in the two panels.
  function bounds(models, camera = {}) {
    const m = rotate(camera.yaw || 0, camera.pitch || 0);
    let left = Infinity,
      right = -Infinity,
      top = -Infinity,
      bottom = Infinity;
    for (const { positions: p } of models)
      for (let i = 0; i < p.length; i += 3) {
        const x = p[i],
          y = p[i + 1],
          z = p[i + 2];
        const a = m[0] * x + m[2] * z,
          b = m[3] * x + m[4] * y + m[5] * z;
        left = min(left, a);
        right = max(right, a);
        top = max(top, b);
        bottom = min(bottom, b);
      }
    return Number.isFinite(left) ? { left, right, top, bottom } : null;
  }
  function allocate(width, height, count) {
    const length = width * height;
    return {
      width,
      height,
      buffer: new Uint8ClampedArray(length * 4),
      depth: new Float32Array(length),
      pick: new Uint16Array(length),
      projected: new Float32Array(count),
      light: new Uint8ClampedArray(count),
    };
  }
  function render(model, width, height, camera = {}, reuse) {
    if (
      !Number.isInteger(width) ||
      !Number.isInteger(height) ||
      width <= 0 ||
      height <= 0 ||
      width * height > 5500000
    )
      throw Error("Unsupported tooth model size.");
    const { positions: p, normals: n, colors, indices, owners, sites, anchors } = model;
    const frame =
      reuse?.width === width && reuse.height === height && reuse.projected.length === p.length
        ? reuse
        : allocate(width, height, p.length);
    const { buffer, depth, pick, projected: screen, light } = frame;
    const selected = anchors.findIndex((a) => a.tooth === camera.selected) + 1;
    const m = rotate(camera.yaw || 0, camera.pitch || 0);
    let left = Infinity,
      right = -Infinity,
      top = -Infinity,
      bottom = Infinity;
    buffer.fill(0);
    depth.fill(-Infinity);
    pick.fill(0);
    for (let i = 0; i < p.length; i += 3) {
      const x = p[i],
        y = p[i + 1],
        z = p[i + 2];
      const a = m[0] * x + m[2] * z,
        b = m[3] * x + m[4] * y + m[5] * z,
        d = m[6] * x + m[7] * y + m[8] * z;
      screen[i] = a;
      screen[i + 1] = b;
      screen[i + 2] = d;
      left = min(a, left);
      right = max(a, right);
      top = max(b, top);
      bottom = min(b, bottom);
      const nx = n[i],
        ny = n[i + 1],
        nz = n[i + 2];
      const vz = m[6] * nx + m[7] * ny + m[8] * nz,
        sign = vz < 0 ? -1 : 1;
      const vx = sign * (m[0] * nx + m[2] * nz),
        vy = sign * (m[3] * nx + m[4] * ny + m[5] * nz),
        toward = abs(vz);
      const diffuse = max(-0.5, -0.39 * vx + 0.54 * vy + 0.743 * toward);
      const half = max(0, -0.208 * vx + 0.29 * vy + 0.934 * toward);
      const specular = half ** 36 * 31;
      const edge = (1 - toward) ** 3;
      const intensity =
        (0.685 + 0.317 * diffuse + 0.052 * max(0, vx) + 0.018 * edge) *
        (0.97 + 0.07 * min(1, max(-0.8, d / 29)));
      light[i] = colors[i] * intensity + specular + 1;
      light[i + 1] = colors[i + 1] * intensity + specular + edge * 9;
      light[i + 2] = colors[i + 2] * intensity + specular + edge * 17 + 4;
    }
    if (!p.length) {
      frame.project = () => [width / 2, height / 2, 0];
      return frame;
    }
    if (camera.fit) ({ left, right, top, bottom } = camera.fit);
    const scale =
      min(width / max(24, right - left), height / max(22, top - bottom)) *
      0.91 *
      (camera.zoom || 1);
    const tx = width * (0.5 + (camera.dx || 0)) - scale * (right + left) * 0.5;
    const ty = height * (0.5 + (camera.dy || 0)) + scale * (top + bottom) * 0.5;
    frame.project = ([x, y, z]) => [
      tx + scale * (m[0] * x + m[2] * z),
      ty - scale * (m[3] * x + m[4] * y + m[5] * z),
      m[6] * x + m[7] * y + m[8] * z,
    ];
    frame.scale = scale;
    for (let i = 0; i < screen.length; i += 3) {
      screen[i] = tx + screen[i] * scale;
      screen[i + 1] = ty - screen[i + 1] * scale;
    }
    // Barycentric interpolation uses the same z value for color and tooth
    // selection, including occluded lingual surfaces and overlapping poses.
    for (let k = 0, tri = 0; k < indices.length; k += 3, tri++) {
      const a = indices[k] * 3,
        b = indices[k + 1] * 3,
        c = indices[k + 2] * 3;
      const ax = screen[a],
        bx = screen[b],
        cx = screen[c];
      const x0 = max(0, ceil(min(ax, bx, cx))),
        x1 = min(width - 1, floor(max(ax, bx, cx)));
      if (x1 < x0) continue;
      const ay = screen[a + 1],
        by = screen[b + 1],
        cy = screen[c + 1];
      const y0 = max(0, ceil(min(ay, by, cy))),
        y1 = min(height - 1, floor(max(ay, by, cy)));
      if (y1 < y0) continue;
      const det = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
      if (abs(det) < 0.00001) continue;
      const ua = (by - cy) / det,
        ub = (cy - ay) / det,
        va = (cx - bx) / det,
        vb = (ax - cx) / det;
      const za = screen[a + 2],
        zb = screen[b + 2],
        zc = screen[c + 2];
      const target = owners[tri] * 8 + sites[tri];
      for (let y = y0; y <= y1; y++) {
        let u = ua * (x0 - cx) + va * (y - cy),
          v = ub * (x0 - cx) + vb * (y - cy);
        let index = y * width + x0;
        for (let x = x0; x <= x1; x++, u += ua, v += ub, index++) {
          if (u < -0.000001 || v < -0.000001 || u + v > 1.000001) continue;
          const w = 1 - u - v;
          const z = u * za + v * zb + w * zc;
          if (z <= depth[index]) continue;
          depth[index] = z;
          pick[index] = target;
          const pixel = index * 4;
          buffer[pixel] = u * light[a] + v * light[b] + w * light[c];
          buffer[pixel + 1] = u * light[a + 1] + v * light[b + 1] + w * light[c + 1];
          buffer[pixel + 2] = u * light[a + 2] + v * light[b + 2] + w * light[c + 2];
          buffer[pixel + 3] = 255;
        }
      }
    }
    if (camera.quick !== true || selected) {
      const step = max(1, Math.round(width / 420)),
        yStep = width * step;
      for (let y = step; y < height - step; y++) {
        for (let k = y * width + step, end = (y + 1) * width - step; k < end; k++) {
          const z = depth[k];
          if (z === -Infinity) continue;
          const j = k * 4;
          if (
            selected &&
            pick[k] >> 3 === selected &&
            (pick[k - step] >> 3 !== selected ||
              pick[k + step] >> 3 !== selected ||
              pick[k - yStep] >> 3 !== selected ||
              pick[k + yStep] >> 3 !== selected)
          ) {
            buffer[j] = 39;
            buffer[j + 1] = 211;
            buffer[j + 2] = 172;
            continue;
          }
          if (camera.quick) continue;
          const shadow = (d) => min(1, max(0, (d - z) * 0.84 - 0.43));
          const occlusion =
            shadow(depth[k - step]) +
            shadow(depth[k + step]) +
            shadow(depth[k - yStep]) +
            shadow(depth[k + yStep]);
          if (occlusion) {
            const f = 1 - 0.092 * occlusion;
            buffer[j] *= f;
            buffer[j + 1] *= f;
            buffer[j + 2] *= f;
          }
        }
      }
    }
    return frame;
  }
  function at(model, frame, x, y) {
    x = floor(x);
    y = floor(y);
    if (!(x >= 0 && x < frame.width && y >= 0 && y < frame.height)) return null;
    const value = frame.pick[y * frame.width + x];
    const anchor = model.anchors[(value >> 3) - 1];
    return anchor ? { tooth: anchor.tooth, site: value & 7 } : null;
  }
  return Object.freeze({ render, at, rotate, bounds });
})();
if (typeof module === "object" && module.exports) module.exports = dentalRaster;

"use strict";
const dicomWindow = (() => {
  const linear = (sample, center, width) => {
    const middle = center - 0.5,
      half = (width - 1) * 0.5;
    if (sample <= middle - half) return 0;
    if (sample > middle + half) return 255;
    return Math.round(((sample - middle) / (width - 1) + 0.5) * 255);
  };
  const read = ({ rows, columns, bits_stored, bits_allocated }, bytes) => {
    const n = rows * columns;
    if (
      n < 1 ||
      n > 4_800_000 ||
      !Number.isInteger(n) ||
      ![8, 16].includes(bits_allocated) ||
      !Number.isInteger(bits_stored) ||
      bits_stored < 8 ||
      bits_stored > bits_allocated ||
      bytes.byteLength !== (n * bits_allocated) / 8
    )
      throw Error("Image data and dimensions disagree.");
    const view = new DataView(bytes),
      samples = new Uint16Array(n),
      mask = 2 ** bits_stored - 1,
      bins = new Uint32Array(256);
    let low = mask,
      high = 0;
    for (let i = 0; i < n; i++) {
      const sample = (bits_allocated === 8 ? view.getUint8(i) : view.getUint16(i * 2, true)) & mask;
      if (sample < low) low = sample;
      if (sample > high) high = sample;
      samples[i] = sample;
      bins[sample >> (bits_stored - 8)]++;
    }
    return { samples, low, high, bins };
  };
  const stretch = (low, high) => ({ center: (low + high + 1) / 2, width: high - low + 1 });
  function paint(view, negative, params, out) {
    const { center, width, invert } = params;
    if (
      !Number.isFinite(center) ||
      !Number.isFinite(width) ||
      Math.abs(center) > 1000000 ||
      width < 1 ||
      width > 1000000 ||
      typeof invert !== "boolean"
    )
      throw Error("Use a finite center and a width of at least one.");
    if (out.length !== view.samples.length * 4)
      throw Error("Select a display surface matching this image.");
    const reverse = negative !== invert,
      colors = new Uint8Array(view.high + 1);
    for (let i = view.low; i <= view.high; i++) {
      const c = linear(i, center, width);
      colors[i] = reverse ? 255 - c : c;
    }
    for (let i = 0; i < view.samples.length; i++) {
      const gray = colors[view.samples[i]],
        j = i * 4;
      out[j] = out[j + 1] = out[j + 2] = gray;
      out[j + 3] = 255;
    }
  }
  return { read, linear, stretch, paint };
})();
if (typeof module !== "undefined") module.exports = dicomWindow;

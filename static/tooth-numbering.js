"use strict";
// Canonical IDs never depend on display settings. In particular, "51"
// means different sites in Universal and FDI. Do not guess from the code.
const toothNumbering = (() => {
  const systems = Object.freeze({
    universal: "Universal",
    fdi: "FDI",
    palmer: "Palmer",
    haderup: "Haderup",
  });
  const entries = [];
  const bySystem = Object.fromEntries(Object.keys(systems).map((k) => [k, new Map()]));
  for (const primary of [false, true]) {
    const size = primary ? 5 : 8;
    for (let index = 0; index < 4 * size; index++) {
      const id = primary ? String.fromCharCode(65 + index) : String(index + 1);
      const q = Math.floor(index / size);
      const rank = q % 2 ? 1 + (index % size) : size - (index % size);
      const sign = q < 2 ? "+" : "−";
      const n = String(rank).padStart(primary ? 2 : 1, "0");
      const mapped = Object.freeze({
        universal: id,
        primary,
        fdi: String((q + (primary ? 5 : 1)) * 10 + rank),
        palmer: ["UR", "UL", "LL", "LR"][q] + (primary ? String.fromCharCode(64 + rank) : rank),
        haderup: [0, 3].includes(q) ? n + sign : sign + n,
      });
      entries.push(mapped);
      for (const [name, lookup] of Object.entries(bySystem)) lookup.set(mapped[name], id);
      const extra = primary ? id + "S" : String(index + 51);
      bySystem.universal.set(extra, extra);
    }
  }
  const sites = new Map(entries.map((e) => [e.universal, e]));
  function parse(system, value) {
    if (!Object.hasOwn(systems, system) || typeof value !== "string") return null;
    const code = value.trim().toUpperCase().replaceAll("-", "−");
    return bySystem[system].get(code) ?? null;
  }
  function convert(id, system) {
    const universal = String(id);
    if (!Object.hasOwn(systems, system) || !bySystem.universal.has(universal)) return null;
    if (system === "universal") return universal;
    return sites.get(universal)?.[system] ?? null;
  }
  function describe(id) {
    return sites.get(String(id)) || null;
  }
  return Object.freeze({ systems, entries: Object.freeze(entries), parse, convert, describe });
})();
if (typeof module !== "undefined") module.exports = toothNumbering;

"use strict";
const noteSitesModel = (() => {
  const num = (n, start) => Array.from({ length: n }, (_, i) => String(start + i));
  const primary = Array.from({ length: 20 }, (_, i) => String.fromCharCode(65 + i));
  const sets = [num(32, 1), primary, num(32, 51), primary.map((t) => t + "S")];
  function parse(raw) {
    if (/[^a-zA-Z0-9#,\s–-]/.test(raw))
      throw Error("Use Universal tooth identifiers and separate them with commas or spaces.");
    const text = raw
      .trim()
      .toUpperCase()
      .replace(/(^|[,\s–-])#(?=[0-9A-Z])/g, "$1")
      .replace(/\s*[-–]\s*/g, "-");
    if (!text) return [];
    const result = new Set();
    for (const token of text.split(/[,\s]+/)) {
      const [start, end, ...extra] = token.split("-"),
        list = sets.find((s) => s.includes(start));
      if (!list || extra.length || (end !== undefined && !list.includes(end)))
        throw Error(
          `Check ${token || "the tooth list"}. Use Universal IDs or a range within one set, such as 2-5 or A-D.`,
        );
      const from = list.indexOf(start),
        to = end ? list.indexOf(end) : from,
        step = from <= to ? 1 : -1;
      for (let i = from; ; i += step) {
        result.add(list[i]);
        if (i === to) break;
      }
    }
    return [...result];
  }
  function associated(note) {
    const direct = note.tooth_numbers || [];
    return [
      ...new Set([
        ...direct,
        ...(note.context?.services || []).map((s) => s.tooth).filter(Boolean),
      ]),
    ];
  }
  function matches(note, f) {
    if (f.date && f.date !== note.service_date) return false;
    if (f.provider && note.provider !== f.provider && note.secondary_provider !== f.provider)
      return false;
    if (f.teeth.length) {
      const teeth = associated(note);
      if (teeth.length === 0) return !!f.includeGeneral;
      return f.teeth.some((t) => teeth.includes(t));
    }
    return true;
  }
  return { parse, associated, matches, sets };
})();
if (typeof module === "object" && module.exports) module.exports = noteSitesModel;

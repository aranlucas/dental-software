"use strict";
// Each phrase is a transaction on an independent draft. Only complete,
// unambiguous phrases advance the pointer. A phrase cannot sign or save.
const perioCommands = ((M) => {
  const numbers =
    "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty".split(
      " ",
    );
  const keys = new Map(M.names.map((n, i) => [n.toLowerCase(), M.keys[i]]));
  const faces = new Map([
    ["facial", "B"],
    ["buccal", "B"],
    ["lingual", "L"],
  ]);
  const grades = ["mobility", "furcation"];
  const namedSites = new Map([
    ["mesial buccal", "MB"],
    ["mesial facial", "MB"],
    ["distal buccal", "DB"],
    ["distal facial", "DB"],
    ["mesial lingual", "ML"],
    ["distal lingual", "DL"],
  ]);
  const same = (a, b) => a.tooth === b.tooth && a.site === b.site;
  function siteName(text) {
    const code = namedSites.get(text) || faces.get(text) || text.toUpperCase();
    if (!M.sites.includes(code)) throw Error("Use a site such as DB, B, MB, DL, L or ML.");
    return code;
  }
  function whole(token) {
    const value = /^(0|[1-9]\d?)$/.test(token) ? Number(token) : numbers.indexOf(token);
    if (value < 0)
      throw Error("Separate whole numbers with spaces. Check the full phrase before continuing.");
    return value;
  }
  function toothNumber(words) {
    const token = words.shift();
    if (token === "thirty" || token === "twenty") {
      const next = numbers.indexOf(words[0]);
      if (next >= 1 && next <= 9) words.shift();
      return (token === "twenty" ? 20 : 30) + (next >= 1 && next <= 9 ? next : 0);
    }
    return whole(token);
  }
  function selectTooth(work, parts) {
    const tooth = String(toothNumber(parts));
    if (!M.numbers.includes(tooth)) throw Error("Select a tooth from 1 to 32.");
    if (M.inactive(M.find(work, tooth)))
      throw Error("This tooth is missing or skipped. Select a present tooth.");
    const side = parts.join(" ") || "buccal";
    if (faces.has(side))
      return M.order.find((p) => p.tooth === tooth && p.site.endsWith(faces.get(side)));
    return { tooth, site: siteName(side) };
  }
  function go(frame, id) {
    const back = id.startsWith("previous") || id === "back",
      byTooth = id.endsWith("tooth");
    let pos = frame.pos;
    if (frame.ended && back && !byTooth) return pos;
    do {
      pos = M.step(frame.work, pos, back ? -1 : 1);
      if (!pos) throw Error("End of this path. Select a tooth or change direction.");
    } while (byTooth && pos.tooth === frame.pos.tooth);
    return pos;
  }
  function change(work, t) {
    const teeth = [...work.teeth.filter((x) => x.tooth !== t.tooth), t].sort(
      (a, b) => +a.tooth - +b.tooth,
    );
    return { ...work, teeth };
  }
  function reading(words, key) {
    const flag = M.keys.indexOf(key) >= 2,
      token = words.shift();
    if (token === "clear") return null;
    if (flag) {
      if (token === "yes") return true;
      if (token === "no") return false;
      throw Error("Use yes or no in a flag row.");
    }
    const negative = token === "minus" || token === "negative" || token.startsWith("-");
    if (negative && key !== M.keys[1])
      throw Error("Negative readings are available only for margins.");
    if (!negative) return whole(token);
    const n = token.startsWith("-") && token.length > 1 ? token.slice(1) : words.shift();
    return -whole(n);
  }
  function input(frame, phrase) {
    if (
      frame.work?.status !== "draft" ||
      !M.keys.includes(frame.key) ||
      !M.order.some((p) => same(p, frame.pos))
    )
      throw Error("Choose a site in an editable exam.");
    if (typeof phrase !== "string" || !phrase.trim() || phrase.length > 180)
      throw Error("Use a short command or a group of readings.");
    const raw = phrase
      .trim()
      .toLowerCase()
      .replace(/[.!?]$/, "")
      .trim()
      .replace(/^(?:select|go to) tooth /, "tooth ")
      .replace(/^(?:probing depth|pocket depth|depths)\b/, "depth")
      .replace(/^(?:gingival margin|margins)\b/, "margin")
      .replace(/^tooth (twenty|thirty)-(?=[a-z])/, "tooth $1 ")
      .replace(/\u2212/g, "-")
      .replace(/,\s+/g, " ")
      .replace(/\s+/g, " ");
    const parts = raw.split(" ");
    if (
      [
        "undo",
        "undo last",
        "pause",
        "stop",
        "stop listening",
        "pause listening",
        "read back",
      ].includes(raw)
    ) {
      return { action: raw.startsWith("undo") ? "undo" : raw === "read back" ? "read" : "pause" };
    }
    let { work, pos, key, ended = false } = frame;
    const updated = () => ({ next: { work, pos, key, ended }, action: "entry", changes });
    const changes = [];
    if (
      raw.startsWith("tooth ") ||
      raw.startsWith("site ") ||
      [
        "next",
        "next site",
        "back",
        "previous",
        "previous site",
        "next tooth",
        "previous tooth",
      ].includes(raw)
    ) {
      if (parts[0] === "tooth") pos = selectTooth(work, parts.slice(1));
      else if (parts[0] === "site")
        pos = { tooth: pos.tooth, site: siteName(parts.slice(1).join(" ")) };
      else pos = go(frame, raw);
      ended = false;
      return updated();
    }
    if (ended) throw Error("The final site is complete. Choose a tooth or say previous.");
    if (M.inactive(M.find(work, pos.tooth)))
      throw Error("Choose a present tooth before entering measurements.");
    if (grades.includes(parts[0])) {
      const name = parts[0],
        value = parts[1] === "clear" ? null : whole(parts[1]);
      if (parts.length !== 2 || value > 3) throw Error("Use a single grade from 0 to 3, or clear.");
      const t = M.find(work, pos.tooth) || M.empty(pos.tooth);
      changes.push({ tooth: pos.tooth, site: "", key: name, before: t[name], after: value });
      work = change(work, { ...t, [name]: value });
      return updated();
    }
    function set(value, type, advance) {
      const before = M.at(work, pos.tooth, pos.site)?.[type] ?? null;
      work = change(work, M.entry(work, pos, type, value));
      changes.push({ ...pos, key: type, before, after: value });
      if (advance) {
        const next = M.step(work, pos, 1);
        if (!next) ended = true;
        else pos = next;
      }
    }
    if (
      ["mark", "no", "clear"].includes(parts[0]) &&
      parts.length === 2 &&
      M.keys.indexOf(keys.get(parts[1])) >= 2
    ) {
      set(parts[0] === "clear" ? null : parts[0] === "mark", keys.get(parts[1]), false);
      return updated();
    }
    if (raw === "clear" || raw === "clear site") {
      set(null, key, false);
      return updated();
    }
    if (keys.has(parts[0])) {
      key = keys.get(parts.shift());
      if (!parts.length) return updated();
    }
    while (parts.length) {
      if (ended)
        throw Error("The group goes past the final site. No readings from this phrase were added.");
      if (changes.length >= 12) throw Error("Use at most 12 readings in a phrase.");
      set(reading(parts, key), key, true);
    }
    if (!changes.length) throw Error("Check the command.");
    return updated();
  }
  function difference(base, work) {
    const entries = [];
    for (const n of M.numbers) {
      const a = M.find(base, n),
        z = M.find(work, n);
      if (a === z) continue;
      function add(site, key, from, to) {
        if ((from ?? null) !== (to ?? null))
          entries.push({ tooth: n, site, key, before: from ?? null, after: to ?? null });
      }
      for (const name of grades) add("", name, a?.[name], z?.[name]);
      for (const site of M.sites) {
        const before = a?.sites.find((v) => v.site === site),
          after = z?.sites.find((v) => v.site === site);
        for (const key of M.keys) add(site, key, before?.[key], after?.[key]);
      }
    }
    const position = (entry) =>
      M.order.findIndex((p) => p.tooth === entry.tooth && (!entry.site || p.site === entry.site));
    return entries.sort((a, b) => position(a) - position(b));
  }
  const title = (key) => M.names[M.keys.indexOf(key)] || key[0].toUpperCase() + key.slice(1);
  return { input, difference, title };
})(typeof module === "object" && module.exports ? require("./perio-model.js") : perioModel);
if (typeof module === "object" && module.exports) module.exports = perioCommands;

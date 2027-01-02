"use strict";
// A guide contains an ordered set of permissible positions. An exam's
// recorded values and tooth status are always read live, including on undo.
const perioPathModel = ((M) => {
  const passes = {
    ub: "Upper buccal",
    ul: "Upper lingual",
    lb: "Lower buccal",
    ll: "Lower lingual",
  };
  const names = {
    site: "Each site",
    tooth: "Each tooth surface",
    surface: "Each arch surface",
    round: "Entire route",
  };
  const sites = { all: "All sites", center: "Middle sites only", outer: "Mesial and distal sites" };
  const label = (k) => M.names[M.keys.indexOf(k)];
  const depth = M.keys[0],
    margin = M.keys[1];
  function preset(name, keys, extra = {}) {
    return {
      name,
      keys,
      passes: ["ub+", "ul-", "lb+", "ll-"],
      group: "site",
      sites: "all",
      skip_filled: true,
      exclude_implants: false,
      ...extra,
    };
  }
  const presets = [
    preset("Depths", [depth]),
    preset("Depth and margin", [depth, margin]),
    preset("Depth and MGJ", [depth, "mgj_mm"]),
    preset("Paired flags", ["bleeding", "suppuration"]),
    preset("Margin after depths", [depth, margin], { group: "round" }),
    preset("Plaque and calculus", ["plaque", "calculus"]),
    preset("Buccal then lingual", [depth], { passes: ["ub+", "lb+", "ll-", "ul-"] }),
  ];
  function surface(code) {
    const [arch, side, travel] = code;
    const result = M.order.filter(
      (p) => +p.tooth <= 16 === (arch === "u") && p.site.endsWith(side.toUpperCase()),
    );
    if ((travel === "+") !== +result[0].tooth < +result.at(-1).tooth) result.reverse();
    return result;
  }
  function describe(code) {
    const seq = surface(code);
    return `${passes[code.slice(0, 2)]} · ${seq[0].tooth} → ${seq.at(-1).tooth}`;
  }
  function make(path, from = 1, to = 32) {
    if (!Number.isInteger(from) || !Number.isInteger(to) || from < 1 || from > to || to > 32)
      throw Error("Use an inclusive range from 1 to 32, lowest number first.");
    if (!path.passes.length || !path.keys.length)
      throw Error("Select at least one surface and measurement.");
    const steps = [];
    const add = (pos, key) => {
      if (M.allowed(pos, key)) steps.push({ pos, key });
    };
    const area = path.passes.map((code) =>
      surface(code).filter(
        (p) =>
          +p.tooth >= from &&
          +p.tooth <= to &&
          (path.sites === "all" || (path.sites === "center") === (p.site.length === 1)),
      ),
    );
    if (path.group === "site")
      for (const pos of area.flat()) for (const key of path.keys) add(pos, key);
    else {
      const groups =
        path.group === "round"
          ? [area.flat()]
          : path.group === "surface"
            ? area
            : area.flatMap((list) => {
                const groups = [];
                for (const p of list) {
                  if (groups.at(-1)?.[0].tooth !== p.tooth) groups.push([]);
                  groups.at(-1).push(p);
                }
                return groups;
              });
      for (const group of groups)
        for (const key of path.keys) for (const pos of group) add(pos, key);
    }
    if (!steps.length)
      throw Error("The chosen range, measurements and surfaces have no matching sites.");
    return { path, from, to, steps };
  }
  const eligible = (s, step) => {
    const t = M.find(s.work, step.pos.tooth);
    return !M.inactive(t) && !(s.guide.path.exclude_implants && t?.implant);
  };
  const blank = (s, step) => M.at(s.work, step.pos.tooth, step.pos.site)?.[step.key] == null;
  const same = (x, y) =>
    x.key === y.key && x.pos.tooth === y.pos.tooth && x.pos.site === y.pos.site;
  const index = (s) => s.guide.steps.findIndex((x) => same(x, s));
  const reason = "Select a step in the active path or leave guided entry.";
  function status(s) {
    const list = s.guide.steps.filter((step) => eligible(s, step));
    const gaps = list.filter((step) => blank(s, step));
    return {
      total: list.length,
      remaining: gaps.length,
      index: list.findIndex((step) => same(step, s)),
      first: list[0],
      next: gaps[0],
      list,
      gaps,
    };
  }
  function start(work, guide, gaps = guide.path.skip_filled) {
    const v = status({ work, guide });
    if (!v.total) throw Error("No eligible teeth in this path. Check the range and tooth status.");
    if (gaps && !v.next)
      throw Error(
        "All readings in this path are filled. Turn off Skip recorded readings to review them.",
      );
    return { ...(gaps ? v.next : v.first), ended: false, guide };
  }
  function advance(s, direction, { review = false } = {}) {
    const i = index(s);
    if (i < 0) throw Error(reason);
    const { steps, path } = s.guide;
    if (s.ended && direction === 1) return null;
    for (let j = i + (s.ended ? 0 : direction); steps[j]; j += direction) {
      const step = steps[j];
      if (!eligible(s, step)) continue;
      if (direction === 1 && !review && path.skip_filled && !blank(s, step)) continue;
      return { ...step, ended: false };
    }
    return null;
  }
  function next(s) {
    const r = advance(s, 1);
    return r || { pos: s.pos, key: s.key, ended: true };
  }
  function select(s, pos, key) {
    if (!s.guide) return { pos, key, ended: false };
    const step = s.guide.steps.find((x) => same(x, { pos, key }) && eligible(s, x));
    if (!step) throw Error(reason);
    return { ...step, ended: false };
  }
  function tooth(s, n, side) {
    const matches = s.guide.steps.filter(
      (step) =>
        step.pos.tooth === n && (!side || step.pos.site.endsWith(side)) && eligible(s, step),
    );
    const step = (s.guide.path.skip_filled && matches.find((x) => blank(s, x))) || matches[0];
    if (!step) throw Error(reason);
    return { ...step, ended: false };
  }
  return {
    label,
    passes,
    names,
    sites,
    presets,
    make,
    describe,
    status,
    start,
    index,
    advance,
    next,
    select,
    tooth,
    eligible,
    blank,
  };
})(typeof module === "object" && module.exports ? require("./perio-model.js") : perioModel);
if (typeof module === "object" && module.exports) module.exports = perioPathModel;

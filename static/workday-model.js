"use strict";
const workdayModel = (() => {
  const priorities = new Set(["urgent", "priority"]);
  function rows(sources, staff, asOf) {
    const seen = new Set();
    const time = asOf.slice(11, 16),
      today = asOf.slice(0, 10);
    return sources
      .flatMap(({ code, title, channel, items }) =>
        items.map((x) => {
          const key = code + "-" + x.id;
          if (seen.has(key)) throw Error("A work list returned the same item twice.");
          seen.add(key);
          const due = x.due || "",
            at = x.time || "";
          const late = !!due && (due < today || (due === today && !!at && at < time));
          const priority = priorities.has(x.priority);
          const mine = x.owner?.id === staff || !!x.following;
          const bucket = late ? "late" : !due ? "undated" : due === today ? "today" : "upcoming";
          const rank = priority ? 0 : late ? 1 : bucket === "today" ? 2 : !due ? 3 : 4;
          return {
            ...x,
            priority,
            key,
            due,
            time: at,
            code,
            title,
            channel,
            mine,
            late,
            bucket,
            rank,
          };
        }),
      )
      .sort(
        (a, b) =>
          a.rank - b.rank ||
          Number(b.late) - Number(a.late) ||
          (a.due || "z").localeCompare(b.due || "z") ||
          (a.time || "z").localeCompare(b.time || "z") ||
          Number(b.mine) - Number(a.mine) ||
          a.title.localeCompare(b.title) ||
          a.id - b.id,
      );
  }
  function match(s, f) {
    if (
      (f.scope === "mine" && !s.mine) ||
      (f.scope === "free" && s.owner) ||
      (f.scope === "assigned" && !s.owner)
    )
      return false;
    if (f.owner && s.owner?.id !== Number(f.owner)) return false;
    if ((f.channel && s.channel !== f.channel) || (f.source && s.code !== f.source)) return false;
    if (f.patient && s.pid !== Number(f.patient)) return false;
    if (
      f.search &&
      ![s.title, s.patient, s.label, s.detail, s.owner?.name, s.id]
        .join(" ")
        .toLowerCase()
        .includes(f.search.toLowerCase().trim())
    )
      return false;
    if (f.when === "priority") return s.priority;
    if (f.when === "attention")
      return s.late || s.bucket === "today" || s.priority || s.bucket === "undated";
    return !f.when || f.when === s.bucket;
  }
  function count(items) {
    const n = {
      all: items.length,
      mine: 0,
      free: 0,
      assigned: 0,
      priority: 0,
      late: 0,
      today: 0,
      upcoming: 0,
      undated: 0,
    };
    for (const r of items) {
      n[r.bucket]++;
      n[r.owner ? "assigned" : "free"]++;
      if (r.priority) n.priority++;
      if (r.mine) n.mine++;
    }
    return n;
  }
  return { rows, match, count };
})();
if (typeof module !== "undefined") module.exports = workdayModel;

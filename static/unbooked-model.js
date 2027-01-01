"use strict";
const unbookedCare = (() => {
  const current = (rows, key) => rows.reduce((n, x) => n + x[key], 0);
  const unit = (raw) => {
    const s = String(raw ?? "").trim();
    if (!s) return 0;
    if (!/^\d{1,8}(\.\d{1,2})?$/.test(s))
      throw Error("Enter a non-negative amount with up to two decimals.");
    const [whole, fract = ""] = s.split(".");
    return Number(whole) * 100 + Number(fract.padEnd(2, "0"));
  };
  const norm = (x) =>
    String(x ?? "")
      .trim()
      .toUpperCase();
  function select(all, q = {}) {
    const minimum = unit(q.fees),
      remaining = unit(q.balance),
      needle = norm(q.search),
      start = norm(q.codeStart),
      end = norm(q.codeEnd);
    if (start && end && start > end) throw Error("Enter the lower procedure code first.");
    for (const [a, b] of [
      ["from", "through"],
      ["seenStart", "seenEnd"],
      ["endsFrom", "endsThrough"],
    ])
      if (q[a] && q[b] && q[a] > q[b]) throw Error("Enter the earlier date first in each range.");
    const range = (day, a, b) => (!a || (day && day >= a)) && (!b || (day && day <= b));
    const cmp = (a, b) => (!a && !b ? 0 : !a ? 1 : !b ? -1 : a.localeCompare(b));
    const eligible = (r) => !r.held && !r.task;
    const coverage = (p) => {
      if (q.carrier && p.carrier !== q.carrier) return false;
      if (q.month && Number(p.from.slice(5, 7)) !== Number(q.month)) return false;
      if (!range(p.through, q.endsFrom, q.endsThrough)) return false;
      if (remaining && (p.review || p.available == null || p.available < remaining)) return false;
      if ((q.evidence === "review" && !p.review) || (q.evidence === "complete" && p.review))
        return false;
      return true;
    };
    const list = [];
    for (const p of all) {
      if (q.office && String(p.home?.id || 0) !== q.office) continue;
      if (q.primary && p.provider !== q.primary) continue;
      if ((q.visit === "none" && p.next) || (q.visit === "scheduled" && !p.next)) continue;
      if (!range(p.last, q.seenStart, q.seenEnd)) continue;
      if (q.contactUntil && p.last_contact && p.last_contact > q.contactUntil) continue;
      if (
        (q.contact === "ready" && !eligible(p)) ||
        (q.contact === "held" && !p.held) ||
        (q.contact === "task" && !p.task)
      )
        continue;
      if (q.channel && !p.contact?.[q.channel]) continue;
      if (
        (q.insurance === "none" && p.coverage.length) ||
        (q.insurance === "primary" && !p.coverage.length) ||
        (q.insurance === "multiple" && p.coverage.length < 2)
      )
        continue;
      const matching = (q.scope === "any" ? p.coverage : p.coverage.slice(0, 1)).find(coverage);
      if (
        !matching &&
        (q.carrier || q.month || remaining || q.evidence || q.endsFrom || q.endsThrough)
      )
        continue;
      const personMatch =
        !needle || norm(p.name).includes(needle) || norm("#" + p.patient_id) === needle;
      const lines = p.services.filter((x) => {
        if (
          !personMatch &&
          ![x.code, x.provider, x.description].some((v) => norm(v).includes(needle))
        )
          return false;
        if ((q.status && q.status !== x.status) || (q.provider && x.provider !== q.provider))
          return false;
        if (q.phase && x.case?.phase !== Number(q.phase)) return false;
        if ((q.queue === "free" && x.links?.length) || (q.queue === "linked" && !x.links?.length))
          return false;
        if (!range(x.date, q.from, q.through)) return false;
        const code = norm(x.code);
        if ((start && code < start) || (end && code > end)) return false;
        return true;
      });
      if (!lines.length) continue;
      const amount = current(lines, "fee_cents");
      if (amount < minimum) continue;
      const first = lines
        .map((s) => s.date)
        .filter(Boolean)
        .sort()
        .at(0);
      list.push({ ...p, lines, amount, first, matched: matching, eligible: eligible(p) });
    }
    const order = {
      fee: (a, b) => b.amount - a.amount,
      ending: (a, b) => cmp(a.matched?.through, b.matched?.through),
      created: (a, b) => cmp(a.first, b.first),
      name: () => 0,
      contact: (a, b) => (a.last_contact || "").localeCompare(b.last_contact || ""),
      benefit: (a, b) =>
        (b.matched?.review ? -1 : (b.matched?.available ?? -1)) -
        (a.matched?.review ? -1 : (a.matched?.available ?? -1)),
    };
    list.sort(
      (a, b) =>
        (order[q.sort] || order.fee)(a, b) || cmp(a.name, b.name) || a.patient_id - b.patient_id,
    );
    const lines = list.flatMap((r) => r.lines);
    return {
      list,
      total: current(list, "amount"),
      count: lines.length,
      accepted: current(
        lines.filter((x) => x.status === "accepted"),
        "fee_cents",
      ),
      ready: list.filter(eligible).length,
      checking: list.filter((x) => x.matched?.review).length,
    };
  }
  return { select };
})();
if (typeof module !== "undefined") module.exports = unbookedCare;

"use strict";
((root, factory) => {
  const api = factory();
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  else root.enamelIncomeModel = api;
})(globalThis, () => {
  function totals(rows) {
    const total = {
      applied: 0,
      reversed: 0,
      patients: 0,
      insurance: 0,
      advance: 0,
      transfers: 0,
      net: 0,
      unassigned: 0,
      other: 0,
    };
    const receipts = new Set();
    for (const row of rows) {
      const n = row.amount_cents;
      if (n < 0) total.reversed -= n;
      else total.applied += n;
      total.net += n;
      total[row.payer === "insurance" ? "insurance" : "patients"] += n;
      if (row.advance) total.advance += n;
      if (row.transferred) total.transfers += n;
      if (!row.provider) total.unassigned += n;
      if (row.category !== "procedure") total.other += n;
      receipts.add(row.receipt_id);
    }
    return { ...total, receipts: receipts.size, count: rows.length };
  }
  function keyFor(item, dimension) {
    return dimension === "provider"
      ? item.provider || ""
      : dimension === "office"
        ? (item.site_id ?? null)
        : dimension === "procedure"
          ? item.code || ""
          : dimension === "method"
            ? item.method || ""
            : item.movement_date;
  }
  function group(rows, dimension) {
    const groups = new Map();
    for (const item of rows) {
      const key = keyFor(item, dimension);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(item);
    }
    return [...groups.entries()]
      .map(([key, items]) => ({
        key,
        label: dimension === "office" ? items[0].site || "Unassigned" : key || "Unassigned",
        ...totals(items),
      }))
      .sort((a, b) => b.net - a.net || a.label.localeCompare(b.label));
  }
  function matches(r, q) {
    if (q.drill && keyFor(r, q.drill.dimension) !== q.drill.key) return false;
    if (q.provider && r.provider !== (q.provider === "-" ? "" : q.provider.slice(1))) return false;
    if (q.site && String(r.site_id ?? "none") !== q.site) return false;
    if (q.payer && r.payer !== q.payer) return false;
    if (q.kind && r.category !== q.kind) return false;
    if (
      (q.flag === "advance" && !r.advance) ||
      (q.flag === "family" && !r.transferred) ||
      (q.flag === "reverse" && r.amount_cents >= 0) ||
      (q.flag === "diff" && (!r.receipt_provider || r.receipt_provider === r.provider))
    )
      return false;
    const term = (q.term || "").trim().toLowerCase();
    return (
      !term ||
      [
        r.patient,
        r.source,
        r.provider,
        r.code,
        r.site,
        r.method,
        ...[r.receipt_id, r.allocation_id, r.charge_id, r.claim_id, r.credit_id]
          .filter(Boolean)
          .map((id) => `#${id}`),
      ].some((s) => s?.toLowerCase().includes(term))
    );
  }
  return Object.freeze({ totals, group, matches });
});

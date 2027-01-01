"use strict";
((root, create) => {
  const model = create();
  if (typeof module !== "undefined" && module.exports) module.exports = model;
  else root.enamelProviderAR = model;
})(globalThis, () => {
  const keys = ["opening", "gross", "adjustment", "patient", "insurance", "other", "closing"];
  const bucketLabels = ["0–30 days", "31–60 days", "61–90 days", "91+ days"];
  const defaults = () => ({
    providers: [],
    sites: [],
    codes: [],
    credits: true,
    term: "",
    account: "all",
    age: "all",
    group: "provider",
    sort: "closing",
    focus: null,
  });
  const siteKey = (r) => String(r.site_id ?? "");
  const providerKey = (r) => r.provider || "";
  const providerName = (r) => providerKey(r) || "Unassigned provider";
  const officeName = (r) => r.site || "No service location";
  const patientName = (r) => `${r.patient} #${r.patient_id}`;
  function groupFor(r, by) {
    if (r.credit) return ["credits", "Unapplied credits"];
    if (by === "patient") return ["patient-" + r.patient_id, patientName(r)];
    if (by === "site") return ["site-" + siteKey(r), officeName(r)];
    if (by === "procedure") return ["code-" + r.code, r.code || "Other entries"];
    return ["provider-" + providerKey(r), providerName(r)];
  }
  function totals(rows) {
    const t = Object.fromEntries(keys.map((k) => [k, 0]));
    const ids = new Set();
    const aging = [0, 0, 0, 0];
    let credits = 0,
      debits = 0;
    for (const r of rows) {
      ids.add(r.patient_id);
      for (const k of keys) t[k] += r[k + "_cents"];
      if (r.credit) credits -= r.closing_cents;
      else {
        aging[r.bucket] += r.closing_cents;
        debits += r.closing_cents;
      }
    }
    t.production = t.gross + t.adjustment;
    t.collected = t.patient + t.insurance;
    t.difference = t.opening + t.production - t.collected + t.other - t.closing;
    t.rate = t.production > 0 ? (100 * t.collected) / t.production : null;
    return { ...t, patients: ids.size, entries: rows.length, aging, credits, debits };
  }
  const includes = (keys, item) => !keys.length || keys.includes(item);
  function matches(r, q) {
    if (!includes(q.sites, siteKey(r))) return false;
    if (q.term && !patientName(r).toLowerCase().includes(q.term.toLowerCase().trim())) return false;
    if (r.credit && (!q.credits || q.providers.length || q.codes.length)) return false;
    if (!includes(q.providers, providerKey(r)) || !includes(q.codes, r.code)) return false;
    if (q.age !== "all" && (r.credit || r.closing_cents === 0 || +q.age !== r.bucket)) return false;
    switch (q.account) {
      case "debits":
        return !r.credit;
      case "open":
        return !r.credit && r.closing_cents > 0;
      case "credits":
        return r.credit;
      case "active":
        return r.events.length > 0;
      case "collections":
        return !r.credit && r.events.some((l) => ["patient", "insurance"].includes(l.category));
      case "released":
        return r.events.some((l) => l.kind === "released");
      default:
        return true;
    }
  }
  function report(items, q) {
    const rows = items.filter((r) => matches(r, q)),
      map = new Map();
    for (const r of rows) {
      const [id, name] = groupFor(r, q.group);
      if (!map.has(id)) map.set(id, { id, name, items: [] });
      map.get(id).items.push(r);
    }
    const groups = [...map.values()]
      .map((g) => ({ ...g, total: totals(g.items) }))
      .sort(
        (a, b) =>
          Number(a.id === "credits") - Number(b.id === "credits") ||
          (q.sort === "name" ? 0 : b.total[q.sort] - a.total[q.sort]) ||
          a.name.localeCompare(b.name),
      );
    const focus = map.get(q.focus);
    const selected = (focus?.items || rows)
      .slice()
      .sort((a, b) => a.age_day.localeCompare(b.age_day) || a.id - b.id);
    return { groups, focus: focus?.name, rows: selected, total: totals(selected) };
  }
  return {
    keys,
    bucketLabels,
    defaults,
    siteKey,
    providerKey,
    providerName,
    officeName,
    patientName,
    totals,
    report,
  };
});

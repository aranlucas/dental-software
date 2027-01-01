"use strict";
const acquisitionModel = (() => {
  const fields = ["gross_cents", "patient_cents", "insurer_cents", "other_cents", "open_cents"];
  const payment = (line) => line.patient_cents + line.insurer_cents;
  const who = (r) => `${r.patient} · #${r.patient_id}`;
  const brands = {
    doctor: "Professional",
    patient: "Patient",
    campaign: "Marketing",
    community: "Community",
    other: "Other",
  };
  const sourceLabel = (s) =>
    s ? `${s.name} · #${s.id}${s.active ? "" : " · Archived"}` : "No source";
  function lines(data) {
    const received = data.basis === "referrals",
      result = [];
    for (const r of data.rows) {
      for (const service of r.services.length ? r.services : [null]) {
        const day = received
          ? r.source.referred_on
          : data.basis === "first"
            ? r.first_day
            : service.day;
        const fresh =
          !!r.first_day &&
          (received ? r.first_day >= day : data.basis === "first" || r.first_day === day);
        const item = {
          person: who(r),
          patient_id: r.patient_id,
          source: sourceLabel(r.source),
          kind: brands[r.source?.kind] || "No source",
          source_id: r.source?.id || 0,
          version: r.source?.assigned_version || "",
          month: day.slice(0, 7),
          referred: r.source?.referred_on || "",
          first: r.first_day || "",
          fresh,
          prior: !!r.first_day && !fresh,
          date: service?.day || "",
          code: service?.code || "",
          charge: service?.charge_id || "",
          procedure: service?.procedure_id || "",
          provider: service ? service.provider || "Unassigned provider" : "No care",
          site: service
            ? service.site_id
              ? `${service.site} · #${service.site_id}`
              : "Unassigned office"
            : "No care",
        };
        for (const k of fields) item[k] = service?.[k] || 0;
        item.paid_cents = payment(item);
        result.push(item);
      }
    }
    return result;
  }
  function totals(rows) {
    const people = new Set(),
      seen = new Set(),
      fresh = new Set();
    const metrics = { items: 0, paid_cents: 0, ...Object.fromEntries(fields.map((f) => [f, 0])) };
    for (const r of rows) {
      people.add(r.patient_id);
      if (r.procedure) {
        seen.add(r.patient_id);
        metrics.items++;
        if (r.fresh) fresh.add(r.patient_id);
      }
      for (const k of fields) metrics[k] += r[k];
    }
    metrics.paid_cents = payment(metrics);
    return {
      ...metrics,
      people: people.size,
      treated: seen.size,
      fresh: fresh.size,
      mean_cents: seen.size ? Math.round(metrics.gross_cents / seen.size) : 0,
    };
  }
  function result(data, filter) {
    const grouped = new Map(),
      all = lines(data),
      rows = [];
    const match = String(filter.search || "")
      .trim()
      .toLowerCase();
    for (const r of all) {
      if (["source", "kind", "provider", "site"].some((k) => filter[k] && filter[k] !== r[k]))
        continue;
      if (match && ![r.person, r.source, r.code].join(" ").toLowerCase().includes(match)) continue;
      const key = r[filter.group || "source"];
      if (!grouped.has(key)) grouped.set(key, []);
      grouped.get(key).push(r);
      rows.push(r);
    }
    const groups = [...grouped].map(([label, items]) => ({ label, items, summary: totals(items) }));
    groups.sort((a, b) =>
      filter.group === "month"
        ? a.label.localeCompare(b.label)
        : b.summary.gross_cents - a.summary.gross_cents ||
          b.summary.people - a.summary.people ||
          a.label.localeCompare(b.label),
    );
    return { all, rows, groups, total: totals(rows) };
  }
  return { lines, totals, result };
})();
if (typeof module !== "undefined") module.exports = acquisitionModel;
if (typeof window !== "undefined") window.enamelAcquisition = acquisitionModel;

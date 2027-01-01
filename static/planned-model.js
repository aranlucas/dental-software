"use strict";
const plannedVisits = (() => {
  const norm = (v) =>
    String(v ?? "")
      .trim()
      .toLowerCase();
  const code = (x) => norm(x).toUpperCase();
  const firstOrLast = (x, y) => (x && y ? x.localeCompare(y) : x ? -1 : y ? 1 : 0);
  function explain(filters) {
    const f = filters;
    if (f.from && f.to && f.from > f.to) return "Choose a start on or before the end date.";
    if (code(f.minimum) && code(f.maximum) && code(f.minimum) > code(f.maximum))
      return "Put the lower procedure code first.";
    return "";
  }
  function subset(rows, f, today) {
    if (explain(f)) return [];
    const min = code(f.minimum),
      max = code(f.maximum),
      s = norm(f.search);
    const result = rows.filter((v) => {
      const q = v.q;
      if (f.provider && f.provider !== q.provider && f.provider !== q.secondary_provider)
        return false;
      if (f.home && String(v.home || "none") !== f.home) return false;
      if (
        s &&
        ![
          v.name,
          v.title,
          q.reason,
          String(q.id),
          `#${v.patient_id}`,
          q.provider,
          q.operatory,
          ...v.codes,
        ].some((x) => norm(x).includes(s))
      )
        return false;
      if (
        (min || max) &&
        !v.codes.some((c) => (!min || code(c) >= min) && (!max || code(c) <= max))
      )
        return false;
      if (f.state && f.state !== "all") {
        const ok = {
          planned: q.status === "planned",
          unscheduled: q.status === "unscheduled",
          next: v.next,
          asap: q.priority === "asap",
          sequenced: !!v.title,
          standalone: !v.title,
          past: v.target && v.target < today,
          review: v.warnings.length > 0,
          changed: v.changed,
          bydate: v.target && v.target <= today,
          blocked: !v.next,
        };
        if (!ok[f.state]) return false;
      }
      const stamp = f.basis === "target" ? v.target : v.created;
      return !((f.from && (!stamp || stamp < f.from)) || (f.to && (!stamp || stamp > f.to)));
    });
    return result.sort((x, y) => {
      const name = x.name.localeCompare(y.name),
        created = firstOrLast(x.created, y.created);
      const a = x.q,
        b = y.q;
      let key = 0;
      switch (f.sort) {
        case "patient":
          key = name || x.title.localeCompare(y.title) || x.position - y.position;
          break;
        case "oldest":
          key = created;
          break;
        case "newest":
          key = -created || b.id - a.id;
          break;
        case "priority":
          key = Number(b.priority === "asap") - Number(a.priority === "asap");
          break;
        case "status":
          key = a.status.localeCompare(b.status) || created;
          break;
        case "provider":
          key = a.provider.localeCompare(b.provider);
          break;
      }
      return (
        key || firstOrLast(x.target, y.target) || name || x.position - y.position || a.id - b.id
      );
    });
  }
  function csv(rows, showCodes) {
    return [
      [
        "Patient",
        "Chart",
        "Queue",
        "Created",
        "Visit",
        "Sequence",
        "Order",
        "Target",
        "Status",
        "Priority",
        "Provider",
        "Other provider",
        "Room",
        "Office",
        "Home office",
        "Minutes",
        ...(showCodes ? ["Service codes"] : []),
        "Review",
      ],
      ...rows.map((v) => [
        v.name,
        v.patient_id,
        v.q.id,
        v.created,
        v.q.reason,
        v.title,
        v.position || "",
        v.target,
        v.q.status,
        v.q.priority,
        v.q.provider,
        v.q.secondary_provider || "",
        v.q.operatory,
        v.office,
        v.homeName,
        v.q.duration_minutes,
        ...(showCodes ? [v.codes.join(" ")] : []),
        v.warnings.join(" · "),
      ]),
    ];
  }
  return { subset, explain, csv };
})();
if (typeof module !== "undefined") module.exports = plannedVisits;

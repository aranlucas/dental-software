"use strict";
const documentationModel = (() => {
  const states = {
    missing: "Missing",
    incomplete: "Incomplete",
    unsigned: "Unsigned",
    review: "Co-signature",
    signed: "Signed",
    excluded: "Excluded",
  };
  const key = (r) => `${r.kind}-${r.id}`;
  const noteName = (r) =>
    ({ examinations: "Exam", signed_notes: "Progress note", note_drafts: "Draft" })[r.kind] ||
    "Note";
  const recordName = (r) =>
    r.kind === "service" ? `Procedure · ${r.code}` : r.kind === "visit" ? "Visit" : noteName(r);
  const defaults = () => ({
    scope: "care",
    by: "provider",
    status: "open",
    provider: "",
    site: "",
    owner: "",
    search: "",
    focus: null,
  });
  const provider = (r) => r.provider || "No provider";
  const office = (r) => r.site?.name || "No office";
  const order = Object.keys(states);
  function derive(d, q) {
    const noteView = q.scope === "notes" || q.scope === "unlinked";
    const own = (r) => r.owner?.id === +q.owner;
    const term = q.search.toLowerCase().trim();
    const base = (noteView ? d.notes : d.care).filter((r) => {
      if (q.scope === "unlinked" && r.linked) return false;
      if (!noteView && q.scope !== "care" && r.kind !== q.scope) return false;
      if (
        (q.provider && q.provider !== provider(r)) ||
        (q.site && q.site !== String(r.site?.id || "none"))
      )
        return false;
      if (q.owner && !(noteView ? own(r) : r.notes.some((i) => own(d.notes[i])))) return false;
      if (!term) return true;
      return [
        r.patient,
        `#${r.patient_id}`,
        recordName(r),
        r.code,
        r.day,
        `#${r.id}`,
        provider(r),
        office(r),
        r.owner?.name,
        r.author?.name,
      ]
        .join(" ")
        .toLowerCase()
        .includes(term);
    });
    const groups = new Map();
    for (const r of base) {
      const name = q.by === "site" ? office(r) : provider(r);
      const id = q.by === "site" ? String(r.site?.id || "none") : name;
      if (!groups.has(id))
        groups.set(id, {
          name,
          id,
          items: [],
          counts: Object.fromEntries(order.map((k) => [k, 0])),
        });
      const g = groups.get(id);
      g.items.push(r);
      g.counts[r.status]++;
    }
    const summary = [...groups.values()].sort(
      (a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id),
    );
    if (q.focus !== null && !groups.has(q.focus)) q.focus = null;
    const rows = q.focus === null ? base : groups.get(q.focus).items;
    const open = (x) => !(x.status === "signed" || x.status === "excluded");
    const selected = rows.filter(
      (x) => q.status === "all" || (q.status === "open" ? open(x) : x.status === q.status),
    );
    selected.sort(
      (a, b) =>
        order.indexOf(a.status) - order.indexOf(b.status) ||
        a.day.localeCompare(b.day) ||
        a.patient.localeCompare(b.patient) ||
        a.id - b.id,
    );
    return {
      noteView,
      summary,
      selected,
      focus: groups.get(q.focus)?.name,
      total: base.length,
      open: base.filter(open).length,
      patients: new Set(base.filter(open).map((x) => x.patient_id)).size,
    };
  }
  function groupCount(items, group) {
    return new Set(
      items.map((r) => (group && r.visit_id ? `${r.patient_id}/${r.day}/${r.visit_id}` : key(r))),
    ).size;
  }
  return { states, key, noteName, recordName, defaults, provider, office, derive, groupCount };
})();
if (typeof module !== "undefined") module.exports = documentationModel;

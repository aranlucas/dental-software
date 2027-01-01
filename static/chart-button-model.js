"use strict";
const chartButtonModel = (() => {
  const placement = (line) => (line.kind === "finding" ? "tooth" : line.placement || "selection");
  function expand(lines, teeth, offset = 0) {
    if (!teeth.length && lines.some((line) => placement(line) === "tooth"))
      throw Error("Select at least one tooth for this button.");
    const items = teeth.length ? teeth : [{ tooth: "", surfaces: "" }];
    const next = [];
    for (const [i, item] of items.entries()) {
      for (const { placement: mode, ...line } of lines) {
        const once = mode === "mouth";
        if (once && i > 0) continue;
        const area = once ? { tooth: "", surfaces: "" } : item;
        const link = area.tooth
          ? next.findLastIndex((s) => s.kind === "finding" && s.tooth === area.tooth)
          : -1;
        next.push({
          ...line,
          ...area,
          ...(line.kind === "procedure" && link >= 0 ? { finding_line: offset + link } : {}),
        });
        if (next.length + offset > 100) throw Error("Review and save up to 100 entries at a time.");
      }
    }
    return next;
  }
  function issues(button, catalog) {
    return button.lines.flatMap((item, i) => {
      if (!item.catalog_version_id) return [];
      const entry = catalog.find((v) => v.code === item.code.toUpperCase());
      return entry?.id === item.catalog_version_id && entry.active
        ? []
        : [{ i, entry, code: item.code }];
    });
  }
  const shelf = (list, category, pinned) => {
    const active = list.filter(
      (row) =>
        row.status === "active" &&
        (!category || row.category === category) &&
        (!pinned || row.favorite),
    );
    return active.sort((a, b) => Number(!!b.favorite) - Number(!!a.favorite) || a.id - b.id);
  };
  return Object.freeze({ placement, expand, issues, shelf });
})();
if (typeof module !== "undefined") module.exports = chartButtonModel;

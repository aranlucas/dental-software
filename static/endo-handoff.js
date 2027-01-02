"use strict";
(() => {
  const { cases, active, extensions } = window.enamelEndo;
  const { button: b, check, byId: get } = workspace;
  const labels = {
    assessment: "Pulpal and apical assessment",
    treatment: "Latest treatment narrative",
    canals: "Current canal measurements and materials",
    outcome: "Latest outcome and assessment",
    report_note: "Note for this referring office",
    plan: "Current plan and review date",
  };
  const linked = (c) =>
    new Set(
      active(c)
        .map((e) => e.referral_id)
        .filter(Boolean),
    );
  function sections(c, r) {
    const current = active(c);
    const review = current.findLast((e) => e.review);
    return [
      "assessment",
      ...(current.some((e) => e.treatment) ? ["treatment"] : []),
      ...(c.canals?.length && !c.canals.some((e) => e.source_corrected) ? ["canals"] : []),
      ...(review ? ["outcome"] : []),
      ...(review?.referral_id === r.id && review.review.report_note ? ["report_note"] : []),
      "plan",
    ];
  }
  const eligible = (r) =>
    cases().filter(
      (c) => c.stage !== "void" && linked(c).has(r.id) && (!r.tooth || r.tooth === c.tooth),
    );
  const name = (c, k) => `endo_${c.id}_${k}`;
  function options(r) {
    const items = eligible(r);
    if (!items.length) return "";
    return `<section class="wide cr-select"><h3>Optional endodontic findings</h3><p>Select individual sections from one case. Check every word in the recipient preview. Clinical images must be attached separately.</p>${items
      .map(
        (c) =>
          `<h4>Tooth #${esc(c.tooth)} · Case #${c.id} · ${esc(c.service_date)}</h4>${sections(c, r)
            .map((k) => check(name(c, k), labels[k]))
            .join(
              "",
            )}${c.canals?.some((e) => e.source_corrected) ? "<p>Review changed canal sources in the chart before sharing measurements.</p>" : ""}`,
      )
      .join("")}</section>`;
  }
  function selection(r, d) {
    const selected = eligible(r)
      .map((c) => ({
        case_id: c.id,
        revision: c.revision,
        sections: sections(c, r).filter((k) => d[name(c, k)]),
      }))
      .filter((o) => o.sections.length);
    if (selected.length > 1) throw Error("Use one endodontic case per letter.");
    return selected.length ? { endodontics: selected[0] } : {};
  }
  extensions.review.tools = (c) =>
    [...linked(c)]
      .map((id) => get("referrals", id))
      .filter((r) => r && r.patient_id === c.patient_id && !window.enamelConsults.ended(r))
      .map((r) => b(`Referral · ${r.contact}`, `consult-open:${r.id}`))
      .join("");
  window.enamelEndo.handoff = { options, selection };
})();

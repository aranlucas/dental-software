"use strict";
(() => {
  const html = (value) =>
    String(value ?? "").replace(
      /[&<>"']/g,
      (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
    );
  function line(p) {
    const tooth = p.tooth ? `Tooth ${p.tooth}` : "";
    return [p.code, p.description, tooth, p.surfaces, p.provider].filter(Boolean).join(" · ");
  }
  function contents(ctx) {
    if (!ctx) return "";
    return `<div class="care-agreement">
       <h3>Procedures on this form</h3>
       ${ctx.case ? `<p>${html(ctx.case.name)} · ${html(ctx.case.option)}</p>` : ""}
       ${ctx.visit ? `<p>Visit · ${html(ctx.visit.start.replace("T", " ").slice(0, 16))} · ${html(ctx.visit.provider)}</p>` : ""}
       <ol>${ctx.services.map((p) => `<li>${html(line(p))}</li>`).join("")}</ol>
       <small>Sign by ${html(ctx.sign_by)} · ${ctx.witness_required ? "Provider and witness requested" : "Provider signature requested"}</small>
       </div>`;
  }
  window.enamelConsentDocument = { line, contents };
})();

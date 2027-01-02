"use strict";
(() => {
  const html = (value) =>
    String(value ?? "").replace(
      /[&<>"']/g,
      (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
    );
  function line(p, spanish = false) {
    const tooth = p.tooth ? `${spanish === true ? "Diente" : "Tooth"} ${p.tooth}` : "";
    return [p.code, p.description, tooth, p.surfaces, p.provider].filter(Boolean).join(" · ");
  }
  function contents(ctx, spanish = false) {
    if (!ctx) return "";
    return `<div class="care-agreement">
       <h3>${spanish ? "Procedimientos incluidos" : "Procedures on this form"}</h3>
       ${ctx.case ? `<p>${html(ctx.case.name)} · ${html(ctx.case.option)}</p>` : ""}
       ${ctx.visit ? `<p>${spanish ? "Visita" : "Visit"} · ${html(ctx.visit.start.replace("T", " ").slice(0, 16))} · ${html(ctx.visit.provider)}</p>` : ""}
       <ol>${ctx.services.map((p) => `<li>${html(line(p, spanish))}</li>`).join("")}</ol>
       <small>${spanish ? "Firmar a más tardar el" : "Sign by"} ${html(ctx.sign_by)} · ${spanish ? (ctx.witness_required ? "Se solicita la firma del profesional y de un testigo" : "Se solicita la firma del profesional") : ctx.witness_required ? "Provider and witness requested" : "Provider signature requested"}</small>
       </div>`;
  }
  window.enamelConsentDocument = { line, contents };
})();

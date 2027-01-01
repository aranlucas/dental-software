"use strict";
(() => {
  // This module is also used on the patient page. It accepts only the
  // patient-facing projection and has no access to the staff app state.
  const escape = (s) =>
    String(s ?? "").replace(
      /[&<>"']/g,
      (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
    );
  const compact = (...parts) => parts.filter(Boolean).map(escape).join(" · ");
  const text = (s) => `<p class="hs-words" dir="auto">${escape(s)}</p>`;
  const block = (title, body) =>
    `<section class="hs-block"><h3>${escape(title)}</h3>${body}</section>`;
  const cells = (heading, sub) =>
    `<li><strong>${heading}</strong>${sub ? `<span>${sub}</span>` : ""}</li>`;
  const list = (data, draw, empty) =>
    data?.length ? `<ul class="hs-items">${data.map(draw).join("")}</ul>` : text(empty);
  const stamp = (v) => v?.replace("T", " at ");
  const appointment = (a) => cells(escape(stamp(a.start)), compact(a.provider, a.office));
  const service = (p) =>
    cells(
      compact(p.description, p.code),
      compact(
        p.day,
        p.tooth && `Tooth ${p.tooth}`,
        Array.isArray(p.surfaces) ? p.surfaces.join(", ") : p.surfaces,
        p.provider,
      ),
    );
  const measures = (v) =>
    `<div class="hs-measures"><h4>${compact(v.day, v.time, v.context, v.performer)}</h4><dl>${v.readings.map((m) => `<div><dt>${escape(m.title)}${m.calculated ? " (calculated)" : ""}</dt><dd>${escape(m.value)} ${escape(m.unit)}</dd></div>`).join("")}</dl></div>`;
  function medical(title, section) {
    if (!section) return "";
    return block(
      title,
      `<p class="hs-review">Reviewed ${compact(section.reviewed_on, section.result === "reviewed" ? "" : section.result)}</p>` +
        (section.items.length
          ? list(section.items, (m) =>
              cells(
                escape(m.title),
                compact(
                  m.reaction,
                  m.severity && `Severity ${m.severity}`,
                  m.started_on && `Since ${m.started_on}`,
                ),
              ),
            )
          : ""),
    );
  }
  function render(view) {
    const { document: d, author, signed_at: signed } = view,
      p = d.patient;
    const history = d.encounter
      ? compact("Visit", stamp(d.encounter.start), d.encounter.provider, d.encounter.office)
      : escape(
          d.from ? `History from ${d.from} through ${d.through}` : `History through ${d.through}`,
        );
    return `<article class="hs-doc" data-fixed-letterhead>
     <div class="hs-doc-head"><div><span class="hs-overline">Patient copy · ${escape(d.as_of)}</span><h2>${escape(d.title)}</h2></div>
     ${d.office ? `<div class="hs-address"><strong>${escape(d.office.name)}</strong><span>${compact(d.office.phone, d.office.email)}</span><span>${escape(d.office.address)}</span></div>` : ""}</div>
     <div class="hs-person"><strong>${escape(p.name)}</strong><span>${p.dob ? `Born ${escape(p.dob)}` : ""}</span></div>
     <p class="hs-history">${history}</p>
     ${block("From your care team", text(d.message))}
     ${d.visits ? block("Completed visits", list(d.visits, appointment, "No completed visits recorded for this period.")) : ""}
     ${d.completed ? block("Completed treatment", list(d.completed, service, d.encounter ? "No completed services are linked to this visit." : "No completed services recorded for this period.")) : ""}
     ${d.vitals ? block("Vital signs", d.vitals.length ? d.vitals.map(measures).join("") : text(d.encounter ? "No signed measurements are linked to this visit." : "No signed measurements recorded for this period.")) : ""}
     ${medical("Allergies", d.allergy)}${medical("Health conditions", d.condition)}${medical("Reported medications", d.medication)}
     ${d.instructions?.map((h) => block(h.title, `<p class="hs-review">${compact(h.day, h.language, h.provider)}</p>${text(h.body)}`)).join("") || ""}
     ${d.accepted ? block("Accepted treatment still to complete", list(d.accepted, service, `No outstanding accepted services recorded on ${d.as_of}.`)) : ""}
     ${d.upcoming ? block(`Appointments after ${d.as_of}`, list(d.upcoming, appointment, "No later appointments on this copy.")) : ""}
     ${d.next_steps ? block("Next steps", text(d.next_steps)) : ""}
     ${d.contact ? block("How to reach us", text(d.contact)) : ""}
     <div class="hs-footer"><strong>${signed ? "Signed by" : "Prepared by"} ${escape(author)}${signed ? ` · ${escape(new Date(signed).toLocaleString())}` : ""}</strong>
     <p>This copy includes selected information from your chart. The medical lists, remaining care and future visits shown reflect what was recorded on ${escape(d.as_of)}.</p></div>
    </article>`;
  }
  window.enamelSummaryDocument = { render };
})();

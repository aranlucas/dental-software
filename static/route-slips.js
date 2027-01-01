"use strict";
(() => {
  const { role, check, dialog, confirm, paper, notice } = workspace;
  const labels = {
    contact: "Phone, email and missed visits",
    next: "Next visit and recall dates",
    preparation: "Preparation status",
    services: "Services on this appointment",
    planned: "Other unbooked care",
    alerts: "Chart alert field",
    account: "Patient balance and guarantor",
    insurance: "Insurance plan names",
  };
  const available = () => [
    "contact",
    "next",
    "preparation",
    ...(role("admin", "read_only", "clinician") ? ["services", "planned", "alerts"] : []),
    ...(role("admin", "read_only", "billing") ? ["account", "insurance"] : []),
  ];
  const text = (value) => esc(value || "—");
  const label = (name, value) => `<div><b>${esc(name)}</b> ${text(value)}</div>`;
  const time = (s) => s.replace("T", " ").slice(0, 16);
  function group(name, html) {
    return `<section class="rs-block"><h3>${esc(name)}</h3>${html}</section>`;
  }
  function services(lines, heading) {
    if (!lines) return "";
    return group(
      heading,
      lines
        .map(
          (r) =>
            `<div class="rs-line"><div><b>${text(r.code)}</b> ${r.tooth ? ` · #${esc(r.tooth)} ${esc(r.surfaces || "")}` : ""} · ${esc(r.description || "")}</div><div>${text(r.status)}</div></div>`,
        )
        .join("") || "<p>None on file</p>",
    );
  }
  function sheet(copy, r) {
    const x = r.contact;
    return `<article data-fixed-letterhead class="rs-sheet">
    <div class="rs-top"><b>${esc(copy.practice || "Enamel")} · Staff routing slip</b><span>Staff only · Visit #${r.id}</span></div>
    <div class="rs-title"><div><h2>${text(r.name)}</h2>Chart #${r.patient_id} · DOB ${text(r.dob)}</div><div><strong>${esc(time(r.start))} – ${esc(r.end.slice(11, 16))}</strong>${text(r.visit_type || "Appointment")} · ${text(r.seated ? "In chair" : r.arrived ? "Arrived" : r.confirmation)}</div></div>
    <div class="rs-room">${[r.location, r.operatory, r.provider].filter(Boolean).map(esc).join(" · ")}</div>
    ${x ? group("Contact on file", `<div class="rs-fields">${label("Phone", x.phone)}${label("Mobile", x.mobile)}${label("Email", x.email)}${label("Preferred", x.preferred_name)}${label("Language", x.language)}${label("Previous broken visits", String(x.missed))}</div><small>Review contact preferences and current permission before use.</small>`) : ""}
    ${Object.hasOwn(r, "alerts") ? group("Chart alert field", `<p>${esc(r.alerts || "No entry in this field")}</p><small>Review the current history and medical lists separately.</small>`) : ""}
    ${services(r.services, "Scheduled care")}
    ${r.checks ? group("Visit preparation", `<div class="rs-checks">${r.checks.map((s) => `<div>${s.warning ? "Flag · " : ""}${text(s.label)} <span>${esc({ review: "Reviewed", assigned: "Assigned", exception: "Exception", pending: "To review", changed: "Recheck" }[s.status] || s.status)}</span></div>`).join("")}</div>`) : ""}
    ${r.insurance ? group("Plans on the visit date", r.insurance.map((e) => `<p>${e.priority}. ${text(e.carrier)} · ${text(e.plan)}</p>`).join("") || "<p>No active enrollments</p>") : ""}
    ${r.account ? group("Current patient account", `<div class="rs-fields">${label("Patient balance", money(r.account.balance_cents))}${label("Guarantor", r.account.guarantor)}</div>`) : ""}
    ${
      r.next
        ? group(
            "Follow-up",
            label(
              "Next visit",
              r.next.visit
                ? [time(r.next.visit.start), r.next.visit.provider, r.next.visit.operatory]
                    .filter(Boolean)
                    .join(" · ")
                : "None scheduled",
            ) +
              (r.next.recalls
                .map((e) => label(e.kind, [e.due_date, e.status].filter(Boolean).join(" · ")))
                .join("") || "<small>No active recalls</small>"),
          )
        : ""
    }
    ${services(r.planned, "Unbooked care · Confirm case decisions before booking")}
    <div class="rs-end"><b>Handoff</b><div></div><div></div><small>For staff review in the fictional practice. Check the current chart before acting.</small></div></article>`;
  }
  function open(visits, selectedId) {
    if (!visits.length) throw Error("No active visits match the current filters.");
    const epoch = window.enamelSessionEpoch,
      pid = patientId,
      when = day;
    const options = available();
    const boxes = visits
      .map((v) =>
        check(
          "visit_" + v.id,
          `${v.start.slice(11, 16)} · ${v.name} · ${v.provider} · ${v.operatory}`,
          v.id === selectedId ? "checked" : "",
        ),
      )
      .join("");
    const sections = options
      .map((k) =>
        check(
          "include_" + k,
          labels[k],
          ["next", "services", "preparation"].includes(k) ? "checked" : "",
        ),
      )
      .join("");
    const active = () => epoch === window.enamelSessionEpoch && pid === patientId && when === day;
    dialog(
      "Routing slips",
      `<div class="wide">${notice("Select up to 50 visits on " + when + ". Each staff slip identifies one patient and starts on a new page. Keep these copies in the practice.")}</div>
    <fieldset class="wide rs-pick"><legend>Visits in the current list</legend>${visits.length > 1 ? check("toggle", "All listed visits") : ""}<div>${boxes}</div></fieldset>
    <fieldset class="wide rs-pick"><legend>Include on every copy</legend><div>${sections}</div></fieldset>` +
        confirm("I reviewed the recipients and the sections for staff use."),
      async (d) => {
        const selected = visits
          .filter((v) => d["visit_" + v.id])
          .map(({ id, patient_id, start }) => ({ id, patient_id, start }));
        if (!selected.length || selected.length > 50) throw Error("Select 1 to 50 visits.");
        const input = { selected, day: when, sections: options.filter((k) => d["include_" + k]) };
        const copy = await api("preparation/slips", input);
        if (!active() || !$("#dialog").open) return { skipReload: true };
        async function verify() {
          if (!active()) throw Error("The selected patient or day changed. Reopen the preview.");
          const reply = await api("preparation/slips", { ...input, digest: copy.digest });
          if (!active() || reply.digest !== copy.digest)
            throw Error("Prepare the routing slips again.");
        }
        paper("Staff routing slips", copy.copies.map((v) => sheet(copy, v)).join(""), "", verify);
        return { skipReload: true };
      },
      "Preview slips",
      true,
    );
    const all = $("#fields [name=toggle]");
    if (all) {
      const boxes = Array.from(document.querySelectorAll('#fields [name^="visit_"]'));
      const set = () => {
        const n = boxes.filter((i) => i.checked).length;
        all.indeterminate = !!n && n !== boxes.length;
        all.checked = n === boxes.length;
      };
      all.addEventListener("change", () => {
        for (const c of boxes) c.checked = all.checked;
        set();
      });
      for (const c of boxes) c.addEventListener("change", set);
      set();
    }
  }
  window.enamelRouteSlips = { open };
})();

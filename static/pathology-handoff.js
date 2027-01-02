"use strict";
(() => {
  const { button: b, action, byId: get, select, dialog, note, check, confirm, notice } = workspace;
  const { find, event, extensions, updateKey, update, dateInput, reminder } =
    window.enamelPathology;
  const { current, detail, evidence } = extensions;
  const { write } = window.enamelSurgery;
  const valid = (c, r) => r && r.patient_id === c.patient_id && !window.enamelConsults.ended(r);
  const snapshot = (r) => ({
    id: r.id,
    revision: r.revision,
    contact: r.contact,
    direction: r.direction,
    specialty: r.specialty,
  });
  const linked = (c, r) =>
    c.handoff?.id === r.id &&
    c.handoff.revision === r.revision &&
    c.handoff.contact === r.contact &&
    c.handoff.direction === r.direction &&
    c.handoff.specialty === r.specialty;
  extensions.detail = (c, o) => {
    const html = detail(c, o);
    if (!c.review_id || c.issue_id) return html;
    const r = get("referrals", c.handoff?.id);
    const ready = valid(c, r) && linked(c, r);
    const active = write() && (c.handoff || related("referrals").some((r) => valid(c, r)));
    if (!active && !r) return html;
    return (
      html +
      `<div class="pathology-report">
      <h3>Specialist correspondence</h3>
      ${c.handoff && !ready ? notice("The linked referral changed. Review the current office before creating another packet.") : ""}
      ${c.handoff ? `<p>${esc(c.handoff.contact)} · ${esc(c.handoff.specialty)} · ${esc(c.handoff.direction)}</p>` : ""}
      <div class="actions">
      ${active ? b(c.handoff ? "Change linked referral" : "Link report to referral", "path-link:" + c.id) : ""}
      ${ready && current(c) ? b("Referral · " + r.contact, "consult-open:" + r.id) : ""}
      </div></div>`
    );
  };
  action("path-link", (id) => {
    const c = find(id);
    if (c?.patient_id !== patientId || !write() || !c.review_id || c.issue_id) return;
    const key = updateKey(c);
    const referrals = related("referrals").filter((r) => valid(c, r) && !linked(c, r));
    dialog(
      "Choose referral for this result",
      reminder(c, key) +
        note(
          "The link makes specimen texts available for individual selection in this office’s referral packet. It does not release the report, attach the file or send a message.",
        ) +
        select(
          "referral",
          "Referral",
          [
            ["", "Choose an open referral"],
            ...referrals.map((r) => [
              r.id,
              `#${r.id} · ${r.contact} · ${r.specialty} · ${r.direction}`,
            ]),
            ...(c.handoff ? [["remove", "Remove the link"]] : []),
          ],
          "",
          "required",
        ) +
        dateInput(c, "Link reviewed at") +
        field("notes", "Internal reason", "textarea", "", "required maxlength=2000") +
        confirm(
          "I checked the named office, referral and reviewed result. Earlier packets using a previous link may expire.",
        ),
      (d) => {
        const selected = referrals.find((r) => r.id === Number(d.referral));
        if (!selected && d.referral !== "remove") throw Error("Choose the intended referral.");
        return update(key, "link", d, {
          ...evidence(c),
          checked: !!d.confirm,
          referral: selected ? snapshot(selected) : null,
        });
      },
      "Sign referral link",
    );
  });
  const eligible = (r) =>
    related("pathology_cases").filter(
      (c) => c.review_id && !c.issue_id && valid(c, r) && linked(c, r) && current(c),
    );
  const specimens = (c, r) =>
    event(c.result_id).items.filter((t) => !r.tooth || !t.tooth || r.tooth === t.tooth);
  const name = (c, i) => `pathology_${c.id}_${i}`;
  function options(r) {
    const candidates = eligible(r).filter((c) => specimens(c, r).length);
    return !candidates.length
      ? ""
      : `<section class="wide cr-select"><h3>Optional pathology report excerpts</h3>
      <p>Choose individual sites from one reviewed report. The recipient receives the lab name, author, report time and selected text. Attach originals separately.</p>
      ${candidates
        .map(
          (
            c,
          ) => `<h4>${esc(c.reference)} · ${esc(c.lab_name)} · ${esc(c.collected.replace("T", " "))}${c.amended ? " · Amended" : ""}</h4>
      ${specimens(c, r)
        .map((t, i) =>
          check(name(c, i), `Specimen ${t.label} · ${t.site}${t.tooth ? " · #" + t.tooth : ""}`),
        )
        .join("")}`,
        )
        .join("")}</section>`;
  }
  function selection(r, data) {
    const selected = eligible(r)
      .map((c) => ({
        case_id: c.id,
        revision: c.revision,
        ...evidence(c),
        labels: specimens(c, r)
          .filter((t, i) => data[name(c, i)])
          .map((t) => t.label),
      }))
      .filter((s) => s.labels.length);
    if (selected.length > 1) throw Error("Choose specimen excerpts from one report at a time.");
    return selected.length ? { pathology: selected[0] } : {};
  }
  window.enamelPathology.handoff = { options, selection };
})();

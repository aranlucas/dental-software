"use strict";
(() => {
  const { tools, linked, name, edit, nextReview, address } = window.enamelHouseholds;
  const {
    action,
    actions,
    button: b,
    check,
    confirm,
    dialog,
    select,
    note,
    paper,
    notice,
    requestId,
  } = workspace;
  const path = "households/contact";
  const groups = ["address", "phone", "mobile_phone", "home_phone", "email"];
  const fields = {
    address: "Street address",
    address2: "Unit or second line",
    city: "City",
    region: "State or region",
    postal_code: "Postal code",
    phone: "Primary phone",
    mobile_phone: "Mobile phone",
    home_phone: "Home phone",
    email: "Email",
  };
  const titles = { ...fields, address: "Mailing address", consent_text: "Text consent" };
  const value = (p, k) => (k === "address" ? address(p) : p[k]);
  const available = (p) =>
    !["deceased", "archived"].includes(p.status) && !state.duplicate_charts?.[p.id];
  function choose(h) {
    const members = linked(h).filter(available);
    const choices = [
      ["", "Enter new details"],
      ...members.map((p) => [p.id, `Copy from ${name(p)}`]),
    ];
    const content =
      select("source", "Source of shared details", choices, "") +
      `<div class="wide hh-grid hh-new-entry">${Object.entries(fields)
        .map(([k, title]) =>
          field(
            k,
            title,
            k === "email" ? "email" : k.includes("phone") ? "tel" : "text",
            "",
            `maxlength="${k.includes("phone") ? 100 : k === "postal_code" ? 50 : ["region", "city"].includes(k) ? 200 : 500}"`,
          ),
        )
        .join("")}</div>` +
      note(
        "Choose which details to replace for each member. A blank value removes an existing detail. Text consent and campaign permissions are never copied.",
      ) +
      members
        .map(
          (p) =>
            `<fieldset class="wide hh-card hh-apply"><legend>${esc(name(p))}</legend>${groups
              .map(
                (k) =>
                  `<div>${check(`${k}-${p.id}`, titles[k])}<small>${esc(value(p, k) || "Empty")}</small></div>`,
              )
              .join("")}</fieldset>`,
        )
        .join("");
    dialog(
      "Update household contacts",
      content,
      async (d) => {
        const form = {
          guarantor_id: h,
          source_id: +d.source || null,
          shared: d.source ? null : Object.fromEntries(Object.keys(fields).map((k) => [k, d[k]])),
          selection: members
            .map((p) => ({ patient_id: p.id, groups: groups.filter((k) => d[`${k}-${p.id}`]) }))
            .filter((s) => s.groups.length),
        };
        if (!form.selection.length)
          throw Error("Select at least one field for a household member.");
        let preview;
        const next = nextReview(() => review(form, preview));
        preview = await api(path + "/preview", form);
        return next();
      },
      "Review contact changes",
      true,
    );
    const source = $('#dialog [name="source"]'),
      entry = $("#dialog .hh-new-entry");
    const draft = {};
    let typed = true;
    source.addEventListener("change", () => {
      const selected = members.find((p) => p.id === +source.value);
      for (const k of Object.keys(fields)) {
        const el = entry.querySelector(`[name="${k}"]`);
        if (typed) draft[k] = el.value;
        el.value = selected ? selected[k] || "" : draft[k] || "";
        el.disabled = !!selected;
      }
      typed = !selected;
    });
  }
  const diff = (changes) =>
    `<dl class="hh-diff">${changes.map(({ key, before, after }) => `<div><dt>${esc(titles[key])}</dt><dd><span>${esc(before || "Empty")}</span><i aria-label="becomes">→</i><strong>${esc(after || "Remove")}</strong></dd></div>`).join("")}</dl>`;
  function review(form, preview) {
    const request_id = requestId();
    const content =
      preview.members
        .map(
          (p) =>
            `<div class="wide hh-shared"><b>${esc(`#${p.patient_id} · ${p.name}`)}</b>${diff(p.changes)}</div>`,
        )
        .join("") +
      note(
        "If the texting number changes, the patient needs to opt in again. Existing opt-outs remain in place. Portal passes covering changed charts expire.",
      ) +
      field("reason", "Reason for update", "textarea", "", "required maxlength=500") +
      (preview.clears
        ? `<div class="wide">${check("clear", `Remove ${preview.clears} saved ${preview.clears === 1 ? "value" : "values"} as shown`, "required")}</div>`
        : "") +
      confirm("I verified these changes for each patient.");
    dialog(
      "Review contact changes",
      content,
      async (d) => {
        await api(path, {
          form,
          digest: preview.digest,
          reason: d.reason,
          confirm_clear: !!d.clear,
          request_id,
          confirm: true,
        });
      },
      "Update contacts",
      true,
    );
  }
  action("hh-update", (id) => choose(+id));
  action("hh-contact-log", async (id) => {
    const version = window.enamelSessionEpoch;
    const { entries } = await api(path + "/log", { patient_id: +id });
    if (version !== window.enamelSessionEpoch || +id !== patientId) return;
    paper(
      `Shared contact history · ${name(patient(id))}`,
      entries
        .map(
          (x) =>
            `<article class="hh-shared"><h3>${esc(new Date(x.at).toLocaleString())} · ${esc(x.author)}</h3><p>${esc(x.reason)}</p>${diff(x.changes)}</article>`,
        )
        .join("") || notice("No shared contact changes for this chart."),
    );
  });
  tools.push((head, members) =>
    head
      ? panel(
          "Shared contact details",
          `<div class="body">${actions(edit() && members.some(available) ? b("Update household contacts", `hh-update:${head.id}`) : "", b("Shared contact history", `hh-contact-log:${patientId}`))}</div>`,
        )
      : "",
  );
})();

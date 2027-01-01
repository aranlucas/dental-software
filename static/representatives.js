"use strict";
(() => {
  const {
    records,
    role,
    action,
    section,
    button: b,
    dialog,
    notice,
    note,
    check,
    confirm,
    actions,
    go,
    remote,
    requestId,
  } = workspace;
  const title = "Representatives",
    path = "representatives/";
  const labels = {
    visits: "View selected visits",
    confirm: "Confirm shared visits",
    instructions: "Read selected instructions",
    balance: "View individual balance",
  };
  const purpose = (g) => g.scopes.map((s) => labels[s]).join(" · ");
  const name = (p) => `<b>${esc(p.name)}</b><small>Chart #${p.id}</small>`;
  const contactButton = () => b("Family & contacts", "rep-contacts");
  const reference = (label) =>
    `<div class="wide">${field("reference", label, "text", "", "required maxlength=500")}</div>`;
  const idFor = (x, s) => `${s}_${x.id}`;
  const upcoming = (g) =>
    records("appointments")
      .filter(
        (x) =>
          x.patient_id === g.patient_id &&
          x.status === "scheduled" &&
          !x.arrived_at &&
          x.start.slice(0, 10) >= directory.today,
      )
      .sort((l, r) => l.start.localeCompare(r.start));
  const handouts = (g) =>
    records("aftercare_letters")
      .filter(
        (x) =>
          x.patient_id === g.patient_id &&
          x.status === "signed" &&
          x.patient_name === g.patient_name,
      )
      .reverse();
  const visitLabel = (v) => `${v.start.replace("T", " ")} – ${v.end.slice(11, 16)} · ${v.provider}`;
  let directory = null;
  window.addEventListener("enamel-logout", () => {
    directory = null;
  });
  function status(g) {
    if (g.status === "revoked") return "Revoked";
    if (g.through < directory.today) return "Expired";
    return g.available ? "Authorized" : "Review contact";
  }
  function grantList(items, outgoing) {
    return `<div class="rep-list">${items
      .map((g) => {
        const who = outgoing ? g.patient_name : g.representative_name;
        const id = outgoing ? g.patient_id : g.representative_id;
        const live = g.status === "active" && g.through >= directory.today;
        return `<article class="rep-item">
      <div class="rep-item-top"><div><strong>${esc(who)}</strong> <span class="muted">#${id} · ${esc(g.relationship)}</span></div><span class="rep-tag ${g.available ? "rep-current" : ""}">${status(g)}</span></div>
      <div>${esc(purpose(g))}</div>
      <div class="rep-item-foot"><small>${esc(g.starts_on)} through ${esc(g.through)}</small>
        ${actions(g.available ? b("Prepare pass", `rep-pass:${g.representative_id}`, "") : "", outgoing ? b("Open chart", `rep-chart:${id}`) : "", live ? b("Revoke", `rep-end:${g.id}`) : "")}</div>
      <details><summary>Authorization #${g.id}</summary>
        <p>Verified by ${esc(g.recorded_by?.name || "staff")} · Contact #${g.contact_id}</p>
        <p>${esc(g.reference)}</p>${g.events.map((v) => `<p>${esc(v.status)} · ${esc(v.note)} · ${esc(v.by?.name || v.recorded_by?.name || "staff")}</p>`).join("")}</details></article>`;
      })
      .join("")}</div>`;
  }
  function list(data) {
    directory = data;
    const allowed = data.grants.filter((g) => g.patient_id === patientId).reverse();
    const acting = data.grants.filter((g) => g.representative_id === patientId).reverse();
    const candidates = data.contacts.filter(
      (c) =>
        c.patient_id === patientId &&
        !allowed.some(
          (g) =>
            g.representative_id === c.representative_id &&
            g.status === "active" &&
            g.through >= data.today,
        ),
    );
    const live = allowed.filter((g) => g.status === "active" && g.through >= data.today);
    const past = allowed.filter((g) => !live.includes(g));
    const choice = candidates
      .map(
        (c) =>
          `<article class="rep-item rep-choice"><div>${name(patient(c.representative_id))}<div class="muted">${esc(c.relationship)} · ${c.ends_on ? `Through ${esc(c.ends_on)}` : "Active contact"}</div><p>${esc(c.permissions.map((s) => labels[s]).join(" · "))}</p></div>${b("Authorize", `rep-authorize:${c.contact_id}`)}</article>`,
      )
      .join("");
    const empty = notice(
      "Link an active patient in Family & contacts and verify their scheduling, billing, caregiver or guardian permissions.",
    );
    return `<div id="rep-panel"><div class="rep-grid"><div>${panel("Authorized to act for " + esc(current().name), live.length ? grantList(live, false) : notice("No representative currently has portal access for this patient."))}${past.length ? panel("Previous authorizations", grantList(past, false)) : ""}</div>
  <div>${panel("Eligible contacts", choice || (live.length ? notice("No other eligible contacts. Revoke an existing authorization to replace its permissions.") : empty))}${acting.length ? panel("Acting for other patients", grantList(acting, true)) : ""}</div></div>
  ${notice("Verify authority and identity with the practice first. Each pass contains only the items you review for the named representative. Family membership alone grants no access.")}</div>`;
  }
  function draw() {
    directory = null;
    if (!current()) return notice("Select a patient to review portal access.");
    return (
      toolbar(
        title,
        `Limited portal access for ${esc(current().name)} · Chart #${patientId}`,
        actions(contactButton(), b("Refresh", "refresh")),
      ) + remote(path + "work", list)
    );
  }
  section("Patients", "Directory", title, draw, () => role("admin"));
  action("rep-contacts", () => go("Patients", "Family & contacts"));
  action("rep-chart", (id) => go("Patients", title, +id));
  action("rep-authorize", (id) => {
    const row = directory.contacts.find((c) => c.contact_id === +id && c.patient_id === patientId);
    if (!row) throw Error("Refresh the patient’s contacts.");
    const request_id = requestId();
    const { patient_id, contact_id, identity, permissions } = row;
    dialog(
      `Authorize ${row.name}`,
      note(
        `${row.patient} · Chart #${patient_id} → ${row.name} · Chart #${row.representative_id} · ${row.relationship}`,
      ) +
        `<fieldset class="wide rep-choices"><legend>Permitted purposes</legend>${permissions.map((s) => check(`permit_${s}`, labels[s])).join("")}</fieldset>` +
        field(
          "through",
          "Authorized through",
          "date",
          "",
          `required min=${directory.today} ${row.ends_on ? `max=${row.ends_on}` : ""}`,
        ) +
        `<p class="muted">Choose an end date${row.ends_on ? ` by ${esc(row.ends_on)}` : ""}. Access also ends if contact details change.</p>` +
        reference("Authorization reference") +
        confirm("I verified both identities, the authorization and the purposes above."),
      async (d) => {
        const scopes = permissions.filter((s) => d[`permit_${s}`]);
        if (!scopes.length) throw Error("Choose at least one permitted purpose.");
        if (scopes.includes("confirm") && !scopes.includes("visits"))
          throw Error("Share visits before allowing confirmations.");
        await api(path + "grant", {
          patient_id,
          contact_id,
          identity,
          through: d.through,
          reference: d.reference,
          scopes,
          request_id,
          confirm: !!d.confirm,
        });
      },
      "Save authorization",
    );
  });
  action("rep-end", (id) => {
    const g = directory.grants.find((g) => g.id === +id);
    dialog(
      `Revoke access for ${g.representative_name}`,
      note(
        `This immediately ends any pass sharing ${g.patient_name}’s information under this authorization, including passes covering other people.`,
      ) +
        reference("Reason for revocation") +
        confirm("End this authorization and any pass that relies on it."),
      (d) =>
        api(path + "revoke", {
          patient_id: g.patient_id,
          id: g.id,
          revision: g.revision,
          reference: d.reference,
          confirm: !!d.confirm,
        }),
      "Revoke access",
    );
  });
  function chooseFor(g) {
    const visits = upcoming(g);
    const sheets = handouts(g);
    const permitted = (s) => g.scopes.includes(s);
    return `<article class="rep-item"><div class="rep-item-top"><strong>${esc(g.patient_name)} · #${g.patient_id}</strong><small>Authorized through ${esc(g.through)}</small></div>
    ${permitted("visits") ? `<fieldset class="rep-choices"><legend>Appointments</legend>${visits.map((v) => check(idFor(v, "visit"), visitLabel(v) + (v.confirmation === "confirmed" ? " · Confirmed" : ""))).join("") || "<p>No upcoming scheduled visits.</p>"}${visits.length && permitted("confirm") ? check(idFor(g, "allow"), "Allow confirmation of selected visits") : ""}</fieldset>` : ""}
    ${permitted("balance") ? check(idFor(g, "total"), "Share individual balance total") : ""}
    ${permitted("instructions") ? `<fieldset class="rep-choices"><legend>Signed instructions</legend>${sheets.map((s) => check(idFor(s, "sheet"), `${s.title} · ${s.service_date} · ${s.language} · #${s.id}`)).join("") || "<p>No active signed copies.</p>"}</fieldset>` : ""}</article>`;
  }
  const available = (rep) =>
    directory.grants
      .filter((g) => g.representative_id === +rep && g.available)
      .sort((a, b) => Number(b.patient_id === patientId) - Number(a.patient_id === patientId));
  action("rep-pass", (id) => {
    const el = $("#rep-panel"),
      agent = patient(+id);
    const grants = available(id);
    if (!grants.length || !agent || !el) throw Error("Refresh the authorized contacts.");
    el.innerHTML = panel(
      "Pass for " + esc(agent.name) + ` · #${agent.id}`,
      `<div id="rep-choose">${notice("Choose items for up to eight people. A person with no selected items stays off this pass. Review up to 20 appointments and 10 signed handouts per person.")}<div class="rep-picks">${grants.map(chooseFor).join("")}</div>
    ${actions(b("Back to access", "rep-close"), b("Review pass", `rep-review:${agent.id}`, ""))}</div>`,
    );
    el.scrollIntoView({ block: "nearest" });
  });
  action("rep-close", () => go("Patients", title));
  function selection(g, el) {
    const marked = (row, k) => el.querySelector(`input[name="${idFor(row, k)}"]`)?.checked;
    const visit_ids = upcoming(g)
      .filter((v) => marked(v, "visit"))
      .map((v) => v.id);
    const instruction_ids = handouts(g)
      .filter((s) => marked(s, "sheet"))
      .map((s) => s.id);
    const scopes = [];
    if (visit_ids.length) scopes.push("visits");
    if (marked(g, "allow")) {
      if (!visit_ids.length)
        throw Error(`Select an appointment for ${g.patient_name} before allowing confirmation.`);
      scopes.push("confirm");
    }
    if (marked(g, "total")) scopes.push("balance");
    if (instruction_ids.length) scopes.push("instructions");
    return { grant_id: g.id, scopes, visit_ids, instruction_ids };
  }
  function preview(r) {
    return `<article class="wide rep-item">
    <div class="rep-item-top"><strong>${esc(r.name)} · #${r.patient_id}</strong><small>Authorization #${r.grant_id}</small></div>
    <div>${esc(purpose(r))}</div>
    ${r.balance ? `<b>Balance total · ${money(r.balance.amount_cents)}</b>` : ""}
    ${r.visits
      .map(
        (v) =>
          `<div>${esc(visitLabel(v))}${v.confirmed ? " · Confirmed" : ""}${
            v.location
              ? `<p class="muted">${["name", "address", "phone", "email", "hours", "directions"]
                  .map((k) => v.location[k])
                  .filter(Boolean)
                  .map(esc)
                  .join(" · ")}</p>`
              : ""
          }</div>`,
      )
      .join("")}
    ${r.copies.map((s) => `<details open><summary>${esc(s.title)} · ${esc(s.language)}</summary><small>${esc(s.service_date)} · ${esc(s.provider)}</small><div class="rep-instructions">${esc(s.body)}</div></details>`).join("")}</article>`;
  }
  action("rep-review", async (id) => {
    const el = $("#rep-choose"),
      epoch = window.enamelSessionEpoch;
    const choices = () =>
      available(id)
        .map((g) => selection(g, el))
        .filter((q) => q.scopes.length);
    const request = { representative_id: +id, people: choices() };
    if (!request.people.length) throw Error("Choose at least one item before reviewing.");
    const result = await api(path + "preview", request);
    if (!el?.isConnected || epoch !== window.enamelSessionEpoch) return;
    if (JSON.stringify(choices()) !== JSON.stringify(request.people))
      throw Error("Selections changed. Review the pass again.");
    dialog(
      `Pass for ${result.name} · #${result.representative_id}`,
      note(
        `A new pass replaces ${result.name}’s current pass or portal session. It includes only these people and items.`,
      ) +
        result.people.map(preview).join("") +
        confirm("I verified the recipient and reviewed every item on this pass."),
      async (d) => {
        const issued = await api(path + "issue", {
          request,
          digest: result.digest,
          confirm: !!d.confirm,
        });
        if (epoch === window.enamelSessionEpoch && el.isConnected && $("#dialog").open) {
          $("#dialog").close();
          go("Patients", title);
          window.enamelPresentPass(issued, { name: result.name });
        }
        return { skipReload: true };
      },
      "Issue representative pass",
      true,
    );
  });
})();

"use strict";
(() => {
  const {
    role,
    button: b,
    action,
    byId,
    select,
    dialog,
    confirm,
    notice,
    note,
    facts,
    requestId,
  } = workspace;
  const states = {
    member: "End this member’s benefits",
    household: "End all remaining benefits",
    void: "Void unused agreement & offset fee",
  };
  function label(t) {
    if (t.ended_on) {
      const x = byId("membership_endings", t.ending_id);
      if (!x) return "";
      return `<p>${t.status === "void" ? `Voided ${esc(t.ended_on)} · full offset #${x.adjustment_id} · schedule closed` : `Benefits ended ${esc(t.ended_on)} · original fee retained`}</p>
       <details><summary>End record #${x.id}</summary><p>${esc(x.reason)}</p><p>${esc(x.recorded_by.name)} · ${esc(date(x.created_at))}</p></details>`;
    }
    return "";
  }
  function control(t) {
    return role("admin", "billing") && t.status === "enrolled" && t.through >= localDate()
      ? b("End benefits", `member-end:${t.id}`)
      : "";
  }
  function report(x) {
    const voiding = x.scope === "void";
    return `<h3>${esc(x.name)} · Agreement #${x.offer_id}</h3>
    ${facts({ "End date": x.end_on, "Charge account": x.signer, Fee: money(x.price_cents), Outstanding: money(x.outstanding_cents), "Payment plan": `#${x.plan_id} · ${x.plan_status}`, "Members remaining": String(x.remaining) })}
    ${table(
      ["Affected member", "Services", "Savings to date"],
      x.members.map((m) =>
        row([`${esc(m.name)} · #${m.id}`, String(m.services), money(m.saved_cents)]),
      ),
    )}
    ${x.mandate ? notice("An outside payment authorization is on file. Review it separately. Ending benefits does not revoke that authorization.") : ""}
    ${voiding ? notice(`Post ${money(x.offset_cents)} in credit to charge #${x.charge_id} and close this payment schedule. This is an offset, with no cash refund.`) : notice("Original charges, payment schedules, past savings and any payments stay on the account. Review billing separately with the responsible person.")}
    ${confirm(voiding ? "I verified the unused agreement and authorize a full fee offset." : "I verified the members and understand this ends their benefits without crediting the fee.")}`;
  }
  action("member-end", (id) => {
    const t = byId("membership_terms", id),
      key = requestId(),
      epoch = window.enamelSessionEpoch;
    if (t.patient_id !== patientId) throw Error("Select the enrolled member before continuing.");
    let valid = null,
      version = 0;
    dialog(
      "Review end of benefits",
      note(
        "Review the affected members and charges before saving. Ending benefits takes effect immediately. Void is available only for unused, unpaid agreements.",
      ) +
        select("scope", "Action", Object.entries(states), "member") +
        field("reason", "Reason for ending", "textarea", "", "required maxlength=1000") +
        `<div class="wide" id="member-end-impact" aria-live="polite"></div>`,
      async (d) => {
        if (!valid || d.scope !== valid.selection.scope || !d.confirm)
          throw Error("Review and confirm the selected action.");
        await api("memberships/end", {
          ...valid,
          reason: d.reason,
          request_id: key,
          confirm: true,
        });
      },
      "Confirm end",
      true,
    );
    const root = $("#member-end-impact"),
      picker = $("#form [name=scope]"),
      save = $("#form button[type=submit]");
    async function refresh() {
      const serial = ++version,
        selection = { patient_id: t.patient_id, term_id: t.id, scope: picker.value },
        live = () =>
          root.isConnected &&
          $("#dialog").open &&
          serial === version &&
          window.enamelSessionEpoch === epoch;
      valid = null;
      save.disabled = true;
      root.innerHTML = notice("Checking this agreement…");
      $("#form-error").textContent = "";
      try {
        const impact = await api("memberships/end-review", selection);
        if (!live()) return;
        valid = { selection, digest: impact.digest };
        root.innerHTML = report(impact);
      } catch (e) {
        if (live()) root.innerHTML = notice(e.message);
      } finally {
        if (live()) save.disabled = false;
      }
    }
    picker.addEventListener("change", refresh);
    $("#dialog").addEventListener(
      "close",
      () => {
        version++;
        if (!$("#dialog").open) save.disabled = false;
      },
      { once: true },
    );
    refresh();
  });
  window.enamelEndBenefits = Object.freeze({ label, control });
})();

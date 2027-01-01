"use strict";
(() => {
  const {
      role,
      section,
      records,
      byId,
      button: b,
      action,
      actions,
      confirm,
      note,
      dialog,
      notice,
      summary,
      facts,
      requestId,
    } = workspace,
    { definitionLabel, explain, benefit } = window.enamelMemberships;
  const visible = () => role("admin", "billing", "read_only"),
    edit = () => role("admin", "billing");
  const identity = (x) => `${x.name} · #${x.id}`,
    term = (id) => byId("membership_terms", id),
    source = (t) => byId("membership_plans", t.plan_id),
    uses = (t) => records("membership_uses").filter((u) => u.term_id === t.id),
    returns = () => new Map(records("membership_returns").map((r) => [r.use_id, r])),
    here = () =>
      records("membership_terms")
        .filter((t) => t.patient_id === patientId)
        .sort((a, b) => b.start.localeCompare(a.start) || b.id - a.id),
    status = (t) =>
      t.status === "void"
        ? "Voided"
        : t.status !== "enrolled"
          ? "Ended"
          : t.start > localDate()
            ? "Upcoming"
            : t.through < localDate()
              ? "Expired"
              : "Current",
    period = (t) => `${t.start} – ${t.through}`,
    insured = (t) =>
      records("enrollments").some(
        (e) =>
          e.patient_id === t.patient_id &&
          e.effective_date <= t.through &&
          (!e.end_date || e.end_date >= t.start),
      );
  action("mbt-activate", (id) => {
    const x = byId("membership_offers", id),
      s = x.snapshot,
      h = s.household,
      decision = byId("membership_decisions", x.decision_id),
      key = requestId();
    dialog(
      "Review membership activation",
      note(
        "This posts the full fee today to the responsible person’s account and creates the agreed payment schedule. Collect payments at checkout. No automatic payments are authorized.",
      ) +
        `<div class="wide"><h3>${esc(s.name)} · ${esc(s.code)} v${s.edition}</h3>
        ${facts({ "Signed by": `${decision.signer_name} · ${decision.channel}`, "Charge account": `${h.signer_name} · #${h.guarantor_id}`, "Charge today": money(h.price_cents), "Service dates": period(s), "Activate by": s.valid_through, Payments: s.billing === "once" ? "One payment" : `${s.schedule.length} monthly · no interest` })}
        ${table(
          ["Member", "Price for term"],
          h.members.map((m) => row([esc(identity(m)), money(m.price_cents)])),
        )}
        <h3>Signed payment schedule</h3>${table(
          ["Due", "Amount"],
          s.schedule.map((i) => row([esc(i.due_date), money(i.amount_cents)])),
        )}</div>` +
        confirm(
          `I verified the signed agreement and authorize a charge of ${money(h.price_cents)} to ${h.signer_name}.`,
        ),
      (d) =>
        api("memberships/activate", {
          id: x.id,
          patient_id: x.patient_id,
          revision: x.revision,
          price_cents: h.price_cents,
          first_due_date: s.start,
          decision_id: x.decision_id,
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Activate & post fee",
      true,
    );
  });
  function summarize(t) {
    const p = source(t),
      d = p.definition,
      order = uses(t),
      reversed = returns(),
      applied = order.filter((u) => u.discount_cents > 0 && !reversed.has(u.id)),
      saved = applied.reduce((n, u) => n + u.discount_cents, 0),
      groups = d.groups.map((g) => {
        const used = applied.filter((u) => u.line.label === g.label).length;
        return { ...g, used, left: g.limit ? Math.max(0, g.limit - used) : null };
      });
    return { p, d, order, reversed, saved, groups, applied };
  }
  function groupTable(groups) {
    return groups.length
      ? table(
          ["Service group", "Price rule", "Used", "Available"],
          groups.map((g) =>
            row([
              `${esc(g.label)}<small>${esc(g.codes.join(", "))}</small>`,
              esc(benefit(g)),
              g.discount_bps ? g.used : "—",
              g.discount_bps ? (g.left ?? "Unlimited") : "—",
            ]),
          ),
        )
      : "";
  }
  function lines(order, reversed) {
    return !order.length
      ? notice("No procedures completed during this enrollment.")
      : table(
          ["Service", "Original", "Savings", "After savings", "Reason", ""],
          order
            .slice()
            .reverse()
            .map((u) => {
              const x = reversed.get(u.id),
                value = x ? 0 : u.discount_cents;
              return row([
                `<strong>${esc(u.line.code)}</strong><small>${esc(u.service_date)} · charge #${u.charge_id}</small>`,
                money(u.line.fee_cents),
                x ? `<s>${money(u.discount_cents)}</s><small>Reversed</small>` : money(value),
                money(u.line.fee_cents - value),
                x
                  ? `Correction #${x.adjustment_id}<small>${esc(x.reason)} · ${esc(date(x.created_at))}</small>`
                  : `${esc(explain(u.line))}${value ? `<small>Credit #${u.discount_id}</small>` : ""}`,
                edit() && value ? b("Reverse discount", `mbt-reverse:${u.id}`) : "—",
              ]);
            }),
        );
  }
  function display(t) {
    const { p, d, order, reversed, saved, groups, applied } = summarize(t),
      bill = byId("membership_signups", t.signup_id),
      stopped = t.status !== "enrolled" || t.through < localDate(),
      price = t.status === "void" ? 0 : t.price_cents;
    return `<section class="member-offer mbt-card">
       <div class="member-heading"><div><small>${esc(period(t))} · Agreement #${t.offer_id}</small><h3>${esc(definitionLabel(p))}</h3></div>${badge(status(t))}</div>
       ${summary([
         [
           "Savings",
           money(saved),
           `${applied.length} discounted service${applied.length === 1 ? "" : "s"}`,
         ],
         [
           "Savings left",
           stopped ? "—" : d.cap_cents ? money(Math.max(0, d.cap_cents - saved)) : "Unlimited",
           stopped
             ? "Term closed"
             : d.cap_cents
               ? `Of ${money(d.cap_cents)} this term`
               : "Individual terms apply",
         ],
         ["Member fee", money(price), t.status === "void" ? "Offset in full" : "For this person"],
         ["Savings less fee", money(saved - price), "Excludes payment activity"],
       ])}
       ${window.enamelEndBenefits.label(t)}
       ${!stopped && insured(t) ? notice("Insurance overlaps this term. Services covered on their completion date skip membership pricing. Review earlier discounts before billing insurance.") : ""}
       ${actions(b("Agreement history", `jump:Account:${t.patient_id}:Membership offers`), b(`Charge #${bill.charge_id}`, `jump:Account:${bill.patient_id}:Ledger & insurance`), b(`Payment plan #${bill.payment_plan_id}`, `mbt-plan:${bill.id}`), b("Checkout", `jump:Account:${bill.patient_id}:Checkout`), window.enamelEndBenefits.control(t))}
       ${groupTable(stopped ? groups.map((g) => ({ ...g, left: 0 })) : groups)}
       <details><summary>Pricing, locations & terms</summary>${window.enamelMemberships.terms(d)}
         <p>${esc(window.enamelMemberships.guidance)}</p><p class="member-contract">${esc(d.terms)}</p></details>
       <h3>Service history</h3>${lines(order, reversed)}</section>`;
  }
  function draw() {
    const terms = here();
    return `<div id="mbt-page">${toolbar("Membership benefits", esc(current()?.name || "Select a patient"), actions(b("Refresh", "refresh"), b("Membership offers", `jump:Account:${patientId}:Membership offers`, terms.length ? "secondary" : "")))}
       ${terms.length ? terms.map(display).join("") : notice("No activated terms for this patient. Prepare and sign an agreement in Membership offers.")}</div>`;
  }

  action("mbt-plan", async (id) => {
    const bill = byId("membership_signups", id);
    workspace.go("Account", "Membership benefits", bill.patient_id);
    await openPaymentPlan(bill.payment_plan_id);
  });
  action("mbt-reverse", (id) => {
    const u = byId("membership_uses", id),
      t = term(u.term_id),
      key = requestId();
    if (t.patient_id !== patientId || returns().has(u.id))
      throw Error("Refresh this patient’s benefits before proceeding.");
    dialog(
      "Reverse membership discount",
      note(
        "This posts an offset to the original discount, restores the allowance and increases the amount due on the original charge. Later services keep their original pricing.",
      ) +
        `<div class="wide">${facts({ Patient: identity(current()), Service: `${u.line.code} · ${u.service_date}`, Charge: `#${u.charge_id} · ${money(u.line.fee_cents)}`, "Discount to reverse": money(u.discount_cents), Enrollment: definitionLabel(source(t)) })}</div>` +
        field("reason", "Correction reason", "textarea", "", "required maxlength=1000") +
        confirm("I checked the service and authorize this balance adjustment."),
      (d) =>
        api("memberships/reverse", {
          patient_id: t.patient_id,
          use_id: u.id,
          discount_cents: u.discount_cents,
          reason: d.reason,
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Confirm reversal",
    );
  });
  section("Account", "Ledger & insurance", "Membership benefits", draw, visible);
  window.enamelMemberBenefits = Object.freeze({ summarize, status, period });
})();

"use strict";
(() => {
  const { action, paper, select } = workspace;
  const price = (n) => (Number.isSafeInteger(n) ? money(n) : "—");
  const stamp = (value) => (value ? new Date(value).toLocaleDateString() : "—");
  function summary(o) {
    const q = o.estimate,
      member = o.membership;
    const detail = o.discount
      ? "Self-pay discounts apply when treatment is completed. Review any coverage or membership change with the practice first."
      : member
        ? "Membership savings depend on the dates, office and benefits available on the service date. This estimate does not reserve benefits."
        : q?.source === "office"
          ? `Office projection for services on ${esc(q.service_date)}. Pending claims ${q.include_pending ? "included" : "excluded"}. Review by ${esc(q.expires)}. ${q.plans ? `Estimated payments by plan · ${q.plans.map((p, i) => `Plan ${i + 1} ${price(p.benefit_cents)} (deductible ${price(p.deductible_cents)})`).join(" · ")}. Each plan’s deductible is reflected in its estimated payment.` : `Your share includes ${price(q.deductible_cents)} of estimated deductible.`} Confirm benefits with the payer.`
          : q
            ? `Estimate dated ${esc(q.received_on)}, valid through ${esc(q.expires)}. Your share includes ${price(q.deductible_cents)} of estimated deductible.`
            : o.insurance_cents == null
              ? "No insurance estimate is available for this option."
              : "The insurance estimate applies to the whole option. No amount has been assigned to an individual visit.";
    return `<div class="tp-summary"><div><small>Total fees</small><b>${price(o.total_cents)}</b></div>
       ${o.discount ? `<div><small>Self-pay discount</small><b>${price(o.discount.discount_cents)}</b></div>` : member ? `<div><small>Member savings</small><b>${price(member.savings_cents)}</b></div>` : `<div><small>Est. insurance</small><b>${price(o.insurance_cents)}</b></div>${q ? `<div><small>Est. reduction</small><b>${price(q.reduction_cents)}</b></div>` : ""}`}
       <div><small>Estimated patient share</small><b>${price(o.patient_cents)}</b></div></div>
       <p class="tp-hint">${detail}</p>`;
  }
  function service(row, codes, fees, split, member) {
    const anatomy = [row.tooth ? `Tooth ${row.tooth}` : "", row.surfaces, codes ? row.code : ""]
      .filter(Boolean)
      .join(" · ");
    return `<tr><td>${esc(row.description)}<small>${esc(anatomy)}</small></td>${fees ? `<td>${price(row.fee_cents)}</td>` : ""}${split ? `<td>${price(row.savings_cents)}</td>${member ? "" : `<td>${price(row.insurance_cents)}</td>`}<td>${price(row.patient_cents)}</td>` : ""}</tr>`;
  }
  function phases(o, codes, fees) {
    const selfPay = o.membership || o.discount;
    const split = fees && (selfPay || o.estimate);
    const labels = [
      "Treatment",
      ...(fees ? ["Fee"] : []),
      ...(split
        ? selfPay
          ? ["Savings", "Your share"]
          : ["Reduction", "Insurance", "Your share"]
        : []),
    ];
    return [...new Set(o.lines.map((l) => l.phase))]
      .map((n) => {
        const lines = o.lines.filter((l) => l.phase === n),
          addr = o.membership?.phases.find((p) => p.phase === n);
        const sum = (k) => price(lines.reduce((sum, l) => sum + l[k], 0));
        const detail =
          fees && addr ? [addr.day, addr.office, addr.plan].filter(Boolean).join(" · ") : "";
        return `<section class="tp-phase"><div class="tp-phase-title"><strong>Phase ${n}</strong>${detail ? `<span>${esc(detail)}</span>` : ""}</div>
        <table><thead><tr>${labels.map((x) => `<th>${x}</th>`).join("")}</tr></thead><tbody>${lines.map((l) => service(l, codes, fees, split, selfPay)).join("")}
        ${fees ? `<tr class="tp-sub"><td>Phase ${n} total</td><td>${sum("fee_cents")}</td>${split ? `<td>${sum("savings_cents")}</td>${selfPay ? "" : `<td>${sum("insurance_cents")}</td>`}<td>${sum("patient_cents")}</td>` : ""}</tr>` : ""}</tbody></table></section>`;
      })
      .join("");
  }
  function identity(doc) {
    return `<div class="tp-ident"><strong>${esc(doc.patient.name)}</strong><span>${doc.patient.dob ? "DOB " + esc(doc.patient.dob) + " · " : ""}Case #${doc.id} · Revision ${doc.revision}</span></div>`;
  }
  function title(doc) {
    return `<small>FICTIONAL PATIENT · ${doc.decision ? "DECISION RECORD" : "TREATMENT ESTIMATE"}</small><h2>${esc(doc.name)}</h2>${identity(doc)}<p class="tp-hint">First presented ${esc(stamp(doc.presented))}</p>`;
  }
  function status(doc, index) {
    const decision = doc.decision;
    if (!decision) return "";
    if (decision.status === "declined") return "Declined";
    return decision.selected_option === index ? "Accepted" : "Alternative not selected";
  }

  function proof(doc, i, settings) {
    const r = doc.receipt;
    if (!r || (doc.decision.selected_option != null && doc.decision.selected_option !== i))
      return "";
    const label =
      r.method === "reported"
        ? "Reported choice"
        : `${r.method === "drawn" ? "Drawn" : "Typed"} ${r.role} signature`;
    return `<span class="ci-proof">Receipt #${r.id} · ${esc(label)} · ${r.source === "portal" ? "Patient portal" : "Office"}</span>
   ${settings.signature ? window.enamelCaseInk.drawing(settings.signature) : ""}
   ${r.review ? `<span class="ci-proof">Practice review by ${esc(r.review.by)} on ${esc(stamp(r.review.at))}</span>` : ""}
   <small>This decision is separate from consent to treatment.</small>`;
  }
  function render(doc, settings) {
    const { choice, fees, codes } = settings,
      all = choice === "all";
    const compare =
      all && doc.options.length > 1 && fees
        ? `<div class="tp-comparison"><h3>Compare options</h3><p>Each option is a separate plan. Do not add the totals together.</p>
       <table><thead><tr><th>Option</th><th>Fees</th><th>Est. insurance</th><th>Est. savings¹</th><th>Your share</th></tr></thead><tbody>
       ${doc.options.map((o, i) => `<tr><td>${i + 1}. ${esc(o.name)}<small>${esc(status(doc, i))}</small></td><td>${price(o.total_cents)}</td><td>${price(o.insurance_cents)}</td><td>${price(o.discount?.discount_cents ?? o.membership?.savings_cents ?? o.estimate?.reduction_cents)}</td><td>${price(o.patient_cents)}</td></tr>`).join("")}</tbody></table><small>¹ Self-pay discounts, membership savings or quoted fee reductions. A dash means an amount is unavailable or does not apply.</small></div>`
        : "";
    const rows = doc.options.map((o, i) => ({ o, i })).filter(({ i }) => all || i === +choice);
    return rows
      .map(
        (
          { o, i },
          index,
        ) => `<article class="tp-handout">${index ? identity(doc) : title(doc) + compare}
        <h3 class="tp-name">Option ${i + 1} · ${esc(o.name)}${status(doc, i) ? `<span>${esc(status(doc, i))}</span>` : ""}</h3>
        ${fees ? summary(o) : ""}${phases(o, codes, fees)}
        <div class="tp-foot">${fees ? `<p>These are estimates at presentation. Actual coverage and costs can change. This document is not a bill.</p>` : "<p>Fees omitted from this copy.</p>"}
        ${doc.decision ? `<strong>${esc(status(doc, i))} · Decision recorded for ${esc(doc.decision.signer)} on ${esc(stamp(doc.decision.recorded_at))}</strong>${proof(doc, i, settings)}` : "<p>Review these options with your care team. This copy does not record acceptance or consent to treatment.</p>"}</div></article>`,
      )
      .join("");
  }
  function show(doc, settings) {
    const picks = [
      ["all", "All options"],
      ...doc.options.map((o, i) => [String(i), `Option ${i + 1} · ${o.name}`]),
    ];
    paper(
      "Treatment handout",
      render(doc, settings),
      `<div class="tp-picks">${select("options", "Include", picks, settings.choice, 'id="tp-choice"')}
      <label><input type="checkbox" id="tp-fees" ${settings.fees ? "checked" : ""}>Fees</label><label><input type="checkbox" id="tp-codes" ${settings.codes ? "checked" : ""}>Codes</label>${doc.receipt?.method === "drawn" && (settings.choice === "all" || doc.decision.status === "declined" || +settings.choice === doc.decision.selected_option) ? `<label><input type="checkbox" id="tp-signature" ${settings.signature ? "checked" : ""}>Signature</label>` : ""}</div>`,
    );
    const controls = $("#work-paper .tp-picks");

    const print = $("#work-paper [data-work=print]"),
      epoch = window.enamelSessionEpoch,
      pid = patientId;
    print.addEventListener("click", async (event) => {
      event.stopPropagation();
      print.disabled = true;
      const stillHere = () =>
        epoch === window.enamelSessionEpoch &&
        pid === patientId &&
        controls.isConnected &&
        $("#work-paper").open;
      try {
        const latest = await api(`care/cases/${doc.id}/handout`, {
          patient_id: pid,
          revision: doc.revision,
        });
        if (!stillHere()) return;
        if (JSON.stringify(latest) !== JSON.stringify(doc))
          throw Error("The patient details or estimates have changed. Reopen the case.");
        window.print();
      } catch (e) {
        if (stillHere()) {
          $("#work-paper").close();
          notify(e);
        }
      } finally {
        print.disabled = false;
      }
    });

    async function change(e) {
      const selector = "#" + e.target.id,
        choice = $("#tp-choice").value;
      let signature = $("#tp-signature")?.checked ? settings.signature : null;
      if (e.target.id === "tp-signature" && e.target.checked) {
        const stillHere = () =>
          epoch === window.enamelSessionEpoch &&
          pid === patientId &&
          controls.isConnected &&
          $("#work-paper").open;
        try {
          const saved = await api(`care/decisions/${doc.receipt.id}/evidence`, {
            case_id: doc.id,
            patient_id: pid,
          });
          if (!stillHere() || !e.target.checked) return;
          signature = saved.signature;
        } catch (error) {
          if (stillHere()) {
            $("#work-paper").close();
            notify(error);
          }
          return;
        }
      }
      if (
        choice !== "all" &&
        doc.decision?.status === "accepted" &&
        +choice !== doc.decision.selected_option
      )
        signature = null;
      show(doc, { choice, fees: $("#tp-fees").checked, codes: $("#tp-codes").checked, signature });
      $(selector)?.focus({ preventScroll: true });
    }
    controls.addEventListener("change", change);
  }
  async function preview(id) {
    const c = related("treatment_cases").find((x) => x.id === +id);
    if (!c) throw Error("Choose a treatment case on this chart.");
    const pid = patientId,
      epoch = window.enamelSessionEpoch;
    const doc = await api(`care/cases/${id}/handout`, { patient_id: pid, revision: c.revision });
    if (
      epoch !== window.enamelSessionEpoch ||
      pid !== patientId ||
      tab !== "Treatment" ||
      !related("treatment_cases").some((row) => row.id === doc.id && row.revision === doc.revision)
    )
      return;
    show(doc, {
      choice: doc.decision?.status === "accepted" ? String(doc.decision.selected_option) : "all",
      fees: true,
      codes: false,
    });
  }

  action("case-evidence", async (id) => {
    const pid = patientId,
      epoch = window.enamelSessionEpoch;
    const d = related("treatment_decisions").find((x) => x.id === Number(id));
    if (!d) throw Error("Refresh the case before reviewing the recorded choice.");
    const data = { patient_id: pid, case_id: d.case_id };
    const [e, doc] = await Promise.all([
      api(`care/decisions/${id}/evidence`, data),
      api(`care/cases/${d.case_id}/handout`, { patient_id: pid, revision: d.case_revision }),
    ]);
    if (epoch !== window.enamelSessionEpoch || pid !== patientId || tab !== "Treatment") return;
    const review = doc.receipt?.review,
      canSign = !review && clinicalRole();
    if (doc.receipt?.id !== d.id) throw Error("Check the stored receipt and selected case.");
    const s = e.signature,
      chosen = doc.options[doc.decision.selected_option];
    const details = workspace.facts({
      "Patient at decision": doc.patient.name,
      Case: `${d.title} · #${d.case_id}`,
      Decision: chosen ? `Accepted · ${chosen.name}` : "All options declined",
      Recorded: new Date(d.signed_at).toLocaleString(),
      "Recorded by": d.recorded_by?.name,
      Signer: s.signer_name,
      Relationship: s.guardian_relationship,
      Evidence:
        s.method === "reported"
          ? "Reported decision"
          : `${s.method === "typed" ? "Typed" : "Drawn"} · ${s.signer_role}`,
      "Practice review": review
        ? `${review.by} · ${new Date(review.at).toLocaleString()}`
        : "Pending",
    });
    const lines = chosen ? [chosen] : doc.options;
    const detail = lines
      .map((o) => `<h3>${esc(o.name)}</h3>${summary(o)}${phases(o, true, true)}`)
      .join("");
    const n = window.enamelStaff.display_name;
    workspace.dialog(
      `Decision receipt #${d.id}`,
      `<div class="wide decision-copy tp-handout">${details}${window.enamelCaseInk.drawing(s)}
      <p>${s.method === "reported" ? "This is a staff entry." : "This is a declared signature."} Consent to treatment and payment are separate.</p>
      ${detail}</div>` +
        (canSign
          ? field("reviewer", "Your staff display name", "text", "", "required autocomplete=off") +
            workspace.confirm(
              `I reviewed this decision. Countersign as ${n} and keep the original choice on file.`,
            )
          : ""),
      (v) =>
        canSign
          ? api(`care/decisions/${id}/review`, {
              ...data,
              reviewer: v.reviewer,
              decision_status: d.status,
              selected: d.selected,
              confirm: !!v.confirm,
            })
          : { skipReload: true },
      canSign ? "Countersign decision" : "Done",
      true,
    );
  });
  $("#dialog").addEventListener("close", () => {
    if ($("#dialog").open || !$("#fields .case-ink, #fields .decision-copy")) return;
    $("#fields").replaceChildren();
    submitForm = null;
  });
  action("case-print", preview);
})();

"use strict";
(() => {
  const {
    role,
    section,
    byId: get,
    button: b,
    action,
    actions,
    dialog,
    confirm,
    note,
    notice,
    select,
    check,
    summary,
    events,
    facts,
    cents,
    remote,
    requestId,
    paper,
    go,
  } = workspace;
  const title = "Financing",
    K = "financing_offers",
    apiRoot = "financing/",
    writer = () => role("admin", "billing"),
    read = () => writer() || role("read_only");
  const frequencies = {
    weekly: "Weekly",
    biweekly: "Every two weeks",
    monthly: "Monthly",
    quarterly: "Quarterly",
  };
  const pct = (n) => `${(n / 100).toFixed(2)}%`,
    moneyInput = (n) => (n / 100).toFixed(2);
  function rowsFor(option) {
    return table(
      ["No.", "Due", "Opening", "Principal", "Interest", "Payment", "Balance"],
      option.rows.map((x) =>
        row([
          x.number,
          esc(x.due_date),
          money(x.opening_cents),
          money(x.principal_cents),
          money(x.interest_cents),
          `<b>${money(x.amount_cents)}</b>`,
          money(x.closing_cents),
        ]),
      ),
    );
  }
  function terms(o, print = false) {
    return `<div class="fn-terms">
   <div class="fn-title"><strong>${esc(o.label)}</strong><small>${esc(frequencies[o.frequency])} · ${o.count} installments</small></div>
   <div class="fn-amount"><b>${money(o.regular_cents)}</b><span>first installment</span></div>
   <dl>${[
     ["Due at agreement", money(o.down_cents)],
     ["Financed", money(o.financed_cents)],
     ["Nominal annual rate", pct(o.rate_bps)],
     ["Interest-free periods", o.grace],
     ["Starts", o.first],
     ["Ends", o.last],
     ["Final installment", money(o.last_cents)],
     ["Total interest", money(o.interest_cents)],
     ["Total with down payment", money(o.total_cents)],
   ]
     .map(([k, v]) => `<div><dt>${k}</dt><dd>${esc(v)}</dd></div>`)
     .join("")}</dl>
   ${print ? "" : `<details><summary>Installment schedule</summary>${rowsFor(o)}</details>`}</div>`;
  }
  const method =
    "The nominal annual rate is divided into 52 weekly, 26 biweekly, 12 monthly or 4 quarterly periods. Each period uses the opening principal and rounds interest to the nearest cent. Interest starts after any selected interest-free periods. The schedule assumes on-time payments.";
  function snapshot(s) {
    return `<div class="fn-review"><h3>${esc(s.title)}</h3><p>${esc(s.patient_name)} · ${money(s.principal_cents)} outstanding · Valid through ${esc(s.valid_through)}</p>
    <div class="fn-options">${s.options.map((o) => terms(o)).join("")}</div>
    <p class="muted">${method}</p></div>`;
  }
  function printing(s, id) {
    const foot = `<p class="fn-disclaimer">Fictional illustration · Offer #${id} · No funds received or debt added. Excludes late fees and outside financing fees.</p>`;
    return (
      `<article class="fn-paper"><p>Payment options · #${id}</p><h2>${esc(s.title)}</h2><h3>${esc(s.patient_name)}</h3>
    <p>Principal ${money(s.principal_cents)} · Valid through ${esc(s.valid_through)}</p>
    <div class="fn-options">${s.options.map((o, i) => terms({ ...o, label: `${i + 1} · ${o.label}` }, true)).join("")}</div>
    <p>${method}</p>
    <div class="fn-signature">
      <p>I reviewed the attached schedules. Select one choice to send to the practice for review.</p>
      <p>${s.options.map((_, i) => `<span>□ Option ${i + 1}</span>`).join("")}<span>□ Decline all</span></p>
      <p>Responsible person ____________________________ Signature _______________________</p>
      <p>Date _______________________ This choice does not authorize automatic payments.</p>
    </div>${foot}</article>` +
      s.options
        .map(
          (
            o,
          ) => `<article class="fn-paper"><small>${esc(s.patient_name)} · #${id}</small><h2>${esc(o.label)}</h2><p>${esc(frequencies[o.frequency])} · Down payment ${money(o.down_cents)} · Nominal annual rate ${pct(o.rate_bps)}</p>
    ${rowsFor(o)}<p>Total with down payment · ${money(o.total_cents)}</p>${foot}</article>`,
        )
        .join("")
    );
  }
  function contractActions(x) {
    return actions(
      writer() && x.status === "signed" ? b("Review activation", `fn-activate:${x.id}`, "") : "",
      x.plan_id ? b(`Open plan #${x.plan_id}`, `fn-plan:${x.plan_id}`, "") : "",
    );
  }
  action("fn-plan", async (id) => {
    const p = get("payment_plans", id);
    if (p?.patient_id !== patientId) throw Error("Reopen the patient's account.");
    await openPaymentPlan(p.id);
  });
  async function openAfterSave(planId, epoch, pid) {
    if (window.enamelSessionEpoch === epoch && pid === patientId) {
      await load();
      if (tab === "Account" && window.enamelSessionEpoch === epoch && pid === patientId) {
        try {
          await openPaymentPlan(planId);
        } catch (err) {
          if (epoch === window.enamelSessionEpoch) notify(err);
        }
      }
    }
    return { skipReload: true };
  }
  action("fn-activate", async (id) => {
    const x = currentItem(id),
      box = $(".fn-page"),
      epoch = window.enamelSessionEpoch,
      selection = {
        patient_id: x.patient_id,
        offer_id: x.id,
        decision_id: x.decision_id,
        revision: x.revision,
      },
      { plan: p, digest } = await api(apiRoot + "activation", selection);
    if (
      epoch !== window.enamelSessionEpoch ||
      x.patient_id !== patientId ||
      !box?.isConnected ||
      $("#dialog").open
    )
      return;
    const option = x.snapshot.options[p.financing.choice - 1],
      req = requestId();
    dialog(
      "Activate signed terms",
      note(`${current().name} · Signed by ${p.financing.signer_name} · Offer #${x.id}`) +
        `<div class="wide fn-review">${terms(option)}</div>` +
        `<div class="wide">${facts({ "Original principal": money(p.principal_cents), Charges: p.charge_snapshots.map((c) => `#${c.id} · ${money(c.planned_cents)}`).join(", "), "Down payment due today": money(p.down_payment_cents) })}</div>` +
        note(
          "This reserves only the listed charges. Record payments separately. Interest must be reviewed before each due amount can be added to the ledger.",
        ) +
        confirm(
          "I checked this choice, signer and schedule. Activate over existing debt without collecting funds.",
        ),
      async (d) => {
        const plan = await api(apiRoot + "activate", {
          ...selection,
          digest,
          request_id: req,
          confirm: !!d.confirm,
        });
        return openAfterSave(plan.id, epoch, x.patient_id);
      },
      "Activate plan",
      true,
    );
  });
  const feeStatus = {
    none: "No interest",
    no_balance: "Paid ahead",
    review: "For review",
    future: "Scheduled",
    posted: "Posted",
    waived: "Waived",
    reversed: "Reversed",
  };
  function showInterest(d, write) {
    const p = d.plan,
      f = p.financing,
      active = p.status === "active";
    if (!f) return "";
    const hint = active
      ? "Only posted interest is included in current amounts. Review each due period before applying the intended payment. Interest never compounds. Closing stops further reviews without forgiving the account balance."
      : "These amounts were frozen when staff closed this plan. Unposted interest was not charged.";
    const lines = d.schedule.filter((s) => s.scheduled_interest_cents > 0);
    function controls(s) {
      if (!active || !write) return "";
      if (s.interest_status === "review")
        return actions(
          b("Post interest", `fn-interest:${s.number}:post`, ""),
          b("Waive", `fn-interest:${s.number}:waive`),
        );
      if (s.interest_status === "posted")
        return s.interest_paid_cents
          ? `<small>Review payment allocations first</small>`
          : b("Reverse interest", `fn-interest:${s.number}:reverse`);
      return "";
    }
    const ledger = d.interest_events.length
      ? `<details class="fn-actions"><summary>Interest history · ${d.interest_events.length}</summary>${d.interest_events
          .map(
            (e) =>
              `<div class="work-event">${badge(e.status)} <strong>Installment ${e.number} · ${money(e.amount_cents)}</strong> ${e.ledger_id ? `Ledger #${e.ledger_id}` : ""}<p>${esc(e.reason)}</p><small>${esc(date(e.created_at))} · ${esc(e.recorded_by.name)}</small></div>`,
          )
          .join("")}</details>`
      : "";
    return `<div class="fn-active">${panel(
      `Signed terms · ${esc(f.label)}`,
      `<div class="body">${facts({ [active ? "Due now" : "Due at closure"]: money(d.due_cents), Remaining: money(d.remaining_cents), Offer: `#${f.offer_id}`, Signer: f.signer_name, "Nominal rate": pct(p.interest_rate_bps), "Original total": money(f.total_cents), "Principal left": money(d.principal_remaining_cents), "Posted interest": money(d.interest_cents), "Interest paid": money(d.interest_paid_cents), "Interest due": money(d.interest_remaining_cents), ...(active ? { "For review": money(d.interest_for_review_cents), "Future interest cap": money(d.future_interest_cap_cents) } : {}) })}
     ${notice(hint)}${ledger}</div>` +
        (lines.length
          ? table(
              ["Period", "Due", "Original interest", "Basis", "Interest", "Status", ""],
              lines.map((s) =>
                row([
                  s.number,
                  esc(s.due_date),
                  money(s.scheduled_interest_cents),
                  money(s.interest_basis_cents),
                  money(s.review_cents ?? s.projected_cents ?? s.interest_cents) +
                    (s.interest_ledger_id ? `<small>Ledger #${s.interest_ledger_id}</small>` : ""),
                  badge(
                    !active && ["review", "future"].includes(s.interest_status)
                      ? "Not charged"
                      : feeStatus[s.interest_status],
                  ),
                  controls(s),
                ]),
              ),
            )
          : ""),
    )}</div>`;
  }
  window.enamelFinancing = { showInterest };

  action("fn-statement", async (id) => {
    const detail = paymentPlanDetail,
      epoch = window.enamelSessionEpoch,
      pid = patientId,
      root = $("#content").firstElementChild;
    if (detail?.plan.id !== Number(id) || detail.plan.patient_id !== pid || tab !== "Account")
      throw Error("Reopen this patient's plan before printing.");
    const s = await api(`${apiRoot}statement/${id}`, undefined, "GET");
    if (
      !root?.isConnected ||
      paymentPlanDetail !== detail ||
      patientId !== pid ||
      epoch !== window.enamelSessionEpoch
    )
      return;
    const closed = s.closed;
    const summary = table(
      [
        "Principal",
        "Posted interest",
        "Applied",
        "Remaining",
        "Past due",
        closed ? "Due at closure" : "Due now",
      ],
      [
        row(
          [
            s.principal_cents,
            s.interest_cents,
            s.paid_cents,
            s.remaining_cents,
            s.overdue_cents,
            s.due_cents,
          ].map(money),
        ),
      ],
    );
    const lines = table(
      ["No.", "Date", "Principal", "Interest", "Applied", "Remaining"],
      s.schedule.map((v) =>
        row([
          v.number || "Down",
          esc(v.due_date),
          money(v.principal_cents),
          money(v.interest_cents),
          money(v.applied_cents),
          money(v.remaining_cents),
        ]),
      ),
    );
    paper(
      "Payment plan",
      `<article class="fn-paper"><p>Payment plan #${s.id} · ${closed ? "Closed" : "Active"} · ${esc(s.as_of)}</p>
      <h2>${esc(s.name)}</h2><p>${esc(frequencies[s.frequency] || s.frequency)} · ${pct(s.rate_bps || 0)} nominal annual rate</p>
      <h3>${closed ? "Summary at closure" : "Plan summary"}</h3>${summary}
      <p>Past due is included in the due amount. This summary covers only the linked plan and posted interest. It excludes future interest estimates and other account activity.</p>
      ${closed ? `<p>Frozen on the closing date. Contact the practice about any remaining balance.</p>` : ""}<h3>Scheduled principal and posted interest</h3>${lines}<p>Fictional patient statement · Plan #${s.id}</p></article>`,
    );
  });
  action("fn-interest", (n, op) => {
    const d = paymentPlanDetail,
      p = d?.plan,
      s = d?.schedule.find((x) => x.number === Number(n));
    if (
      p?.patient_id !== patientId ||
      p.status !== "active" ||
      !s ||
      tab !== "Account" ||
      !writer()
    )
      throw Error("Reopen the active plan.");
    const reverse = op === "reverse",
      waive = op === "waive",
      amount = reverse ? s.interest_cents : s.review_cents,
      title = reverse ? "Reverse interest" : waive ? "Waive interest" : "Post interest",
      prompt = reverse
        ? `Create a credit and allocate it to the original interest adjustment #${s.interest_ledger_id}. That period remains reversed.`
        : waive
          ? "Save the waiver for this period without a ledger entry. The waiver is final."
          : "Record one new interest adjustment today. It will become part of this plan’s amount due.",
      epoch = window.enamelSessionEpoch,
      req = requestId();
    dialog(
      title,
      note(
        `${p.patient_snapshot.name} · Plan #${p.id} · Installment ${s.number} due ${s.due_date}`,
      ) +
        `<div class="wide">${facts({ "Original interest": money(s.scheduled_interest_cents), "Principal basis": money(s.interest_basis_cents), "Nominal annual rate": pct(p.interest_rate_bps), [title]: money(amount) })}</div>` +
        note(prompt) +
        field("reason", "Review note", "textarea", "", "required maxlength=500 rows=3") +
        confirm(`${title} of ${money(amount)} for this period.`),
      async (data) => {
        await api(apiRoot + "interest", {
          patient_id: p.patient_id,
          plan_id: p.id,
          action: op,
          number: s.number,
          reason: data.reason,
          digest: d.review_digest,
          confirm: !!data.confirm,
          request_id: req,
        });
        return openAfterSave(p.id, epoch, p.patient_id);
      },
      title,
    );
  });

  function decisionPanel(x) {
    const d = get("financing_decisions", x.decision_id);
    if (!d || d.offer_id !== x.id) return "";
    return `<div class="fn-decision">${facts({ "Recorded choice": d.label || "Declined all options", "Signed by": d.signer_name, Method: d.channel === "portal" ? "Personal pass" : "Signed copy", "Document reference": d.reference, Received: date(d.created_at) })}
    ${contractActions(x)}${writer() && x.status !== "withdrawn" ? actions(b("Print decision", `fn-receipt:${x.id}`), x.status === "signed" ? b("Withdraw signed choice", `fn-withdraw:${x.id}`) : "") : ""}</div>`;
  }
  function agreementPaper(r) {
    return `<article class="fn-paper"><small>Payment decision · Offer #${r.id} · ${esc(r.patient_name)}</small>
    <h2>${esc(r.title)}</h2><h3>${r.option ? `Selected · ${esc(r.option.label)}` : "Declined all options"}</h3>
    ${r.option ? `<p>Principal ${money(r.option.principal_cents)}</p>${terms(r.option, true)}<p>${method}</p>` : ""}
    <p>Signed by ${esc(r.signer_name)} · ${r.channel === "portal" ? "Patient pass" : "Signed paper"} · Received ${esc(date(r.received))}</p>
    <p class="fn-disclaimer">This records a fictional decision. It does not collect funds or authorize automatic payments. Contact the office to confirm activation or changes.</p></article>
    ${
      r.option
        ? `<article class="fn-paper"><small>Offer #${r.id} · ${esc(r.patient_name)}</small><h2>${esc(r.option.label)} · Original schedule</h2>
     <p>${r.option.count} installments · ${esc(frequencies[r.option.frequency])} · Down payment ${money(r.option.down_cents)}</p>${rowsFor(r.option)}<p>Illustrative total ${money(r.option.total_cents)}</p></article>`
        : ""
    }`;
  }
  action("fn-receipt", async (id) => {
    const x = currentItem(id),
      box = $(".fn-page"),
      epoch = window.enamelSessionEpoch;
    const r = await api(apiRoot + "agreement/" + id, {
      patient_id: patientId,
      revision: x.revision,
    });
    if (!box?.isConnected || x.patient_id !== patientId || epoch !== window.enamelSessionEpoch)
      return;
    paper("Payment decision", agreementPaper(r));
  });
  action("fn-record", async (id) => {
    const x = currentItem(id),
      box = $(".fn-page"),
      epoch = window.enamelSessionEpoch;
    const s = await api(apiRoot + "copy/" + id, { patient_id: patientId, revision: x.revision });
    if (
      !box?.isConnected ||
      x.patient_id !== patientId ||
      epoch !== window.enamelSessionEpoch ||
      $("#dialog").open
    )
      return;
    const signer = patient(s.guarantor_id || x.patient_id),
      req = requestId();
    dialog(
      "Record signed decision",
      note(
        `Match the signed copy to offer #${x.id} for ${s.patient_name}. The person responsible is ${signer?.name || "on file"}.`,
      ) +
        select(
          "choice",
          "Decision on signed copy",
          [
            ["", "Select a decision"],
            ...s.options.map((o, i) => [i + 1, `${o.label} · ${money(o.total_cents)} total`]),
            [0, "Declined all options"],
          ],
          "",
          "required",
        ) +
        field(
          "signer_name",
          "Name on signature",
          "text",
          "",
          "required maxlength=200 autocomplete=off",
        ) +
        field(
          "reference",
          "Signed document reference",
          "text",
          "",
          "required maxlength=180 autocomplete=off",
        ) +
        `<div class="wide" id="fn-evidence"></div>` +
        confirm(
          "I verified the signer, choice and exact terms against the signed paper copy. No funds are collected.",
        ),
      (d) =>
        api(apiRoot + "paper", {
          patient_id: x.patient_id,
          offer_id: x.id,
          revision: x.revision,
          choice: Number(d.choice),
          signer_name: d.signer_name,
          reference: d.reference,
          confirm: !!d.confirm,
          request_id: req,
        }),
      "Record decision",
      true,
    );
    const form = $("#form");
    form.elements.choice.addEventListener("change", () => {
      const value = form.elements.choice.value,
        o = s.options[Number(value) - 1];
      form.elements.confirm.checked = false;
      $("#fn-evidence").innerHTML = o
        ? terms(o)
        : value === "0"
          ? notice("The signed decision declines all options.")
          : "";
    });
  });

  function history(x, today) {
    const s = x.snapshot,
      expired = x.status === "offered" && s.valid_through < today;
    return `<div class="fn-history"><div class="fn-line"><div><strong>${esc(s.title)} · #${x.id}</strong><small>${money(s.principal_cents)} · ${s.options.length} options · ${esc(x.recorded_by.name)} · ${esc(date(x.created_at))}</small></div>${badge(expired ? "expired" : x.status)}</div>
     ${decisionPanel(x)}<details><summary>Terms & history</summary>${snapshot(s)}<p>Selected ledger entries · ${s.charges.map((line) => `#${line.id} · ${money(line.principal_cents)}`).join(", ")}</p>${events(x)}</details>
     ${writer() && x.status === "offered" ? actions(!expired ? b("Print comparison", `fn-print:${x.id}`) : "", !expired ? b("Record signed copy", `fn-record:${x.id}`) : "", b("Revise as new", `fn-clone:${x.id}`), b("Withdraw offer", `fn-withdraw:${x.id}`)) : ""}</div>`;
  }
  function account(data) {
    const proposals = related(K).reverse();
    return `<div class="fn-page">${toolbar("Financing", `${esc(current().name)} · Examples over posted charges`, actions(b("Account", "fn-account"), b("Refresh", "refresh"), writer() && data.available_cents && data.charges.length ? b("Compare terms", "fn-new", "") : ""))}
    ${summary([
      ["Current balance", money(data.balance_cents), "Posted account"],
      ["In active plans", money(data.committed_cents), "Open principal"],
      ["Available", money(data.available_cents), "After plans and credits"],
      [
        "Offers",
        proposals.filter((x) => x.status === "offered" && x.snapshot.valid_through >= data.today)
          .length,
        "Within the offer period",
      ],
    ])}
    ${data.has_credit ? notice("Unallocated credits reduce the available balance. Allocate credits before financing the full amount of a charge.") : ""}
    ${!data.charges.length ? notice("No eligible open charges. Existing installment commitments and refunds are excluded.") : ""}
    ${panel("Payment options", `<div class="body">${proposals.map((x) => history(x, data.today)).join("") || notice("Compare up to three options for the same charges. Preparing an offer creates no plan, payment or new debt.")}</div>`)}</div>`;
  }
  section(
    "Account",
    "Ledger & insurance",
    title,
    () => {
      return current()
        ? remote(apiRoot + "available/" + patientId, account)
        : notice("Choose a patient.");
    },
    read,
  );
  action("fn-account", () => go("Account", "Ledger & insurance"));
  const currentItem = (id) => {
    const x = get(K, id);
    if (x?.patient_id !== patientId) throw Error("Refresh the selected account.");
    return x;
  };
  action("fn-print", async (id) => {
    const x = currentItem(id),
      el = $(".fn-page"),
      epoch = window.enamelSessionEpoch;
    const s = await api(apiRoot + "copy/" + id, { patient_id: x.patient_id, revision: x.revision });
    if (
      epoch !== window.enamelSessionEpoch ||
      x.patient_id !== patientId ||
      !el?.isConnected ||
      tab !== "Account"
    )
      return;
    paper("Financing options", printing(s, id));
  });
  action("fn-withdraw", (id) => {
    const x = currentItem(id);
    dialog(
      x.status === "signed" ? "Withdraw signed choice" : "Withdraw offer",
      note(`Withdraw “${x.snapshot.title}” for ${current().name}. Earlier terms stay on file.`) +
        field("note", "Reason for withdrawal", "text", "", "required maxlength=600") +
        confirm("Withdraw this offer."),
      (d) =>
        api(apiRoot + "withdraw/" + x.id, {
          patient_id: x.patient_id,
          revision: x.revision,
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Withdraw offer",
    );
  });
  function option(i, o = {}, today) {
    const prefix = "term" + i + "_",
      mode = o.payment_cents ? "amount" : "count";
    const fieldName = (label) => `Option ${i} ${label}`;
    return `<fieldset class="fn-editor"><legend>Option ${i}</legend>
    ${field(prefix + "label", fieldName("name"), "text", o.label || `Option ${i}`, "required maxlength=72")}
    ${select(prefix + "frequency", fieldName("frequency"), Object.entries(frequencies), o.frequency || "monthly")}
    ${field(prefix + "first", fieldName("first installment"), "date", o.first >= today ? o.first : dayOffset(today, 28), `required min="${today}"`)}
    ${field(prefix + "down", fieldName("down payment ($)"), "number", moneyInput(o.down_cents || 0), "required step=0.01 min=0")}
    ${field(prefix + "rate", fieldName("annual rate (%)"), "number", moneyInput(o.rate_bps || 0), "required step=0.01 min=0 max=50")}
    ${field(prefix + "grace", fieldName("interest-free periods"), "number", o.grace || 0, "min=0 max=119 step=1 required")}
    ${select(
      prefix + "mode",
      fieldName("set by"),
      [
        ["count", "Installment count"],
        ["amount", "Payment amount"],
      ],
      mode,
      "data-mode",
    )}
    ${field(prefix + "count", fieldName("installments"), "number", o.count || i * 6, "data-count min=1 max=120 required")}
    ${field(prefix + "payment", fieldName("payment ($)"), "number", o.payment_cents ? moneyInput(o.payment_cents) : "", "data-payment required step=0.01 min=0.01")}
    </fieldset>`;
  }
  function termsFrom(d, i) {
    const get = (k) => d["term" + i + "_" + k];
    return {
      label: get("label"),
      frequency: get("frequency"),
      first: get("first"),
      down_cents: cents(get("down")),
      rate_bps: cents(get("rate"), 5000),
      grace: Number(get("grace")),
      ...(get("mode") === "count"
        ? { count: Number(get("count")) }
        : { payment_cents: cents(get("payment")) }),
    };
  }
  async function compose(source) {
    const currentBox = $(".fn-page"),
      pid = patientId,
      epoch = window.enamelSessionEpoch,
      req = requestId(),
      data = await api(apiRoot + "available/" + pid, undefined, "GET");
    if (
      !currentBox?.isConnected ||
      epoch !== window.enamelSessionEpoch ||
      pid !== patientId ||
      $("#dialog").open
    )
      return;
    if (!writer() || data?.patient_id !== pid || !data?.available_cents || !data.charges.length)
      throw Error("Choose an account with eligible open charges.");
    const old = source?.selection,
      today = data.today,
      defaultDay = old?.valid_through >= today ? old.valid_through : today;
    let prepared = null,
      version = 0;
    const options = old?.options || [{}, {}];
    const missing = old?.charge_ids.some((id) => !data.charges.some((c) => c.id === id));
    dialog(
      old ? "Revise as a new offer" : "Compare payment options",
      `<div class="wide" id="fn-input">
    ${notice(`${current().name} · ${money(data.available_cents)} available. Select charges and choose terms. The first installment must fall on or after the last day of the offer.`)}
    ${old ? notice("Review the current amounts and dates. Saving a new comparison leaves earlier offers unchanged.") : ""}${missing ? notice("One or more prior charges are no longer eligible.") : ""}
    <div class="fn-head">${field("title", "Offer title", "text", old?.title || "Payment options", "required maxlength=110")}${field("valid_through", "Valid through", "date", defaultDay, `required min="${today}" max="${dayOffset(today, 90)}"`)}</div>
    <fieldset class="fn-charges"><legend>Current charges</legend>
    ${data.charges.map((c) => check("charge_" + c.id, `${money(c.outstanding_cents)} · ${c.description} · ${c.service_date} · #${c.id}`, (old ? old.charge_ids.includes(c.id) : data.charges.length === 1) ? "checked" : "")).join("")}
    <output id="fn-sum"></output></fieldset>
    <div class="fn-head">${select(
      "choices",
      "Options to compare",
      [
        ["1", "One"],
        ["2", "Two"],
        ["3", "Three"],
      ],
      options.length,
    )}</div>
    <div class="fn-editors">${[1, 2, 3].map((i) => option(i, options[i - 1], today)).join("")}</div>
    </div><div class="wide">${'<button type="button" id="fn-preview" class="secondary">Preview options</button>'}</div>
    <div class="wide" id="fn-result" aria-live="polite"></div>`,
      async (d) => {
        if (!prepared || !d.confirm)
          throw Error("Preview the current charges and confirm the comparison.");
        await api(apiRoot + "offer", { ...prepared, request_id: req, confirm: true });
      },
      "Save offer",
      true,
    );
    const box = $("#fn-input"),
      output = $("#fn-result"),
      form = $("#form");
    function update() {
      version++;
      prepared = null;
      output.replaceChildren();
      $("#form-error").textContent = "";
      const n = Number(form.elements.choices.value);
      Array.from(box.querySelectorAll(".fn-editor")).forEach((editor, i) => {
        editor.disabled = editor.hidden = i >= n;
        const amount = editor.querySelector("[data-mode]").value === "amount";
        for (const [selector, hide] of [
          ["[data-count]", amount],
          ["[data-payment]", !amount],
        ]) {
          const node = editor.querySelector(selector);
          node.disabled = node.parentElement.hidden = hide;
        }
      });
      const total = data.charges.reduce(
        (sum, c) => sum + (form.elements["charge_" + c.id].checked ? c.outstanding_cents : 0),
        0,
      );
      $("#fn-sum").textContent = `Selected principal · ${money(total)}`;
    }
    box.addEventListener("input", update);
    box.addEventListener("change", update);
    update();
    $("#fn-preview").addEventListener("click", async (e) => {
      const trigger = e.currentTarget;
      update();
      if (!form.reportValidity()) return;
      const curr = version,
        valid = () =>
          epoch === window.enamelSessionEpoch &&
          pid === patientId &&
          curr === version &&
          output.isConnected &&
          $("#dialog").open;
      trigger.disabled = true;
      try {
        const d = Object.fromEntries(new FormData(form));
        const selection = {
          patient_id: pid,
          title: d.title,
          valid_through: d.valid_through,
          charge_ids: data.charges.filter((c) => d["charge_" + c.id]).map((c) => c.id),
          options: Array.from({ length: Number(d.choices) }, (_, i) => termsFrom(d, i + 1)),
        };
        if (!selection.charge_ids.length) throw Error("Select at least one outstanding charge.");
        const result = await api(apiRoot + "preview", selection);
        if (!valid()) return;
        prepared = { selection, digest: result.digest };
        output.innerHTML =
          snapshot(result.snapshot) +
          confirm("I reviewed the options, charges and patient details. No funds are collected.");
        output.scrollIntoView({ block: "start" });
      } catch (err) {
        if (valid()) $("#form-error").textContent = err.message;
      } finally {
        trigger.disabled = false;
      }
    });
    $("#dialog").addEventListener(
      "close",
      () => {
        version++;
        prepared = null;
        output.replaceChildren();
        box.replaceChildren();
      },
      { once: true },
    );
  }
  action("fn-new", () => compose());
  action("fn-clone", (id) => compose(currentItem(id)));
})();

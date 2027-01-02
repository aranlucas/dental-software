"use strict";
(() => {
  const intakeFields = window.enamelIntakeFields;
  const $ = (s) => document.querySelector(s);
  const html = (s) =>
    String(s ?? "").replace(
      /[&<>"']/g,
      (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
    );
  const app = $("#app"),
    tools = $("#tools"),
    modal = $("#modal"),
    status = $("#status"),
    problem = $("#problem");
  const button = (label, key, primary = false) =>
    `<button type="button" data-do="${html(key)}" class="${primary ? "" : "secondary"}">${html(label)}</button>`;

  const locationInfo = (loc) =>
    loc
      ? `<p class="portal-office"><strong>${html(loc.name)}</strong>${[
          loc.address,
          loc.phone,
          loc.email,
          loc.hours,
          loc.directions,
        ]
          .filter(Boolean)
          .map((s) => `<br>${html(s)}`)
          .join("")}</p>`
      : "";
  const when = (s, locale = []) =>
    new Date(s).toLocaleString(locale, {
      weekday: "short",
      month: "short",
      day: "numeric",
      year: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  const time = (s) => new Date(s).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const money = (n) =>
    new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" }).format(n / 100);
  const actions = (...actions) => `<div class="actions">${actions.join("")}</div>`;
  let token = "",
    view = null,
    finish = null,
    busy = false,
    epoch = 0,
    lastActivity = 0;
  let fileUrl = "",
    fileTimer;
  function closeModal() {
    clearSummary();
    if (fileUrl) {
      URL.revokeObjectURL(fileUrl);
      fileUrl = "";
    }
    clearTimeout(fileTimer);
    finish = null;
    inLanguage({});
    modal.close();
    $("#fields").replaceChildren();
    $("#modal-title").textContent = "";
    problem.textContent = "";
  }
  modal.addEventListener("cancel", (e) => {
    e.preventDefault();
    closeModal();
  });
  function login(message = "") {
    epoch++;
    token = "";
    view = null;
    busy = false;
    closeModal();
    tools.innerHTML = '<a href="/">Staff sign-in</a>';
    status.textContent = message;
    app.innerHTML = `<section class="welcome"><div class="intro"><div class="mini">Welcome</div><h1>Ready for your visit?</h1><p>Use the one-time pass from the front desk to check in, review upcoming visits and fill out forms.</p></div><form id="enter" autocomplete="off"><label>Patient pass<input name="pass" placeholder="Paste your one-time pass" minlength="32" maxlength="32" required autocomplete="off" autocapitalize="none" spellcheck="false"></label><button>Open my portal</button><small>Passes expire after 10 minutes. Ask the front desk for a new pass if yours has expired.</small></form></section>`;
  }
  function error(err) {
    const target = modal.open ? problem : status;
    target.textContent = err.message;
    target.classList.add("error");
    target.scrollIntoView({ block: "nearest" });
  }
  async function send(data, pass = "", leaving = false) {
    const seq = epoch;
    const headers = { "Content-Type": "application/json" };
    if (!pass) headers.Authorization = `Bearer ${token}`;
    const res = await fetch("/api/portal/" + (pass ? "enter" : "action"), {
      method: "POST",
      headers,
      body: JSON.stringify(pass ? { pass } : data),
      cache: "no-store",
      keepalive: leaving,
    });
    if (leaving || seq !== epoch) return;
    if (res.ok && data?.action === "open_file") {
      const blob = await res.blob();
      if (seq === epoch) return blob;
      return;
    }
    const out = await res.json();
    if (seq !== epoch) return;
    if (res.status === 401) {
      login(out.error || "Your session has ended.");
      return;
    }
    if (!res.ok) throw Error(out.error || "Unable to save. Please try again.");
    return out;
  }
  function leave(reason) {
    if (token) send({ action: "exit" }, "", true).catch(() => {});
    login(reason);
  }
  function touch() {
    lastActivity = Date.now();
  }
  for (const event of ["pointerdown", "input", "keydown", "scroll"])
    document.addEventListener(event, touch, { passive: true });
  function checkExpiry() {
    if (token && (Date.now() >= view.expires * 1000 || Date.now() - lastActivity > 5 * 60 * 1000)) {
      leave("Your session ended. Ask the front desk for a new pass.");
    }
  }
  window.addEventListener("pagehide", () => leave(""));
  document.addEventListener("visibilitychange", checkExpiry);
  setInterval(checkExpiry, 1000);
  // Verify access between interactions without replacing a partly filled form.
  setInterval(async () => {
    if (token && !busy && !document.hidden) {
      try {
        await send({ action: "refresh" });
      } catch {
        /* An interaction will surface connection errors. */
      }
    }
  }, 30000);
  function visitCard(v, representative = false) {
    const today = v.start.startsWith(view.today),
      d = new Date(v.start),
      arrived = v.arrived;
    return `<article class="visit ${today ? "today" : ""}">
   <div class="calendar"><span>${html(d.toLocaleString([], { month: "short" }))}</span><b>${d.getDate()}</b></div>
   <div class="main"><div class="mini">${today ? "Today" : html(d.toLocaleDateString([], { weekday: "long", year: "numeric" }))}</div>
   <h3>${html(time(v.start))} – ${html(time(v.end))}</h3><p>${html(v.provider)}</p>${locationInfo(v.location)}
   <span class="tag ${!arrived && !v.confirmed ? "pending" : ""}">${arrived ? "Checked in" : v.confirmed ? "Confirmed" : "Awaiting confirmation"}</span></div>
   ${representative ? (v.can_confirm ? actions(button("Confirm visit", `representative-confirm:${v.key}`, true)) : "") : arrived ? "" : actions(today ? button("Check in", `arrive:${v.id}`, true) : "", !v.confirmed ? button("Confirm visit", `confirm:${v.id}`, !today) : "", button("Request change", `change:${v.id}`))}
   </article>`;
  }

  function costReview(o) {
    const q = o.estimate;
    const total = `Total ${html(money(o.total_cents))}`;

    if (o.discount) {
      const d = o.discount;
      return `${total} · Self-pay discount ${money(d.discount_cents)}
          <br><strong>Estimated patient share ${money(d.patient_cents)}</strong>
          <br><small>Discounts apply when care is completed. Contact the practice if coverage or membership changes.</small>`;
    }
    if (o.membership) {
      const m = o.membership;
      return `${total} · Membership savings ${money(m.savings_cents)}
       <br><strong>Estimated patient share ${money(m.patient_cents)}</strong><br>
       ${m.phases.map((p) => `<small>Phase ${p.phase} · ${html(p.day)} · ${html(p.office || "Unassigned office")} · ${html(p.plan || "Outside member term")}</small>`).join("<br>")}
       <br><small>Changing dates, offices or other visits can change the savings. This estimate does not reserve benefits.</small>`;
    }
    if (o.insurance_cents == null) return `${total} · No insurance estimate`;
    const patient = q ? q.patient_cents : o.total_cents - o.insurance_cents;
    return `${total} · Estimated insurance ${html(money(o.insurance_cents))}
     ${q ? `<br>Estimated reduction ${html(money(q.reduction_cents))}` : ""}
     <br><strong>Estimated patient share ${html(money(patient))}</strong>
     ${q?.source === "office" ? `<br><small>Office projection for ${html(q.service_date)}. Pending claims ${q.include_pending ? "included" : "excluded"}. ${q.plans ? `Estimated payments by plan · ${q.plans.map((p, i) => `Plan ${i + 1} ${html(money(p.benefit_cents))} (deductible ${html(money(p.deductible_cents))})`).join(" · ")}. Each plan’s deductible is reflected in its estimated payment.` : `Includes an estimated deductible of ${html(money(q.deductible_cents))}.`} Review by ${html(q.expires)}. Confirm benefits with the payer.</small>` : q ? `<br><small>Includes an estimated deductible of ${html(money(q.deductible_cents))}. Estimate dated ${html(q.received_on)}, valid through ${html(q.expires)}. Actual benefits can change.</small>` : ""}`;
  }
  function treatment(c) {
    if (!c) return "";
    return `<section><div class="mini">Treatment options</div><h2>${html(c.name)}</h2><p>Compare proposed visits and fees. Insurance amounts are estimates. Discuss questions with the practice before recording a decision.</p>${c.options.map((o, index) => `<article class="option"><h3>${html(o.name)}</h3>${o.lines.map((l, i) => `<div class="line"><div><small>Phase ${html(l.phase)}${l.tooth ? ` · Tooth ${html(l.tooth)}` : ""}</small><br>${html(l.description)}${o.discount || o.membership ? `<br><small>After savings ${money((o.discount || o.membership).lines[i].net_cents)}</small>` : ""}</div><strong>${html(money(l.fee_cents))}</strong></div>`).join("")}<p>${costReview(o)}</p>${button("Select this option", `accept:${index}`, true)}</article>`).join("")}${actions(button("Ask a question", "discuss"), button("Decline all options", "decline"))}</section>`;
  }

  function decisionReceipt(d) {
    const o = d.selected;
    return `<section class="decision-copy"><div class="mini">Treatment decision · Case #${d.case_id}</div>
       <h2>${html(d.title)}</h2><p><strong>${o ? "Accepted" : "Declined all options"}</strong> · ${html(d.signer)} · ${html(when(d.signed_at))}</p>
       ${
         o
           ? `<h3>${html(o.name)}</h3>
       ${o.lines.map((l) => `<div class="line"><div><small>Phase ${l.phase}${l.tooth ? ` · Tooth ${html(l.tooth)}` : ""}</small><br>${html(l.description)}</div><strong>${money(l.fee_cents)}</strong></div>`).join("")}
       <p>${costReview(o)}</p>`
           : "<p>Contact the practice to reconsider treatment.</p>"
       }
       <small>This records your choice. Consent, scheduling and payment are separate. Costs are estimates as of your decision.</small></section>`;
  }
  function decide(index) {
    const c = view.treatment,
      chosen = c.options[index];
    let signature;
    ask(
      chosen ? "Record your choice?" : "Decline all options?",
      `<p>${html(c.name)}</p>${chosen ? `<h3>${html(chosen.name)}</h3><p>${costReview(chosen)}</p>` : "<h3>All options will be declined.</h3>"}<p>${chosen ? "This selects your preferred option. Other alternatives will close." : "Contact the practice to reconsider."} No payment will be taken. Treatment consent and scheduling are separate.</p><label>Your full name<input name="signer" required maxlength="200"></label>${window.enamelCaseInk.fields()}<label class="check"><input name="attest" type="checkbox" required>I have reviewed these options and costs. Record my decision with my name and selected signature method.</label>`,
      chosen ? "Accept option" : "Confirm decline",
      (d) =>
        save(
          {
            action: "decision",
            id: c.id,
            revision: c.revision,
            option_index: chosen ? index : null,
            signer: d.signer,
            signature: signature(),
            attest: !!d.attest,
            status: chosen ? "accepted" : "declined",
          },
          "Your decision has been recorded. The team will review the next steps.",
        ),
    );
    signature = window.enamelCaseInk.bind(modal);
  }

  let shownSummary = null,
    shownForm = null;
  function clearSummary() {
    shownForm = null;
    shownSummary = null;
    modal.classList.remove("hs-patient");
    document.body.classList.remove("hs-printing");
    document.getElementById("hs-print-output")?.remove();
  }
  function summaryPanel(s) {
    if (!s) return "";
    return `<section class="patient-sheet"><div class="mini">Health summary</div><h2>${html(s.title)}</h2>
            <p>Signed by ${html(s.author)} · ${html(when(s.signed_at))}</p>${s.received_at ? `<p>Receipt confirmed · ${html(when(s.received_at))}</p>` : ""}
            ${actions(button("Open health summary", "summary-open", true), button("Ask about my summary", "summary-ask"))}</section>`;
  }
  async function readSummary() {
    const s = view.summary;
    if (!s) return;
    const copy = await send({ action: "open_summary" });
    if (!copy || s !== view?.summary) return;
    shownSummary = copy;
    modal.classList.add("hs-patient");
    ask(
      "Your health summary",
      window.enamelSummaryDocument.render(copy) +
        (s.allow_print
          ? `<div class="hs-print-option"><p>Print only on a private device. Check the selected printer and collect every page.</p>${button("Print summary", "summary-print")}</div>`
          : "") +
        (s.received_at
          ? ""
          : '<label class="check"><input name="received" required type="checkbox">I received this summary. I can still ask the practice questions.</label>'),
      s.received_at ? "Done" : "Confirm receipt",
      async (d) => {
        if (s.received_at) return closeModal();
        try {
          await save(
            { action: "acknowledge_summary", received: !!d.received },
            "Receipt confirmed.",
          );
        } catch (err) {
          closeModal();
          throw err;
        }
      },
    );
  }
  async function printSummary() {
    const initial = shownSummary;
    if (!initial || !modal.open || !view.summary?.allow_print) return;
    try {
      const copy = await send({ action: "print_summary" });
      if (!copy || shownSummary !== initial || !modal.open) return;
      if (JSON.stringify(copy) !== JSON.stringify(initial))
        throw Error("This summary changed. Ask for a current copy.");
      printCopy(window.enamelSummaryDocument.render(copy));
    } catch (err) {
      closeModal();
      throw err;
    }
  }
  function instructions() {
    return (view.instructions || [])
      .map(
        (
          s,
        ) => `<section class="patient-sheet"><div class="mini">Visit instructions · ${html(s.language)}</div><h2>${html(s.title)}</h2>
      <p>${html(s.service_date)} · ${html(s.provider)}</p><div class="copy">${html(s.body)}</div>
      ${s.acknowledged_at ? `<p>Receipt confirmed on ${html(when(s.acknowledged_at))}.</p>` : button("Confirm receipt", `ack-sheet:${s.id}`, true)}
      ${button("Ask about these instructions", `ask-sheet:${s.id}`)}</section>`,
      )
      .join("");
  }
  function financeOption(o) {
    const periods = {
      weekly: "Weekly",
      biweekly: "Every two weeks",
      monthly: "Monthly",
      quarterly: "Quarterly",
    };
    return `<h3>${html(o.label)}</h3><p><strong>${money(o.total_cents)} total</strong> · ${money(o.down_cents)} due at agreement</p>
   <p>${html(periods[o.frequency])} · ${o.count} installments · ${html(o.first)} to ${html(o.last)}</p>
   <p>${money(o.financed_cents)} financed · ${(o.rate_bps / 100).toFixed(2)}% nominal yearly rate · ${o.grace} interest-free periods · ${money(o.interest_cents)} total interest</p>
   <details><summary>Installments · first ${money(o.regular_cents)}, last ${money(o.last_cents)}</summary>
     <ol>${o.rows.map((r) => `<li><strong>${html(r.due_date)} · ${money(r.amount_cents)}</strong><br>${money(r.principal_cents)} principal · ${money(r.interest_cents)} interest · ${money(r.closing_cents)} left</li>`).join("")}</ol></details>`;
  }
  function financeCard(x) {
    if (!x) return "";
    const open = x.status === "offered";
    return `<section class="portal-financing"><h2>Payment options</h2><p>${html(x.title)} · #${x.id}</p>
   ${
     open
       ? `<p>${money(x.principal_cents)} in selected charges. Review by ${html(x.valid_through)}. Each total includes the down payment and assumes scheduled payments.</p>
     ${x.options.map((o, i) => `<div class="portal-term">${financeOption(o)}${button(`Choose option ${i + 1}`, `finance:${i + 1}`)}</div>`).join("")}${button("Decline all options", "finance:0")}`
       : `<p>${x.option ? "Choice received" : "Options declined"} · ${html(x.signer_name)} · ${html(when(x.received))}</p>${x.option ? financeOption(x.option) : ""}`
   }
    <p>Your decision goes to the practice for review. No funds are collected or card details requested.</p>${button("Ask about payment options", "ask-financing")}</section>`;
  }
  function decideFinancing(index) {
    const x = view.financing;
    if (!x || x.status !== "offered") return;
    const n = Number(index),
      o = x.options[n - 1];
    if (n !== 0 && !o) return;
    ask(
      o ? "Review your selection" : "Decline payment options",
      `<div class="portal-financing"><p>${html(view.name)} · Offer #${x.id}</p>${o ? financeOption(o) : "<p>This will decline all options on this offer.</p>"}</div>
    <p>Signing records your decision for the practice to review. It does not collect funds or authorize automatic payments.</p>
    <label>Your full name<input name="signer_name" maxlength="200" autocomplete="off" required></label>
    <label class="check"><input type="checkbox" name="confirm" required>${o ? "I reviewed and choose these terms." : "I decline these options."} Use my typed name as my signature.</label>`,
      o ? "Sign selection" : "Sign decline",
      (d) =>
        save(
          {
            action: "financing",
            offer_id: x.id,
            revision: x.revision,
            choice: n,
            signer_name: d.signer_name,
            confirm: !!d.confirm,
          },
          o ? "Your choice was recorded for review." : "Your decision to decline was recorded.",
        ),
    );
  }

  function clubTerms(x) {
    const d = x.terms,
      pct = (b) => `${b / 100}%`;
    return `<h3>${html(d.name)}</h3><p>${html(x.start)} – ${html(x.through)} · ${html(d.code)} · Version ${x.edition}</p>
       <p><strong>${money(x.total_cents)} total</strong> · ${x.billing === "monthly" ? `${x.schedule.length} monthly payments, no interest` : "One payment"}</p>
       <p>${d.sites.length ? `Offices · ${html(d.sites.map((o) => o.name).join(", "))}` : "All offices"} · ${d.cap_cents ? `${money(d.cap_cents)} maximum savings for this term` : "No savings cap"}</p>
       ${d.groups.map((g) => `<p class="portal-term"><strong>${html(g.label)}</strong> · ${g.discount_bps ? `${pct(g.discount_bps)} off · ${g.limit ? `up to ${g.limit} uses shared across this group` : "unlimited uses"}` : "Excluded"}<br>${html(g.codes.join(", "))}</p>`).join("")}
       <p>Other procedures use ${d.schedule ? `the ${html(d.schedule.name)} price list (v${d.schedule.revision}) when available, otherwise ` : ""}the default discount of ${pct(d.default_bps)}. Each discounted procedure in a group counts as one use. A group that runs out has no further discount.</p>
       <p class="portal-membership-terms">${html(d.terms)}</p>
       <h3>${x.status === "void" ? "Original schedule · voided" : "Payment schedule"}</h3><ol>${x.schedule.map((i) => `<li>${html(i.due_date)} · ${money(i.amount_cents)}</li>`).join("")}</ol>`;
  }
  function membershipCard(x) {
    if (!x) return "";
    return `<section class="portal-financing" id="my-membership"><h2>Membership offer</h2>
    ${
      x.decision
        ? `<p><strong>${x.status === "ended" ? "Benefits ended" : x.status === "void" ? "Voided · fee offset" : x.status === "active" ? "Activated" : x.decision.choice === "signed" ? "Signed for review" : "Declined"}</strong> · ${html(x.decision.name)} · ${html(when(x.decision.received))}</p>`
        : `<p>Decision and practice activation by ${html(x.valid_through)}.</p>`
    }
    ${clubTerms(x)}
    ${x.status === "offered" ? `<p>Your signature sends the choice to the practice for review. No money is collected.</p>${button("Review & accept", "membership:signed")}${button("Decline membership", "membership:declined")}` : ""}
    ${button("Ask about membership", "ask-membership")}</section>`;
  }
  function membershipDecision(choice) {
    const x = view.membership,
      yes = choice === "signed";
    if (!x || x.status !== "offered" || (!yes && choice !== "declined")) return;
    ask(
      yes ? "Review membership" : "Decline membership",
      `<div class="portal-financing"><p>${html(x.signer_name)} · Offer #${x.id}</p>${clubTerms(x)}</div>
    <p>The practice must activate signed terms separately. This choice does not authorize automatic payments.</p>
    <label>Your full name<input name="signer_name" required maxlength="300" autocomplete="off"></label>
    <label class="check"><input type="checkbox" name="confirm" required>${yes ? "I accept these membership terms." : "I decline this membership."} Use my typed name as my signature.</label>`,
      yes ? "Sign membership" : "Sign decline",
      (d) =>
        save(
          {
            action: "membership",
            id: x.id,
            revision: x.revision,
            choice,
            signer_name: d.signer_name,
            confirm: !!d.confirm,
          },
          yes
            ? "Your choice was recorded for practice review."
            : "Your decision to decline was recorded.",
        ),
    );
  }
  const answerLabels = {
    reported: "Report outside payment",
    help: "Ask for help",
    declined: "Decline request",
  };
  function requestCard(x) {
    if (!x) return "";
    const statusText = {
      reported:
        "Your payment report is waiting for the office to verify it. No money has been collected here.",
      recorded: "The office matched your payment to a receipt.",
      declined: "You declined this request. No payment was made here.",
      help: "The office has received your request for help.",
    };
    return `<section id="my-payment-request"><div class="mini">Payment request #${x.id}</div><h2>${x.purpose === "deposit" ? "Visit deposit" : "Account payment"} · ${money(x.amount_cents)}</h2>
       ${x.start ? `<p>For the appointment on ${html(when(x.start))}. The office will apply the deposit separately.</p>` : ""}
       ${
         x.status === "offered"
           ? `<p>Respond by ${html(x.expires_on)}. If you’ve already paid this exact amount outside Enamel, tell the office here. This demo does not collect money or accept bank or card details.</p>
       ${actions(...Object.entries(answerLabels).map(([key, label]) => button(label, `answer-payment:${key}`, key === "reported")))}`
           : `<p>${html(statusText[x.status])}</p>${x.reported_on ? `<p>Payment date reported · ${html(x.reported_on)}</p>` : ""}`
       }</section>`;
  }
  function answerRequest(answer) {
    const x = view.payment_request;
    if (!x || x.status !== "offered" || !Object.hasOwn(answerLabels, answer)) return;
    const paid = answer === "reported",
      comments = {
        reported: "I paid this amount outside Enamel and want the office to verify it.",
        declined:
          "I decline this request. This does not remove any balance or cancel my appointment.",
        help: "I want the office to follow up about this request.",
      };
    ask(
      answerLabels[answer],
      `<p>Request #${x.id} · ${money(x.amount_cents)}. This response does not send any money.</p>${paid ? `<label>Date paid outside Enamel<input type="date" name="reported_on" max="${html(view.today)}" value="${html(view.today)}" required></label>` : ""}<label class="check"><input type="checkbox" name="confirm" required>${html(comments[answer])}</label>`,
      "Send response",
      (d) =>
        save(
          {
            action: "payment_response",
            id: x.id,
            revision: x.revision,
            response: answer,
            confirm: !!d.confirm,
            reported_on: paid ? d.reported_on : null,
          },
          "The office received your response.",
        ),
    );
  }
  function paymentPlan(x) {
    if (!x) return "";
    const next = x.schedule.find((row) => row.remaining_cents > 0);
    const amount = (text, n) =>
      `<div class="line"><span>${html(text)}</span><strong>${money(n)}</strong></div>`;
    const installment = (r) => (r.number ? `Installment ${r.number}` : "Down payment");
    const paid = x.principal_cents + x.interest_cents;
    const percent = paid
      ? Math.min(100, Math.max(0, Math.round((x.paid_cents / paid) * 100)))
      : 100;
    return `<section id="my-plan"><div class="mini">Plan #${x.id} · ${html(x.as_of)}</div>
     <h2>Payment plan</h2><div class="my-plan-lead"><span>Due now</span><strong>${money(x.due_cents)}</strong></div>
     ${x.overdue_cents ? `<p>Includes ${money(x.overdue_cents)} past due.</p>` : ""}
     <progress max="100" value="${percent}" aria-label="Share of posted charges covered"></progress>
     <p>${money(x.paid_cents)} applied to ${money(paid)} in posted charges</p>
     ${amount("Remaining on this plan", x.remaining_cents)}
     ${next ? amount(`${installment(next)} · ${next.due_date}`, next.remaining_cents) : "<p>All posted installments are covered.</p>"}
     <p>${x.pending_interest ? "The practice is reviewing interest due this period. " : ""}${x.rate_bps ? `${(x.rate_bps / 100).toFixed(2)}% nominal yearly rate. Amounts include only posted interest. ` : ""}Ask the office to confirm the amount before an early payoff.</p>
     <details><summary>Review ${x.schedule.length} scheduled payments</summary>
       ${amount("Original principal", x.principal_cents)}${amount("Posted interest", x.interest_cents)}
       <ol>${x.schedule.map((r) => `<li><div class="line"><span>${html(installment(r))} · ${html(r.due_date)}</span><strong>${r.remaining_cents ? `${money(r.remaining_cents)} left` : "Covered"}</strong></div><small>${money(r.principal_cents)} principal · ${money(r.interest_cents)} interest · ${money(r.applied_cents)} applied</small></li>`).join("")}</ol>
     </details>${button("Ask about my plan", "ask-plan")}</section>`;
  }
  function paymentHistory(x) {
    if (!x) return "";
    const kinds = {
      payment: "Patient payment",
      insurance: "Insurance payment",
      payer_return: "Return to insurance",
      refund: "Patient refund",
    };
    return `<section id="my-payments"><h2>Payment history</h2>
     <p>Payments and refunds recorded for your chart. Adjustments and account transfers are shown separately on statements.</p>
     ${
       x.lines.length
         ? `<details><summary>${x.more ? "50 most recent entries" : `${x.lines.length} ${x.lines.length === 1 ? "entry" : "entries"}`}</summary>
      ${x.lines.map((row) => `<div class="line"><span>${html(kinds[row.kind])}<br><small>${html(row.date)}</small></span><strong>${money(row.amount_cents)}</strong></div>`).join("")}</details>`
         : "<p>No payments or refunds on file.</p>"
     }
     ${button("Ask about a payment", "ask-payment")}</section>`;
  }
  function walkout(s) {
    if (!s) return "";
    const item = (label, n) =>
      `<div class="line"><span>${html(label)}</span><strong>${html(money(n))}</strong></div>`;
    return `<section><h2>Visit statement</h2><p>${html(s.day)} · #${s.id}</p>
     ${s.prior != null ? item("Previous balance", s.prior) : ""}
     ${s.entries
       .map((x) => {
         const t = x.treatment;
         const name = t
           ? [t.code, t.description, t.tooth && `Tooth ${t.tooth}`, t.surfaces, t.provider]
               .filter(Boolean)
               .join(" · ")
           : [x.label, x.method].filter(Boolean).join(" · ");
         return item(name, x.amount_cents);
       })
       .join("")}
     ${s.balance != null ? item("Closing balance", s.balance) : ""}
     ${s.message ? `<p class="portal-visit-message">${html(s.message)}</p>` : ""}
     ${s.next ? `<p>Appointment at preparation · ${html(when(s.next.start))} · ${html(s.next.provider)}</p>` : ""}
     <small>Prepared ${html(s.prepared)}. Check your appointments above for changes.</small></section>`;
  }
  function statements(billing) {
    return billing.statements
      .map(
        (s) =>
          `<details><summary>Statement · ${html(s.as_of)} · #${s.id}</summary>${s.entries.map((l) => `<div class="line"><span>${html(l.service_date)} · ${html(l.kind)}</span><strong>${html(money(l.amount_cents))}</strong></div>`).join("")}<p>Balance on ${html(s.as_of)} · <b>${html(money(s.balance_cents))}</b></p></details>`,
      )
      .join("");
  }

  function intake() {
    const i = view.intake;
    if (!i || (!i.contact && !i.outdated && !i.health && !i.health_sent && !i.contact_sent))
      return "";
    return `<section><h2>Before your visit</h2>${i.outdated ? "<p>The office has updated your contact record. Ask for a new pass to review it.</p>" : ""}
 ${i.contact ? `<div class="line"><h3>Contact details</h3>${button("Review contact details", "update-contact")}</div>` : ""}
 ${i.contact_sent ? "<p>Contact review received.</p>" : ""}
 ${i.health ? `<div class="line"><h3>Health history</h3>${button("Complete health history", "update-health")}</div>` : ""}
 ${i.health_sent ? "<p>Health history sent to the clinical team.</p>" : ""}</section>`;
  }
  const intakeSignature = () =>
    `<hr><h3>Review & sign</h3><label>Signing as<select id="intake-role" name="signer_role"><option value="patient">Patient</option><option value="representative">Representative</option></select></label><div id="intake-representative" hidden><label>Relationship to patient<input name="relationship" maxlength="160" disabled></label></div><label>Full name of signer<input name="signer" autocomplete="off" required maxlength="160"></label><label class="check"><input name="attest" type="checkbox" required>I reviewed the details for ${html(view.name)}. I am the patient or their authorized representative.</label>`;
  function completeIntake(health) {
    const input = health ? "health" : "contact",
      base = view.intake.contact;
    const instructions = health
      ? "Describe each item in your own words. If you have nothing to report for an item, say so. A clinician will review these answers."
      : "Check each value. Clear a field to request its removal. Text opt-outs take effect now. Other changes go to staff for review.";
    const fields = Object.entries(intakeFields[input])
      .map(([key, label]) => {
        if (health)
          return `<label>${label}<textarea name="${key}" required maxlength="20000" rows="3"></textarea></label>`;
        if (key === "consent_text")
          return `<label>${label}<select name="${key}">${[
            ["unknown", "Not specified"],
            ["yes", "Yes"],
            ["no", "No"],
          ]
            .map(
              ([value, text]) =>
                `<option value="${value}" ${base[key] === value ? "selected" : ""}>${text}</option>`,
            )
            .join("")}</select></label>`;
        return `<label>${label}<input type="${key === "email" ? "email" : key.includes("phone") ? "tel" : "text"}" autocomplete="off" name="${key}" value="${html(base[key])}" maxlength="${key === "postal_code" ? 50 : key.startsWith("address") || key === "email" ? 500 : ["preferred_name", "city", "region"].includes(key) ? 200 : 100}"></label>`;
      })
      .join("");
    ask(
      health ? "Health history" : "Contact details",
      `<p>${instructions} Use fictional information only.</p>${fields}${health ? '<label>Other concerns (optional)<textarea name="concerns" maxlength="20000"></textarea></label>' : ""}${intakeSignature()}`,
      health ? "Send health history" : "Submit contact review",
      (d) => {
        const values = Object.fromEntries(
          Object.keys(intakeFields[input])
            .filter((k) => health || base[k] !== d[k])
            .map((k) => [k, d[k]]),
        );
        if (health) values.concerns = d.concerns;
        return save(
          {
            action: health ? "health_intake" : "contact_review",
            values,
            signer: d.signer,
            signer_role: d.signer_role,
            relationship: d.relationship || "",
            attest: !!d.attest,
          },
          health
            ? "Your health history was sent for clinical review."
            : "The office received your contact review.",
        );
      },
    );
    signerEvents();
  }
  function signerEvents() {
    $("#intake-role").addEventListener("change", (e) => {
      const representative = e.target.value === "representative";
      $("#intake-representative").hidden = !representative;
      const input = $("#intake-representative input");
      input.required = representative;
      input.disabled = !representative;
    });
  }

  function bookingView(b) {
    if (!b) return "";
    if (b.unavailable)
      return `<section><h2>Booking options changed</h2><p>Please contact the office for an updated invitation.</p></section>`;
    const heading =
      b.mode === "move"
        ? "Change your appointment"
        : b.mode === "cancel"
          ? "Cancel your appointment"
          : b.mode === "recall"
            ? "Book your recall visit"
            : "Choose a time";
    const grouped = new Map();
    for (const choice of b.slots) {
      const day = choice.start.slice(0, 10);
      if (!grouped.has(day)) grouped.set(day, []);
      grouped.get(day).push(choice);
    }
    return `<section class="booking-offer"><h2>${html(heading)}</h2><p><b>${html(b.label)}</b>${b.due_date ? ` · Due ${html(b.due_date)}` : ""}</p>
 ${b.current ? `<p>Currently booked for ${html(when(b.current.start))} with ${html(b.current.provider)}.</p>` : ""}
 ${
   b.slots.length
     ? `<p>${b.current ? "Choose a new time with" : "Available times with"} ${html(b.slots[0].provider)}. ${b.lead_hours ? `At least ${b.lead_hours} hours of notice is required.` : ""} Choices may change until confirmed.</p>${locationInfo(b.slots[0].location)}
 ${Array.from(grouped.entries(), ([day, choices]) => `<div class="booking-group"><h3>${html(new Date(day + "T12:00").toLocaleDateString([], { weekday: "long", month: "long", day: "numeric", year: "numeric" }))}</h3><div class="actions">${choices.map((s) => button(`${time(s.start)} – ${time(s.end)}`, `pick:${s.index}`)).join("")}</div></div>`).join("")}`
     : b.mode !== "cancel"
       ? "<p>No offered times are still available. Please contact the office.</p>"
       : ""
 }
 ${b.cancel ? `<p>${b.mode === "cancel" ? "Use this option if you no longer need this appointment." : "You can also cancel this visit without booking a replacement."}</p>${button("Cancel this appointment", "cancel-slot")}` : ""}</section>`;
  }

  function intakeFiles() {
    const u = view.uploads;
    if (!u) return "";
    const states = {
      pending: "Awaiting review",
      filed: "Added to chart",
      declined: "Not filed · Ask the office",
    };
    return `<section id="send-files"><div class="mini">Files for the practice</div><h2>My uploads</h2>
   <p>Use fictional files only. The practice reviews each upload before adding it to your chart. This list covers the current pass.</p>
   ${u.items.map((f) => `<div class="shared-line"><div><h3>${html(f.title)}</h3><p>${html(f.media_type.split("/")[1].toUpperCase())} · ${Math.ceil(f.byte_count / 1024)} KB</p></div><strong>${html(states[f.status])}</strong></div>`).join("")}
   <p>${u.available ? `${u.available} uploads remaining · PNG, JPEG or PDF up to 5 MiB` : "You’ve used all five uploads for this pass."}</p>
   ${actions(u.available ? button("Choose a file", "add-file", true) : "", button("Ask about my uploads", "ask-upload"))}</section>`;
  }
  function uploadFile(insurance = false) {
    if (!view.uploads?.available) return;
    const seq = epoch;
    const id = Array.from(crypto.getRandomValues(new Uint8Array(16)), (v) =>
      v.toString(16).padStart(2, "0"),
    ).join("");
    ask(
      "Share a file with the practice",
      `<p>Only upload a fictional file for ${html(view.name)}. Check every page and any embedded details. Never include bank or payment card information.</p>
   <label>File type<select name="kind" required><option value="">Select a type</option><option value="insurance">Insurance card</option><option value="referral">Referral letter</option><option value="clinical">Clinical document or photo</option><option value="other">Other</option></select></label>
   <label>Title for the practice<input name="title" required maxlength="100" placeholder="For example, referral letter"></label>
   <label>File to upload<input type="file" name="attachment" accept="image/png,image/jpeg,application/pdf" required></label>
   <p role="status" id="patient-file-info">Choose one PNG, JPEG or PDF up to 5 MiB.</p>
   <label>Comment for staff (optional)<textarea name="comment" rows="2" maxlength="500"></textarea></label>
   <label class="check"><input type="checkbox" required name="confirm"> I reviewed the file and want the practice to receive it.</label>`,
      "Upload for review",
      async (d) => {
        const file = d.attachment;
        if (
          !file?.size ||
          file.size > 5242880 ||
          !["image/png", "image/jpeg", "application/pdf"].includes(file.type)
        )
          throw Error("Choose a PNG, JPEG or PDF file up to 5 MiB.");
        if (!d.confirm) throw Error("Check the file before sharing.");
        const encoded = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(reader.result.split(",")[1]);
          reader.onerror = reader.onabort = () => reject(Error("This file could not be read."));
          reader.readAsDataURL(file);
        });
        if (epoch !== seq || !modal.open || !$("#patient-file-info")) return;
        return save(
          {
            action: "upload_file",
            request_id: id,
            kind: d.kind,
            title: d.title,
            comment: d.comment,
            media_type: file.type,
            content_base64: encoded,
            confirm: true,
          },
          "File submitted for practice review.",
        );
      },
    );
    if (insurance) $("#fields [name=kind]").value = "insurance";
    const field = $("#fields [name=attachment]"),
      info = $("#patient-file-info");
    field.onchange = () => {
      const file = field.files[0];
      $("#fields [name=confirm]").checked = false;
      info.textContent =
        file &&
        file.size <= 5242880 &&
        file.size > 0 &&
        ["image/png", "image/jpeg", "application/pdf"].includes(file.type)
          ? `${file.name} · ${Math.ceil(file.size / 1024)} KB`
          : "Choose a PNG, JPEG or PDF file up to 5 MiB.";
    };
  }
  function sharedFiles() {
    const r = view.shared;
    if (!r) return "";
    const items = r.files
      .map(
        (f) => `<div class="shared-line">
      <div><h3>${html(f.title)}</h3><p>${html(f.media_type.split("/")[1].toUpperCase())} · ${Math.ceil(f.byte_count / 1024)} KB${f.opened ? " · Opened" : ""}</p></div>
      ${actions(f.media_type !== "application/pdf" ? button("View image", "share-open:" + f.index) : "", button(f.media_type === "application/pdf" ? "Save PDF" : "Save image", "share-save:" + f.index))}</div>`,
      )
      .join("");
    return `<section id="my-files"><div class="mini">Files from the practice</div><h2>${html(r.title)}</h2>
     <p>Available through ${html(r.through)} with a current pass. Only save copies on a device you control.</p>
     ${items}
     ${r.received ? "<p>You confirmed receipt.</p>" : r.files.every((f) => f.opened) ? button("Confirm receipt", "share-receive", true) : "<p>Open or save each file to confirm receipt.</p>"}
     ${button("Ask about these files", "share-question")}</section>`;
  }
  function confirmSave(index) {
    const f = view.shared?.files[index];
    if (!f) return;
    ask(
      "Save a personal copy",
      `<h3>${html(f.title)}</h3><p>Do not save files on a shared kiosk. This file stays on the device after sign-out. Check that you can open the saved copy before confirming receipt.</p><label class="check"><input name="personal" type="checkbox" required> I am using a device I control.</label>`,
      "Save file",
      async (d) => {
        if (!d.personal) return;
        closeModal();
        await getFile(index, true);
      },
    );
  }
  function acknowledgeFiles() {
    if (!view.shared) return;
    ask(
      "Confirm receipt",
      `<p>${html(view.shared.title)} · ${view.shared.files.length} files. This tells the practice you received the files. Ask the office about anything you can’t open.</p><label class="check"><input type="checkbox" required name="received"> I received all of these files.</label>`,
      "Send receipt",
      (d) =>
        save({ action: "received_files", confirm: !!d.received }, "Receipt sent to the practice."),
    );
  }
  async function getFile(index, download) {
    const seq = epoch,
      f = view.shared?.files[index];
    if (!f || (!download && f.media_type === "application/pdf")) return;
    const invoke = window.__TAURI__?.core?.invoke;
    if (invoke && download) {
      let path;
      try {
        path = await invoke("save_portal_file", { index, sessionToken: token });
      } catch {
        if (seq === epoch)
          await save(
            { action: "refresh" },
            "File unavailable. Check your patient pass and try again.",
          );
        return;
      }
      if (!path || seq !== epoch) return;
    } else {
      let blob;
      try {
        blob = await send({ action: "open_file", index });
      } catch (err) {
        if (seq === epoch)
          await save(
            { action: "refresh" },
            err.message || "File unavailable. Refresh your patient pass.",
          );
        return;
      }
      if (!blob || seq !== epoch) return;
      if (blob.type !== f.media_type || blob.size !== f.byte_count)
        throw Error("This file could not be verified. Ask the office for help.");
      if (download) {
        const link = document.createElement("a");
        link.href = URL.createObjectURL(blob);
        link.download =
          "enamel-file." +
          { "image/png": "png", "image/jpeg": "jpg", "application/pdf": "pdf" }[blob.type];
        document.body.append(link);
        link.click();
        link.remove();
        setTimeout(() => URL.revokeObjectURL(link.href), 1000);
      } else {
        fileUrl = URL.createObjectURL(blob);
        f.opened = true;
        $("#my-files").outerHTML = sharedFiles();
        ask(
          f.title,
          `<img class="shared-preview" alt="${html(f.title)}" src="${html(fileUrl)}"><p>This preview closes after two minutes. You can reopen it with your current pass.</p>`,
          "Done viewing",
          () => closeModal(),
        );
        const img = modal.querySelector("img");
        img.onerror = () => {
          problem.textContent = "Unable to display this image. Ask the practice for another copy.";
        };
        fileTimer = setTimeout(closeModal, 120000);
        return;
      }
    }
    f.opened = true;
    $("#my-files").outerHTML = sharedFiles();
    status.textContent = "Check your saved copy on this device.";
  }

  function conversations(messages) {
    const groups = new Map();
    for (const m of messages) {
      if (!groups.has(m.thread)) groups.set(m.thread, []);
      groups.get(m.thread).push(m);
    }
    const bubble = (m) =>
      `<div class="pu-line ${m.direction === "inbound" ? "pu-mine" : ""}"><div class="mini">${m.direction === "inbound" ? "You" : "Practice"} · ${html(when(m.created_at))}</div><p>${html(m.body)}</p></div>`;
    const threads = Array.from(groups.values()).sort(
      (a, b) => messages.indexOf(b.at(-1)) - messages.indexOf(a.at(-1)),
    );
    return threads
      .map((items) => {
        const last = items.at(-1),
          previous = items.slice(0, -1),
          unread = items.filter((m) => !m.read).length;
        return `<article class="message pu-conversation"><h3>${html(last.subject)}</h3>
     ${previous.length ? `<details><summary>${previous.length} earlier ${previous.length === 1 ? "message" : "messages"}</summary>${previous.map(bubble).join("")}</details>` : ""}
     ${bubble(last)}
     ${unread ? `<small>${unread} unread from the practice. Marking read confirms you saw these messages.</small>` : ""}
     ${actions(button("Reply", "pu-reply:" + last.key), unread ? button("Mark read", "pu-read:" + last.key) : "")}</article>`;
      })
      .join("");
  }

  function representativeView() {
    const scopes = {
      balance: "Balance total",
      instructions: "Care instructions",
      visits: "Appointments",
      confirm: "Confirm visits",
    };
    const p = view.selected;
    const introduction = `<div class="title"><div><div class="mini">Representative access · ${html(view.name)}</div>
      <h1>${p ? html(p.name) : "Whose information do you need?"}</h1></div><small>Session ends at ${html(time(new Date(view.expires * 1000)))} or after 5 minutes of inactivity.</small></div>`;
    if (!p) {
      app.innerHTML =
        introduction +
        `<section class="rep-directory"><h2>People on your pass</h2>
      <p>You can open the items the practice shared for each person. Contact the office to request changes.</p>
      ${view.representatives.map((r) => `<div class="line"><div><h3>${html(r.name)}</h3><p>${r.scopes.map((s) => html(scopes[s])).join(" · ")}</p></div>${button(`View ${r.name}`, `representative-select:${r.key}`, true)}</div>`).join("")}</section>`;
      return;
    }
    const account = Number.isInteger(p.balance_cents)
      ? `<section><div class="mini">Individual balance</div><h2 class="amount">${html(money(p.balance_cents))}</h2><p>As of ${html(view.today)} for ${html(p.name)}.</p></section>`
      : "";
    const visits = p.visits
      ? `<section><h2>Shared appointments</h2>${p.visits.map((v) => visitCard(v, true)).join("")}</section>`
      : "";
    const sheets = (p.instructions || [])
      .map(
        (s) =>
          `<section class="patient-sheet"><div class="mini">Visit instructions · ${html(s.language)}</div><h2>${html(s.title)}</h2><p>${html(s.service_date)} · ${html(s.provider)}</p><div class="copy">${html(s.body)}</div></section>`,
      )
      .join("");
    const back = `<div class="rep-back">${button("Back to people", "representative-select")}<span>Only items shared on this pass are shown.</span></div>`;
    app.innerHTML =
      introduction +
      back +
      (account && (visits || sheets)
        ? `<div class="layout"><div>${visits}${sheets}</div><div>${account}</div></div>`
        : `${visits}${account}${sheets}`);
  }
  function representativeAction(key, id) {
    if (key === "refresh")
      return run(() => save({ action: "refresh" }, "Shared details are up to date."));
    if (key === "representative-select")
      return run(() => save({ action: "representative_select", key: id || null }, ""));
    const p = view.selected;
    if (key === "representative-confirm" && p) {
      const v = p.visits?.find((row) => row.key === id);
      if (!v?.can_confirm) return;
      return ask(
        `Confirm for ${p.name}?`,
        `<p>Confirm ${html(p.name)}’s visit with ${html(v.provider)} on ${html(when(v.start))}.</p>${locationInfo(v.location)}`,
        "Confirm appointment",
        () =>
          save(
            { action: "representative_confirm", key: p.key, visit_key: v.key, confirm: true },
            `Visit confirmed for ${p.name}.`,
          ),
      );
    }
  }

  const campaignNames = { email: "Email", text: "Text", portal: "Portal" };
  function campaignSettings(p) {
    if (!p) return "";
    const pause = p.pause_through ? `<p>Campaign pause through ${html(p.pause_through)}.</p>` : "";
    const all = p.channels.length > 1 ? button("Stop all campaigns", "stop-campaign:all") : "";
    const choices = p.channels
      .map((k) =>
        button("Stop " + campaignNames[k].toLowerCase() + " campaigns", "stop-campaign:" + k),
      )
      .join("");
    return `<section><h2>Practice announcements</h2>${p.channels.length ? `<p>Approved channels · ${html(p.channels.map((k) => campaignNames[k]).join(", "))}</p>${pause}${actions(choices, all)}` : "<p>Campaign messages are off.</p>"}<p>Changing these choices leaves appointment reminders and individual messages unchanged.</p></section>`;
  }
  function render(message = "") {
    closeModal();
    status.classList.remove("error");
    status.textContent = message;
    tools.innerHTML = actions(
      button("Refresh", "refresh"),
      button("Finish & sign out", "leave", true),
    );
    if (view.representatives) return representativeView();
    const { visits, forms, offers, billing, messages } = view;
    const whenEnds = time(new Date(view.expires * 1000));
    const formsList = forms.map(releasedCard).join("");

    const reservations = (view.reservations || [])
      .map(
        (o) => `<section><h2>Time held for you</h2>
  <p>${o.previous ? `Move your appointment from ${html(when(o.previous))} to this earlier time.` : "The practice has reserved a time for your visit."}</p>
  <h3>${html(when(o.start))} – ${html(time(o.end))}</h3><p>With ${html(o.provider)}</p>
  ${locationInfo(o.location)}<p>Held until ${html(when(o.expires * 1000))}.</p>
  ${actions(button("Take this time", `take:${o.id}`, true), button("Pass on this time", `pass:${o.id}`))}</section>`,
      )
      .join("");
    const openings = offers.length
      ? `<section><h2>Book a visit</h2><p>${html(offers[0].reason)} with ${html(offers[0].provider)}. Choose one available time.</p>${locationInfo(offers[0]?.location)}${offers.map((o) => `<div class="line"><strong>${html(when(o.start))} – ${html(time(o.end))}</strong>${button("Choose", `offer:${o.index}`)}</div>`).join("")}</section>`
      : "";

    const reminderSettings = view.reminders
      ? `<section><h2>Reminders</h2>${view.reminders.stopped ? "<p>Reminders are turned off. Contact the practice if you want to receive them again.</p>" : `<p>You can stop future practice reminders here. Existing appointments will stay booked.</p>${button("Stop reminders", "stop-reminders")}`}</section>`
      : "";
    const account = billing
      ? `<section><div class="mini">Current balance</div><h2 class="amount">${html(money(billing.balance_cents))}</h2>${billing.lines.length ? `<details><summary>Recent activity</summary>${billing.lines.map((l) => `<div class="line"><span>${html(l.service_date)} · ${html(l.kind)}</span><strong>${html(money(l.amount_cents))}</strong></div>`).join("")}</details>` : ""}${statements(billing)}${actions(button("Ask about billing", "billing"))}</section>`
      : "";
    const thread = conversations(messages);
    app.innerHTML = `<div class="title"><div><div class="mini">Your visit</div><h1>Hello, ${html(view.name)}</h1></div><small>Session ends at ${html(whenEnds)} or after 5 minutes of inactivity.</small></div>
 <div class="layout"><div>${reservations}${bookingView(view.booking)}<section><h2>Appointments</h2>${visits.map((v) => visitCard(v)).join("") || "<p>You have no upcoming appointments.</p>"}</section>${openings}${treatment(view.treatment)}${(view.decision_receipts || []).map(decisionReceipt).join("")}</div>
 <div>${sharedFiles()}${window.enamelPortalInsurance.panel(view, button)}${intakeFiles()}${summaryPanel(view.summary)}${instructions()}${intake()}<section><h2>Forms to complete</h2>${formsList || "<p>You’re all caught up.</p>"}${signedForms()}</section>${membershipCard(view.membership)}${requestCard(view.payment_request)}${financeCard(view.financing)}${paymentPlan(view.payment_plan)}${paymentHistory(view.payment_history)}${walkout(view.walkout)}${account}${campaignSettings(view.campaigns)}${window.enamelPortalSurveys.panel(view.surveys, button, actions)}${reminderSettings}<section><div class="line first"><h2>Messages</h2>${button("Write message", "message")}</div>${thread || "<p>No messages yet. Contact the office here with a non-urgent question.</p>"}</section>${view.practice ? `<section><h2>Practice contact</h2>${locationInfo(view.practice)}</section>` : ""}</div></div>`;
  }
  async function run(fn) {
    if (busy) return;
    busy = true;
    const seq = epoch;
    for (const btn of document.querySelectorAll("button,[data-form-language]")) btn.disabled = true;
    try {
      await fn();
    } catch (err) {
      if (seq === epoch) error(err);
    } finally {
      if (seq === epoch) busy = false;
      for (const btn of document.querySelectorAll("button,[data-form-language]"))
        btn.disabled = false;
    }
  }
  async function save(data, success) {
    const result = await send(data);
    if (!result) return;
    view = result;
    render(success);
    document.documentElement.scrollTop = 0;
  }
  function ask(title, body, label, callback) {
    $("#modal-title").textContent = title;
    $("#fields").innerHTML = body;
    $("#submit").textContent = label;
    problem.textContent = "";
    finish = callback;
    modal.showModal();
    modal.scrollTop = 0;
  }
  function compose(subject = "", body = "", reply = null) {
    const req = Array.from(crypto.getRandomValues(new Uint8Array(16)), (v) =>
      v.toString(16).padStart(2, "0"),
    ).join("");
    ask(
      "Write to the office",
      `<p>For non-urgent messages only. Use fictional information. Do not include card numbers or payment details.</p>${reply ? `<h3>${html(reply.subject)}</h3><p>${html(reply.body)}</p>` : `<label>Subject<input name="subject" required maxlength="160" value="${html(subject)}"></label>`}<label>Message<textarea name="body" required maxlength="3000" rows="4">${html(body)}</textarea></label>`,
      "Send message",
      (d) =>
        save(
          {
            action: "message",
            ...(reply ? { reply_to: reply.key } : { subject: d.subject }),
            body: d.body,
            request_id: req,
          },
          "Your message was added to the practice inbox.",
        ),
    );
  }

  function spanish(f) {
    return f?.language?.split("-")[0] === "es";
  }
  const tr = (f, en, es) => (spanish(f) ? es : en);
  function inLanguage(f) {
    $("#modal-title").lang = f.language || "en";
    $("#modal-title").dir = "auto";
    $("#fields").lang = spanish(f) ? "es" : "en";
    $("#details .actions").lang = spanish(f) ? "es" : "en";
    $("#details [data-do=cancel]").textContent = tr(f, "Cancel", "Cancelar");
  }
  function formActions(f) {
    return f.prior_available
      ? actions(
          button(
            tr(f, "Review previous answers", "Revisar respuestas anteriores"),
            `prior:${f.id}`,
            true,
          ),
          button(tr(f, "Start blank", "Empezar en blanco"), `form:${f.id}`),
        )
      : button(tr(f, "Review form", "Revisar formulario"), `form:${f.id}`);
  }
  function releasedCard(f) {
    const choices = f.translations || [];
    const translated = choices.length > 0;
    return `<div class="line release-form" data-release-id="${f.id}"><div><h3 lang="${html(f.language || "en")}" dir="auto">${html(f.title)}</h3>${f.consent ? `<small>${f.consent.services.length} ${tr(f, "procedure(s) · Sign by", "procedimiento(s) · Firmar a más tardar el")} ${html(f.consent.sign_by)}</small>` : ""}
      ${translated ? `<label>Language · Idioma<select data-form-language="${f.id}"><option value="">Original</option>${choices.map((t) => `<option value="${t.id}" lang="${html(t.language)}" ${f.translation_id === t.id ? "selected" : ""}>${html(t.name)}</option>`).join("")}</select></label>` : ""}</div><div data-form-actions>${formActions(f)}</div></div>`;
  }
  document.addEventListener("change", (event) => {
    const control = event.target.closest("[data-form-language]");
    if (!control || !token || !view?.forms) return;
    const form = view.forms.find((f) => f.id === Number(control.dataset.formLanguage));
    if (!form) return;
    const choice = form.translations?.find((c) => c.id === Number(control.value));
    const item = control.closest("[data-release-id]"),
      heading = item.querySelector("h3");
    heading.textContent = choice?.title || form.original_title;
    heading.lang = choice?.language || "en";
    item.querySelector("[data-form-actions]").innerHTML = formActions({
      ...form,
      language: choice?.language,
    });
    const caption = item.querySelector("small");
    if (caption && form.consent)
      caption.textContent = `${form.consent.services.length} ${tr(choice, "procedure(s) · Sign by", "procedimiento(s) · Firmar a más tardar el")} ${form.consent.sign_by}`;
  });
  async function openReleasedForm(f, prior) {
    if (!f) return;
    let entry = f;
    if (f.translations?.length) {
      const selector = $(`[data-form-language="${f.id}"]`);
      if (!selector) return;
      const selected = selector.value;
      const reply = await send({
        action: "form_wording",
        id: f.id,
        translation_id: selected ? Number(selected) : null,
      });
      if (
        !reply ||
        !selector.isConnected ||
        selector.value !== selected ||
        reply.id !== f.id ||
        !view?.forms?.includes(f)
      )
        return;
      entry = { ...reply, consent: f.consent, prior_available: f.prior_available };
    }
    return prior ? reviewPrior(entry) : sign(entry);
  }
  const displayed = (field, value) => {
    const i = field?.options?.indexOf(value) ?? -1;
    return i === -1 ? value : (field.option_labels?.[i] ?? value);
  };
  function signedForms() {
    if (!view.signed_forms?.length) return "";
    const es = view.signed_forms.every(spanish);
    return `<div class="portal-receipts"><h3>${es ? "Formularios firmados en esta sesión" : "Signed this session"}</h3><p>${es ? "Estas copias se cerrarán al salir. Comuníquese con la clínica para solicitar otra copia o una corrección." : "These copies close when you sign out. Contact the practice for a later copy or a correction."}</p>${view.signed_forms.map((f) => `<div class="line"><div><strong>${html(f.title)}</strong><br><small>${html(when(f.signed_at, tr(f, [], "es")))}</small></div>${button(tr(f, "View signed form", "Ver formulario firmado"), `receipt:${f.id}`)}</div>`).join("")}</div>`;
  }
  function formCopy(f) {
    const s = f.signature;
    const answer = (value) =>
      value === false
        ? "No"
        : value === true
          ? tr(f, "Yes", "Sí")
          : value == null || value === ""
            ? tr(f, "No answer", "Sin respuesta")
            : value;
    return `<article class="signed-form-copy" lang="${spanish(f) ? "es" : "en"}">
    <div class="mini">${tr(f, "Signed form", "Formulario firmado")} · #${f.id} · ${tr(f, "Version", "Versión")} ${f.version}${f.language_name ? " · " + html(f.language_name) : ""}</div>
    <h2 lang="${html(f.language || "en")}" dir="auto">${html(f.title)}</h2><p><strong>${html(f.patient)}</strong> · ${html(new Date(f.signed_at).toLocaleString(tr(f, [], "es"), { dateStyle: "long", timeStyle: "medium" }))}</p>
    ${window.enamelConsentDocument.contents(f.consent, spanish(f))}<div lang="${html(f.language || "en")}" dir="auto" class="copy">${html(f.body)}</div>
    ${!f.answers.length ? "" : `<h3>${tr(f, "Answers", "Respuestas")}</h3><dl lang="${html(f.language || "en")}" dir="auto">${f.answers.map((a) => `<div><dt>${html(a.label)}</dt><dd>${html(answer(a.value))}</dd></div>`).join("")}</dl>`}
    <div class="signed-form-mark"><h3>${s.method === "typed" ? tr(f, "Typed signature", "Firma escrita con teclado") : tr(f, "Drawn signature", "Firma dibujada")}</h3>
    ${window.enamelCaseInk.drawing(s)}<p><strong>${html(s.signer_name)}</strong> · ${s.signer_role === "guardian" ? `${tr(f, "Guardian", "Tutor")} (${html(s.guardian_relationship)})` : tr(f, "Patient", "Paciente")}</p>
    <small>${tr(f, "The signer reviewed this form and confirmed the answers.", "La persona firmante revisó este formulario y confirmó las respuestas.")}</small></div>
    <p class="mini">${tr(f, "Fictional record · Patient copy", "Expediente ficticio · Copia para el paciente")}</p></article>`;
  }
  async function openFormReceipt(id) {
    const session = view;
    if (!session.signed_forms?.some((f) => f.id === id)) return;
    const copy = await send({ action: "open_form", id });
    if (!copy || view !== session) return;
    shownForm = copy;
    ask(
      tr(copy, "Your signed form", "Su formulario firmado"),
      formCopy(copy) +
        (copy.allow_print
          ? `<div class="hs-print-option"><p>${tr(copy, "Use a private device and printer. Collect every page.", "Use un dispositivo y una impresora privados. Recoja todas las páginas.")}</p>${button(tr(copy, "Print signed form", "Imprimir formulario firmado"), "receipt-print")}</div>`
          : ""),
      tr(copy, "Done", "Listo"),
      closeModal,
    );
    inLanguage(copy);
  }
  async function printFormReceipt() {
    const initial = shownForm;
    if (!initial?.allow_print || !modal.open) return;
    try {
      const copy = await send({ action: "print_form", id: initial.id });
      if (!copy || shownForm !== initial || !modal.open) return;
      if (JSON.stringify(copy) !== JSON.stringify(initial))
        throw Error("This form changed. Ask the practice for a current copy.");
      printCopy(formCopy(copy));
    } catch (err) {
      if (shownForm === initial) closeModal();
      throw err;
    }
  }
  function printCopy(contents) {
    const output = document.createElement("div");
    output.id = "hs-print-output";
    output.innerHTML = contents;
    document.body.append(output);
    document.body.classList.add("hs-printing");
    try {
      window.print();
    } finally {
      document.body.classList.remove("hs-printing");
      output.remove();
    }
  }
  function answerField(f, doc) {
    const key = `answer-${html(f.key)}`,
      caption = html(f.label) + (f.required ? "" : tr(doc, " (optional)", " (opcional)")),
      req = f.required ? "required" : "";
    if (f.type === "checkbox")
      return `<label class="check"><input name="${key}" type="checkbox" ${req}>${caption}</label>`;
    let input = `<input name="${key}" type="date" ${req}>`;
    if (f.type === "select")
      input = `<select name="${key}" ${req}><option value="">${tr(doc, "Choose an option", "Seleccione una opción")}</option>${f.options.map((o) => `<option value="${html(o)}">${html(displayed(f, o))}</option>`).join("")}</select>`;
    if (f.type === "text")
      input = `<textarea rows="2" name="${key}" maxlength="20000" ${req}></textarea>`;
    return `<label>${caption}${input}</label>`;
  }

  async function reviewPrior(f) {
    if (!f?.prior_available) return;
    const doc = await send({ action: "review_prior", id: f.id });
    if (!doc || doc.id !== f.id) return;
    function chosen() {
      const selected = new Map();
      for (const [i, q] of doc.items.entries()) {
        const input = $(`#prior-${i}`);
        input.disabled = !!q.parent && !selected.has(q.parent);
        if (input.disabled) input.checked = false;
        if (input.checked) selected.set(q.key, q.answer);
      }
      return selected;
    }
    const field = (q) => f.fields.find((x) => x.key === q.key);
    const value = (q) =>
      q.answer === true
        ? tr(f, "Yes", "Sí")
        : q.answer === false
          ? "No"
          : displayed(field(q), q.answer);
    ask(
      tr(f, "Review previous answers", "Revisar respuestas anteriores"),
      `<h3>${html(f.title)}</h3><p>${tr(f, "Signed", "Firma del")} ${html(when(doc.signed_at, tr(f, [], "es")))}. ${tr(f, "Select the answers you want to use as a starting point. You can change them on the next screen. Nothing is filed until you sign.", "Elija las respuestas que desea usar. Puede cambiarlas en la siguiente pantalla. Nada se guarda hasta que firme.")}</p>
         <div class="prior-choices">${doc.items.map((q, i) => `<label class="check"><input id="prior-${i}" type="checkbox"><span>${html(field(q)?.label || q.label)}<strong>${html(value(q))}</strong>${q.parent ? `<small>${tr(f, "First choose", "Primero elija")} “${html(f.fields.find((p) => p.key === q.parent)?.label)}”.</small>` : ""}</span></label>`).join("")}</div>`,
      tr(f, "Use selected answers", "Usar respuestas seleccionadas"),
      () => {
        const data = chosen();
        if (!data.size)
          throw Error(
            tr(
              f,
              "Select at least one answer or cancel to start blank.",
              "Seleccione al menos una respuesta o cancele para empezar en blanco.",
            ),
          );
        sign(f, data);
      },
    );
    inLanguage(f);
    $("#fields .prior-choices").addEventListener("change", chosen);
    chosen();
  }
  function sign(f, prior) {
    let signature, readAnswers;
    ask(
      f.title,
      `${window.enamelConsentDocument.contents(f.consent, spanish(f))}<div class="copy" dir="auto" lang="${html(f.language || "en")}">${html(f.body)}</div>${prior ? `<p class="using-prior">${spanish(f) ? `Respuestas anteriores seleccionadas · ${prior.size}. Revise cada respuesta antes de firmar. Para empezar en blanco, cancele y elija Empezar en blanco.` : `Using ${prior.size} previous ${prior.size === 1 ? "answer" : "answers"}. Check every answer before you sign. To start blank, cancel and choose Start blank.`}</p>` : ""}<div class="released-questions" lang="${html(f.language || "en")}" dir="auto">${f.fields.map((q) => answerField(q, f)).join("")}</div><hr><h3>${tr(f, "Review & sign", "Revisar y firmar")}</h3><p>${tr(f, "Review the information above. Once signed it will become part of this fictional record. Contact the office for corrections.", "Revise la información anterior. Una vez firmada, formará parte de este expediente ficticio. Para hacer correcciones, comuníquese con la clínica.")}</p><label>${tr(f, "Your full name", "Su nombre completo")}<input name="signer_name" maxlength="200" required></label>${window.enamelCaseInk.fields(false, true, spanish(f))}<label class="check"><input type="checkbox" name="acknowledged" required>${tr(f, "I reviewed the form, confirm my answers and agree to sign.", "He revisado el formulario, confirmo mis respuestas y acepto firmar.")}</label>`,
      tr(f, "Sign & submit", "Firmar y enviar"),
      (d) => {
        const answers = readAnswers();
        return save(
          {
            action: "sign",
            id: f.id,
            ...(Object.hasOwn(f, "translation_id") ? { translation_id: f.translation_id } : {}),
            ...(prior ? { prior_fields: [...prior.keys()] } : {}),
            answers,
            ...signature(),
            signer_name: d.signer_name,
            acknowledged: !!d.acknowledged,
          },
          tr(f, `${f.title} signed and filed.`, `${f.title} · Formulario firmado y guardado.`),
        );
      },
    );

    if (prior) {
      for (const [key, value] of prior) {
        const control = $("#details").elements.namedItem(`answer-${key}`);
        if (control.type === "checkbox") control.checked = value === true;
        else control.value = value;
      }
    }
    inLanguage(f);
    signature = window.enamelCaseInk.bind(modal);
    readAnswers = window.enamelFormConditions.bind($("#fields"), f.fields, "answer-");
  }
  document.addEventListener("submit", (event) => {
    event.preventDefault();
    const d = Object.fromEntries(new FormData(event.target));
    if (event.target.id === "enter") {
      run(async () => {
        const result = await send(null, d.pass.trim());
        if (result) {
          token = result.token;
          view = result.view;
          touch();
          render();
        }
      });
    } else if (event.target.id === "details" && finish) run(() => finish(d));
  });
  document.addEventListener("click", (event) => {
    const btn = event.target.closest("button[data-do]");
    if (!btn || busy || !token) return;
    const [key, id] = btn.dataset.do.split(":");
    const item = (list) => list.find((i) => i.id === Number(id));
    if (key === "cancel") return closeModal();
    if (key === "leave")
      return leave("You’ve signed out. You may return this device to the front desk.");
    if (view.representatives) return representativeAction(key, id);
    if (key === "refresh")
      return run(() => save({ action: "refresh" }, "Visits and messages are up to date."));
    if (key.startsWith("survey-"))
      return window.enamelPortalSurveys.action(key, id, view.surveys, ask, save);
    if (key === "summary-open") return run(readSummary);
    if (key === "summary-print") return run(printSummary);
    if (key === "summary-ask" && view.summary) return compose("Question about my health summary");
    if (key === "coverage-upload") return uploadFile(true);
    if (key === "coverage-add")
      return window.enamelPortalInsurance.open(view, Number(id), {
        ask,
        save,
        html,
        signature: intakeSignature,
        signerEvents,
      });
    if (key === "add-file") return uploadFile();
    if (key === "ask-upload") return compose("Files I submitted");
    if (key === "share-open") return run(() => getFile(+id, false));
    if (key === "share-save") return confirmSave(+id);
    if (key === "share-receive") return acknowledgeFiles();
    if (key === "share-question") return compose("Files from the practice");
    if (key === "receipt") return run(() => openFormReceipt(+id));
    if (key === "receipt-print") return run(printFormReceipt);
    if (key === "prior" || key === "form")
      return run(() => openReleasedForm(item(view.forms), key === "prior"));
    if (key === "membership") return membershipDecision(id);
    if (key === "ask-membership" && view.membership)
      return compose(`Membership offer #${view.membership.id}`);
    if (key === "finance") return decideFinancing(id);
    if (key === "answer-payment") return answerRequest(id);
    if (key === "ask-plan" && view.payment_plan) return compose("My payment plan");
    if (key === "ask-payment" && view.payment_history) return compose("Payment history");
    if (key === "ask-financing" && view.financing)
      return compose(`Payment options #${view.financing.id}`);
    if (key === "update-contact") return completeIntake(false);
    if (key === "update-health") return completeIntake(true);

    if (key === "stop-campaign" && view.campaigns) {
      const p = view.campaigns;
      return ask(
        "Stop campaign messages",
        `<p>Stop future practice announcements ${id === "all" ? "through all channels" : "by " + html(campaignNames[id])}? Ask the practice to record permission again if you change your mind.</p>`,
        "Stop announcements",
        () =>
          save(
            { action: "stop_campaigns", key: p.key, channel: id, confirm: true },
            "Campaign preference updated.",
          ),
      );
    }
    if (key === "stop-reminders")
      return ask(
        "Stop future reminders?",
        "<p>This turns off all reminder channels, including the patient portal. It does not cancel a visit or remove messages already posted. You can ask the office to turn reminders back on.</p>",
        "Turn off reminders",
        () =>
          save(
            { action: "stop_reminders", prior_id: view.reminders.id, confirm: true },
            "Your reminder choices have been updated.",
          ),
      );
    if (key === "pu-reply" || key === "pu-read") {
      const m = view.messages.find((x) => x.key === id);
      if (!m) return;
      if (key === "pu-read")
        return run(() =>
          save({ action: "read_messages", latest: m.key }, "Conversation marked read."),
        );
      return compose("", "", m);
    }
    if (key === "message") return compose();
    if (key === "billing") return compose("Question about my account");

    if (key === "take" || key === "pass") {
      const reservation = (view.reservations || []).find((o) => o.id === Number(id));
      if (!reservation) return;
      const accept = key === "take",
        movable = reservation.previous;
      return ask(
        accept
          ? movable
            ? "Move your appointment?"
            : "Confirm this appointment?"
          : "Release this time?",
        `<p>${html(when(reservation.start))} – ${html(time(reservation.end))} with ${html(reservation.provider)}</p>${locationInfo(reservation.location)}<p>${movable && accept ? `Your previous time of ${html(when(movable))} will become available for another patient.` : accept ? "Your visit will be confirmed." : "Your existing appointments will stay the same."}</p>`,
        accept ? "Confirm reservation" : "Release reservation",
        () =>
          save(
            {
              action: "opening",
              id: reservation.id,
              start: reservation.start,
              revision: reservation.revision,
              decision: accept ? "accepted" : "declined",
            },
            accept ? "Your appointment is confirmed." : "The reserved time was released.",
          ),
      );
    }

    if (key === "pick" || key === "cancel-slot") {
      const b = view.booking,
        cancel = key === "cancel-slot",
        moving = b.mode === "move";
      const a = cancel ? b.current : b.slots.find((s) => s.index === Number(id));
      if (!a) return;
      const title = cancel
        ? "Cancel this appointment?"
        : moving
          ? "Move to this time?"
          : "Confirm this opening?";
      const submit = cancel
        ? "Yes, cancel appointment"
        : moving
          ? "Confirm move"
          : "Confirm booking";
      return ask(
        title,
        `<p>${html(b.label)} with ${html(a.provider)}</p>${moving && !cancel ? `<p>Previous time · ${html(when(b.current.start))}</p>` : ""}<h3>${html(when(a.start))} – ${html(time(a.end))}</h3>${locationInfo(a.location)}<p>${cancel ? "This time will be released. Contact the office to arrange a new visit." : "Confirming will remove the other choices in this invitation."}</p>`,
        submit,
        () =>
          save(
            {
              action: "booking",
              choice: cancel ? "cancel" : b.mode,
              index: cancel ? null : a.index,
              start: a.start,
              confirm: true,
            },
            cancel
              ? "Your appointment was cancelled."
              : moving
                ? "Your appointment was moved and confirmed."
                : "Your appointment is booked and confirmed.",
          ),
      );
    }
    if (key === "offer") {
      const slot = view.offers.find((i) => i.index === Number(id));
      return ask(
        "Book this appointment?",
        `<p>${html(slot.reason)} with ${html(slot.provider)}</p><h3>${html(when(slot.start))} – ${html(time(slot.end))}</h3>${locationInfo(slot.location)}<p>Booking this opening will remove the other choices in this offer.</p>`,
        "Book visit",
        () =>
          save(
            { action: "book", index: slot.index, start: slot.start },
            "Your new visit is booked and confirmed.",
          ),
      );
    }

    if (key === "ack-sheet" || key === "ask-sheet") {
      const sheet = view.instructions?.find((x) => x.id === Number(id));
      if (!sheet) return;
      if (key === "ask-sheet") return compose(`Question about instructions #${sheet.id}`);
      return ask(
        "Confirm receipt",
        `<p>${html(sheet.title)} · ${html(sheet.service_date)}</p><label class="check"><input type="checkbox" name="received" required>I received these instructions. I can still contact the office with questions.</label>`,
        "Record receipt",
        (d) =>
          save(
            { action: "acknowledge-instructions", id: sheet.id, received: !!d.received },
            "Receipt confirmed.",
          ),
      );
    }
    if (key === "discuss") return compose(`Question about case #${view.treatment.id}`);
    if (key === "accept" || key === "decline") return decide(key === "accept" ? Number(id) : -1);
    const v = item(view.visits);
    if (key === "change")
      return compose(
        "Request an appointment change",
        `My visit with ${v.provider} is on ${when(v.start)}. `,
      );
    if (key === "confirm" || key === "arrive") {
      const checking = key === "arrive";
      return ask(
        checking ? "Check in now?" : "Confirm your visit?",
        `<p>${html(v.provider)}</p><h3>${html(when(v.start))}</h3>${checking ? "<p>Let the office know you’re here and ready to be seen.</p>" : ""}`,
        checking ? "I’m here" : "Yes, confirm",
        () =>
          save(
            {
              action: key,
              id: v.id,
              start: v.start,
              revision: checking ? v.attendance_revision : v.confirmation_revision,
            },
            checking
              ? "You’re checked in. The front desk can see your arrival."
              : "Your visit is confirmed.",
          ),
      );
    }
  });
  login();
})();

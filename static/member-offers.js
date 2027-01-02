"use strict";
(() => {
  const {
    role,
    records,
    byId,
    section,
    action,
    button: b,
    actions,
    dialog,
    select,
    check,
    confirm,
    note,
    notice,
    paper,
    summary,
    events,
    facts,
    requestId,
  } = workspace;
  const { terms, rules, guidance, definitionLabel, latest } = window.enamelMemberships,
    title = "Membership offers",
    path = "memberships/",
    kind = "membership_offers",
    editable = () => role("admin", "billing"),
    visible = () => role("admin", "billing", "read_only"),
    plans = () => latest().filter((p) => p.status === "published"),
    selected = (id) => byId(kind, id),
    plan = (id) => byId("membership_plans", id),
    common = (r) => ({ patient_id: r.patient_id, id: r.id, revision: r.revision }),
    display = (p) => `${p.name} · chart #${p.id}`,
    displayTerms = (d) =>
      `${terms(d)}${rules(d)}<p>${esc(guidance)} Savings limits apply to each person separately.</p><p class="member-contract">${esc(d.terms)}</p>`,
    membershipList = (members) =>
      table(
        ["Member", "Price for term"],
        members.map((m) =>
          row([
            esc(m.name) + (m.ended_on ? `<small>Ended ${esc(m.ended_on)}</small>` : ""),
            money(m.price_cents),
          ]),
        ),
      ),
    schedule = (s) =>
      table(
        ["Due date", "Amount"],
        s.map((i) => row([esc(i.due_date), money(i.amount_cents)])),
      ),
    dateSpan = (s) => `${s.start} – ${s.through}`,
    timing = (s) =>
      s.billing === "monthly"
        ? `${s.schedule.length} monthly payments · first ${money(s.schedule[0].amount_cents)}`
        : `Single payment on ${s.start}`,
    step = (r) =>
      ["offered", "signed"].includes(r.status) && r.snapshot.valid_through < localDate()
        ? "expired"
        : r.status;
  const labels = {
    offered: "Awaiting decision",
    signed: "Signed",
    active: "Activated",
    withdrawn: "Withdrawn",
    declined: "Declined",
    expired: "Expired",
    ended: "Ended",
    void: "Voided",
  };
  let filter = { status: "all", text: "" };
  window.addEventListener("enamel-logout", () => {
    filter = { status: "all", text: "" };
  });
  const source = () =>
    records(kind)
      .filter(
        (x) =>
          tab === "Finance" ||
          x.selection.member_ids.includes(patientId) ||
          x.snapshot.household.guarantor_id === patientId,
      )
      .reverse();
  function offer(r) {
    const s = r.snapshot,
      h = s.household,
      d = plan(s.plan_id).definition,
      decision = byId("membership_decisions", r.decision_id),
      personal = h.members.length === 1 && h.guarantor_id === r.patient_id,
      status = step(r);
    return `<section class="member-offer"><div class="member-heading"><div><small>Offer #${r.id} · ${esc(s.code)} · v${s.edition}</small><h3>${esc(s.name)}</h3></div>${badge(labels[status])}</div>
      ${r.selection.renewal_of ? `<p>Renewal of term #${r.selection.renewal_of}</p>` : ""}<p><strong>${esc(h.signer_name)}</strong> · ${h.members.length === 1 ? esc(h.members[0].name === h.signer_name ? "Personal agreement" : `For ${h.members[0].name}`) : `${h.members.length} members`}</p>
      ${facts({ "Total for term": money(h.price_cents), "Payment schedule": timing(s), "Service dates": dateSpan(s), "Decision by": s.valid_through })}
      <p>${decision ? `${esc(decision.signer_name)} · ${esc(decision.channel)} · ${esc(date(decision.created_at))}` : status === "offered" ? (personal ? "Share a personal offer on a pass or take a signed copy." : "Use a paper agreement for this household.") : ""}</p>
      ${status === "signed" ? notice("Signature received. Review activation before charging the membership fee.") : ""}
      ${actions(
        editable() && !["withdrawn", "expired"].includes(status)
          ? b("Print agreement", `mbo-print:${r.id}`)
          : "",

        editable() && status === "signed" ? b("Review activation", `mbt-activate:${r.id}`, "") : "",
        ["active", "ended", "void"].includes(status)
          ? h.members
              .map((m) =>
                b(
                  h.members.length === 1 ? "Member benefits" : `Benefits · ${m.name}`,
                  `jump:Account:${m.id}:Membership benefits`,
                ),
              )
              .join("")
          : "",
        editable() && status === "offered" ? b("Record decision", `mbo-paper:${r.id}`, "") : "",
        role("admin") && personal && status === "offered"
          ? b("Open patient portal", `jump:Inbox:${r.patient_id}:Patient portal`)
          : "",
        editable() && ["signed", "offered"].includes(r.status)
          ? b("Withdraw offer", `mbo-end:${r.id}`)
          : "",
      )}
      <details><summary>Members & payments</summary>${membershipList(h.members)}${schedule(s.schedule)}</details>
      <details><summary>Terms & history</summary>${displayTerms(d)}<p>Prepared by ${esc(r.recorded_by.name)} · ${esc(date(r.created_at))}</p>${decision?.reference ? `<p>Paper record · ${esc(decision.reference)}</p>` : ""}${events(r)}</details></section>`;
  }
  function results() {
    const q = filter.text.toLowerCase().trim(),
      selected = source().filter((r) => {
        const s = r.snapshot,
          h = s.household;
        return (
          (filter.status === "all" || step(r) === filter.status) &&
          [r.id, s.name, s.code, h.signer_name, ...h.members.map((m) => m.name)]
            .join(" ")
            .toLowerCase()
            .includes(q)
        );
      });
    return selected.map(offer).join("") || notice("No matching membership offers.");
  }
  function draw() {
    const all = source(),
      count = (key) => all.filter((r) => step(r) === key).length;
    return `<div id="mbo-page">${toolbar(title, tab === "Finance" ? "Household agreements · all patients" : esc(current()?.name || "Select a patient"), actions(b("Refresh", "mbo-refresh"), b("Plan catalog", "mbo-plans"), editable() && plans().length ? b("New membership offer", "mbo-new", "") : ""))}
    ${!plans().length ? notice("Publish a plan in Manage → Membership plans to start an offer.") : ""}
    ${summary([
      ["Waiting", count("offered"), "Review before the deadline"],
      ["Signed", count("signed"), "Ready for review"],
      ["Activated", count("active"), "Including past terms"],
      [
        "Closed",
        count("withdrawn") + count("expired") + count("declined") + count("ended") + count("void"),
        "Ended, void, declined or expired",
      ],
    ])}
    <form class="rcm-filters" id="mbo-filter">${select("status", "Decision", [["all", "All offers"], ...Object.entries(labels)], filter.status)}
       ${field("text", "Member, plan or offer #", "search", filter.text)}<button type="submit">Apply filters</button></form>
    <div class="member-catalog" id="mbo-list">${results()}</div></div>`;
  }
  section("Account", "Ledger & insurance", title, draw, visible);
  section("Finance", "Checkout", title, draw, visible);
  action("mbo-refresh", () => load());
  action("mbo-plans", () => workspace.go("Manage", "Membership plans"));
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "mbo-filter") return;
    e.preventDefault();
    filter = Object.fromEntries(new FormData(e.target));
    $("#mbo-list").innerHTML = results();
  });
  function details(s, d) {
    const h = s.household;
    return `<h3>${esc(s.name)} · ${esc(s.code)} v${s.edition}</h3>${facts({ "Responsible person": h.signer_name, "Total price": money(h.price_cents), "Service dates": dateSpan(s), "Decision by": s.valid_through })}
      ${membershipList(h.members)}<h4>${esc(timing(s))}</h4>${schedule(s.schedule)}
      ${displayTerms(d)}`;
  }
  action("mbo-new", (termId) => {
    const prior = termId ? byId("membership_terms", termId) : null;
    if (termId && !prior) throw Error("Refresh the register before renewing this term.");
    const start = prior && prior.through >= localDate() ? dayOffset(prior.through, 1) : localDate();
    const active = records("patients").filter((p) => p.status === "active"),
      who = active.filter((p) =>
        prior ? p.id === prior.patient_id : tab !== "Account" || p.id === patientId,
      ),
      offerings = plans().filter(
        (o) => !prior || o.definition.code === plan(prior.plan_id).definition.code,
      ),
      id = requestId(),
      epoch = window.enamelSessionEpoch;
    if (!who.length || !offerings.length)
      throw Error("Select an active patient and published plan.");
    let reviewed = null,
      version = 0;
    dialog(
      prior ? "Prepare renewal" : "New membership offer",
      (prior
        ? note(
            `Renew term #${prior.id} after ${prior.through}. The latest published prices apply. Select other household members again and get a new signature.`,
          )
        : "") +
        note(
          "The first member pays the standard rate. Add people from the same household. The responsible person pays the total. Check for overlapping insurance before offering a self-pay plan.",
        ) +
        `<div class="wide member-offer-fields" id="mbo-fields">
      ${!prior && tab !== "Account" && window.enamelChartPicker.large() ? window.enamelChartPicker.field({scope:"active",title:"First member"}) : select(
        "patient_id",
        "First member",
        who.map((p) => [p.id, display(p)]),
        patientId,
        "required",
      )}
      ${select(
        "plan_id",
        "Membership plan",
        offerings.map((p) => [p.id, `${definitionLabel(p)} · ${money(p.definition.price_cents)}`]),
        "",
        "required",
      )}
      <div class="wide" id="mbo-members"></div>
      ${field("start", "First day of benefits", "date", start, `required min="${start}" max="${dayOffset(localDate(), 90)}"`)}
      ${field("valid_through", "Decide and activate by", "date", localDate(), `required min="${localDate()}" max="${dayOffset(localDate(), 30)}"`)}
      ${select("billing", "Payment timing", [
        ["once", "In full on the start date"],
        ["monthly", "Monthly · no interest"],
      ])}
      <button class="secondary" type="button" id="mbo-check">Review offer</button></div>
      <div class="wide" id="mbo-preview" aria-live="polite"></div>`,
      async (data) => {
        if (!reviewed || !data.confirm) throw Error("Review and confirm the current offer.");
        await api(path + "offer", { ...reviewed, confirm: true, request_id: id });
        filter = { status: "all", text: "" };
      },
      "Save offer",
      true,
    );
    const form = $("#form"),
      fields = $("#mbo-fields"),
      members = $("#mbo-members"),
      out = $("#mbo-preview"),
      review = $("#mbo-check"),
      head = (p) => p.guarantor_id || p.id;
    function relatedHousehold() {
      const lead = patient(+form.elements.patient_id.value);
      if(!lead){members.replaceChildren();return;}
      const signer = patient(head(lead)),
        others = active.filter((x) => x.id !== lead.id && head(x) === head(lead));
      members.innerHTML =
        notice("Responsible person · " + signer.name) +
        (others.length
          ? `<fieldset class="member-locations"><legend>Additional members</legend>${others.map((p) => check("member_" + p.id, display(p))).join("")}</fieldset>`
          : "");
    }
    function invalidate() {
      version++;
      reviewed = null;
      out.replaceChildren();
      $("#form-error").textContent = "";
    }
    function updateBilling() {
      const only = plan(+form.elements.plan_id.value).definition.months === 1;
      form.elements.billing.options[1].disabled = only;
      if (only) form.elements.billing.value = "once";
    }
    fields.addEventListener("input", invalidate);
    fields.addEventListener("change", (e) => {
      invalidate();
      if (e.target.name === "patient_id") relatedHousehold();
      if (e.target.name === "plan_id") updateBilling();
    });
    relatedHousehold();
    updateBilling();
    review.addEventListener("click", async () => {
      invalidate();
      if (!form.reportValidity()) return;
      const v = version,
        isCurrent = () =>
          version === v &&
          out.isConnected &&
          $("#dialog").open &&
          epoch === window.enamelSessionEpoch;
      const d = Object.fromEntries(new FormData(form)),
        selection = {
          patient_id: +d.patient_id,
          plan_id: +d.plan_id,
          ...(prior ? { renewal_of: prior.id } : {}),
          member_ids: [
            +d.patient_id,
            ...active.filter((p) => d["member_" + p.id]).map((p) => p.id),
          ],
          start: d.start,
          valid_through: d.valid_through,
          billing: d.billing,
        };
      review.disabled = true;
      try {
        const { snapshot, digest } = await api(path + "preview", selection);
        if (!isCurrent()) return;
        reviewed = { selection, digest };
        out.innerHTML =
          details(snapshot, plan(snapshot.plan_id).definition) +
          confirm(
            "I reviewed the responsible person, prices, dates, terms and payment schedule. This saves an offer only.",
          );
        out.scrollIntoView({ block: "nearest" });
      } catch (e) {
        if (isCurrent()) $("#form-error").textContent = e.message;
      } finally {
        review.disabled = false;
      }
    });
  });
  action("mbo-paper", (id) => {
    const x = selected(id),
      s = x.snapshot,
      key = requestId();
    dialog(
      "Record signed decision",
      note(
        "Match the responsible person and the decision to the original signed copy. Store a short reference without payment details.",
      ) +
        `<div class="wide">${details(s, plan(s.plan_id).definition)}</div>` +
        select(
          "choice",
          "Decision",
          [
            ["", "Select decision"],
            ["signed", "Accept offer"],
            ["declined", "Decline offer"],
          ],
          "",
          "required",
        ) +
        field(
          "signer_name",
          "Signer’s full name",
          "text",
          "",
          "required maxlength=300 autocomplete=off",
        ) +
        field(
          "reference",
          "Signed form reference",
          "text",
          "",
          "required maxlength=140 autocomplete=off",
        ) +
        confirm("I checked the signature and all terms against the original form."),
      (d) =>
        api(path + "decision", {
          ...common(x),
          choice: d.choice,
          signer_name: d.signer_name,
          reference: d.reference,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Record decision",
      true,
    );
  });
  action("mbo-end", (id) => {
    const x = selected(id);
    dialog(
      "Withdraw membership offer",
      note(
        `Offer #${x.id} · ${x.snapshot.household.signer_name} · ${money(x.snapshot.household.price_cents)}. The original signature and history will remain.`,
      ) +
        field("reason", "Reason for withdrawal", "textarea", "", "required maxlength=600") +
        confirm("End this offer and remove it from any active pass."),
      (d) => api(path + "withdraw", { ...common(x), reason: d.reason, confirm: !!d.confirm }),
      "Withdraw offer",
    );
  });
  action("mbo-print", async (id) => {
    const epoch = window.enamelSessionEpoch,
      pid = patientId,
      doc = await api(path + "agreement", common(selected(id)));
    if (epoch !== window.enamelSessionEpoch || patientId !== pid) return;
    const d = doc.terms,
      x = doc.decision;
    paper(
      "Membership agreement",
      `<article class="member-print"><small>Enamel · Fictional membership agreement #${doc.id} · ${esc(d.code)} · v${doc.edition}</small>
    <h2>${esc(d.name)}</h2><p>${esc(labels[doc.status])} · ${esc(dateSpan(doc))} · Decision & activation by ${esc(doc.valid_through)}</p>
    ${facts({ "Responsible person": doc.signer_name, "Total for term": money(doc.total_cents), Payments: timing(doc) })}
    ${doc.status === "void" ? "<p>Voided agreement. The original fee was offset in full. The schedule below is historical.</p>" : doc.status === "ended" ? "<p>Benefits ended. Original terms and due dates are shown below.</p>" : ""}${membershipList(doc.members)}${displayTerms(d)}
    <h3>Due dates</h3>${schedule(doc.schedule)}
    <div class="member-signature"><p>A signature records the choice. The practice must activate the term separately. No automatic payments are authorized.</p>
    ${x ? `<h3>${x.choice === "signed" ? "Accepted" : "Declined"}</h3><p>${esc(x.name)} · ${esc(date(x.received))} · ${esc(x.channel)}</p>` : `<p>My choice &nbsp; ◯ Accept &nbsp;&nbsp; ◯ Decline</p><p>Signature __________________________________ &nbsp; Date ________________</p>`}</div></article>`,
    );
  });
})();

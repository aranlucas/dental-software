"use strict";
(() => {
  const {
    role,
    section,
    remote,
    button: b,
    go,
    action,
    actions,
    select,
    confirm,
    facts,
    dialog,
    notice,
    note,
    requestId,
    cents,
    summary,
  } = workspace;
  const tabName = "Outside payments",
    path = "installments/";
  const read = () => role("admin", "billing", "read_only"),
    edit = () => role("admin", "billing");
  const statuses = {
    ready: "Ready",
    household: "Check guarantor",
    declined: "Declined",
    paid: "Paid in full",
    hold: "On hold",
    inactive: "No current authorization",
    expired: "Expired",
    outside: "Outside balance",
    interest: "Review interest",
    credit: "Unapplied credit",
    future: "Upcoming",
    limit: "Over limit",
    closed: "Closed",
  };
  const categories = {
    all: "All schedules",
    ready: "Ready to reconcile",
    declined: "Unresolved declines",
    other: "Review required",
    inactive: "Not enrolled",
    future: "Upcoming",
    paid: "Paid in full",
    closed: "Closed with history",
  };
  const reasons = {
    declined: "Declined",
    insufficient: "Insufficient funds",
    expired: "Expired method",
    unavailable: "Processor unavailable",
    other: "Other",
  };
  const resolutions = {
    updated: "Outside method updated",
    other_method: "Different payment arranged · pause authorization",
    canceled: "Arrangement canceled · revoke authorization",
    contacted: "Follow-up completed",
  };
  const actionsByKind = {
    enroll: "Record authorization",
    pause: "Pause",
    resume: "Resume",
    revoke: "Revoke",
  };
  const method = (k) => (k === "card" ? "Card" : "EFT");
  let data,
    query = { scope: "all", search: "" };
  window.addEventListener("enamel-logout", () => {
    data = null;
    query = { scope: "all", search: "" };
  });
  const fields = (r) => ({ patient_id: r.patient_id, plan_id: r.plan_id, digest: r.digest });
  const enrolled = (r) => r.history.find((x) => x.id === r.mandate_id);
  const period = (r) =>
    r.due ? (r.number ? `Installment ${r.number}` : "Down payment") : "Paid in full";
  const code = (k, label) =>
    field(
      k,
      label,
      "text",
      "",
      'required autocomplete=off maxlength=36 minlength=4 pattern="[A-Za-z0-9_\\-]+"',
    );
  function current(id) {
    const r = data?.rows.find((r) => r.plan_id === Number(id));
    if (!r || !$("#op-page")) throw Error("Refresh the active plans.");
    return r;
  }
  const history = (r) => {
    const entries = r.history;
    return `<details><summary>History · ${entries.length}</summary>${
      entries
        .map(
          (
            x,
          ) => `<div class="work-event"><b>${esc(x.action ? actionsByKind[x.action] : x.status === "resolved" ? resolutions[x.resolution] : x.status === "paid" ? "Payment recorded" : reasons[x.reason])}</b>
    <span>${x.reference ? esc(x.reference) : ""}</span>
    <small>${esc(date(x.created_at))} · ${esc(x.recorded_by.name)}</small>
    ${x.action ? `<p>${method(x.method)} · Limit ${money(x.limit_cents)} · Through ${esc(x.through)}</p>` : ""}${x.amount_cents ? `<p>${x.number ? `Installment ${x.number}` : "Down payment"} · ${money(x.amount_cents)} · ${x.family_receipt_id ? `Receipt #${x.family_receipt_id} · Ledger #${x.payment_id}` : "No money recorded"}</p>` : ""}</div>`,
        )
        .join("") || notice("No outside activity recorded.")
    }</details>`;
  };
  function buttons(r) {
    const m = enrolled(r),
      live = m && m.status !== "revoked";
    return actions(
      edit() && r.pending ? b("Resolve decline", `op-resolve:${r.plan_id}`, "") : "",
      edit() && r.state === "ready" ? b("Record result", `op-result:${r.plan_id}`, "") : "",
      edit() && r.can_enroll && (!live || r.expired)
        ? b("Record authorization", `op-change:${r.plan_id}:enroll`)
        : "",
      edit() && live && r.status === "active" && !r.expired && m.status === "active"
        ? b("Pause", `op-change:${r.plan_id}:pause`)
        : "",
      edit() && live && !r.expired && m.status === "paused" && r.can_enroll
        ? b("Resume", `op-change:${r.plan_id}:resume`)
        : "",
      edit() && live ? b("Revoke", `op-change:${r.plan_id}:revoke`) : "",
      b("View plan", `op-plan:${r.plan_id}`),
    );
  }
  function record(r) {
    const m = enrolled(r),
      last = r.history.find((x) => x.id === r.last_id);
    return `<div class="op-item"><div class="op-line"><div><strong>${esc(r.patient_name)}</strong><small>${esc(r.title)} · Plan #${r.plan_id} · Responsible person ${esc(r.guarantor)}</small></div>${badge(statuses[r.state])}</div>
    ${facts({ "First outstanding": r.due ? `${period(r)} · ${r.due}` : "None", "Installment balance": money(r.amount_cents), "Total due": money(r.due_cents), Authorization: m ? `${method(m.method)} · ${m.reference} · ${m.status}` : "None", "Limit per installment": m ? money(m.limit_cents) : null, Through: m?.through, "Last result": last ? (last.resolution ? resolutions[last.resolution] : `${last.reference} · ${last.status}`) : null })}
    <p>${esc(r.note)}</p>${buttons(r)}${history(r)}</div>`;
  }
  function filtered() {
    const q = query.search.toLowerCase().trim();
    const list = data.rows.filter((r) => {
      if (
        q &&
        ![r.patient_name, r.title, r.guarantor, `#${r.plan_id}`, enrolled(r)?.reference].some((x) =>
          x?.toLowerCase().includes(q),
        )
      )
        return false;
      if (query.scope === "declined") return r.pending;
      if (query.scope === "other")
        return !["ready", "inactive", "future", "paid", "closed"].includes(r.state);
      return query.scope === "all" || r.state === query.scope;
    });
    return panel(
      `Plans · ${list.length}`,
      `<div class="body">${list.map(record).join("") || notice("No plans match these filters.")}</div>`,
    );
  }
  function draw(x) {
    data = x;
    const ready = x.rows.filter((r) => r.state === "ready");
    return `<div id="op-page">${toolbar(tabName, `Outside authorizations and recorded results · ${esc(x.today)}`, actions(b("Refresh", "refresh"), b("Plan manager", "jump:Finance:0:Plan manager"), edit() ? b("Open worksheets", "jump:Finance:0:Payment worksheets") : ""))}
   ${summary([
     ["Ready", ready.length, "First outstanding installment"],
     [
       "Ready amount",
       money(ready.reduce((n, r) => n + r.amount_cents, 0)),
       "Awaiting reconciliation",
     ],
     ["Declines", x.rows.filter((r) => r.pending).length, "Awaiting resolution"],
     [
       "Authorized",
       x.rows.filter((r) => r.authorization === "active" && !r.expired && r.status === "active")
         .length,
       "Current agreement on file",
     ],
   ])}
   ${notice("Record only fictional results confirmed outside the app. No charge is initiated. Never enter card, bank or access details.")}
   <form class="rcm-filters" id="op-filter">${field("search", "Patient, plan or reference", "search", query.search)}${select("scope", "Queue", Object.entries(categories), query.scope)}<button type="submit">Apply filters</button></form>
   <div id="op-results">${filtered()}</div></div>`;
  }
  section(
    "Finance",
    "Checkout",
    tabName,
    () => {
      data = null;
      return remote(path + "list", draw);
    },
    read,
  );
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "op-filter") return;
    e.preventDefault();
    query = Object.fromEntries(new FormData(e.target));
    $("#op-results").innerHTML = filtered();
  });
  action("op-plan", async (id) => {
    const r = current(id);
    go("Account", "Financing", r.patient_id);
    await openPaymentPlan(r.plan_id);
  });
  action("op-change", (id, kind) => {
    const r = current(id),
      enroll = kind === "enroll",
      title = actionsByKind[kind],
      key = requestId();
    dialog(
      title,
      note(
        `${r.patient_name} · Plan #${id} · Responsible person ${r.guarantor}. Record the state of an outside authorization. This action sends no instructions to a processor.`,
      ) +
        (enroll
          ? select("method", "Outside method", [
              ["card", "Card"],
              ["eft", "EFT"],
            ]) +
            code("reference", "Authorization reference") +
            field("through", "Valid through", "date", "", `required min="${data.today}"`) +
            field(
              "limit",
              "Limit per installment ($)",
              "number",
              "",
              "required min=0.01 max=1000000 step=0.01",
            ) +
            note(
              "Use a fictional document reference with a letter and no more than nine digits. Never enter a card number, bank details or access token.",
            )
          : note(
              `Reference ${enrolled(r).reference} · ${method(enrolled(r).method)} · ${money(enrolled(r).limit_cents)} per installment.`,
            )) +
        confirm(
          enroll
            ? "I verified the responsible person’s authorization and the limit against a separate record."
            : "I verified this change outside Enamel and will record it here.",
        ),
      (d) =>
        api(path + "mandate", {
          ...fields(r),
          action: kind,
          request_id: key,
          confirm: !!d.confirm,
          ...(enroll
            ? {
                reference: d.reference,
                method: d.method,
                through: d.through,
                limit_cents: cents(d.limit),
              }
            : {}),
        }),
      title,
    );
  });
  action("op-result", (id) => {
    const r = current(id),
      key = requestId(),
      epoch = window.enamelSessionEpoch;
    let prepared = null,
      version = 0;
    dialog(
      "Record outside result",
      note(
        `${r.patient_name} · Plan #${id} · ${period(r)} · ${money(r.amount_cents)} due ${r.due}. Only enter a confirmed result. No payment is sent.`,
      ) +
        `<div id="op-choice" class="wide">${select(
          "outcome",
          "Outside outcome",
          [
            ["", "Select outcome"],
            ["paid", "Payment received"],
            ["declined", "Declined"],
          ],
          "",
          "required",
        )}${select("reason", "Reason", [["", "Choose reason"], ...Object.entries(reasons)], "", "required")}${code("reference", "Transaction reference")}${field("received_on", "Result date", "date", data.today, `required min="${r.due}" max="${data.today}"`)}${field("amount", "Confirmed amount ($)", "number", "", "min=0.01 max=1000000 step=0.01 required")}</div>
    <div class="wide"><button type="button" id="op-preview" class="secondary">Review result</button></div>
    <div id="op-summary" class="wide" aria-live="polite"></div>`,
      (d) => {
        if (!prepared || !d.confirm) throw Error("Review and confirm the current outcome.");
        return api(path + "record", { ...prepared, request_id: key, confirm: true });
      },
      "Save result",
      true,
    );
    const box = $("#op-choice"),
      form = $("#form"),
      out = $("#op-summary");
    const clear = () => {
      prepared = null;
      version++;
      out.replaceChildren();
      $("#form-error").textContent = "";
      const why = form.elements.reason;
      why.disabled = why.parentElement.hidden = form.elements.outcome.value !== "declined";
    };
    clear();
    box.addEventListener("input", clear);
    box.addEventListener("change", clear);
    $("#op-preview").addEventListener("click", async (e) => {
      clear();
      if (!form.reportValidity()) return;
      const btn = e.currentTarget,
        n = version;
      const valid = () =>
        n === version &&
        epoch === window.enamelSessionEpoch &&
        out.isConnected &&
        $("#dialog").open;
      btn.disabled = true;
      try {
        const d = Object.fromEntries(new FormData(form));
        const selection = {
          ...fields(r),
          outcome: d.outcome,
          reason: d.reason || null,
          reference: d.reference,
          received_on: d.received_on,
          amount_cents: cents(d.amount),
        };
        const { review: v, digest } = await api(path + "preview", selection);
        if (!valid()) return;
        prepared = { selection, digest };
        out.innerHTML =
          facts({
            Patient: v.patient_name,
            Result: v.status === "paid" ? "Payment received" : reasons[v.reason],
            Reference: v.reference,
            "Post to ledger": money(v.posted_cents),
            "Remaining on plan": money(v.remaining_cents),
            "Applies to": v.allocations
              ?.map((c) => `#${c.charge_id} · ${money(c.amount_cents)}`)
              .join(", "),
          }) +
          confirm(
            v.status === "paid"
              ? "I verified receipt and checked for prior entries. Record this payment once."
              : "I verified the decline. No payment will be posted.",
          );
        out.scrollIntoView({ block: "nearest" });
      } catch (err) {
        if (valid()) $("#form-error").textContent = err.message;
      } finally {
        btn.disabled = false;
      }
    });
    $("#dialog").addEventListener(
      "close",
      () => {
        version++;
        prepared = null;
        box.replaceChildren();
        out.replaceChildren();
      },
      { once: true },
    );
  });
  action("op-resolve", (id) => {
    const r = current(id),
      last = r.history.find((x) => x.id === r.last_id),
      key = requestId();
    dialog(
      "Resolve declined payment",
      note(
        `${r.patient_name} · ${last.reference} · ${reasons[last.reason]} · ${money(last.amount_cents)}. Recording the outcome creates no payment and makes no retry.`,
      ) +
        select(
          "resolution",
          "Resolution",
          [["", "Choose outcome"], ...Object.entries(resolutions)],
          "",
          "required",
        ) +
        confirm("I reviewed the failed attempt and the follow-up outcome."),
      (d) =>
        api(path + "resolve", {
          ...fields(r),
          resolution: d.resolution,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Resolve decline",
    );
  });
})();

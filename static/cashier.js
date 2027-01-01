"use strict";
(() => {
  const {
    role,
    section,
    addTab,
    button: b,
    action,
    dialog,
    select,
    notice,
    facts,
    paper,
    cents,
    requestId,
    download,
    events,
  } = workspace;
  const visible = () => role("admin", "billing", "read_only");
  const writer = () => role("admin", "billing");
  const rows = (k) => state[k] || [];
  const byId = (k, id) => rows(k).find((i) => i.id === Number(id));
  const sum = (list, key = "amount_cents") => list.reduce((n, r) => n + r[key], 0);
  const relatedTo = (k, id) => rows(k).filter((r) => r.patient_id === Number(id));
  const ledger = (pid) => relatedTo("ledger", pid);
  const amount = (n) => (n / 100).toFixed(2);
  const balance = (pid) => sum(ledger(pid));
  const memberHead = (p) => p.guarantor_id || p.id;
  const members = (p) => rows("patients").filter((i) => memberHead(i) === memberHead(p));
  const today = () => localDate();
  const check = (key, label, extra = "") =>
    `<label class="work-check"><input name="${esc(key)}" type="checkbox" ${extra}>${esc(label)}</label>`;
  const note = (m) => `<div class="wide">${notice(m)}</div>`;
  const dollars = (key, label, value = "", extra = "") =>
    field(key, esc(label), "number", value, `min="0" max="1000000" step="0.01" ${extra}`);
  const paymentMethods = [
    ["cash", "Cash"],
    ["check", "Check"],
    ["card", "Card · already processed"],
    ["eft", "Electronic transfer"],
    ["other", "Other"],
  ];
  const openAccount = (id) => b("Account", `jump:Account:${id}`);
  const outstanding = (p, sign = 1) => {
    const used = new Map();
    for (const a of relatedTo("allocations", p.id)) {
      if (a.status === "reversed") continue;
      const id = sign > 0 ? a.charge_id : a.credit_id;
      used.set(id, (used.get(id) || 0) + a.amount_cents);
    }
    return ledger(p.id)
      .filter((l) => l.amount_cents * sign > 0 && l.kind !== "refund")
      .map((l) => ({ ...l, available: Math.abs(l.amount_cents) - (used.get(l.id) || 0) }))
      .filter((l) => l.available > 0)
      .sort(
        (a, b) =>
          (a.aging_date || a.service_date || "").localeCompare(
            b.aging_date || b.service_date || "",
          ) || a.id - b.id,
      );
  };
  const shareable = (p) =>
    balance(p.id) < 0
      ? outstanding(p, -1).filter(
          (l) =>
            !l.claim_id &&
            (l.kind === "payment" ||
              l.kind === "opening" ||
              l.opening_adjustment_id ||
              l.transfer_id),
        )
      : [];
  const dueCard = (title, value, sub) =>
    `<div><small>${esc(title)}</small><b>${esc(value)}</b><span>${esc(sub)}</span></div>`;
  let preview = null,
    checkoutPid = 0,
    selected = new Set(),
    statusFilter = "due",
    minDue = 0,
    hideRecent = true,
    minAge = 0,
    skipActive = false,
    activeOnly = true,
    find = "";
  window.addEventListener("enamel-logout", () => {
    preview = null;
    checkoutPid = 0;
    selected.clear();
    statusFilter = "due";
    minDue = 0;
    hideRecent = true;
    minAge = 0;
    skipActive = false;
    activeOnly = true;
    find = "";
  });
  function receiptContent(r) {
    return (
      facts({
        Payer: r.paid_by,
        Method: r.method,
        Reference: r.reference || "—",
        "Date received": r.received_on,
        "Total paid": money(r.amount_cents),
        "Left unapplied": money(r.unallocated_cents),
      }) +
      r.splits
        .map(
          (item) =>
            `<div class="rcm-balance"><strong>${esc(item.name)} · ${money(item.amount_cents)}</strong><span>Balance ${money(item.balance_before_cents)} → ${money(item.balance_after_cents)}</span></div>` +
            (item.allocations.length
              ? table(
                  ["Date", "Charge", "Open before", "Applied"],
                  item.allocations.map((l) =>
                    row([
                      esc(l.service_date),
                      esc(l.description),
                      money(l.open_cents),
                      money(l.amount_cents),
                    ]),
                  ),
                )
              : "") +
            (item.unallocated_cents
              ? `<p>${money(item.unallocated_cents)} retained as unapplied credit.</p>`
              : ""),
        )
        .join("")
    );
  }
  function familyList(group) {
    const receipts = rows("family_receipts")
      .filter((r) => r.patient_id === memberHead(group[0]))
      .slice()
      .reverse();
    const transfers = rows("credit_transfers")
      .filter((r) => r.patient_id === memberHead(group[0]))
      .slice()
      .reverse();
    return (
      panel(
        "Family accounts",
        table(
          ["Patient", "Open charges", "Unapplied", "Balance", ""],
          group.map((p) => {
            const head = p.id === memberHead(p);
            return row([
              `${person(p)}<small>${head ? "Guarantor" : "Family member"}</small>`,
              money(sum(outstanding(p), "available")),
              money(sum(outstanding(p, -1), "available")),
              `<b>${money(balance(p.id))}</b>`,
              `<div class="actions">${openAccount(p.id)}${writer() && group.length > 1 && shareable(p).length ? b("Move credit", `cash-transfer:${p.id}`) : ""}</div>`,
            ]);
          }),
        ),
      ) +
      panel(
        "Payment receipts",
        receipts.length
          ? table(
              ["Date", "Paid by", "Method", "Total", ""],
              receipts.map((r) =>
                row([
                  esc(r.review.received_on),
                  esc(r.review.paid_by),
                  esc(r.review.method),
                  money(r.review.amount_cents),
                  b(`Receipt #${r.id}`, `cash-receipt:${r.id}`),
                ]),
              ),
            )
          : notice(
              "New family receipts will appear here. The patient account includes all ledger history.",
            ),
      ) +
      (transfers.length
        ? panel(
            "Credit transfers",
            table(
              ["Date", "From", "To", "Amount", "Reason"],
              transfers.map((t) =>
                row([
                  esc(date(t.created_at)),
                  esc(t.from),
                  esc(t.to),
                  money(t.request.amount_cents),
                  esc(t.request.reason),
                ]),
              ),
            ),
          )
        : "")
    );
  }
  function checkout() {
    const p = current();
    if (!p) return notice("Select a patient to review family accounts.");
    const group = members(p),
      head = patient(memberHead(p)),
      net = group.reduce((n, i) => n + balance(i.id), 0);
    const ready = preview && checkoutPid === p.id;
    return (
      toolbar(
        "Family checkout",
        `Guarantor · ${esc(head.name)} · ${group.length} ${group.length === 1 ? "account" : "accounts"}`,
        b("Refresh", "refresh") +
          (writer() && !ready
            ? b("Visit statement", "wo-open") + b("Record payment", "cash-entry", "")
            : ""),
      ) +
      (ready
        ? panel(
            "Check the payment split",
            `<div class="body">${notice("Review only. No ledger entries have been added.")}${receiptContent(preview.review)}<div class="actions">${b("Discard", "cash-cancel")}${b("Edit split", "cash-edit")}${b("Confirm payment", "cash-confirm", "")}</div></div>`,
          )
        : `<div class="cash-balance"><div><small>Net family balance</small><strong>${money(net)}</strong></div><div><small>Patient balances due</small><b>${money(group.reduce((n, i) => n + Math.max(0, balance(i.id)), 0))}</b></div><div><small>Family credits</small><b>${money(group.reduce((n, i) => n + Math.max(0, -balance(i.id)), 0))}</b></div></div>`) +
      familyList(group)
    );
  }
  addTab("Finance", '<path d="M3 7h18v12H3zM6 7V4h12v3M3 11h18M7 15h4"/>', checkout, visible);
  section("Account", "Ledger & insurance", "Checkout", checkout, visible);
  action("cash-receipt", (id) => {
    const r = byId("family_receipts", id);
    paper(
      `Payment receipt #${r.id}`,
      `<article><small>enamel · Fictional practice</small><h2>Payment receipt #${r.id}</h2>${receiptContent(r.review)}<p>Recorded by ${esc(r.recorded_by?.name)} · ${esc(date(r.created_at))}</p></article>`,
      b("Export JSON", `cash-export-receipt:${id}`),
    );
  });
  action("cash-export-receipt", (id) => download(`receipt-${id}`, byId("family_receipts", id)));
  function takePayment(original = null) {
    const selected = current(),
      group = members(selected),
      head = patient(memberHead(selected)),
      epoch = window.enamelSessionEpoch;
    const request = original || {
      request_id: requestId(),
      paid_by: head.name,
      method: "cash",
      reference: "",
      received_on: today(),
      amount_cents: Math.max(0, balance(selected.id)),
      splits: [],
    };
    const charges = new Map(group.map((p) => [p.id, outstanding(p)]));
    dialog(
      `Record payment · ${head.name}`,
      field("paid_by", "Paid by", "text", request.paid_by, "required maxlength=200") +
        select("method", "Payment method", paymentMethods, request.method) +
        field(
          "received_on",
          "Received on",
          "date",
          request.received_on,
          `required max="${today()}"`,
        ) +
        field("reference", "Receipt reference", "text", request.reference, "maxlength=100") +
        dollars(
          "amount",
          "Payment total ($)",
          request.amount_cents ? amount(request.amount_cents) : "",
          "required",
        ) +
        `<div class="cash-helper"><p id="cash-delta" role="status"></p>${b("Fill balances", "cash-fill")}</div>` +
        group
          .map((p) => {
            const prev = request.splits.find((s) => s.patient_id === p.id);
            const initial =
              prev?.amount_cents ||
              (!original && selected.id === p.id ? Math.max(0, balance(p.id)) : 0);
            return `<fieldset class="cash-split wide" data-member="${p.id}"><legend>${esc(p.name)} · Balance ${money(balance(p.id))}</legend>
        <div>${dollars(`part_${p.id}`, `${p.name} payment ($)`, initial ? amount(initial) : "")}${select(
          `mode_${p.id}`,
          "Apply to",
          [
            ["oldest", "Oldest charges first"],
            ["manual", "Select charges"],
            ["unallocated", "Leave as credit"],
          ],
          prev?.mode || "oldest",
        )}</div>
        <div class="cash-charges" hidden>${
          charges
            .get(p.id)
            .map((l) => {
              const applied = prev?.allocations?.find((a) => a.charge_id === l.id)?.amount_cents;
              return dollars(
                `line_${l.id}`,
                `#${l.id} · ${l.description} · open ${money(l.available)}`,
                applied ? amount(applied) : "",
              );
            })
            .join("") || notice("No open charges. Choose unapplied credit.")
        }</div></fieldset>`;
          })
          .join("") +
        note(
          "Record a payment already received. For a card, check or transfer enter a short receipt reference. Never enter card or bank details.",
        ),
      async (d) => {
        const splits = group
          .map((p) => ({
            patient_id: p.id,
            amount_cents: cents(d[`part_${p.id}`] || "0"),
            mode: d[`mode_${p.id}`],
            allocations:
              d[`mode_${p.id}`] === "manual"
                ? charges
                    .get(p.id)
                    .filter((l) => Number(d[`line_${l.id}`]) > 0)
                    .map((l) => ({ charge_id: l.id, amount_cents: cents(d[`line_${l.id}`]) }))
                : [],
          }))
          .filter((s) => s.amount_cents > 0);
        const body = {
          request_id: request.request_id,
          paid_by: d.paid_by,
          method: d.method,
          reference: d.reference,
          received_on: d.received_on,
          amount_cents: cents(d.amount),
          guarantor_id: head.id,
          splits,
        };
        const review = await api("cashier/checkout/preview", body);
        if (epoch === window.enamelSessionEpoch && patientId === selected.id) {
          checkoutPid = patientId;
          preview = { request: body, review };
          render();
        }
        return { skipReload: true };
      },
      "Review payment",
      true,
    );
    const form = $("#form"),
      fieldBy = (n) => form.elements.namedItem(n);
    function update() {
      for (const p of group) {
        const box = $(`#fields [data-member="${p.id}"] .cash-charges`);
        box.hidden = fieldBy(`mode_${p.id}`).value !== "manual";
        for (const input of box.querySelectorAll("input")) input.disabled = box.hidden;
      }
      const paid = Math.round(Number(fieldBy("amount").value) * 100);
      const split = group.reduce(
        (n, p) => n + Math.round(Number(fieldBy(`part_${p.id}`).value) * 100),
        0,
      );
      $("#cash-delta").textContent =
        paid === split && paid ? "Split matches payment" : `${money(paid - split)} left to assign`;
      fieldBy("reference").required = ["card", "check", "eft"].includes(fieldBy("method").value);
    }
    $("#fields").oninput = (e) => {
      if (group.length === 1 && e.target.name === "amount")
        fieldBy(`part_${group[0].id}`).value = e.target.value;
      update();
    };
    $("#dialog").addEventListener(
      "close",
      () => {
        $("#fields").oninput = null;
      },
      { once: true },
    );
    update();
  }
  action("cash-fill", () => {
    let total = 0;
    for (const el of document.querySelectorAll("#fields [data-member]")) {
      const due = Math.max(0, balance(Number(el.dataset.member)));
      total += due;
      el.querySelector('[name^="part_"]').value = amount(due);
      el.querySelector("select").value = "oldest";
    }
    const input = $("#fields [name=amount]");
    input.value = amount(total);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  action("cash-entry", () => takePayment());
  action("cash-edit", () => takePayment(preview.request));
  action("cash-cancel", () => {
    preview = null;
    render();
  });
  action("cash-confirm", () => {
    const reviewed = preview;
    dialog(
      "Post family payment",
      note(
        `${money(reviewed.review.amount_cents)} · ${reviewed.review.method} · ${reviewed.review.paid_by}. Posted entries are permanent.`,
      ) + check("confirm", "I verified the payment, accounts and allocation.", "required"),
      async (d) => {
        await api("cashier/checkout", { ...reviewed, confirm: !!d.confirm });
        preview = null;
      },
      "Post payment",
    );
  });
  action("cash-transfer", (id) => {
    const source = patient(id),
      credits = shareable(source),
      key = requestId();
    dialog(
      `Move credit · ${source.name}`,
      note(
        `${money(-balance(source.id))} in net credit. Moving a credit records two offsetting adjustments. The recipient can apply the incoming credit to charges.`,
      ) +
        select(
          "credit_id",
          "Available payment",
          credits.map((i) => [i.id, `#${i.id} · ${i.service_date} · ${money(i.available)}`]),
        ) +
        select(
          "target",
          "Transfer to",
          members(source)
            .filter((i) => i.id !== source.id)
            .map((p) => [p.id, `${p.name} · ${money(balance(p.id))}`]),
        ) +
        dollars("amount", "Transfer amount ($)", "", "required") +
        field("reason", "Reason for transfer", "textarea", "", "required maxlength=2000") +
        check("confirm", "I’ve verified both accounts and the amount.", "required"),
      (d) =>
        api("cashier/transfer", {
          from_id: source.id,
          to_id: Number(d.target),
          credit_id: Number(d.credit_id),
          guarantor_id: memberHead(source),
          amount_cents: cents(d.amount),
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Transfer credit",
    );
  });
  const last = (kind, pid) => rows(kind).findLast((r) => r.patient_id === pid);
  const age = (s) =>
    Math.max(0, Math.trunc((Date.parse(today()) - Date.parse(s?.slice(0, 10))) / 86400000));
  function receivables() {
    const entries = rows("patients").map((p) => {
      const event = last("collection_events", p.id),
        entry = last("ledger", p.id),
        statement = last("statements", p.id);
      const open = outstanding(p),
        oldest = open[0]?.aging_date || open[0]?.service_date;
      const due = balance(p.id),
        days = oldest && due > 0 ? age(oldest) : 0;
      const recent = statement && age(statement.as_of) < 28;
      const same =
        statement &&
        statement.as_of === today() &&
        statement.account?.ledger?.at(-1)?.id === entry?.id;
      const plans = relatedTo("payment_plans", p.id).filter((s) => s.status === "active");
      const payer = relatedTo("claims", p.id).filter((c) =>
        ["submitted", "ready", "draft"].includes(c.status),
      );
      return {
        p,
        due,
        days,
        event,
        entry,
        statement,
        recent,
        same,
        plans: plans.length,
        payer: sum(payer, "total_cents"),
      };
    });
    return entries
      .filter((i) => i.due || i.event || i.statement)
      .sort((a, b) => b.days - a.days || b.due - a.due);
  }
  function accountFlags(i) {
    return [
      i.event?.hold ? badge("Statement hold") : "",
      i.plans ? badge("Payment plan") : "",
      i.payer ? badge(`Open claims · ${money(i.payer)}`) : "",
    ].join(" ");
  }
  function collectionFilter(i) {
    switch (statusFilter) {
      case "all":
        return true;
      case "hold":
        return i.event?.hold;
      case "promise":
        return i.event?.status === "promised";
      case "follow":
        return i.event?.due_date && i.event.due_date <= today() && i.due > 0;
      case "credit":
        return i.due < 0;
      case "aged":
        return i.days > 30 && i.due > 0;
      case "due":
        return i.due > 0;
      default:
        return false;
    }
  }
  function collections() {
    const list = receivables(),
      due = list.filter((i) => i.due > 0),
      over30 = due.filter((i) => i.days > 30);
    const items = list.filter(
      (i) => collectionFilter(i) && i.p.name.toLowerCase().includes(find.toLowerCase()),
    );
    return (
      toolbar(
        "Collections",
        "Oldest open charge is shown for review. Balances include unapplied credits.",
        b("Refresh", "refresh") + b("Export CSV", "cash-export-collections"),
      ) +
      `<div class="rcm-summary">${dueCard("Patient balances due", money(sum(due, "due")), `${due.length} accounts`)}${dueCard("Over 30 days", over30.length, "Oldest open item")}${dueCard("Follow-up due", due.filter((i) => i.event?.due_date && i.event.due_date <= today()).length, "Accounts with a balance")}${dueCard("On hold", list.filter((i) => i.event?.hold).length, "Excluded from statements")}</div>` +
      panel(
        "Patient balances",
        `<div class="rcm-filters">${select(
          "collection_filter",
          "View accounts",
          [
            ["due", "Balance due"],
            ["aged", "Over 30 days"],
            ["follow", "Follow-up due"],
            ["promise", "Promises"],
            ["credit", "Credits"],
            ["hold", "On hold"],
            ["all", "All activity"],
          ],
          statusFilter,
        )}${field("collection_find", "Find patient", "search", find, 'placeholder="Patient name"')}</div>` +
          (items
            .map((i) => {
              const h = i.event,
                p = i.p;
              return `<div class="cash-case"><details><summary><span>${person(p)}<small>${i.days ? `${i.days} days since oldest open charge` : i.due < 0 ? "Account credit" : "Current"}</small></span><b>${money(i.due)}</b><span>${h ? badge(h.status) : "No contact"}${h?.promise_cents ? ` ${money(h.promise_cents)}` : ""}<small>${h?.due_date ? `Follow up ${esc(h.due_date)}` : ""}</small></span><span>${accountFlags(i)}</span></summary>
           <div class="body">${facts({ Guarantor: patient(memberHead(p))?.name, "Last statement": i.statement?.as_of, Phone: p.phone || p.mobile_phone, "Outstanding claims": money(i.payer) })}
           ${relatedTo("collection_events", p.id)
             .reverse()
             .map(
               (e) =>
                 `<div class="work-event">${badge(e.status)} ${esc(date(e.created_at))} · ${esc(e.recorded_by?.name)} · ${money(e.balance_cents)}${e.promise_cents ? ` · Promised ${money(e.promise_cents)}` : ""}<p>${esc(e.note)}</p></div>`,
             )
             .join("")}
           ${openAccount(p.id)}</div></details>
           <div class="actions">${writer() ? b("Follow up", `cash-contact:${p.id}`) : ""}${b("Checkout", `jump:Finance:${p.id}`)}</div></div>`;
            })
            .join("") || notice("No accounts match the current filters.")),
      )
    );
  }
  section("Finance", "Checkout", "Collections", collections);
  action("cash-export-collections", () =>
    download(
      `collections-${today()}`,
      [
        [
          "Patient ID",
          "Patient",
          "Balance (USD)",
          "Oldest open (days)",
          "Next contact",
          "Status",
          "Hold",
          "Open claims (USD)",
        ],
        ...receivables()
          .filter((i) => collectionFilter(i) && i.p.name.toLowerCase().includes(find.toLowerCase()))
          .map((i) => [
            i.p.id,
            i.p.name,
            i.due / 100,
            i.days,
            i.event?.due_date,
            i.event?.status,
            i.event?.hold ? "Yes" : "No",
            i.payer / 100,
          ]),
      ],
      "csv",
    ),
  );
  action("cash-contact", (id) => {
    const p = patient(id),
      prior = last("collection_events", p.id),
      bal = balance(p.id),
      key = requestId();
    dialog(
      `Balance follow-up · ${p.name}`,
      note(
        `Current balance ${money(bal)}. Follow-up notes are visible to billing staff. Assigning a date adds a task with no payment details.`,
      ) +
        select("status", "Outcome", [
          ["contacted", "Contact recorded"],
          ...(bal > 0 ? [["promised", "Payment promised"]] : [["resolved", "Balance resolved"]]),
          ...(prior?.hold
            ? [["released", "Release statement hold"]]
            : [["hold", "Hold statements"]]),
        ]) +
        dollars("promise", "Promised amount ($)", "", "required") +
        field("due_date", "Follow-up date", "date", "", `min="${today()}"`) +
        select("owner", "Task owner", [
          ["", "No assignment"],
          ...rows("team")
            .filter((i) => ["billing", "admin"].includes(i.role))
            .map((i) => [i.id, i.name]),
        ]) +
        field("note", "Billing note", "textarea", "", "required maxlength=4000"),
      (d) =>
        api("cashier/collections", {
          patient_id: p.id,
          request_id: key,
          last_id: prior?.id ?? null,
          expected_balance_cents: bal,
          status: d.status,
          assignee_id: Number(d.owner) || null,
          promise_cents: d.status === "promised" ? cents(d.promise) : null,
          due_date: d.due_date || "",
          note: d.note,
        }),
      "Save follow-up",
      true,
    );
    const outcome = $("#fields [name=status]"),
      promise = $("#fields [name=promise]"),
      dateInput = $("#fields [name=due_date]"),
      owner = $("#fields [name=owner]");
    function update() {
      promise.disabled = outcome.value !== "promised";
      promise.parentElement.hidden = promise.disabled;
      dateInput.required = outcome.value === "promised";
      dateInput.disabled = owner.disabled = outcome.value === "resolved";
    }
    outcome.addEventListener("change", update);
    update();
  });
  function eligible() {
    return receivables().filter(
      (i) =>
        i.due > 0 &&
        i.due >= minDue &&
        i.days >= minAge &&
        (!activeOnly || i.p.status === "active") &&
        !(skipActive && (i.payer || i.plans)) &&
        !i.event?.hold &&
        !i.same &&
        !(hideRecent && i.recent),
    );
  }
  function countRun() {
    const chosen = eligible().filter((i) => selected.has(i.p.id));
    return `${chosen.length} selected · ${money(sum(chosen, "due"))}`;
  }
  function statements() {
    const candidates = eligible(),
      runs = rows("statement_runs").slice().reverse();
    const title = writer() ? b("Prepare statements", "cash-run", "") : "";
    return (
      toolbar(
        "Statement runs",
        "Balances as of today · Held accounts and unchanged statements already prepared today are excluded.",
        b("Refresh", "refresh") + title,
      ) +
      panel(
        "Accounts to review",
        `<div class="rcm-filters">${dollars("minimum_due", "Minimum balance ($)", amount(minDue))}${select(
          "statement_recent",
          "Recent statements",
          [
            ["hide", "Skip last 28 days"],
            ["show", "Include recent statements"],
          ],
          hideRecent ? "hide" : "show",
        )}${select(
          "statement_age",
          "Oldest open charge",
          [
            [0, "Any age"],
            [31, "Over 30 days"],
            [61, "Over 60 days"],
            [91, "Over 90 days"],
          ],
          minAge,
        )}${select(
          "statement_coverage",
          "Plans & open claims",
          [
            ["include", "Include for review"],
            ["skip", "Exclude these accounts"],
          ],
          skipActive ? "skip" : "include",
        )}${select(
          "statement_patient",
          "Patient status",
          [
            ["active", "Active only"],
            ["all", "All statuses"],
          ],
          activeOnly ? "active" : "all",
        )}${writer() ? b("Select eligible", "cash-all") + b("Clear", "cash-none") : ""}</div><div class="rcm-commands"><b id="cash-count">${countRun()}</b></div>` +
          (candidates.length
            ? table(
                ["Patient", "Due", "Previous", "Review", ""],
                candidates.map((i) =>
                  row([
                    `${writer() ? `<label class="cash-pick"><input type="checkbox" data-statement="${i.p.id}" ${selected.has(i.p.id) ? "checked" : ""}>${esc(i.p.name)}</label>` : esc(i.p.name)}`,
                    money(i.due),
                    esc(i.statement?.as_of || "None"),
                    accountFlags(i),
                    openAccount(i.p.id),
                  ]),
                ),
              )
            : notice("No eligible accounts. Adjust the filters or review holds in Collections.")),
      ) +
      panel(
        "Run history",
        runs.length
          ? runs
              .map(
                (
                  r,
                ) => `<details class="work-details"><summary>${esc(r.reference)} · ${esc(r.as_of)} · ${r.items.length} accounts · ${money(r.total_cents)} ${badge(r.status)}</summary>
       ${table(
         ["Statement", "Patient", "Balance"],
         r.items.map((i) => row([`#${i.statement_id}`, esc(i.name), money(i.balance_cents)])),
       )}${events(r)}
       <div class="actions">${b("Print preview", `cash-run-print:${r.id}`)}${b("Export run", `cash-run-export:${r.id}`)}${writer() && ["prepared", "printed"].includes(r.status) ? b("Record delivery", `cash-run-status:${r.id}`) : ""}</div></details>`,
              )
              .join("")
          : notice(
              "Prepared statement runs appear here. Each statement remains available on the patient account.",
            ),
      )
    );
  }
  section("Finance", "Checkout", "Statements", statements);
  document.addEventListener("input", (e) => {
    if (tab !== "Finance" || e.target.name !== "collection_find") return;
    find = e.target.value;
    const pos = e.target.selectionStart;
    render();
    const el = $("#content [name=collection_find]");
    if (el) {
      el.focus({ preventScroll: true });
      el.setSelectionRange(pos, pos);
    }
  });
  document.addEventListener("change", (e) => {
    if (tab !== "Finance") return;
    const el = e.target;
    if (el.matches("[data-statement]")) {
      const id = Number(el.dataset.statement);
      if (el.checked) selected.add(id);
      else selected.delete(id);
      $("#cash-count").textContent = countRun();
      return;
    }
    if (el.name === "collection_filter") statusFilter = el.value;
    else if (el.name === "minimum_due") {
      try {
        minDue = cents(el.value || "0");
      } catch (err) {
        notify(err);
        return;
      }
    } else if (el.name === "statement_recent") hideRecent = el.value === "hide";
    else if (el.name === "statement_age") minAge = Number(el.value);
    else if (el.name === "statement_coverage") skipActive = el.value === "skip";
    else if (el.name === "statement_patient") activeOnly = el.value === "active";
    else return;
    selected.clear();
    render();
  });
  action("cash-all", () => {
    selected = new Set(eligible().map((i) => i.p.id));
    render();
  });
  action("cash-none", () => {
    selected.clear();
    render();
  });
  action("cash-run", () => {
    const chosen = eligible().filter((i) => selected.has(i.p.id)),
      key = requestId(),
      day = today();
    if (!chosen.length) throw Error("Select at least one account first.");
    dialog(
      "Prepare statements",
      note(
        `${countRun()} · ${day}. Each snapshot is saved in the patient's account. Nothing will be sent.`,
      ) +
        `<div class="wide">${table(
          ["Recipient", "Balance", "Review"],
          chosen.map((i) => row([esc(i.p.name), money(i.due), accountFlags(i)])),
        )}</div>` +
        field(
          "reference",
          "Run reference",
          "text",
          `Statements ${day} · ${rows("statement_runs").length + 1}`,
          "required maxlength=150",
        ) +
        check("review", "I reviewed claims, payment plans and the selected balances.", "required"),
      async (d) => {
        await api("cashier/statement-runs", {
          request_id: key,
          reference: d.reference,
          as_of: day,
          confirm: !!d.review,
          items: chosen.map((i) => ({
            patient_id: i.p.id,
            balance_cents: i.due,
            last_event_id: i.event?.id ?? null,
            last_statement_id: i.statement?.id ?? null,
            last_entry_id: i.entry.id,
          })),
        });
        selected.clear();
      },
      "Save statements",
      true,
    );
  });
  function printStatement(s) {
    const r = s.recipient,
      a = s.account;
    return `<article><small>enamel · Fictional practice</small><h2>Statement #${s.id}</h2><p>${esc(s.as_of)}</p><h3>${esc(r.name)}</h3><p>${esc([r.address, r.address2, r.city, r.region, r.postal_code].filter(Boolean).join(", "))}</p>
      ${table(
        ["Date", "Activity", "Description", "Amount"],
        a.ledger.map((l) =>
          row([
            esc(l.service_date),
            esc(l.kind),
            esc(
              l.transfer_id
                ? l.amount_cents > 0
                  ? "Family credit transferred"
                  : "Family credit received"
                : l.kind === "refund"
                  ? "Refund of prior payment"
                  : l.description,
            ),
            money(l.amount_cents),
          ]),
        ),
      )}
      <h3>Balance due · ${money(a.net_due_cents)}</h3>${facts({ Current: money(a.net_aging.current_cents), "31–60 days": money(a.net_aging.days_31_60_cents), "61–90 days": money(a.net_aging.days_61_90_cents), "91+ days": money(a.net_aging.days_91_plus_cents) })}</article>`;
  }
  action("cash-run-print", (id) => {
    const r = byId("statement_runs", id);
    paper(
      `Statements · ${r.reference}`,
      r.items.map((i) => printStatement(byId("statements", i.statement_id))).join(""),
    );
  });
  action("cash-run-export", (id) => {
    const r = byId("statement_runs", id);
    return download(`statements-${id}`, {
      run: r,
      statements: r.items.map((i) => byId("statements", i.statement_id)),
    });
  });
  action("cash-run-status", (id) => {
    const r = byId("statement_runs", id);
    dialog(
      `Record delivery · ${r.reference}`,
      note("Record how staff handled the printed statements. This app does not deliver them.") +
        select(
          "status",
          "Action",
          r.status === "printed" ? ["delivered", "retired"] : ["printed", "delivered", "retired"],
        ) +
        field("note", "Delivery details", "textarea", "", "required maxlength=1500"),
      (d) => api(`cashier/statement-runs/${id}/status`, { ...d, revision: r.revision }),
      "Save status",
    );
  });
})();

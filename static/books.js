"use strict";
(() => {
  const {
    role,
    section,
    action,
    dialog,
    button: b,
    requestId,
    select,
    notice,
    facts,
    paper,
    download,
  } = workspace;
  const cents = (input) => workspace.cents(input, 1_000_000_000_000);
  const admin = () => role("admin"),
    write = () => role("admin", "billing");
  const data = (k) => state[k] || [],
    get = (k, id) => data(k).find((i) => i.id === Number(id));
  const sum = (rows, key = "amount_cents") => rows.reduce((n, r) => n + r[key], 0);
  const dollars = (n) => (n / 100).toFixed(2);
  const signed = (txt) => (txt.startsWith("-") ? -cents(txt.slice(1)) : cents(txt));
  const amount = (name, label, value = "", extra = "required") =>
    field(name, label, "number", value, `step="0.01" ${extra}`);
  const note = (m) => `<div class="wide">${notice(m)}</div>`;
  const confirmBox = (label) =>
    `<label class="work-check wide"><input type="checkbox" required name="confirm">${esc(label)}</label>`;
  const metric = (label, value, sub = "") =>
    `<div><small>${esc(label)}</small><b>${esc(value)}</b><span>${esc(sub)}</span></div>`;
  const asOf = () => localDate();
  const bankAccounts = () => [
    ["1000", "1000 · Operating bank"],
    ...data("journal_accounts")
      .filter((a) => a.category === "bank")
      .map((a) => [a.code, `${a.code} · ${a.name}`]),
  ];
  const labelOf = (code) => bankAccounts().find(([k]) => k === code)?.[1] || code;
  const method = (l) => l.payment_method || "other";
  let from = asOf().slice(0, 7) + "-01",
    to = asOf(),
    closeDay = asOf(),
    depositDay = asOf(),
    account = "",
    bank = "1000",
    result = null,
    daily = null,
    tick = 0;
  let picked = new Set();
  window.addEventListener("enamel-logout", () => {
    tick++;
    from = asOf().slice(0, 7) + "-01";
    to = closeDay = depositDay = asOf();
    account = "";
    bank = "1000";
    result = daily = null;
    picked.clear();
  });
  const cover = (title, html) =>
    `<article><small>enamel · Fictional practice</small><h2>${esc(title)}</h2>${html}</article>`;
  function unbanked() {
    const used = new Set(
      data("deposits")
        .filter((i) => i.status === "posted" || i.void_day > depositDay)
        .flatMap((i) => i.lines.map((l) => l.ledger_id)),
    );
    const refs = new Map();
    for (const r of data("remittances"))
      for (const row of r.links)
        if (row.payment_id) refs.set(row.payment_id, `Payer batch #${r.id}`);
    for (const r of data("family_receipts"))
      for (const row of r.entries) refs.set(row.payment_id, `Receipt #${r.id}`);
    return data("ledger")
      .filter(
        (l) =>
          ["payment", "refund"].includes(l.kind) &&
          !used.has(l.id) &&
          (l.service_date || l.created_at.slice(0, 10)) <= depositDay,
      )
      .map((l) => ({
        id: l.id,
        day: l.service_date || l.created_at.slice(0, 10),
        name: patient(l.patient_id)?.name,
        kind: l.kind,
        method: method(l),
        amount_cents: -l.amount_cents,
        group: refs.get(l.id) || `Item #${l.id}`,
        reference: l.payment_reference || l.remittance_reference || "",
      }));
  }
  const chosen = () => unbanked().filter((l) => picked.has(l.id));
  function depositLines(rows) {
    return table(
      ["Ledger", "Patient", "Date", "Method", "Reference", "Net"],
      rows.map((l) =>
        row([
          `#${l.ledger_id || l.id}`,
          esc(l.name),
          esc(l.service_date || l.day),
          esc(l.method),
          esc(l.reference || "—"),
          money(l.amount_cents),
        ]),
      ),
    );
  }
  function depositSummary(r) {
    return (
      facts({
        Bank: labelOf(r.bank),
        "Deposit date": r.day,
        "Net amount": money(r.net_cents),
        Status: r.status,
        "Recorded by": r.recorded_by?.name,
        Note: r.note,
        "Void reason": r.events[0]?.note,
      }) +
      depositLines(r.lines) +
      facts(
        Object.fromEntries(Object.entries(r.methods).map(([k, v]) => [k.toUpperCase(), money(v)])),
      )
    );
  }
  function depositLabel() {
    const lines = chosen();
    return `${lines.length} selected · ${money(sum(lines))}`;
  }
  function deposits() {
    const lines = unbanked(),
      slips = data("deposits").slice().reverse();
    return (
      toolbar(
        "Deposit slips",
        "Select receipts and refunds. A family payment or remittance stays together.",
        b("Refresh", "refresh") + (write() ? b("Prepare deposit", "make-deposit", "") : ""),
      ) +
      panel(
        "Undeposited funds",
        `<div class="rcm-filters">${field("deposit_day", "Deposit date", "date", depositDay, `max="${asOf()}" required`)}${write() ? b("Select all receipts", "deposit-all") + b("Clear", "deposit-none") : ""}</div>
        <div class="rcm-commands"><b id="deposit-count">${depositLabel()}</b><span class="muted">${money(sum(lines))} available through ${esc(depositDay)}</span></div>` +
          (lines.length
            ? table(
                ["Item", "Patient", "Date", "Type", "Method", "Net"],
                lines.map((l) =>
                  row([
                    write()
                      ? `<label class="cash-pick"><input type="checkbox" data-deposit="${l.id}" ${picked.has(l.id) ? "checked" : ""}>${esc(l.group)}</label>`
                      : esc(l.group),
                    esc(l.name),
                    esc(l.day),
                    badge(l.kind),
                    esc(l.method),
                    money(l.amount_cents),
                  ]),
                ),
              )
            : notice("No outstanding receipts or refunds on or before this date.")),
      ) +
      panel(
        "Deposit history",
        slips
          .map(
            (
              r,
            ) => `<details class="work-details"><summary>${esc(r.reference)} · ${esc(r.day)} · ${money(r.net_cents)} ${badge(r.status)}</summary>
         ${depositSummary(r)}<div class="actions">${b("Print slip", `deposit-print:${r.id}`)}${b("Export slip", `deposit-export:${r.id}`)}${admin() && r.status === "posted" && !data("reconciliations").some((a) => a.bank === r.bank && (a.end >= asOf() || a.items.some((i) => i.key === "deposit-" + r.id))) ? b("Void slip", `deposit-void:${r.id}`) : ""}</div></details>`,
          )
          .join("") || notice("Saved deposits appear here."),
      )
    );
  }
  section("Finance", "Checkout", "Deposits", deposits);
  action("deposit-all", () => {
    picked = new Set(unbanked().map((l) => l.id));
    render();
  });
  action("deposit-none", () => {
    picked.clear();
    render();
  });
  action("deposit-print", (id) => {
    const r = get("deposits", id);
    paper("Deposit slip", cover(`Deposit · ${r.reference}`, depositSummary(r)));
  });
  action("deposit-export", (id) => download(`deposit-${id}`, get("deposits", id)));
  action("deposit-void", (id) => {
    const r = get("deposits", id);
    dialog(
      `Void deposit · ${r.reference}`,
      note(
        `${money(r.net_cents)} will return to undeposited funds. A reversal will appear in the books. Patient balances are unchanged.`,
      ) + field("reason", "Reason for void", "textarea", "", "required maxlength=1500"),
      (d) => api(`books/deposits/${id}/void`, { revision: r.revision, reason: d.reason }),
      "Void deposit",
    );
  });
  action("make-deposit", () => {
    const lines = chosen(),
      key = requestId(),
      day = depositDay;
    if (!lines.length) throw Error("Choose at least one payment or refund.");
    dialog(
      "Prepare deposit",
      note(
        `${depositLabel()} · ${day}. Verify the control amount against the bank deposit or settlement record.`,
      ) +
        `<div class="wide">${depositLines(lines)}</div>` +
        field("reference", "Deposit reference", "text", "", "required maxlength=150") +
        select("bank", "Destination", bankAccounts(), bank) +
        amount("control", "Verified deposit total ($)") +
        field("note", "Deposit note", "textarea", "", "maxlength=1500") +
        confirmBox(
          "I verified the amount and selected items. This records a deposit without moving funds.",
        ),
      async (d) => {
        await api("books/deposits", {
          request_id: key,
          reference: d.reference,
          bank: d.bank,
          day,
          ledger_ids: lines.map((l) => l.id),
          expected_cents: signed(d.control),
          note: d.note,
          confirm: !!d.confirm,
        });
        picked.clear();
      },
      "Save deposit",
      true,
    );
  });
  function asyncPanel(type, path, display) {
    const seq = ++tick,
      epoch = window.enamelSessionEpoch;
    setTimeout(async () => {
      const target = $("#books-results");
      if (!target || seq !== tick) return;
      try {
        const res = await fetch(`/api/books/${path}`),
          out = await res.json();
        if (!res.ok) throw Error(out.error || "Review the selected dates.");
        if (!target.isConnected || seq !== tick || epoch !== window.enamelSessionEpoch) return;
        if (type === "day") daily = out;
        else result = out;
        target.innerHTML = display(out);
      } catch (e) {
        if (target.isConnected && seq === tick && epoch === window.enamelSessionEpoch)
          target.innerHTML = notice(e.message);
      }
    }, 0);
    return (
      '<div id="books-results" aria-live="polite">' +
      notice("Preparing the current balances…") +
      "</div>"
    );
  }
  const ranges = () =>
    `<div class="rcm-filters books-range">${field("books_from", "From", "date", from, `required max="${asOf()}"`)}${field("books_to", "Through", "date", to, `required max="${asOf()}"`)}${b("Current month", "books-reset")}</div>`;
  const keys = (rows) => rows.map((i) => `#${i}`).join(", ");
  function dayDetails(s) {
    const summary = [
      ["Service charges", s.charges_cents],
      ["Signed adjustments", s.adjustments_cents],
      ...(s.opening_balance_cents == null ? [] : [["Opening balances", s.opening_balance_cents]]),
      ["Patient payments", s.patient_cents],
      ["Insurance receipts", s.insurance_cents],
      ["Refunds and payer returns", s.refunds_cents],
      ["Net collections", s.net_collections_cents],
      ["Change in patient balances", s.change_cents],
      ["Closing patient balances", s.closing_balance_cents],
    ];
    return `<div class="books-summary"><div><h3>Account activity</h3>${summary.map(([l, n]) => `<p><span>${esc(l)}</span><b>${money(n)}</b></p>`).join("")}</div>
     <div><h3>Net collections by method</h3>${
       Object.entries(s.methods)
         .map(([l, n]) => `<p><span>${esc(l.toUpperCase())}</span><b>${money(n)}</b></p>`)
         .join("") || notice("No payments or refunds.")
     }
      <p><span>Net deposited on this day</span><b>${money(s.deposit_net_cents)}</b></p>
      <p><span>Day’s receipts still undeposited</span><b>${money(s.unbanked_cents)}</b></p>
      <h3>Review before closing</h3>
      <p>${s.visits} active visits · ${s.incomplete_visits.length} unfinished</p>
      ${s.incomplete_visits.length ? `<p>Unfinished visits · ${keys(s.incomplete_visits)}</p>` : ""}
      ${s.unclaimed.length ? `<p>Unclaimed services · ${keys(s.unclaimed)}</p>` : ""}
      ${s.missing_charges.length ? `<p class="rcm-warning">Missing charges · ${keys(s.missing_charges)}</p>` : ""}
     </div></div>`;
  }
  function dayRows(s) {
    return s.items.length
      ? table(
          ["Entry", "Patient", "Activity", "Method", "Banked", "Amount"],
          s.items.map((i) =>
            row([
              `#${i.ledger_id}`,
              esc(patient(i.patient_id)?.name),
              esc(i.kind) + "<br><small>" + esc(i.description) + "</small>",
              esc(i.method || (["payment", "refund"].includes(i.kind) ? "other" : "—")),
              ["payment", "refund"].includes(i.kind) ? (i.deposited ? "Yes" : "No") : "—",
              money(i.amount_cents),
            ]),
          ),
        )
      : notice("No ledger activity for this day.");
  }
  function dayReport(s) {
    const prior = data("day_closeouts")
        .filter((r) => r.day === s.day)
        .reverse(),
      last = prior[0];
    const changed = last && JSON.stringify(last.snapshot) !== JSON.stringify(s);
    return (
      (last
        ? notice(
            changed
              ? "New activity since the last closeout. Review the differences and save a revised copy."
              : `Reviewed · version ${last.sequence} · ${date(last.created_at)} · ${last.recorded_by?.name}`,
          )
        : "") +
      panel(
        "Day sheet",
        dayDetails(s),
        `<div class="actions">${b("Export CSV", "books-day-export")}${b("Print day sheet", "books-day-print")}${write() ? b(last ? "Revise closeout" : "Close day", "books-close", "") : ""}</div>`,
      ) +
      panel("Transactions", dayRows(s)) +
      panel(
        "Review history",
        prior
          .map(
            (r) =>
              `<details class="work-details"><summary>Version ${r.sequence} · ${esc(r.recorded_by?.name)} · ${esc(date(r.created_at))} · Variance ${money(r.variance_cents)}</summary>${facts({ Counted: money(r.counted_cents), Note: r.note })}${dayDetails(r.snapshot)}${b("Print saved review", `books-day-print:${r.id}`)}</details>`,
          )
          .join("") || notice("No saved closeout for this date."),
      )
    );
  }
  section(
    "Finance",
    "Checkout",
    "Day close",
    () =>
      toolbar(
        "Daily closeout",
        "Service-date totals and the end-of-day account balance. Revised copies preserve every review.",
        field("close_day", "Review date", "date", closeDay, `required max="${asOf()}"`) +
          b("Refresh", "refresh"),
      ) + asyncPanel("day", `day?day=${closeDay}`, dayReport),
  );
  action("books-day-print", (id) => {
    const r = id ? get("day_closeouts", id) : null,
      s = r?.snapshot || daily;
    paper(
      "Daily closeout",
      cover(
        `Day sheet · ${s.day}`,
        (r
          ? facts({
              Version: r.sequence,
              Reviewer: r.recorded_by?.name,
              Counted: money(r.counted_cents),
              Variance: money(r.variance_cents),
              Note: r.note,
            })
          : "") +
          dayDetails(s) +
          dayRows(s),
      ),
    );
  });
  action("books-day-export", () =>
    download(
      `day-${daily.day}`,
      [
        ["Ledger", "Patient", "Type", "Method", "Deposited", "Amount USD"],
        ...daily.items.map((l) => [
          l.ledger_id,
          patient(l.patient_id)?.name,
          l.kind,
          l.method,
          l.deposited,
          l.amount_cents / 100,
        ]),
      ],
      "csv",
    ),
  );
  action("books-close", () => {
    const s = daily,
      last = data("day_closeouts").findLast((r) => r.day === s.day),
      key = requestId();
    dialog(
      `Close ${s.day}`,
      note(
        `Expected net cash ${money(s.cash_cents)} · Net collections ${money(s.net_collections_cents)}. Record the day's cash receipts less refunds. Explain any difference or change from a prior version.`,
      ) +
        amount("counted", "Counted cash ($)") +
        field("note", "Closeout note", "textarea", "", "maxlength=3000") +
        confirmBox("I reviewed unfinished visits, claims and account activity."),
      (d) =>
        api("books/close", {
          request_id: key,
          day: s.day,
          last_id: last?.id ?? null,
          counted_cents: signed(d.counted),
          note: d.note,
          snapshot: s,
          confirm: !!d.confirm,
        }),
      "Save closeout",
    );
  });
  function trial(r) {
    return table(
      ["Account", "Type", "Opening", "Debits", "Credits", "Closing"],
      r.accounts.map((a) =>
        row([
          `<b>${esc(a.code)}</b> · ${esc(a.name)}`,
          esc(a.category),
          money(a.opening_cents),
          money(a.debit_cents),
          money(a.credit_cents),
          money(a.closing_cents),
        ]),
      ),
    );
  }
  function journalRows(items) {
    return table(
      ["Date", "Reference", "Account", "Memo", "Debit", "Credit"],
      items.map((l) =>
        row([
          esc(l.day),
          esc(l.reference),
          esc(l.account),
          esc(l.memo),
          l.amount_cents > 0 ? money(l.amount_cents) : "—",
          l.amount_cents < 0 ? money(-l.amount_cents) : "—",
        ]),
      ),
    );
  }
  function financials(r) {
    return (
      `<div class="rcm-summary">${metric("Net income", money(r.net_cents), `${r.from} – ${r.to}`)}${metric("Income", money(r.income_cents), "Includes adjustments")}${metric("Expenses", money(r.expense_cents), "Journal entries")}${metric("Deposits pending", money(r.accounts.find((a) => a.code === "1100")?.closing_cents), "Undeposited funds")}</div>` +
      `<div class="books-summary"><div><h3>Balance sheet · ${esc(r.to)}</h3><p><span>Assets</span><b>${money(r.assets_cents)}</b></p><p><span>Liabilities</span><b>${money(r.liabilities_cents)}</b></p><p><span>Equity with earnings</span><b>${money(r.equity_cents)}</b></p></div><div><h3>Journal controls</h3><p><span>Total debits</span><b>${money(r.total_debits_cents)}</b></p><p><span>Total credits</span><b>${money(r.total_credits_cents)}</b></p><p><span>Difference</span><b>${money(r.total_debits_cents - r.total_credits_cents)}</b></p></div></div>`
    );
  }
  function bookReport(r) {
    const manual = data("journal_entries")
      .filter((j) => j.day >= r.from && j.day <= r.to)
      .reverse();
    const filtered = r.entries.filter((i) => !account || i.account === account).reverse();
    return (
      financials(r) +
      panel(
        "Trial balance",
        notice(
          "Debit balances are positive and credit balances are negative. Patient charges, adjustments, receipts and deposits flow from the source ledger.",
        ) + trial(r),
        `<div class="actions">${b("Print summary", "books-print")}${admin() ? b("Add account", "books-account") : ""}</div>`,
      ) +
      panel(
        `${manual.length} journal ${manual.length === 1 ? "entry" : "entries"}`,
        manual
          .map(
            (
              i,
            ) => `<details class="work-details"><summary>${esc(i.day)} · ${esc(i.reference)} · ${money(i.total_cents)}${i.reversal_of ? ` · Reversal of #${i.reversal_of}` : ""}</summary>
       ${journalRows(r.entries.filter((l) => l.key === `journal-${i.id}`))}${admin() && !i.request?.supply_invoice_id && !i.reversal_of && !data("journal_entries").some((j) => j.reversal_of === i.id) ? b("Reverse entry", `books-reverse:${i.id}`) : ""}</details>`,
          )
          .join("") ||
          notice("Record an opening balance or practice expense to begin the journal."),
        admin() ? b("New journal entry", "books-journal", "") : "",
      ) +
      panel(
        "Transaction register",
        journalRows(filtered),
        `<div class="actions">${select("book_account", "Account", [["", "All accounts"], ...r.accounts.map((a) => [a.code, `${a.code} · ${a.name}`])], account)}${b("Export register", "books-export")}</div>`,
      )
    );
  }
  section(
    "Finance",
    "Checkout",
    "Books",
    () =>
      toolbar(
        "Practice books",
        "Double-entry journal and trial balance for the selected period.",
        b("Refresh", "refresh"),
      ) +
      ranges() +
      asyncPanel("period", `period?from=${from}&to=${to}`, bookReport),
  );
  action("books-reset", () => {
    from = asOf().slice(0, 7) + "-01";
    to = asOf();
    render();
  });
  action("books-print", () =>
    paper(
      "Practice books",
      cover("Practice financial summary", financials(result) + trial(result)),
    ),
  );
  action("books-export", () =>
    download(
      `journal-${result.from}-${result.to}`,
      [
        ["Date", "Reference", "Account", "Memo", "Debit USD", "Credit USD"],
        ...result.entries
          .filter((l) => !account || l.account === account)
          .map((l) => [
            l.day,
            l.reference,
            l.account,
            l.memo,
            Math.max(0, l.amount_cents) / 100,
            Math.max(0, -l.amount_cents) / 100,
          ]),
      ],
      "csv",
    ),
  );
  action("books-account", () => {
    dialog(
      "New account",
      field(
        "code",
        "Four-digit code",
        "text",
        "",
        'pattern="[0-9]{4}" inputmode="numeric" required',
      ) +
        field("name", "Account name", "text", "", "required maxlength=120") +
        select("category", "Account type", [
          "asset",
          "bank",
          "liability",
          "equity",
          "income",
          "expense",
        ]),
      (d) => api("books/accounts", d),
      "Create account",
    );
  });
  function journalLine(i) {
    const options = result.accounts
      .filter((a) => !a.controlled)
      .map((a) => [a.code, `${a.code} · ${a.name}`]);
    return `<div class="books-line">${select(`account_${i}`, `Account ${i}`, options, i === 1 ? "5000" : "1000")}${amount(`debit_${i}`, `Debit ${i} ($)`, "", 'min="0"')}${amount(`credit_${i}`, `Credit ${i} ($)`, "", 'min="0"')}${i > 2 ? b("Remove", `books-remove:${i}`) : ""}</div>`;
  }
  let lineNo = 2;
  function journalTotals() {
    let debit = 0,
      credit = 0;
    for (const input of document.querySelectorAll("#book-lines input")) {
      if (input.name.startsWith("debit")) debit += Math.round(Number(input.value) * 100);
      if (input.name.startsWith("credit")) credit += Math.round(Number(input.value) * 100);
    }
    $("#journal-total").textContent =
      `Debits ${money(debit)} · Credits ${money(credit)} · Difference ${money(debit - credit)}`;
  }
  action("books-remove", (id) => {
    $(`#book-lines [name=account_${id}]`).closest(".books-line").remove();
    journalTotals();
  });
  action("books-add", () => {
    if (document.querySelectorAll(".books-line").length >= 30)
      throw Error("Up to 30 lines per entry.");
    $("#book-lines").insertAdjacentHTML("beforeend", journalLine(++lineNo));
  });
  action("books-journal", () => {
    const key = requestId();
    lineNo = 2;
    dialog(
      "New journal entry",
      field("reference", "Journal reference", "text", "", "required maxlength=150") +
        field("day", "Journal date", "date", to, `required max="${asOf()}"`) +
        field("memo", "Memo", "textarea", "", "required maxlength=2000") +
        `<div class="wide" id="book-lines">${journalLine(1)}${journalLine(2)}</div><div class="wide work-line">${b("Add line", "books-add")}<b id="journal-total" role="status"></b></div>` +
        note(
          "Use a different account on each line. Patient balances and undeposited funds come from the patient ledger. To correct an entry, post a reversal.",
        ),
      (d) => {
        const lines = [];
        for (const el of document.querySelectorAll("#book-lines select")) {
          const i = el.name.slice(8),
            debit = cents(d[`debit_${i}`] || "0"),
            credit = cents(d[`credit_${i}`] || "0");
          if (debit > 0 === credit > 0)
            throw Error("Enter either a debit or a credit on each line.");
          lines.push({ account: el.value, amount_cents: debit - credit });
        }
        return api("books/journal", {
          reference: d.reference,
          day: d.day,
          memo: d.memo,
          lines,
          request_id: key,
        });
      },
      "Post entry",
      true,
    );
    $("#book-lines").addEventListener("input", journalTotals);
    journalTotals();
  });
  action("books-reverse", (id) => {
    const j = get("journal_entries", id),
      key = requestId();
    dialog(
      `Reverse ${j.reference}`,
      note(
        `${money(j.total_cents)} · ${j.day}. This creates a new entry with the opposite debits and credits.`,
      ) +
        field("reference", "Reversal reference", "text", "", "required maxlength=150") +
        field("day", "Reversal date", "date", asOf(), `required min="${j.day}" max="${asOf()}"`) +
        field("memo", "Reason for reversal", "textarea", "", "required maxlength=2000"),
      (d) => api(`books/journal/${j.id}/reverse`, { ...d, request_id: key }),
      "Post reversal",
    );
  });
  function bankRows(lines, editable = false) {
    return table(
      ["Reference", "Date", "Activity", "Amount"],
      lines.map((line) =>
        row([
          editable
            ? `<label class="cash-pick"><input type="checkbox" data-bank-key="${esc(line.key)}">${esc(line.reference)}</label>`
            : esc(line.reference),
          esc(line.day),
          esc(line.memo),
          money(line.amount_cents),
        ]),
      ),
    );
  }
  function bankReport(r) {
    const group = r.pending[bank];
    if (!group) return notice("Choose an available bank.");
    const last = group.last,
      opening = last?.closing_cents || 0,
      unlocked = !last || last.end < to;
    return (
      panel(
        "Match the bank statement",
        `<div class="body">${facts({ Bank: labelOf(bank), "Last locked statement": last?.end || "None", "Opening balance": money(opening), "Statement end": to })}${
          unlocked
            ? `<p class="muted">Select the items shown on this statement. Unchecked entries remain open. Record initial funding with a journal entry.</p>${bankRows(group.lines, admin())}${admin() ? `<div class="rcm-filters bank-controls">${amount("closing", "Ending balance ($)", dollars(opening))}<b id="bank-difference">Cleared ${money(opening)} · Difference ${money(0)}</b>${b("Review reconciliation", "bank-review", "")}</div>` : ""}`
            : notice(
                "This period has been reconciled. Choose a later statement date to match outstanding items.",
              )
        }</div>`,
      ) +
      panel(
        "Locked statements",
        data("reconciliations")
          .filter((r) => r.bank === bank)
          .reverse()
          .map(
            (r) =>
              `<details class="work-details"><summary>${esc(r.reference)} · ${esc(r.end)} · ${money(r.closing_cents)}</summary>${facts({ "Opening balance": money(r.opening_cents), "Ending balance": money(r.closing_cents), "Reviewed by": r.recorded_by?.name })}${bankRows(r.items)}${b("Print statement", `bank-print:${r.id}`)}</details>`,
          )
          .join("") || notice("No locked statements for this bank."),
      )
    );
  }
  section(
    "Finance",
    "Checkout",
    "Reconcile",
    () =>
      toolbar(
        "Bank reconciliation",
        "Match cleared transactions to a fictional statement. Locked periods prevent backdated bank postings.",
        b("Refresh", "refresh"),
      ) +
      `<div class="rcm-filters books-range">${select("books_bank", "Bank account", bankAccounts(), bank)}${field("reconcile_to", "Statement end", "date", to, `required max="${asOf()}"`)}</div>` +
      asyncPanel("bank", `period?from=${to}&to=${to}`, bankReport),
  );
  function cleared() {
    const group = result.pending[bank],
      opening = group.last?.closing_cents || 0;
    const keys = [...document.querySelectorAll("[data-bank-key]:checked")].map(
      (e) => e.dataset.bankKey,
    );
    const rows = group.lines.filter((l) => keys.includes(l.key));
    return { keys, rows, opening, closing: opening + sum(rows) };
  }
  document.addEventListener("input", (e) => {
    if (!e.target.matches("[data-bank-key],input[name=closing]") || !$("#bank-difference")) return;
    const { closing } = cleared(),
      target = Math.round(Number($("#content input[name=closing]").value) * 100);
    $("#bank-difference").textContent =
      `Cleared ${money(closing)} · Difference ${money(target - closing)}`;
  });
  action("bank-review", () => {
    const { keys, rows, opening, closing } = cleared(),
      key = requestId();
    if (signed($("#content input[name=closing]").value) !== closing)
      throw Error("Select transactions until the cleared balance matches the statement.");
    const snapshot = {
      request_id: key,
      bank,
      end: to,
      last_id: result.pending[bank].last?.id ?? null,
      opening_cents: opening,
      closing_cents: closing,
      keys,
    };
    dialog(
      `Reconcile ${labelOf(bank)}`,
      note(
        `${to} · ${money(opening)} opening · ${money(closing)} closing. Locking this statement prevents new bank postings on or before this date.`,
      ) +
        `<div class="wide">${bankRows(rows)}</div>` +
        field("reference", "Statement reference", "text", "", "required maxlength=150") +
        confirmBox("I matched the cleared transactions to the statement."),
      (d) => api("books/reconcile", { ...snapshot, reference: d.reference, confirm: !!d.confirm }),
      "Lock statement",
      true,
    );
  });
  action("bank-print", (id) => {
    const r = get("reconciliations", id);
    paper(
      "Bank reconciliation",
      cover(
        `Reconciliation · ${r.reference}`,
        facts({
          Bank: labelOf(r.bank),
          Through: r.end,
          Opening: money(r.opening_cents),
          Closing: money(r.closing_cents),
          Reviewer: r.recorded_by?.name,
        }) + bankRows(r.items),
      ),
    );
  });
  document.addEventListener("change", (e) => {
    if (tab !== "Finance") return;
    const el = e.target;
    if (el.matches("[data-deposit]")) {
      const lines = unbanked(),
        group = lines.find((l) => l.id === Number(el.dataset.deposit))?.group;
      for (const line of lines.filter((l) => l.group === group)) {
        if (el.checked) picked.add(line.id);
        else picked.delete(line.id);
        $(`[data-deposit="${line.id}"]`).checked = el.checked;
      }
      $("#deposit-count").textContent = depositLabel();
      return;
    }
    const value = el.value;
    if (el.name === "deposit_day") {
      depositDay = value || asOf();
      picked.clear();
    } else if (el.name === "book_account") {
      account = value;
      $("#books-results").innerHTML = bookReport(result);
      return;
    } else if (el.name === "books_from") from = value || asOf().slice(0, 7) + "-01";
    else if (el.name === "books_to" || el.name === "reconcile_to") to = value || asOf();
    else if (el.name === "books_bank") bank = value;
    else if (el.name === "close_day") closeDay = value || asOf();
    else return;
    render();
  });
})();

"use strict";
(() => {
  const {
    role,
    records,
    action,
    section,
    remote,
    actions,
    button: b,
    dialog,
    confirm,
    notice,
    note,
    download,
    requestId,
    check,
    facts,
    summary,
  } = workspace;
  const path = "installments/",
    allowed = () => role("admin", "billing");
  const item = (r) => ({ plan_id: r.plan_id, patient_id: r.patient_id, digest: r.digest });
  let active,
    proof,
    version = 0;
  function clear() {
    active = null;
    proof = null;
    version++;
  }
  window.addEventListener("enamel-logout", clear);
  function receipt(x) {
    const events = records("installment_results");
    const rows = x.result_ids.map((id) => events.find((r) => r.id === id)).filter(Boolean);
    return `<details class="work-details"><summary>Batch #${x.id} · ${esc(date(x.created_at))} · ${esc(x.recorded_by.name)} · ${x.paid} paid · ${x.declined} declined · ${money(x.posted_cents)}</summary>${lines(rows, true)}</details>`;
  }
  function lines(rows, posted = false) {
    return table(
      [
        "Patient",
        "Installment",
        "Result",
        "Reference",
        "Amount",
        posted ? "Receipt" : "Allocations",
      ],
      rows.map((x) =>
        row([
          esc(x.patient_name) + `<small>Plan #${x.plan_id}</small>`,
          label(x) + `<small>${esc(x.due_date)}</small>`,
          x.status === "paid"
            ? badge("Paid")
            : badge("Declined") + `<small>${esc(x.reason)}</small>`,
          esc(x.reference) + `<small>${esc(x.received_on)} · ${esc(x.method)}</small>`,
          money(x.amount_cents),
          posted
            ? x.family_receipt_id
              ? `Receipt #${x.family_receipt_id}`
              : "No money"
            : x.allocations
                ?.map((a) => `#${a.charge_id} · ${money(a.amount_cents)}`)
                .join("<br>") || "No money",
        ]),
      ),
    );
  }
  const label = (r) => (r.number ? `No. ${r.number}` : "Down payment");
  function draw(data) {
    active = data.rows.filter((r) => r.state === "ready");
    const batches = records("installment_batches").slice().reverse();
    return `<div id="op-files">
    ${toolbar("Payment worksheets", "Reconcile up to 50 confirmed outside results together", actions(b("View payment queue", "jump:Finance:0:Outside payments"), b("Refresh", "refresh")))}
    ${notice("Fictional results only. No payment is initiated. Never upload bank or card details, tokens, personal details or additional columns.")}
    ${panel(
      "1 · Select ready installments",
      `<div class="body"><p>Download a worksheet without names or payment credentials. Keep columns one to six unchanged. Only include confirmed payments and declines in the returned file.</p>
    ${
      active.length
        ? `${actions(b("Select first 50", "ops-all"), b("Clear selection", "ops-none"), b("Download worksheet (0)", "ops-export", "", "disabled"))}
    ${table(
      ["Patient", "Plan", "Installment", "Due", "Amount"],
      active.map((x) =>
        row([
          check("ops-row", x.patient_name, `value="${x.plan_id}"`),
          `#${x.plan_id} · ${esc(x.title)}`,
          label(x),
          esc(x.due),
          money(x.amount_cents),
        ]),
      ),
    )}`
        : notice("No installments ready to reconcile.")
    }</div>`,
    )}
    ${panel(
      "2 · Review the completed file",
      `<div class="body"><p>Complete the last four columns of today’s worksheet. Keep only the rows with confirmed results. Use a separate transaction reference for every row.</p>
    ${facts({ received_on: "YYYY-MM-DD", outcome: "paid or declined", reason: "Blank for paid. For a decline use declined, insufficient, expired, unavailable or other.", reference: "Fictional transaction ID · 4–36 letters, digits, dashes or underscores. Include a letter and up to nine digits." })}
    <div class="actions"><label>Completed worksheet<input id="ops-file" type="file" accept=".csv,.tsv,text/csv,text/tab-separated-values"></label>${b("Review worksheet", "ops-preview", "")}</div>
    <div id="ops-result" aria-live="polite"></div></div>`,
    )}
    ${panel("Saved batches", `<div class="body">${batches.map(receipt).join("") || notice("No batches saved yet.")}</div>`)}</div>`;
  }
  section(
    "Finance",
    "Checkout",
    "Payment worksheets",
    () => {
      clear();
      return remote(path + "list", draw);
    },
    allowed,
  );
  const boxes = () => [...document.querySelectorAll("#op-files [name=ops-row]")];
  function update() {
    const checked = boxes().filter((x) => x.checked).length;
    for (const box of boxes()) box.disabled = !box.checked && checked >= 50;
    const btn = $('[data-work="ops-export"]');
    if (btn) {
      btn.disabled = !checked || checked > 50;
      btn.textContent = `Download worksheet (${checked})`;
    }
  }
  document.addEventListener("change", (e) => {
    if (e.target.name === "ops-row") update();
    if (e.target.id === "ops-file") {
      proof = null;
      version++;
      $("#ops-result").replaceChildren();
    }
  });
  action("ops-all", () => {
    boxes().forEach((box, i) => (box.checked = i < 50));
    update();
  });
  action("ops-none", () => {
    for (const box of boxes()) box.checked = false;
    update();
  });
  action("ops-export", async () => {
    const list = boxes().filter((x) => x.checked);
    const items = list.map((node) => item(active.find((r) => r.plan_id === Number(node.value))));
    const root = $("#op-files");
    const x = await api(path + "sheet", { items });
    if (!root.isConnected || !allowed()) return;
    const current = boxes().filter((node) => node.checked);
    if (current.length !== list.length || current.some((node, i) => node !== list[i]))
      throw Error("The selected plans changed. Review and download again.");
    await download("outside-installments", [x.headers, ...x.lines], "csv");
  });
  action("ops-preview", async () => {
    const file = $("#ops-file"),
      out = $("#ops-result"),
      token = ++version;
    proof = null;
    out.replaceChildren();
    const valid = () => version === token && file.isConnected && allowed();
    const { data: sheet } = await window.enamelMigration.fileData(file, 50);
    if (!valid()) return;
    const headers = [
      "plan_id",
      "installment",
      "match_key",
      "method",
      "due_date",
      "amount_cents",
      "received_on",
      "outcome",
      "reason",
      "reference",
    ];
    if (headers.length !== sheet.headers.length || headers.some((k, i) => sheet.headers[i] !== k))
      throw Error("Use the original worksheet columns in order.");
    // Never send unrecognized columns or account-like values from an arbitrary file.
    for (const [i, r] of sheet.lines.entries()) {
      if (
        !/^[1-9]\d{0,15}$/.test(r[0]) ||
        !/^\d{1,3}$/.test(r[1]) ||
        !/^R-[\da-f]{64}$/.test(r[2]) ||
        !["card", "eft"].includes(r[3]) ||
        !/^\d{4}-\d\d-\d\d$/.test(r[4]) ||
        !/^\d{1,9}$/.test(r[5]) ||
        !/^\d{4}-\d\d-\d\d$/.test(r[6]) ||
        !["paid", "declined"].includes(r[7]) ||
        !["", "declined", "insufficient", "unavailable", "expired", "other"].includes(r[8]) ||
        !/^[A-Za-z0-9_-]{4,36}$/.test(r[9]) ||
        !/[a-zA-Z]/.test(r[9]) ||
        r[9].replace(/\D/g, "").length > 9
      )
        throw Error(
          `Review row ${i + 2}. Use only the original six identifiers and a valid fictional date, outcome, reason and transaction reference.`,
        );
    }
    const x = await api(path + "check-sheet", sheet);
    if (!valid()) return;
    if (x.errors.length)
      out.innerHTML =
        notice("Nothing saved. Correct the file and review it again.") +
        table(
          ["Row", "Problem"],
          x.errors.map((e) => row([e.row, esc(e.message)])),
        );
    else {
      proof = {
        input: { sheet, digest: x.digest, request_id: requestId(), confirm: true },
        count: x.count,
        total: x.posted_cents,
        paid: x.paid,
        declined: x.declined,
      };
      out.innerHTML =
        summary([
          ["Rows", x.count, "All matched"],
          ["Paid", x.paid, "Receipts"],
          ["Declined", x.declined, "Follow-up"],
          ["Total to post", money(x.posted_cents), "Payments only"],
        ]) +
        lines(x.reviews) +
        actions(b("Discard worksheet", "ops-discard"), b("Save batch", "ops-post", ""));
    }
    out.scrollIntoView({ block: "nearest" });
  });
  action("ops-discard", () => {
    version++;
    proof = null;
    $("#ops-file").value = "";
    $("#ops-result").replaceChildren();
  });
  action("ops-post", () => {
    if (!proof) throw Error("Review this worksheet first.");
    const saved = proof;
    dialog(
      "Confirm payment batch",
      note(
        `You are saving ${saved.count} results. ${saved.paid} payments totaling ${money(saved.total)} will post to the ledger. ${saved.declined} declines will open follow-up without posting money.`,
      ) +
        confirm(
          "I matched the amounts and references to the outside results and verified the receipts have not already been entered.",
        ),
      () => {
        if (saved !== proof || !$("#op-files")) throw Error("Review this worksheet again.");
        return api(path + "apply-sheet", saved.input);
      },
      "Post reviewed results",
    );
  });
})();

"use strict";
(() => {
  const {
    role,
    section,
    action,
    go,
    button: b,
    select,
    dialog,
    notice,
    note,
    summary,
    actions,
    confirm,
    requestId,
    facts,
    cents,
    records: rows,
    download,
  } = workspace;
  const admin = () => role("admin"),
    finance = () => role("admin", "billing", "read_only");
  const invoices = () => rows("supply_invoices").filter((i) => i.category === "laboratory");
  const due = (i) => (i.status === "void" ? 0 : i.total_cents - i.paid_cents);
  const sum = (list, key) =>
    list.reduce((total, r) => total + (typeof key === "function" ? key(r) : r[key]), 0);
  const amount = (k, label, n, required = true) =>
    field(
      k,
      label,
      "number",
      n == null ? "" : (n / 100).toFixed(2),
      `step=0.01 min=0 max=10000000000 ${required ? "required" : ""}`,
    );
  const sub = (a, z) => `<b class="lw-key">${esc(a)}</b><small class="lw-sub">${esc(z)}</small>`;
  const usd = (n) => `${n > 0 ? "+" : ""}${money(n)}`;
  let pending = null,
    lid = "",
    status = "",
    from = "",
    through = "";
  function clear() {
    pending = null;
    lid = "";
    status = "";
    from = "";
    through = "";
  }
  window.addEventListener("enamel-logout", clear);
  function awaiting() {
    if (!admin()) return [];
    const used = new Set(
      invoices()
        .filter((i) => i.status !== "void")
        .flatMap((i) => i.lab_items.map((r) => r.receipt_id)),
    );
    const slips = new Map(rows("lab_slips").map((r) => [r.id, r]));
    const cases = new Map(rows("lab_cases").map((r) => [r.id, r]));
    return labTrackModel
      .effective(rows("lab_tracking"))
      .filter((e) => e.operation === "receive" && !used.has(e.id))
      .map((e) => {
        const slip = slips.get(e.slip_id),
          c = cases.get(e.case_id);
        const cycle = e.before.cycle || 1;
        return {
          ...e,
          cycle,
          lab: slip.lab_name,
          expected: cycle > 1 ? 0 : slip.cost_cents,
          provider: slip.provider,
          cancelled: c.status === "cancelled",
        };
      })
      .sort((a, b) => a.day.localeCompare(b.day) || a.id - b.id);
  }
  function lines(i) {
    return table(
      ["Case", "Receipt", "Quoted", "Billed", "Difference", "Explanation"],
      i.lab_items.map((l) =>
        row([
          sub(`#${l.case_id}`, `Order #${l.slip_id} · Cycle ${l.cycle}`),
          sub(`#${l.receipt_id}`, l.received),
          money(l.expected_cents),
          money(l.billed_cents),
          usd(l.difference_cents),
          esc(l.reason || "—"),
        ]),
      ),
    );
  }
  function selection() {
    return invoices()
      .filter(
        (i) =>
          (!lid || Number(lid) === i.laboratory_id) &&
          (!status || status === i.status || (status === "outstanding" && due(i) > 0)) &&
          (!from || from <= i.day) &&
          (!through || through >= i.day),
      )
      .reverse();
  }
  function contents() {
    if (from && through && from > through)
      return notice("Choose an end date on or after the start date.");
    const matched = selection(),
      live = matched.filter((i) => i.status !== "void"),
      open = live.filter((i) => due(i) > 0);
    const available = awaiting().filter((r) => !lid || r.laboratory_id === Number(lid));
    return (
      summary([
        ["Invoiced", money(sum(live, "total_cents")), `${live.length} bills · excludes voids`],
        ["Cost variance", usd(sum(live, "difference_cents")), "Billed services less quotes"],
        ["Outstanding", money(sum(open, due)), `${open.length} unpaid or partial`],
        [
          "Past due",
          money(
            sum(
              open.filter((i) => i.due < localDate()),
              due,
            ),
          ),
          "Unpaid after due date",
        ],
      ]) +
      (admin()
        ? panel(
            "Unmatched receipts",
            available.length
              ? table(
                  ["Laboratory", "Case", "Packing reference", "Expected", ""],
                  available.map((r) =>
                    row([
                      sub(r.lab, r.provider),
                      sub(
                        `#${r.case_id} · Cycle ${r.cycle}`,
                        r.cancelled ? "Cancelled" : `Order #${r.slip_id}`,
                      ),
                      sub(r.reference, `#${r.id} · ${r.day}`),
                      money(r.expected),
                      actions(
                        b("View case", `lw-open:${r.case_id}`),
                        b("Match bill", `lb-match:${r.laboratory_id}:${r.id}`),
                      ),
                    ]),
                  ),
                )
              : notice("No unmatched receipts for this lab. All receipt dates are included."),
            available.length
              ? b("Match invoice", `lb-match:${available[0].laboratory_id}`, "")
              : "",
          )
        : "") +
      panel(
        "Laboratory invoices",
        matched
          .map(
            (
              i,
            ) => `<details class="work-details lb-entry"><summary>${esc(i.reference)} · ${esc(i.supplier_name)} · ${money(due(i))} due ${esc(i.due)} ${badge(i.status)}</summary>${facts({ Invoice: i.day, Quoted: money(i.estimated_cents), "Cost variance": usd(i.difference_cents), "Tax and freight": money(i.charges_cents), Total: money(i.total_cents), Paid: money(i.paid_cents), Note: i.note })}
      ${actions(
        b("Print invoice", `stock-invoice:${i.id}`),
        admin() && due(i) > 0
          ? b("Record supplier payment", `stock-settle:${i.id}:payment`, "")
          : "",
        admin() && ["open", "no_charge"].includes(i.status)
          ? b("Void invoice", `stock-settle:${i.id}:void`)
          : "",
      )}
      ${window.enamelSupplies.payments(i, true)}${lines(i)}</details>`,
          )
          .join("") || notice("No invoices match the current filters."),
      )
    );
  }
  function draw() {
    if (pending && admin() && pending.epoch === window.enamelSessionEpoch) return preview();
    const labs = new Map(invoices().map((i) => [i.laboratory_id, i.supplier_name]));
    for (const r of awaiting()) labs.set(r.laboratory_id, r.lab);
    return (
      toolbar(
        "Lab invoices",
        "Compare quoted work with the lab bill. Matched bills share the supplier payments and reversal history.",
        actions(b("All payables", "lb-payables"), b("Export invoices", "lb-export")),
      ) +
      `<div id="lb-filters" class="panel rcm-filters">
     ${select("lab", "Laboratory", [["", "All laboratories"], ...labs], lid)}
     ${select(
       "status",
       "Invoice status",
       [
         ["", "All invoices"],
         ["outstanding", "Outstanding"],
         ["paid", "Paid"],
         ["no_charge", "No charge"],
         ["void", "Void"],
       ],
       status,
     )}
     ${field("from", "Invoiced from", "date", from)}${field("through", "Invoiced through", "date", through)}${b("Clear filters", "lb-reset")}
     </div><div id="lb-result">${contents()}</div>`
    );
  }
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#lb-filters")) return;
    const { name, value } = e.target;
    if (name === "lab") lid = value;
    if (name === "status") status = value;
    if (name === "from") from = value;
    if (name === "through") through = value;
    $("#lb-result").innerHTML = contents();
  });
  action("lb-reset", () => {
    clear();
    render();
  });
  action("lb-payables", () => go("Finance", "Payables"));
  action("lb-queue", () => go("Finance", "Lab invoices"));
  section("Finance", "Checkout", "Lab invoices", draw, finance);
  action("lb-export", () =>
    download(
      "lab-invoices-" + localDate(),
      [
        [
          "Laboratory",
          "Invoice",
          "Invoice day",
          "Due",
          "Status",
          "Estimated cents",
          "Variance cents",
          "Tax and freight cents",
          "Total cents",
          "Paid cents",
          "Due cents",
          "Receipt numbers",
        ],
        ...selection().map((i) => [
          i.supplier_name,
          i.reference,
          i.day,
          i.due,
          i.status,
          i.estimated_cents,
          i.difference_cents,
          i.charges_cents,
          i.total_cents,
          i.paid_cents,
          due(i),
          i.lab_items.map((r) => r.receipt_id).join(", "),
        ]),
      ],
      "csv",
    ),
  );
  function match(id, selected, previous) {
    const available = awaiting(),
      labs = [...new Map(available.map((r) => [r.laboratory_id, r.lab]))],
      epoch = window.enamelSessionEpoch;
    if (!available.length || !admin()) throw Error("No receipts are available for matching.");
    const today = localDate();
    dialog(
      "Match laboratory invoice",
      note(
        "Choose the receipts on one invoice. A return starts at zero expected cost. Enter only accounting details in explanations and notes.",
      ) +
        select("laboratory_id", "Laboratory", labs, id, "required") +
        field(
          "reference",
          "Invoice number",
          "text",
          previous?.reference || "",
          "maxlength=120 required",
        ) +
        field("day", "Invoice date", "date", previous?.day || today, `max="${today}" required`) +
        field("due", "Payment due", "date", previous?.due || dayOffset(today, 30), "required") +
        `<div id="lb-lines" class="wide"></div>` +
        amount("charges", "Tax and freight ($)", previous?.charges_cents || 0) +
        amount("total", "Invoice total ($)", previous?.total_cents) +
        `<div id="lb-total" class="wide" role="status"></div>` +
        field("note", "Accounting note", "textarea", previous?.note || ""),
      async (d) => {
        const lines = available
          .filter((r) => !!d[`r_${r.id}`])
          .map((r) => ({
            receipt_id: r.id,
            billed_cents: cents(d[`bill_${r.id}`], 1e12),
            reason: d[`explain_${r.id}`] || "",
          }));
        const input = {
          laboratory_id: Number(d.laboratory_id),
          reference: d.reference,
          day: d.day,
          due: d.due,
          charges_cents: cents(d.charges),
          total_cents: cents(d.total, 1e12),
          note: d.note,
          lines,
        };
        const view = await api("supplies/lab-preview", input);
        if (epoch === window.enamelSessionEpoch) {
          pending = { view, input, epoch, request_id: requestId() };
          go("Finance", "Lab invoices");
        }
        return { skipReload: true };
      },
      "Review invoice",
      true,
    );
    const box = $("#fields"),
      read = (k) => box.querySelector(`[name="${k}"]`);
    function balance() {
      let quoted = 0,
        total = 0,
        count = 0,
        valid = true;
      const cost = (x) => {
        try {
          return cents(x, 1e12);
        } catch {
          valid = false;
          return 0;
        }
      };
      box.querySelectorAll(".lb-row").forEach((el) => {
        const k = el.dataset.id,
          checked = read("r_" + k).checked,
          value = read("bill_" + k),
          why = read("explain_" + k);
        value.disabled = why.disabled = !checked;
        if (!checked) return;
        const n = cost(value.value),
          expected = Number(el.dataset.estimate);
        quoted += expected;
        total += n;
        count++;
        why.required =
          n !== expected || el.dataset.cancel === "true" || read("day").value < el.dataset.day;
        el.classList.toggle("lb-exception", why.required);
      });
      total += cost(read("charges").value);
      $("#lb-total").textContent = valid
        ? `${count} selected · Quoted ${money(quoted)} · Invoice with charges ${money(total)}`
        : "Check the selected amounts and charges.";
    }
    function rebuild() {
      $("#lb-lines").innerHTML = available
        .filter((r) => r.laboratory_id === Number(read("laboratory_id").value))
        .map((r) => {
          const old = previous?.lines.find((l) => l.receipt_id === r.id);
          return `<div class="lb-row" data-id="${r.id}" data-estimate="${r.expected}" data-day="${esc(r.day)}" data-cancel="${r.cancelled}"><label class="work-check wide"><input type="checkbox" name="r_${r.id}" ${old || r.id === Number(selected) ? "checked" : ""}>${esc(`${r.reference} · received ${r.day} · case #${r.case_id}, cycle ${r.cycle} · quoted ${money(r.expected)}${r.cancelled ? " · Cancelled" : ""}`)}</label>
         ${amount(`bill_${r.id}`, "Billed ($)", old?.billed_cents ?? r.expected)}${field(`explain_${r.id}`, "Exception reason", "text", old?.reason || "")}</div>`;
        })
        .join("");
      balance();
    }
    read("laboratory_id").addEventListener("change", rebuild);
    for (const element of [$("#lb-lines"), read("charges"), read("day")])
      element.addEventListener("input", balance);
    rebuild();
  }
  action("lb-match", match);
  function preview() {
    const { view: i } = pending;
    return (
      toolbar(
        "Review lab invoice",
        "Check the amount against the original bill. Only the accounting details below are added to accounts payable.",
        actions(
          b("Discard", "lb-cancel"),
          b("Edit match", "lb-edit"),
          b("Confirm match", "lb-confirm", ""),
        ),
      ) +
      panel(
        `Invoice ${esc(i.reference)}`,
        facts({
          Laboratory: i.supplier_name,
          Date: i.day,
          Due: i.due,
          Quoted: money(i.estimated_cents),
          "Service variance": usd(i.difference_cents),
          "Tax and freight": money(i.charges_cents),
          Total: money(i.total_cents),
          Note: i.note,
        }) +
          lines(i) +
          notice(
            i.total_cents
              ? "Posting debits Laboratory fees (5400) and credits Accounts payable (2000). Payments are recorded separately."
              : "No-charge match. No journal lines will be created.",
          ),
      )
    );
  }
  action("lb-edit", () => match(pending.input.laboratory_id, null, pending.input));
  action("lb-cancel", () => {
    pending = null;
    render();
  });
  action("lb-confirm", () => {
    const current = pending;
    const { view, input, request_id } = current;
    dialog(
      "Confirm laboratory invoice",
      note(`${view.supplier_name} · ${view.reference} · ${money(view.total_cents)}`) +
        confirm(
          "I checked all receipt amounts, extra charges and exceptions against the laboratory statement.",
        ),
      async (d) => {
        await api("supplies/lab-invoice", {
          input,
          digest: view.digest,
          request_id,
          confirm: !!d.confirm,
        });
        if (current === pending) {
          clear();
          lid = String(input.laboratory_id);
        }
      },
      view.total_cents ? "Post invoice" : "Record no charge",
    );
  });
  window.enamelLabBills = { lines };
})();

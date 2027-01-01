"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    confirm,
    action,
    actions,
    check,
    requestId,
    dialog,
    notice,
    summary,
    cents,
    records,
  } = workspace;
  const editors = new WeakMap();
  const describe = (d) =>
    `Self-pay discount ${money(d.discount_cents)} · Est. patient ${money(d.patient_cents)}`;
  const rowsFor = (root, option) =>
    option
      ? option.lines.map((line) => ({ ...line, id: line.procedure_id }))
      : [...root.querySelectorAll('[name="case_procedure"]:checked')].map((x) =>
          related("procedures").find((p) => p.id === +x.value),
        );
  function attach(root, option) {
    if (editors.has(root)) return;
    const node = document.createElement("div");
    node.className = "wide case-discount-editor";
    node.innerHTML =
      check("use_discount", "Apply self-pay discounts", option?.discount ? "checked" : "") +
      `
    <div hidden data-select>
    <p class="muted">For self-pay services only. Review a change in insurance or membership before completion. Leave discounts blank for full-price services.</p>
    <div class="cd-bulk"><label>Common discount (%)<input data-common type="number" step="0.01" min="0.01" max="100" inputmode="decimal" placeholder="e.g. 10"></label>
    <button type="button" class="secondary" data-fill>Apply to all</button>
    <button type="button" class="secondary" data-clear>Clear amounts</button></div>
    <div data-lines></div><div data-total aria-live="polite"></div>
    ${check("discount_reviewed", "I reviewed the original fees, self-pay savings and patient share.")}
    </div>`;
    const quotes = root.querySelector(".care-quote"),
      insurance = root.querySelector("[name=insurance]"),
      member = root.querySelector("[name=use_membership]");
    quotes.before(node);
    const enable = node.querySelector("[name=use_discount]"),
      area = node.querySelector("[data-select]"),
      lines = node.querySelector("[data-lines]"),
      common = node.querySelector("[data-common]"),
      total = node.querySelector("[data-total]"),
      reviewed = node.querySelector("[name=discount_reviewed]");
    const drafts = new Map();
    function collect() {
      const list = rowsFor(root, option),
        selected = [];
      let billed = 0,
        discount = 0;
      for (const p of list) {
        billed += p.fee_cents;
        const el = lines.querySelector(`[data-service="${p.id}"]`);
        if (!el || !p.fee_cents) continue;
        const input = el.querySelector("input"),
          type = el.querySelector("select").value;
        const blank = !input.value && input.validity.valid;
        if (blank) {
          el.querySelector("strong").textContent = money(p.fee_cents);
          continue;
        }
        const value = cents(input.value, type === "rate" ? 10000 : p.fee_cents);
        const n = type === "rate" ? Math.floor((p.fee_cents * value + 5000) / 10000) : value;
        if (n < 1 || n > p.fee_cents)
          throw Error("Each reduction must save at least a cent and stay within the service fee.");
        discount += n;
        el.querySelector("strong").textContent = money(p.fee_cents - n);
        selected.push({
          procedure_id: p.id,
          ...(type === "rate" ? { percent_bps: value } : { amount_cents: value }),
        });
      }
      if (!list.length) throw Error("Choose at least one service for this option.");
      if (!selected.length)
        throw Error("Enter a percentage or dollar amount on one or more services.");
      return { request: { lines: selected, discount_cents: discount }, net: billed - discount };
    }
    function amounts() {
      reviewed.checked = false;
      for (const row of lines.children) {
        const input = row.querySelector("input");
        if (!input) continue;
        const method = row.querySelector("select").value;
        input.max = method === "rate" ? 100 : String(+row.dataset.fee / 100);
        row.querySelector("strong").textContent = "—";
        drafts.set(+row.dataset.service, { method, value: input.value });
      }
      try {
        const { request, net } = collect();
        total.innerHTML = `<p>Discount ${money(request.discount_cents)} · <b>Estimated share ${money(net)}</b></p>`;
      } catch (e) {
        total.innerHTML = notice(e.message);
      }
    }
    function refresh() {
      lines.innerHTML = rowsFor(root, option)
        .map((p) => {
          const saved = option?.discount?.lines.find((x) => x.procedure_id === p.id);
          const prior = drafts.get(p.id);
          const type =
            prior?.method ?? (saved?.discount_cents && !saved.percent_bps ? "amount" : "rate");
          const value =
            prior?.value ??
            (saved?.discount_cents
              ? ((saved.percent_bps || saved.discount_cents) / 100).toFixed(2)
              : "");
          const name = esc(`${p.code} #${p.id}`);
          return `<div class="cd-line" data-service="${p.id}" data-fee="${p.fee_cents}">
       <div>${esc(p.description)}<small>${name} · ${money(p.fee_cents)}</small></div>
       ${
         p.fee_cents
           ? `<select aria-label="Discount type for ${name}"><option value="rate">Percent</option><option value="amount" ${type === "amount" ? "selected" : ""}>Dollars</option></select>
       <input type="number" aria-label="Discount for ${name}" inputmode="decimal" step="0.01" min="0.01" value="${esc(value)}" placeholder="—">`
           : "<small>Zero fee</small>"
       }<strong>${money(p.fee_cents)}</strong></div>`;
        })
        .join("");
      amounts();
    }
    function sync() {
      area.hidden = !enable.checked;
      if (member) member.disabled = enable.checked;
      if (member) enable.disabled = member.checked;
      const off = !!member?.checked || enable.checked;
      quotes.hidden = off || !quotes.querySelector("[name=quote]");
      quotes.querySelectorAll("select").forEach((input) => (input.disabled = off));
      insurance.disabled = off || !!quotes.querySelector("[name=quote]")?.value;
      insurance.parentElement.hidden = insurance.disabled;
      area.querySelectorAll("input,select,button").forEach((n) => (n.disabled = !enable.checked));
    }
    function update() {
      if (enable.checked) refresh();
      else reviewed.checked = false;
      sync();
    }
    enable.addEventListener("change", update);
    member?.addEventListener("change", sync);
    lines.addEventListener("input", amounts);
    lines.addEventListener("change", amounts);
    node.querySelector("[data-fill]").addEventListener("click", () => {
      common.required = true;
      const ok = common.reportValidity();
      common.required = false;
      if (!ok) return;
      for (const el of lines.children) {
        const input = el.querySelector("input");
        if (!input) continue;
        el.querySelector("select").value = "rate";
        input.value = common.value;
      }
      common.value = "";
      amounts();
    });
    node.querySelector("[data-clear]").addEventListener("click", () => {
      common.value = "";
      for (const input of lines.querySelectorAll("input")) input.value = "";
      amounts();
    });
    if (!option)
      root.addEventListener("change", (e) => {
        if (e.target.name === "case_procedure") update();
      });
    editors.set(root, {
      sync,
      capture() {
        if (!enable.checked) return null;
        const result = collect();
        if (common.value) throw Error("Apply the common discount or clear the common percentage.");
        if (!reviewed.checked) throw Error("Review the self-pay savings and confirm the figures.");
        return result.request;
      },
    });
    update();
  }
  const ids = (kind) => new Map(records(kind).map((o) => [o.approval_id, o]));
  function ledger() {
    const posted = ids("discount_applications"),
      undo = ids("discount_corrections");
    return related("procedure_discounts")
      .reverse()
      .map((r) => {
        const entry = posted.get(r.id),
          correction = undo.get(r.id);
        return {
          r,
          entry,
          correction,
          status: correction?.status ?? (entry ? "applied" : "approved"),
        };
      });
  }
  function draw() {
    if (!current()) return notice("Select a patient to review their case discounts.");
    const items = ledger(),
      sum = (status) =>
        money(items.filter((x) => x.status === status).reduce((n, x) => n + x.r.discount_cents, 0));
    return (
      toolbar("Case discounts", `${esc(current().name)} · Self-pay treatment and corrections`) +
      summary([
        ["Approved", sum("approved"), "Pending completion"],
        ["Applied", sum("applied"), "Current adjustments"],
        ["Withdrawn", sum("withdrawn"), "Before treatment"],
        ["Reversed", sum("reversed"), "Offset after posting"],
      ]) +
      panel(
        "Self-pay services",
        `<div class="body">${notice("An approved discount posts on completion. If insurance or membership starts, review the accepted price with the patient before changing it. The original signed choice stays on file.")}</div>` +
          (items.length
            ? table(
                ["Service", "Original fee", "Discount", "Price at approval", "Status", ""],
                items.map(({ r, entry, correction, status }) =>
                  row([
                    `<b>${esc(r.code)}</b><small>Case #${r.case_id} · Service #${r.procedure_id}</small>`,
                    money(r.fee_cents),
                    `${money(r.discount_cents)}<small>${r.percent_bps ? `${r.percent_bps / 100}%` : "Fixed amount"}</small>`,
                    money(r.net_cents),
                    `${badge(status)}${entry ? `<small>Charge #${entry.charge_id} · Credit #${entry.discount_id} · ${esc(entry.service_date)}</small>` : ""}${correction ? `<small>${correction.adjustment_id ? `Offset #${correction.adjustment_id} · ` : ""}${esc(correction.reason)} · ${esc(correction.recorded_by?.name)}</small>` : ""}`,
                    !correction && role("admin", "billing")
                      ? b(
                          entry ? "Reverse discount" : "Withdraw discount",
                          `discount-correct:${r.id}`,
                        )
                      : "",
                  ]),
                ),
              )
            : `<div class="body">${notice("No self-pay case discounts on this account.")}</div>`),
        actions(b("View account", "jump:Account:" + patientId + ":Ledger & insurance")),
      )
    );
  }
  action("discount-correct", (id) => {
    const x = ledger().find((r) => r.r.id === +id && !r.correction);
    if (!x) throw Error("Check the latest case discount.");
    const { r, entry } = x,
      title = entry ? "Reverse discount" : "Withdraw discount";
    const request = requestId();
    dialog(
      title,
      `<div class="wide"><b>${esc(current().name)} · ${esc(r.code)} #${r.procedure_id}</b>
    <p>Case #${r.case_id} · ${money(r.discount_cents)} discount on ${money(r.fee_cents)}</p>
    ${notice(entry ? `Post a positive adjustment of ${money(r.discount_cents)} against credit #${entry.discount_id}. Charge #${entry.charge_id} will have that amount open again.` : "Withdraw the discount before completion. The service stays accepted at the full fee. No ledger entry will be posted.")}</div>` +
        field("reason", "Reason for correction", "textarea", "", "required maxlength=1000") +
        confirm("I reviewed the price change with the patient and checked coverage."),
      (d) =>
        api("discounts/correct", {
          patient_id: patientId,
          approval_id: r.id,
          application_id: entry?.id ?? null,
          discount_cents: r.discount_cents,
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: request,
        }),
      title,
    );
  });
  section("Account", "Ledger & insurance", "Case discounts", draw, () =>
    role("admin", "billing", "read_only"),
  );
  window.enamelDiscounts = {
    attach,
    describe,
    capture: (root) => editors.get(root)?.capture(),
    sync: (root) => editors.get(root)?.sync(),
  };
})();

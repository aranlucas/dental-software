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
    <div class="fn-options">${s.options.map((o) => terms(o, true)).join("")}</div>
    <p>${method}</p>${foot}</article>` +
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
  function history(x, today) {
    const s = x.snapshot,
      expired = x.status === "offered" && s.valid_through < today;
    return `<div class="fn-history"><div class="fn-line"><div><strong>${esc(s.title)} · #${x.id}</strong><small>${money(s.principal_cents)} · ${s.options.length} options · ${esc(x.recorded_by.name)} · ${esc(date(x.created_at))}</small></div>${badge(expired ? "expired" : x.status)}</div>
     <details><summary>Terms & history</summary>${snapshot(s)}<p>Selected ledger entries · ${s.charges.map((line) => `#${line.id} · ${money(line.principal_cents)}`).join(", ")}</p>${events(x)}</details>
     ${writer() && x.status === "offered" ? actions(!expired ? b("Print comparison", `fn-print:${x.id}`) : "", b("Revise as new", `fn-clone:${x.id}`), b("Withdraw offer", `fn-withdraw:${x.id}`)) : ""}</div>`;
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
      "Withdraw offer",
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

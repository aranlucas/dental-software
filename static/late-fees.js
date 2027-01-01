"use strict";
(() => {
  const {
    section,
    button: b,
    actions,
    action,
    select,
    dialog,
    confirm,
    notice,
    note,
    summary,
    paper,
    records,
    byId,
    role,
    remote,
    requestId,
    cents,
    download,
    go,
  } = workspace;
  const path = "cycles/fees/",
    rules = "overdue_fee_rules",
    terms = "overdue_fee_terms",
    fees = "overdue_charges",
    offsets = "overdue_charge_corrections";
  const title = "Overdue charges",
    config = "Charge rules";
  const writable = () => role("admin", "billing");
  const allowed = () => writable() || role("read_only");
  const admin = () => role("admin");
  const stages = {
    ready: "Ready",
    setup: "Needs setup",
    hold: "On hold",
    posted: "Already posted",
    below: "Below minimum",
  };
  const formats = { flat: "Flat billing fee", annual: "Monthly finance charge" };
  const site = (id) => (id ? window.enamelOffice.siteName(id) : "No home office");
  const moneyInput = (id, label, n = 0) =>
    field(id, label, "text", (n / 100).toFixed(2), 'inputmode="decimal" required');
  const sub = (s) => `<small class="lf-meta">${esc(s)}</small>`;
  const latest = () =>
    [...new Map(records(rules).map((r) => [r.billing_type.toLowerCase(), r])).values()].sort(
      (a, b) => a.billing_type.localeCompare(b.billing_type),
    );
  const policy = (p) =>
    p?.method === "annual"
      ? `${p.annual_bps / 100}% annual ÷ 12`
      : p?.method === "flat"
        ? `${money(p.amount_cents)} flat`
        : "No active rule";
  const explain = (p) =>
    p
      ? `<div class="lf-policy"><strong>${esc(policy(p))}</strong>${sub(`Over ${p.age_days} days · Minimum overdue base ${money(p.balance_min_cents)}`)}${p.method === "annual" ? sub(`Skip below ${money(p.skip_below_cents)} · Minimum ${money(p.minimum_cents)} · ${p.maximum_cents ? `Cap ${money(p.maximum_cents)}` : "No additional cap"}`) : ""}${sub(p.delivery_days ? `Requires a household statement marked delivered within ${p.delivery_days} days` : "No statement delivery requirement")}</div>`
      : "";
  const help =
    "Fictional billing only. These adjustments do not run automatically. Verify the recorded household agreement and all amounts before posting.";
  const shortcut = () => b("Overdue charge list", "lf-board");
  const cycles = () => b("Review billing cycles", "jump:Finance:0:Billing cycles");
  const manage = () => (admin() ? b("Set charge rules", "jump:Finance:0:Charge rules") : "");
  const ruleRows = () =>
    latest().map((r) =>
      row([
        `<strong>${esc(r.billing_type)}</strong>${sub(`v${r.version} · ${r.enabled ? "Active" : "Retired"}`)}`,
        explain(r.policy),
        esc(r.note) + sub(r.recorded_by.name),
        actions(
          b(r.enabled ? "Revise" : "Restore", `lf-rule:${r.id}`),
          b("Versions", `lf-versions:${r.id}`),
          r.enabled ? b("Retire", `lf-retire:${r.id}`) : "",
        ),
      ]),
    );
  function settings() {
    const rows = ruleRows();
    return `<div class="lf-host">${toolbar(config, "One current rule per billing type. New versions require the household terms to be reviewed again.", actions(shortcut(), b("New charge rule", "lf-rule", "")))}
     ${notice(help)}
     ${rows.length ? panel("Billing type rules", table(["Billing type", "Calculation", "Revision note", "Actions"], rows)) : notice("Add a rule that matches a billing type in Billing cycles.")}${actions(cycles())}</div>`;
  }
  section("Finance", "Checkout", config, settings, admin);
  action("lf-rule", (id) => {
    const old = byId(rules, id),
      p = old?.policy || {},
      token = requestId();
    const options = [...new Set(records("billing_cycles").map((c) => c.settings.billing_type))];
    dialog(
      old ? "Revise charge rule" : "New charge rule",
      field(
        "billing",
        "Billing type",
        "text",
        old?.billing_type || "",
        `required list="lf-types" maxlength=50 ${old ? "readonly" : ""}`,
      ) +
        select(
          "method",
          "Calculation",
          Object.entries(formats),
          p.method || "flat",
          'id="lf-method"',
        ) +
        `<datalist id="lf-types">${options.map((n) => `<option value="${esc(n)}"></option>`).join("")}</datalist>` +
        field(
          "age",
          "Older than (days)",
          "number",
          p.age_days ?? 30,
          "required min=1 max=3650 step=1",
        ) +
        moneyInput("base", "Minimum overdue balance ($)", p.balance_min_cents) +
        `<div class="wide" id="lf-flat">${moneyInput("flat", "Flat fee ($)", p.amount_cents)}</div>
     <div class="wide" id="lf-annual"><div class="lf-pair">
     ${moneyInput("annual", "Annual rate (%)", p.annual_bps)}
     ${moneyInput("skip", "Skip charges below ($)", p.skip_below_cents)}
     ${moneyInput("min", "Minimum charge ($)", p.minimum_cents)}
     ${moneyInput("max", "Maximum charge ($)", p.maximum_cents)}
     </div>${sub("Multiply the eligible family balance by the annual rate divided by 12. Round once, check the skip threshold, then apply the minimum and maximum. Zero turns off a limit.")}</div>` +
        field(
          "delivery",
          "Delivery required within (days)",
          "number",
          p.delivery_days ?? 0,
          "required min=0 max=365 step=1",
        ) +
        field("reason", "Revision note", "text", "", "required maxlength=500") +
        note(
          "Use zero for no delivery requirement. A positive value requires a family statement marked delivered with the current billing preferences. Prior fees and payment plan interest do not accrue additional charges.",
        ) +
        confirm("I reviewed this fictional billing rule and its calculation."),
      (d) => {
        const isFlat = d.method === "flat";
        const policy = {
          method: d.method,
          age_days: +d.age,
          balance_min_cents: cents(d.base),
          delivery_days: +d.delivery,
          amount_cents: isFlat ? cents(d.flat) : 0,
          annual_bps: isFlat ? 0 : cents(d.annual, 10000),
          skip_below_cents: isFlat ? 0 : cents(d.skip),
          minimum_cents: isFlat ? 0 : cents(d.min),
          maximum_cents: isFlat ? 0 : cents(d.max),
        };
        return api(path + "rule", {
          billing_type: d.billing,
          previous_id: old?.id ?? null,
          enabled: true,
          policy,
          note: d.reason,
          confirm: true,
          request_id: token,
        });
      },
      "Save charge rule",
      true,
    );
    adjust();
  });
  function adjust() {
    const flat = $("#lf-method").value === "flat";
    for (const [selector, hide] of [
      ["#lf-flat", !flat],
      ["#lf-annual", flat],
    ]) {
      const container = $(selector);
      container.hidden = hide;
      container.querySelectorAll("input").forEach((el) => (el.disabled = hide));
    }
  }
  action("lf-retire", (id) => {
    const old = byId(rules, id),
      token = requestId();
    dialog(
      "Retire billing rule",
      note(`${old.billing_type} · Existing authorizations will stop matching.`) +
        field("note", "Retirement note", "text", "", "required maxlength=500") +
        confirm("Stop this rule."),
      (d) =>
        api(path + "rule", {
          billing_type: old.billing_type,
          previous_id: old.id,
          enabled: false,
          note: d.note,
          confirm: true,
          request_id: token,
        }),
      "Retire rule",
    );
  });
  action("lf-versions", (id) => {
    const r = byId(rules, id);
    const history = records(rules).filter(
      (p) => p.billing_type.toLowerCase() === r.billing_type.toLowerCase(),
    );
    paper(
      "Charge rule history",
      `<article><h2>${esc(r.billing_type)}</h2>${history
        .reverse()
        .map(
          (p) =>
            `<section><h3>v${p.version} · ${p.enabled ? "Active" : "Retired"}</h3>${explain(p.policy)}<p>${esc(p.note)}</p>${sub(`${p.recorded_by.name} · ${new Date(p.created_at).toLocaleString()}`)}</section>`,
        )
        .join("")}</article>`,
    );
  });
  let data, q, selected, page, mode;
  function reset() {
    q = { status: "", type: "", office: "", term: "" };
    data = null;
    page = 0;
    selected = new Set();
    mode = "work";
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  action("lf-board", () => {
    reset();
    go("Finance", title);
  });
  const size = 25;
  const sum = (rows) => rows.reduce((n, r) => n + r.amount_cents, 0);
  const list = () =>
    data.rows.filter(
      (r) =>
        (!q.status || q.status === r.status) &&
        (!q.type || q.type === r.billing_type) &&
        (!q.office || q.office === String(r.site_id || 0)) &&
        (!q.term ||
          r.members.some((m) =>
            `${m.name} #${m.patient_id}`.toLowerCase().includes(q.term.toLowerCase().trim()),
          )),
    );
  const pageRows = () => list().slice(page * size, (page + 1) * size);
  const chosen = () => list().filter((r) => selected.has(r.patient_id));
  const find = (id) => data.rows.find((r) => r.patient_id === +id);
  const who = (r) =>
    `<strong>${esc(r.name)} #${r.patient_id}</strong>${sub(`${r.billing_type || "No billing type"} · ${site(r.site_id)}`)}`;
  const termsButton = (r) =>
    !writable()
      ? ""
      : actions(
          r.can_enable && !r.authorized
            ? b(r.enabled ? "Reconfirm terms" : "Enable charges", `lf-terms:${r.patient_id}:on`)
            : "",
          r.enabled ? b("Stop charges", `lf-terms:${r.patient_id}:off`) : "",
        );
  function calculation(r) {
    return `<div class="lf-evidence">${who(r)}${explain(r.policy)}
    ${table(
      ["Family member", "Aged", "Available credit", "Eligible"],
      r.members.map((m) =>
        row([
          esc(`${m.name} #${m.patient_id}`),
          money(m.aged_cents),
          money(m.credit_cents),
          money(m.base_cents),
        ]),
      ),
    )}
    <div class="lf-totals"><span>Overdue ${money(r.base_cents)}</span><span>Before limits ${money(r.raw_cents)}</span><strong>${r.ledger_id ? "Posted" : "Calculated fee"} ${money(r.amount_cents)}</strong></div></div>`;
  }
  function listRow(r) {
    const id = r.patient_id,
      eligible = r.status === "ready";
    const box =
      eligible && writable()
        ? `<input type="checkbox" class="lf-pick" data-id="${id}" aria-label="Select ${esc(r.name)} #${id}" ${selected.has(id) ? "checked" : ""}>`
        : "";
    return row([
      `<div class="lf-person">${box}<div>${who(r)}</div></div>`,
      esc(stages[r.status]) + sub(r.issues[0] || `Cycle ${r.cycle}`),
      money(r.base_cents) + sub(policy(r.policy)),
      eligible ? `<strong>${money(r.amount_cents)}</strong>` : "—",
      actions(b("Inspect", `lf-info:${id}`)) + termsButton(r),
    ]);
  }
  function bulk() {
    const s = chosen();
    return actions(
      b("Select ready on page", "lf-select"),
      b("Clear selection", "lf-none"),
      b(`Review ${s.length} · ${money(sum(s))}`, "lf-review", "", s.length ? "" : "disabled"),
    );
  }
  function pageMarkup() {
    const rows = list();
    if (!rows.length)
      return notice("No matching households. Change the filters or check Billing cycles.");
    return `<div class="lf-tools"><span>${page * size + 1}–${Math.min(rows.length, (page + 1) * size)} of ${rows.length}</span>
    ${page > 0 ? b("Previous", "lf-page:-1") : ""}${rows.length > (page + 1) * size ? b("Next", "lf-page:1") : ""}
    ${writable() ? `<div id="lf-batch">${bulk()}</div>` : ""}</div>
    ${table(["Guarantor", "Status", "Overdue base", "Charge", "Actions"], pageRows().map(listRow))}`;
  }
  function work(d) {
    data = d;
    selected.clear();
    page = 0;
    const typeList = [...new Set(d.rows.map((r) => r.billing_type).filter(Boolean))].sort();
    const officeList = [...new Map(d.rows.map((r) => [String(r.site_id || 0), site(r.site_id)]))];
    const order = Object.keys(stages);
    data.rows.sort(
      (a, b) => order.indexOf(a.status) - order.indexOf(b.status) || a.name.localeCompare(b.name),
    );
    const active = data.rows.filter((r) => r.status === "ready");
    return `${summary([
      ["Ready", active.length, "Eligible households"],
      ["Proposed", money(sum(active)), d.today],
      ["On hold", d.rows.filter((r) => r.status === "hold").length, "Check household details"],
      ["Already posted", d.rows.filter((r) => r.status === "posted").length, "This month or cycle"],
    ])}
     ${notice(help)}
     <div id="lf-filters">${field("term", "Family member", "search", q.term, 'id="lf-search" placeholder="Name or #ID" autocomplete="off"')}${select("status", "Status", [["", "Every status"], ...Object.entries(stages)], q.status)}${select("type", "Billing type", [["", "All types"], ...typeList], q.type)}${select("office", "Home office", [["", "All offices"], ...officeList], q.office)}${b("Reset", "lf-board")}</div>
     <div id="lf-list">${pageMarkup()}</div>`;
  }
  const corrections = () => new Map(records(offsets).map((r) => [r.charge_id, r]));
  function history() {
    const all = records(fees).slice().reverse();
    const offset = corrections();
    if (!all.length) return notice("No overdue adjustments have been posted.");
    return panel(
      "Overdue charge register",
      table(
        ["Guarantor", "Day", "Original", "Correction", "Actions"],
        all.map((r) => {
          const correction = offset.get(r.id);
          return row([
            who(r),
            r.day + sub(`Batch #${r.batch_id} · Ledger #${r.ledger_id}`),
            money(r.amount_cents) + sub(policy(r.policy)),
            correction
              ? money(-correction.amount_cents) +
                sub(`${correction.day} · Entry #${correction.credit_id}`)
              : "—",
            actions(
              b(`Review #${r.id}`, `lf-receipt:${r.id}`),
              b("Account", `jump:Account:${r.patient_id}:Ledger & insurance`),
              writable() && !correction ? b("Correct", `lf-offset:${r.id}`) : "",
            ),
          ]);
        }),
      ),
      b("Export register", "lf-export"),
    );
  }
  function draw() {
    data = null;
    return `<div class="lf-host">${toolbar(title, "Review one monthly adjustment per eligible guarantor. The worklist uses today’s account balances.", actions(cycles(), manage(), b("Refresh", "refresh")))}
    <div class="lf-tabs">${b("Review households", "lf-tab:work", mode === "work" ? "" : "secondary")}${b("Posted charges", "lf-tab:history", mode === "history" ? "" : "secondary")}</div>
    ${mode === "history" ? history() : remote(path + "work", work)}</div>`;
  }
  section("Finance", "Checkout", title, draw, allowed);
  action("lf-tab", (m) => {
    mode = m;
    render();
  });
  function redraw() {
    if ($("#lf-list")) $("#lf-list").innerHTML = pageMarkup();
  }
  function filter(e) {
    q[e.target.name] = e.target.value;
    page = 0;
    selected.clear();
    redraw();
  }
  document.addEventListener("input", (e) => {
    if (e.target.id === "lf-search") filter(e);
  });
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (el.id === "lf-method") adjust();
    if (el.closest("#lf-filters") && el.name !== "term") filter(e);
    if (el.matches(".lf-pick")) {
      if (el.checked && selected.size >= 50) {
        el.checked = false;
        notify("Review 50 households or fewer.");
        return;
      }
      if (el.checked) selected.add(+el.dataset.id);
      else selected.delete(+el.dataset.id);
      $("#lf-batch").innerHTML = bulk();
    }
  });
  action("lf-page", (n) => {
    page += +n;
    redraw();
  });
  action("lf-select", () => {
    const result = new Set([
      ...selected,
      ...pageRows()
        .filter((r) => r.status === "ready")
        .map((r) => r.patient_id),
    ]);
    if (result.size > 50) throw Error("Choose 50 households or fewer.");
    selected = result;
    redraw();
  });
  action("lf-none", () => {
    selected.clear();
    redraw();
  });
  action("lf-info", (id) => {
    const r = find(id);
    const agreements = records(terms)
      .filter((t) => t.patient_id === +id)
      .reverse();
    const lines = r.members.flatMap((m) =>
      m.lines.map((l) => row([esc(m.name), `#${l.ledger_id}`, l.day, l.age, money(l.open_cents)])),
    );
    paper(
      "Review household",
      `<article><h2>${esc(stages[r.status])}</h2>
      ${r.issues.length ? notice(r.issues.join(" · ")) : ""}${calculation(r)}
      <p>Cycle ${esc(r.cycle || "Pending")} · Last delivery ${esc(r.delivered || "None")} · Last charge ${esc(r.last_fee || "None")}</p>
      <p>Unapplied credits reduce overdue balances on their own charts. Prior fees and payment plan interest stay out of the calculation.</p>
      ${lines.length ? table(["Member", "Entry", "Aging from", "Days", "Open"], lines) : ""}
      <h3>Household terms</h3>${
        agreements.length
          ? table(
              ["Day", "Rule", "Action", "Source", "Staff"],
              agreements.map((a) =>
                row([
                  a.day,
                  a.rule_id ? `#${a.rule_id}` : "—",
                  a.enabled ? "Enabled" : "Stopped",
                  esc(a.reference),
                  esc(a.recorded_by.name),
                ]),
              ),
            )
          : notice("No fee agreement recorded.")
      }</article>`,
    );
  });
  action("lf-terms", (id, mode) => {
    const r = find(id),
      token = requestId(),
      enable = mode === "on";
    dialog(
      enable ? "Record household terms" : "Stop overdue charges",
      `<div class="wide">${who(r)}${explain(r.policy)}${sub(r.members.map((m) => m.name).join(" · "))}</div>` +
        note(
          enable
            ? "Record the previously reviewed fictional agreement. This sets the terms for future staff review and posts no charge. A changed rule, family or billing preference requires a new review."
            : "Existing charges remain in the register. Use a correction there to offset a posting.",
        ) +
        field(
          "ref",
          enable ? "Agreement reference" : "Reason to stop",
          "text",
          "",
          "maxlength=300 required",
        ) +
        confirm(
          enable
            ? "I reviewed the household agreement and the current terms."
            : "Stop new charges on this household.",
        ),
      (d) =>
        api(path + "terms", {
          patient_id: r.patient_id,
          digest: r.digest,
          enabled: enable,
          reference: d.ref,
          confirm: true,
          request_id: token,
        }),
      enable ? "Save household terms" : "Stop charges",
    );
  });
  action("lf-review", async () => {
    const input = () => ({
      items: chosen().map((r) => ({ patient_id: r.patient_id, digest: r.digest })),
    });
    const node = $("#lf-batch"),
      epoch = window.enamelSessionEpoch,
      request = input(),
      token = requestId();
    const result = await api(path + "preview", request);
    if (
      !node.isConnected ||
      epoch !== window.enamelSessionEpoch ||
      JSON.stringify(input()) !== JSON.stringify(request)
    )
      return;
    dialog(
      "Review overdue charges",
      note(
        `${result.day} · ${result.rows.length} ${result.rows.length === 1 ? "household" : "households"} · ${money(result.total_cents)}. Posting adds a separate adjustment to each guarantor’s account.`,
      ) +
        `<div class="wide lf-review">${result.rows.map((r) => calculation(r)).join("")}</div>` +
        confirm(
          `I checked each household and authorize ${money(result.total_cents)} in fictional adjustments.`,
        ),
      () =>
        api(path + "post", {
          request,
          digest: result.digest,
          expected_cents: result.total_cents,
          request_id: token,
          confirm: true,
        }),
      "Post charges",
      true,
    );
  });
  action("lf-receipt", (id) => {
    const r = byId(fees, id),
      correction = corrections().get(+id);
    paper(
      "Charge record",
      `<article><h2>Charge #${r.id} · ${r.day}</h2>${calculation(r)}
    <p>Batch #${r.batch_id} · Ledger #${r.ledger_id} · Terms #${r.agreement_id} · Rule #${r.rule_id} · ${esc(r.recorded_by.name)}</p>
    ${correction ? `<h3>Offset ${money(-r.amount_cents)} · ${correction.day}</h3><p>Ledger #${correction.credit_id} · ${esc(correction.reason)} · ${esc(correction.recorded_by.name)}</p>` : ""}</article>`,
    );
  });
  action("lf-export", () => {
    const links = corrections();
    return download(
      "overdue-charges",
      [
        [
          "Day",
          "Batch",
          "Guarantor",
          "Patient number",
          "Type",
          "Rule",
          "Terms",
          "Base cents",
          "Posted cents",
          "Ledger",
          "Offset date",
          "Correction cents",
          "Offset ledger",
        ],
        ...records(fees).map((r) => {
          const voided = links.get(r.id);
          return [
            r.day,
            r.batch_id,
            r.name,
            r.patient_id,
            r.billing_type,
            r.rule_id,
            r.agreement_id,
            r.base_cents,
            r.amount_cents,
            r.ledger_id,
            voided?.day || "",
            voided ? -r.amount_cents : 0,
            voided?.credit_id || "",
          ];
        }),
      ],
      "csv",
    );
  });
  action("lf-offset", (id) => {
    const fee = byId(fees, id),
      token = requestId();
    dialog(
      "Offset overdue charge",
      note(
        `${fee.name} #${fee.patient_id} · ${fee.day} · ${money(fee.amount_cents)}. Record an equal, opposite adjustment and apply it to entry #${fee.ledger_id}. The original stays on the account.`,
      ) +
        field("reason", "Correction reason", "text", "", "maxlength=500 required") +
        confirm("I reviewed the original charge and approve the offset."),
      (d) =>
        api(path + "offset", {
          charge_id: fee.id,
          ledger_id: fee.ledger_id,
          amount_cents: fee.amount_cents,
          reason: d.reason,
          request_id: token,
          confirm: true,
        }),
      "Post offset",
    );
  });
})();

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
    remote,
    dialog,
    confirm,
    requestId,
    note,
    notice,
    select,
    cents,
    summary,
  } = workspace;
  const title = "Statement messages",
    history = () => records("statement_messages"),
    write = () => role("admin");
  const root = (v) => v.root_id || v.id;
  const latest = () =>
    Array.from(new Map(history().map((x) => [root(x), x])).values()).sort(
      (a, b) => a.rule.priority - b.rule.priority,
    );
  const age = [
    ["any", "Any age"],
    ["current", "0–30 days"],
    ["31", "31–60 days"],
    ["61", "61–90 days"],
    ["91", "91+ days"],
  ];
  const claims = [
    ["any", "Any claim status"],
    ["open", "Open claims"],
    ["none", "No open claims"],
  ];
  const plans = [
    ["any", "Any plan status"],
    ["active", "Active plan"],
    ["none", "No active plans"],
  ];
  const payments = [
    ["any", "Any payment date"],
    ["never", "No net patient payment"],
    ...[30, 60, 90, 120, 180, 365].map((v) => [String(v), `${v}+ days ago or none`]),
  ];
  const offices = () => [
    ["", "All offices"],
    ...records("office_sites").map((o) => [o.id, o.name]),
  ];
  const word = (opts, value) => opts.find(([k]) => k === value)?.[1] || "";
  const page = (s) =>
    `<div class="stm-tags">${[
      word(age, s.age),
      s.billing_type || "",
      s.site_id ? window.enamelOffice.siteName(s.site_id) : "",
      s.minimum_cents ? `From ${money(s.minimum_cents)}` : "",
      s.claims !== "any" ? word(claims, s.claims) : "",
      s.plans !== "any" ? word(plans, s.plans) : "",
      s.missed ? `${s.missed}+ overdue installments` : "",
      s.last_payment !== "any" ? word(payments, s.last_payment) : "",
      s.emphasis === "strong" ? "Bold" : "",
    ]
      .filter(Boolean)
      .map((t) => `<span>${esc(t)}</span>`)
      .join("")}</div>`;
  function card(x, rows) {
    const versions = history()
      .filter((h) => root(h) === root(x))
      .reverse();
    const s = x.rule,
      matching = rows.filter((r) => r.notice?.rule_id === x.id);
    let tools = write()
      ? actions(
          b(x.enabled ? "Edit rule" : "Restore rule", `stm-edit:${x.id}`),
          b("Duplicate", `stm-copy:${x.id}`),
          x.enabled ? b("Retire", `stm-retire:${x.id}`) : "",
        )
      : "";
    return `<article class="stm-card"><div class="stm-head"><div><small>${x.enabled ? `Priority ${s.priority}` : "Retired"} · Edition ${versions.length}</small><h3>${esc(s.name)}</h3></div>${tools}</div>
     ${page(s)}
     <p class="${s.emphasis === "strong" ? "stm-bold" : ""}">${esc(s.body)}</p>
     <div class="stm-history">${matching.length ? `<details><summary>${matching.length} ready to review</summary>${matching.map((r) => `<div><b>${esc(r.name)} · #${r.patient_id}</b><p>${esc(r.notice.body)}</p></div>`).join("")}</details>` : ""}
     <details><summary>Rule history</summary>${versions.map((h) => `<div><b>${esc(h.enabled ? "Published" : "Retired")} · ${esc(h.recorded_by.name)} · ${esc(date(h.created_at))} · Priority ${h.rule.priority}</b>${page(h.rule)}<p>${esc(h.rule.body)}</p></div>`).join("")}</details></div></article>`;
  }
  function renderMessages(view) {
    const list = latest(),
      live = list.filter((x) => x.enabled),
      retired = list.filter((x) => !x.enabled);
    const enrolled = view.rows.filter((r) => r.settings?.include_notice),
      ready = enrolled.filter((r) => r.status === "ready"),
      matched = ready.filter((r) => r.notice);
    return `<div id="stm-work">${toolbar(title, "Add one practice reminder to participating family statements. The lowest matching priority number wins.", actions(b("Review billing cycles", "jump:Finance:0:Billing cycles"), write() ? b("New rule", "stm-edit:0", "") : ""))}
    ${summary([
      ["Published rules", live.length, "First match applies"],
      ["Participating", enrolled.length, "Households opted in"],
      ["Ready with a match", matched.length, "Preview before preparing"],
      ["Ready without a match", ready.length - matched.length, "No extra message"],
    ])}
    ${live.map((x) => card(x, ready)).join("") || notice("No rules published. Families still receive their usual statement note.")}
    ${retired.length ? `<details class="stm-retired"><summary>Retired rules (${retired.length})</summary>${retired.map((x) => card(x, [])).join("")}</details>` : ""}
    ${notice("Enable reminders in each household’s billing preferences. Age uses the oldest unpaid bucket before insurance and installment reductions. The minimum applies to the amount requested. A change to the selected rule stops an unissued copy from being printed or marked as delivered.")}</div>`;
  }
  section(
    "Finance",
    "Checkout",
    title,
    () => remote("cycles/board", renderMessages),
    () => role("admin", "billing", "read_only"),
  );
  const payload = (x, req) => ({
    root_id: x ? root(x) : null,
    last_id: x?.id || null,
    request_id: req,
    confirm: true,
  });
  function example() {
    const target = $("#stm-example");
    if (!target) return;
    const body = $("#form [name=body]")?.value || "";
    const strong = $("#form [name=emphasis]")?.value === "strong";
    target.classList.toggle("stm-bold", strong);
    target.textContent =
      body.replaceAll("{amount}", "$75.00").replaceAll("{due_date}", dayOffset(localDate(), 30)) ||
      "Type a reminder to see it here.";
  }
  document.addEventListener("input", (e) => {
    if (["body", "emphasis"].includes(e.target.name) && $("#stm-example")) example();
  });
  function edit(id, copy = false) {
    const x = byId("statement_messages", id),
      s = x?.rule || {},
      req = requestId();
    const next = new Set(
      latest()
        .filter((x) => x.enabled)
        .map((x) => x.rule.priority),
    );
    let priority = 10;
    while (priority <= 990 && next.has(priority)) priority += 10;
    if (priority > 999) priority = 1;
    dialog(
      copy
        ? "Duplicate message rule"
        : x?.enabled
          ? "Edit message rule"
          : x
            ? "Restore message rule"
            : "New message rule",
      field("name", "Internal rule name", "text", s.name || "", "required maxlength=64") +
        field(
          "priority",
          "Priority (1 goes first)",
          "number",
          copy ? priority : s.priority || priority,
          "required min=1 max=999",
        ) +
        select("site_id", "Guarantor office", offices(), s.site_id || "") +
        field(
          "billing_type",
          "Billing type",
          "text",
          s.billing_type || "",
          `maxlength=50 placeholder="All billing types" list="stm-types"`,
        ) +
        `<datalist id="stm-types">${Array.from(
          new Set(records("billing_cycles").map((r) => r.settings.billing_type)),
        )
          .map((x) => `<option value="${esc(x)}"></option>`)
          .join("")}</datalist>` +
        select("age", "Oldest open balance", age, s.age || "any") +
        field(
          "minimum",
          "Minimum requested ($)",
          "text",
          ((s.minimum_cents || 0) / 100).toFixed(2),
          'required inputmode="decimal"',
        ) +
        select("last_payment", "Last household payment", payments, s.last_payment || "any") +
        select("claims", "Insurance", claims, s.claims || "any") +
        select("plans", "Installments", plans, s.plans || "any") +
        field(
          "missed",
          "Minimum overdue installments",
          "number",
          s.missed || 0,
          "required min=0 max=120",
        ) +
        note(
          "Use Active plan for an overdue installment minimum. Last payment counts patient receipts after linked refunds. The amount field uses the requested portion due, which may be an estimate.",
        ) +
        field("body", "Reminder on statement", "textarea", s.body || "", "required maxlength=450") +
        select(
          "emphasis",
          "Appearance",
          [
            ["standard", "Regular"],
            ["strong", "Bold"],
          ],
          s.emphasis || "standard",
        ) +
        `<div class="stm-fields"><b>Available fields</b><small>{amount} · {due_date}</small></div>
      <div class="wide stm-selected"><small>Sample for $75.00 due in 30 days</small><p id="stm-example"></p></div>` +
        confirm("I reviewed the wording, criteria and priority for participating households."),
      (f) =>
        api("cycles/messages", {
          ...payload(copy ? null : x, req),
          enabled: true,
          rule: {
            name: f.name,
            priority: +f.priority,
            site_id: +f.site_id || null,
            billing_type: f.billing_type,
            age: f.age,
            last_payment: f.last_payment,
            claims: f.claims,
            plans: f.plans,
            missed: +f.missed,
            minimum_cents: cents(f.minimum),
            body: f.body,
            emphasis: f.emphasis,
          },
        }),
      "Publish rule",
      true,
    );
    example();
  }
  action("stm-edit", (id) => edit(id));
  action("stm-copy", (id) => edit(id, true));
  action("stm-retire", (id) => {
    const x = byId("statement_messages", id),
      req = requestId();
    dialog(
      "Retire statement message",
      note(
        `Retire “${x.rule.name}”. Lower priority messages may apply instead. Recheck any prepared copies before handing them out.`,
      ) + confirm("I reviewed the effect on participating households."),
      () => api("cycles/messages", { ...payload(x, req), enabled: false }),
      "Retire rule",
    );
  });
})();

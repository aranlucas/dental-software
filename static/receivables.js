"use strict";
(() => {
  const {
    role,
    records,
    action,
    actions,
    button: b,
    section,
    remote,
    select,
    summary,
    download,
    notice,
    dialog,
    check,
    confirm,
    requestId,
    note,
    paper,
    cents,
  } = workspace;
  const { groups, subset, promises, sum, csv } = arModel;
  const title = "Receivables";
  const writable = () => role("admin", "billing");
  const site = (id) => window.enamelOffice.siteName(id);
  let q = {},
    data = null,
    all = [],
    page = 0;
  const size = 30;
  const defaults = () => ({ mode: "family", status: "open", sort: "next" });
  function reset() {
    q = defaults();
    page = 0;
    data = null;
    all = [];
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  const options = (items, selected) =>
    Array.from(new Set([...items, selected].filter(Boolean))).sort();
  function controls() {
    const pick = (name, label, choices) => select("ar_" + name, label, choices, q[name]);
    const input = (name, label, type = "text") =>
      field(
        "ar_" + name,
        label,
        type,
        q[name] || "",
        `autocomplete="off" ${type === "text" ? 'inputmode="decimal"' : ""}`,
      );
    const dates = [
      ["", "Any date"],
      ["none", "No history"],
      ...[30, 60, 90, 120, 180, 365].map((n) => [String(n), `${n}+ days ago or none`]),
    ];
    const sites = records("office_sites");
    const providers = data.families.flatMap((f) => [
      f.provider,
      ...f.members.map((m) => m.provider),
    ]);
    return `<div id="ar-controls">
 <div class="rcm-filters">${input("search", "Search receivables", "search")}
 ${pick("mode", "Group accounts by", [
   ["family", "Guarantor"],
   ["patient", "Individual chart"],
 ])}
 ${pick("status", "Account list", [
   ["open", "Balance due"],
   ["all", "All activity"],
   ["contact", "Open without an assigned task or hold"],
   ["due", "Staff follow-up due"],
   ["hold", "On hold"],
   ["promise", "Promise outstanding"],
   ["credit", "Separate credit"],
 ])}
 ${pick("age", "Balance age", [
   ["", "Any age"],
   ["1", "Over 30 days"],
   ["2", "Over 60 days"],
   ["3", "Over 90 days"],
 ])}
 ${pick("sort", "Order by", [
   ["next", "Follow-up priority"],
   ["name", "Name"],
   ["amount", "Largest balance"],
   ["age", "Oldest bucket"],
   ["receipt", "Earliest payment"],
   ["billed", "Earliest statement"],
   ["contact", "Earliest contact"],
 ])}
 ${b("Clear filters", "ar-reset")}</div>
 <details class="ar-advanced"><summary>Payment, promise and visit filters</summary>
 <div class="rcm-filters">${input("minimum", "Minimum balance ($)")}${input("maximum", "Maximum balance ($)")}
 ${pick("promise", "Payment promise", [["", "Any"], ["any", "Any promise"], ...Object.entries(promises)])}
 ${pick("paid", "Last patient payment", dates)}${pick("billed", "Last statement", dates)}${pick("called", "Last billing contact", dates)}
 ${pick("type", "Billing type", [
   ["", "All types"],
   ...options(
     data.families.map((f) => f.billing_type),
     q.type,
   ),
 ])}
 ${pick("provider", "Primary provider", [["", "All providers"], ...options(providers, q.provider)])}
 ${sites.length ? pick("office", "Guarantor location", [["", "All locations"], ["none", "Unassigned"], ...sites.map((s) => [s.id, s.name])]) : ""}
 ${pick("owner", "Task assigned to", [["", "Anyone"], ["none", "Unassigned"], ...Array.from(new Map(data.families.flatMap((f) => f.members.flatMap((m) => m.linked_tasks.filter((t) => t.status === "open" && t.assignee_id).map((t) => [String(t.assignee_id), t.assignee]))))).sort((a, b) => a[1].localeCompare(b[1]))])}
 ${pick("cover", "Insurance claims", [
   ["", "Any"],
   ["open", "Open claims"],
   ["none", "No open claims"],
 ])}
 ${pick("plan", "Installment agreement", [
   ["", "Any"],
   ["yes", "Active plan"],
   ["no", "No active plan"],
 ])}
 ${pick("visits", "Upcoming visit", [
   ["", "Any"],
   ["future", "Scheduled"],
   ["none", "No booking"],
 ])}</div></details></div>`;
  }
  function filtered() {
    const min = q.minimum ? cents(q.minimum, Number.MAX_SAFE_INTEGER) : 0;
    const max = q.maximum ? cents(q.maximum, Number.MAX_SAFE_INTEGER) : null;
    if (max != null && min > max) throw Error("Enter a minimum no greater than the maximum.");
    const bound = (key) =>
      !q[key] || q[key] === "none" ? q[key] : dayOffset(data.today, -Number(q[key]));
    return subset(
      all,
      { ...q, min, max, paid: bound("paid"), billed: bound("billed"), called: bound("called") },
      data.today,
    );
  }
  function detail(m) {
    const p = m.promise,
      t = m.task,
      id = m.patient_id;
    const payment = m.last_receipt;
    const flags = [
      m.hold ? "Statement hold" : "",
      m.open_claim ? "Open claim" : "",
      m.payment_plan ? "Active plan" : "",
    ].filter(Boolean);
    return `<section class="ar-chart">
    <div><b>${esc(m.name)} · #${id}</b><span>${money(m.balance_cents)}</span>${flags.length ? `<small>${flags.join(" · ")}</small>` : ""}
   <small>${payment ? `Last receipt ${payment.date} · ${money(payment.amount_cents)}` : "No patient receipt"}</small>
   <small>Last visit ${m.last_visit || "—"} · Next ${m.next_visit || "—"}</small></div>
   <div>${p ? `<strong>${esc(promises[p.status])}</strong><small>Promised ${money(p.amount_cents)} by ${p.due}</small><small>Net receipts ${money(p.since_cents)} · Still unmatched ${money(p.remaining_cents)}</small>` : "<small>No current promise</small>"}
    ${t ? `<small>Task ${esc(t.status)} · ${esc(t.assignee || "Unassigned")} · ${esc(t.due)}</small>` : ""}
   <small>Contact ${m.last_contact || "—"} · Statement ${m.last || "—"}</small></div>
   ${actions(
     b("Open account", `jump:Account:${id}`),
     writable() ? b("Follow up", `cash-contact:${id}`) : "",
     writable() && t
       ? [
           b("Task", `task-edit:${t.id}`),
           ...m.linked_tasks
             .slice(1)
             .filter((x) => x.status === "open")
             .map((x) => b(`Task #${x.id} · ${x.due}`, `task-edit:${x.id}`)),
         ].join("")
       : "",
   )}
   </section>`;
  }
  function item(r) {
    const p = r.last_receipt;
    return `<article class="ar-card"><div class="ar-line">
   <div><b>${esc(r.name)}</b><small>${q.mode === "family" ? `Guarantor #${r.head} · ${r.members.length} ${r.members.length === 1 ? "chart" : "charts"}` : `#${r.id} · ${esc(r.guarantor)}`}</small>
   <small>${esc([r.type, r.provider, site(r.site)].filter(Boolean).join(" · "))}</small></div>
   <div><strong>${money(r.due)}</strong><small>Open balance</small>${r.credit ? `<small>${money(r.credit)} separate credit</small>` : ""}</div>
   <div><small>Last patient receipt</small>${p ? `<b>${money(p.amount_cents)}</b> · ${p.date}` : "—"}<small>Statement ${r.last || "—"}</small></div>
   <div>${r.held ? badge("Hold") : r.promise_cents ? `<b>${money(r.promise_cents)} unmatched</b>` : ""}<small>Contact ${r.last_contact || "—"}</small>
   ${r.next ? `<strong class="${r.next <= data.today ? "ar-urgent" : ""}">Follow-up ${r.next}</strong>` : "<small>No current task</small>"}</div></div>
   <details><summary>Review aging and activity</summary><div class="bcy-aging">${cycleModel.labels.map((x, i) => `<div><small>${x}</small><b>${money(r.aging[i])}</b></div>`).join("")}</div>${r.members.map(detail).join("")}</details></article>`;
  }
  function results() {
    let rows;
    try {
      rows = filtered();
    } catch (e) {
      return notice(e.message);
    }
    if (!rows.length) return notice("No accounts match the filters.");
    const start = page * size,
      slice = rows.slice(start, start + size),
      amount = sum(rows, "due"),
      old = amount - rows.reduce((s, v) => s + v.aging[0], 0);
    return (
      summary([
        [
          "Open balances",
          money(amount),
          `${rows.length} ${(q.mode === "family" ? "household" : "chart") + (rows.length === 1 ? "" : "s")}`,
        ],
        ["Over 30 days", money(old), "After personal credits"],
        ["Unmatched promises", money(sum(rows, "promise_cents")), "After linked refunds"],
        ["Separate credits", money(sum(rows, "credit")), "Kept on the same chart"],
      ]) +
      `<div class="bcy-tools"><span>${start + 1}–${start + slice.length} of ${rows.length}</span>${actions(start ? b("Previous", "ar-page:-1") : "", start + size < rows.length ? b("Next", "ar-page:1") : "", writable() && eligible(slice).length ? b("Assign reviews", "ar-assign", "") : "", b("Print aging", "ar-print"), b("Export CSV", "ar-export"))}</div>` +
      slice.map(item).join("")
    );
  }
  function draw(view) {
    data = view;
    all = groups(view.families, q.mode, view.today);
    page = 0;
    return `<div id="ar-work">${toolbar(title, `As of ${esc(data.today)} · Match payment promises to patient receipts and follow up on open balances.`, actions(b("Collections", "jump:Finance:0:Collections"), b("Billing cycles", "jump:Finance:0:Billing cycles"), b("Refresh", "refresh")))}
    ${controls()}<div id="ar-results">${results()}</div>
    ${notice("Matches count net patient receipts posted after the promise on that chart. Check intent with the patient. Insurance, adjustments, credit transfers and other family members’ receipts are excluded. Matching leaves tasks open for staff review.")}</div>`;
  }
  section(
    "Finance",
    "Checkout",
    title,
    () => remote("cycles/receivables", draw),
    () => writable() || role("read_only"),
  );
  function update() {
    if ($("#ar-results")) $("#ar-results").innerHTML = results();
  }
  document.addEventListener("input", (event) => {
    const el = event.target;
    if (!el.name?.startsWith("ar_") || !el.closest?.("#ar-controls")) return;
    const key = el.name.slice(3);
    q[key] = el.value;
    if (key === "mode") all = groups(data.families, q.mode, data.today);
    page = 0;
    update();
  });
  action("ar-reset", () => {
    reset();
    render();
  });
  action("ar-page", (delta) => {
    page = Math.max(0, page + Number(delta));
    update();
    $("#ar-results").scrollIntoView({ block: "start" });
  });

  function eligible(list) {
    return list.flatMap((r) =>
      r.members.filter((m) => m.assignable).map((m) => ({ ...m, guarantor: r.guarantor })),
    );
  }
  function updateCount() {
    const count = document.querySelectorAll("#ar-task-list input:checked").length;
    const counter = document.getElementById("ar-task-count");
    if (counter) counter.textContent = `${count} selected · 100 maximum`;
  }
  document.addEventListener("change", (event) => {
    if (event.target.closest?.("#ar-task-list")) updateCount();
  });
  action("ar-check", (which) => {
    document.querySelectorAll("#ar-task-list input").forEach((input, i) => {
      input.checked = which === "page" && i < 100;
    });
    updateCount();
  });
  action("ar-assign", () => {
    const matches = eligible(filtered().slice(page * size, (page + 1) * size));
    if (!matches.length) throw Error("No eligible chart on this page.");
    const key = requestId();
    const directory = records("team")
      .filter((x) => ["admin", "billing"].includes(x.role))
      .map((x) => [x.id, x.name]);
    const explain =
      q.mode === "family"
        ? "Each matching household includes all eligible member charts."
        : "Only matching charts appear here.";
    dialog(
      "Assign account reviews",
      note(
        `Choose charts on this page for internal follow-up. ${explain} Holds, credits, inactive patients and open billing reviews are excluded. The shared task omits amounts, comments and guarantor details. No message will be sent.`,
      ) +
        select(
          "assignee_id",
          "Billing team member",
          [["", "Choose staff"], ...directory],
          "",
          "required",
        ) +
        field("due_date", "Review date", "date", data.today, `required min="${data.today}"`) +
        `<div class="wide bcy-tools"><b id="ar-task-count">0 selected · 100 maximum</b>${actions(b(matches.length > 100 ? "Select first 100" : "Select page", "ar-check:page"), b("Clear selection", "ar-check:none"))}</div>
       <div class="wide" id="ar-task-list">${matches.map((m) => `<div>${check("account_" + m.patient_id, `${m.name} · #${m.patient_id}`)}<span>${money(m.net_due_cents)}</span><small>${esc(m.guarantor)} · ${m.promise ? esc(promises[m.promise.status]) : "No current promise"}</small></div>`).join("")}</div>` +
        confirm("I reviewed the selected charts for internal follow-up."),
      (d) => {
        const items = matches
          .filter((m) => d["account_" + m.patient_id])
          .map(({ patient_id, digest }) => ({ patient_id, digest }));
        if (!items.length || items.length > 100) throw Error("Choose one to 100 charts.");
        return api("cycles/assign", {
          items,
          assignee_id: Number(d.assignee_id),
          due_date: d.due_date,
          request_id: key,
          confirm: !!d.confirm,
        });
      },
      "Assign reviews",
    );
  });
  action("ar-export", () => download("receivables-" + data.today, csv(filtered(), site), "csv"));
  action("ar-print", () => {
    const rows = filtered();
    const body = rows.map((r) =>
      row([
        esc(r.name),
        ...r.aging.map(money),
        money(r.due),
        money(r.credit),
        r.last_receipt?.date || "—",
      ]),
    );
    body.push(
      row([
        "Total",
        ...cycleModel.labels.map((_, i) => money(rows.reduce((s, r) => s + r.aging[i], 0))),
        money(sum(rows, "due")),
        money(sum(rows, "credit")),
        "",
      ]),
    );
    paper(
      title,
      `<article class="ar-paper"><h2>Aging · ${data.today}</h2><p>Staff only · ${q.mode === "family" ? "Grouped by guarantor" : "Individual accounts"} · ${rows.length} shown</p>${table(["Name", "Current", "31–60", "61–90", "91+", "Due", "Credit", "Last paid"], body)}<p>Separate credits remain with each patient. Amounts include open claims and future installment principal.</p></article>`,
    );
  });
})();

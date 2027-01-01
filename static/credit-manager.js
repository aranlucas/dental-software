"use strict";
(() => {
  const {
    action,
    button: b,
    section,
    role,
    records,
    byId,
    actions,
    remote,
    select,
    summary,
    confirm,
    dialog,
    note,
    notice,
    paper,
    requestId,
    cents,
    go,
  } = workspace;
  const writable = () => role("admin", "billing");
  const allowed = () => writable() || role("read_only");
  const title = "Credit manager";
  const modes = {
    oldest: "Oldest charge first",
    provider: "Match provider first",
    manual: "Manual split",
  };
  const areas = {
    all: "All credits",
    ready: "Eligible for suggestions",
    manual: "Manual review",
    payer: "Insurance credit",
    plan: "Active installment charge",
    waiting: "No open charges",
  };
  const plans = () => records("credit_allocation_runs");
  const sum = (items, k) => items.reduce((n, r) => n + r[k], 0);
  const plain = (r) =>
    r.charges.filter((c) => !c.pending && !c.plan && ["procedure", "other"].includes(c.category));
  const available = (r) =>
    sum(
      r.credits.filter((c) => c.payer === "patient"),
      "remaining_cents",
    );
  const possible = (r) => Math.min(available(r), sum(plain(r), "open_cents"));
  const status = (r) => (possible(r) ? "ready" : r.charges.length ? "manual" : "waiting");
  const label = (l) =>
    l.code ||
    { other: "Other charge", opening: "Opening balance", adjustment: "Adjustment" }[l.category] ||
    "Charge";
  const key = (r) => ({ patient_id: r.patient_id, digest: r.digest });
  let current = {},
    q = {},
    checked = new Set(),
    active = null;
  const pageSize = 25;
  function reset() {
    current = {};
    q = { area: "all", term: "", mode: "oldest", page: 0 };
    checked.clear();
    active = null;
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) active = null;
  });
  function filter(r) {
    const term = q.term.trim().toLowerCase();
    const matches =
      !term ||
      [
        r.name,
        `#${r.patient_id}`,
        ...r.credits.flatMap((c) => [c.source, `#${c.receipt_id}`, c.receipt_provider]),
        ...r.charges.flatMap((c) => [c.provider, c.code, c.site]),
      ].some((v) => v?.toLowerCase().includes(term));
    return (
      matches &&
      (q.area === "all" ||
        status(r) === q.area ||
        (q.area === "payer" && r.credits.some((c) => c.payer === "insurance")) ||
        (q.area === "plan" && r.charges.some((c) => c.plan)))
    );
  }
  function display(d) {
    current = d;
    checked.clear();
    q.page = 0;
    current.rows.sort((a, b) => possible(b) - possible(a) || a.name.localeCompare(b.name));
    const credits = d.rows.flatMap((r) => r.credits),
      patientCash = d.rows.reduce((s, r) => s + available(r), 0);
    return `<section id="cm-area">
    ${summary([
      ["Accounts", d.rows.length, "With unapplied cash"],
      ["Patient credit", money(patientCash), "Includes family transfers"],
      [
        "Insurance credit",
        money(sum(credits, "remaining_cents") - patientCash),
        "Manual review only",
      ],
      ["Eligible", money(d.rows.reduce((n, r) => n + possible(r), 0)), "For automatic suggestions"],
    ])}
    <div class="cm-filter">
    ${field("cm-search", "Search credits", "search", q.term, 'id="cm-search" placeholder="Patient, receipt or provider" autocomplete=off')}
    ${select("cm-area", "Review group", Object.entries(areas), q.area, 'id="cm-filter"')}
    ${writable() ? select("cm-mode", "Apply patient cash", Object.entries(modes).slice(0, 2), q.mode, 'id="cm-mode"') : ""}
    ${b("Refresh", "refresh")}</div>
    ${writable() ? notice("Suggestions stay on the same chart. They skip insurance credits, pending claim amounts, active plans and adjustments. A provider match uses the receipt provider first, then the oldest eligible charges.") : ""}
    <div id="cm-list">${results()}</div>
    </section>`;
  }
  function draw() {
    current = {};
    return `<div id="credit-manager">${toolbar(title, "Review remaining cash and apply existing credit without recording another receipt.", actions(b("Allocation history", "cm-history"), b("Income report", "jump:Reports:0:Income allocation")))}${remote("income/credits", display)}</div>`;
  }
  section("Finance", "Checkout", title, draw, allowed);
  section(
    "Account",
    "Ledger & insurance",
    "Payment credits",
    () => {
      current = {};
      return `<div id="credit-manager">${toolbar("Payment credits", "Review unapplied receipts for this patient.", b("All credits", "cm-worklist"))}${remote(
        "income/credits",
        (d) => {
          current = d;
          const r = d.rows.find((x) => x.patient_id === Number(patientId));
          return r ? card(r, true) : notice("No unapplied payment credit for this patient.");
        },
      )}</div>`;
    },
    allowed,
  );
  action("cm-worklist", () => {
    reset();
    go("Finance", title);
  });
  const tag = (x) => `<small>${esc(x)}</small>`;
  const reason = (l) =>
    [l.plan ? "Active plan" : "", l.pending ? "Claim under review" : ""]
      .filter(Boolean)
      .join(" · ");
  const allowedAmount = (c, l) =>
    c.payer === "insurance"
      ? Math.min(c.limits[l.charge_id] || 0, c.remaining_cents)
      : l.plan
        ? 0
        : Math.min(l.open_cents, c.remaining_cents);
  function card(r, single = false) {
    const id = r.patient_id,
      estimate = possible(r);
    const lines = r.credits.map((c) =>
      row([
        `#${c.receipt_id} · ${esc(c.method || "Payment")}${tag(c.receipt_date)}`,
        c.payer === "insurance"
          ? `Claim #${c.claim_id}${tag(c.outcome_id ? "Reviewed breakdown" : "Review original service")}`
          : esc(c.source) + (c.transferred ? tag(`Transferred credit #${c.credit_id}`) : ""),
        esc(c.receipt_provider || "Unassigned"),
        `<strong>${money(c.remaining_cents)}</strong>`,
        writable() && r.charges.some((l) => allowedAmount(c, l) > 0)
          ? b("Choose charges", `cm-choose:${id}:${c.credit_id}`)
          : c.payer === "insurance"
            ? "Check claim"
            : "—",
      ]),
    );
    return `<article class="cm-chart">
    <div class="cm-top"><div class="cm-who">${!single && writable() && estimate ? `<input class="cm-selected" type="checkbox" data-id="${id}" aria-label="Select ${esc(r.name)} #${id}" ${checked.has(id) ? "checked" : ""}>` : ""}<div><strong>${esc(r.name)}</strong>${tag(`#${id} · ${areas[status(r)]}`)}</div></div>
    <div><strong>${money(sum(r.credits, "remaining_cents"))}</strong>${tag(`${money(estimate)} eligible · ${money(sum(r.charges, "open_cents"))} open`)}</div></div>
    <div class="cm-table">${table(["Receipt", "From", "Receipt provider", "Remaining", "Allocation"], lines)}</div>
    ${
      r.charges.length
        ? `<details><summary>Review ${r.charges.length} open ${r.charges.length === 1 ? "charge" : "charges"}</summary>${table(
            ["Charge", "Service", "Provider", "Restrictions", "Open"],
            r.charges.map((l) =>
              row([
                `#${l.charge_id} · ${esc(label(l))}`,
                esc(l.service_date),
                esc(l.provider || "Unassigned"),
                esc(reason(l) || "—"),
                money(l.open_cents),
              ]),
            ),
          )}</details>`
        : ""
    }
    ${actions(b("Open account", `jump:Account:${id}:Ledger & insurance`), b("Family checkout", `jump:Account:${id}:Checkout`), r.credits.some((x) => x.claim_id) ? b("Claim worklist", `jump:Claims:${id}:Claim worklist`) : "")}
   </article>`;
  }
  const visible = () => current.rows.filter(filter);
  const portion = () => visible().slice(q.page * pageSize, (q.page + 1) * pageSize);
  function chosen() {
    const selected = visible().filter((r) => checked.has(r.patient_id));
    return actions(
      b("Select eligible on page", "cm-select"),
      b("Clear selection", "cm-none"),
      b(
        `Review ${selected.length} · ${money(selected.reduce((s, r) => s + possible(r), 0))}`,
        "cm-review",
        "",
        selected.length ? "" : "disabled",
      ),
    );
  }
  function results() {
    const filtered = visible();
    if (!filtered.length) return notice("No unapplied cash matches this review.");
    const start = q.page * pageSize;
    return `<div class="cm-top"><span>${start + 1}–${Math.min(filtered.length, start + pageSize)} of ${filtered.length}</span>${actions(start ? b("Previous", "cm-page:-1") : "", start + pageSize < filtered.length ? b("Next", "cm-page:1") : "")}</div>
   ${writable() ? `<div id="cm-bulk">${chosen()}</div>` : ""}${portion()
     .map((r) => card(r))
     .join("")}`;
  }
  function refresh() {
    if ($("#cm-list")) $("#cm-list").innerHTML = results();
  }
  function applyFilter() {
    if (!$("#cm-area")) return;
    q.area = $("#cm-filter").value;
    q.term = $("#cm-search").value;
    q.page = 0;
    checked.clear();
    refresh();
  }
  action("cm-page", (d) => {
    q.page = Math.max(0, q.page + Number(d));
    refresh();
  });
  action("cm-select", () => {
    const ids = portion()
      .filter(possible)
      .map((r) => r.patient_id);
    const next = new Set([...checked, ...ids]);
    if (next.size > 50) throw Error("Review up to 50 accounts at once.");
    checked = next;
    refresh();
  });
  action("cm-none", () => {
    checked.clear();
    refresh();
  });
  document.addEventListener("input", (e) => {
    if (e.target.id === "cm-search") applyFilter();
    if (e.target.matches("#cm-entry input[data-charge]")) invalidate();
  });
  document.addEventListener("change", (e) => {
    const t = e.target;
    if (t.id === "cm-filter") applyFilter();
    if (t.id === "cm-mode") q.mode = t.value;
    if (t.matches(".cm-selected")) {
      const id = +t.dataset.id;
      if (t.checked && checked.size >= 50) {
        t.checked = false;
        notify("Review up to 50 accounts.");
        return;
      }
      if (t.checked) checked.add(id);
      else checked.delete(id);
      $("#cm-bulk").innerHTML = chosen();
    }
  });
  const details = (p) =>
    `<section class="cm-proof"><h3>${esc(modes[p.mode])} · ${money(p.amount_cents)}</h3><p>${p.count} allocations on ${p.charts.length} ${p.charts.length === 1 ? "account" : "accounts"} · ${p.day}</p>${p.charts
      .map(
        (r) =>
          `<section><strong>${esc(r.name)} #${r.patient_id} · ${money(r.amount_cents)}</strong>${table(
            ["Receipt", "To charge", "Provider", "Amount"],
            r.splits.map((l) =>
              row([
                `#${l.receipt_id} · ${esc(l.payer)}${l.claim_id ? tag(`Claim #${l.claim_id}`) : ""}`,
                `#${l.charge_id} · ${esc(l.code || "Charge")}${tag(l.service_date)}${reason(l) ? tag(reason(l)) : ""}`,
                esc(l.provider || "Unassigned") + tag(l.site || "No location"),
                money(l.amount_cents),
              ]),
            ),
          )}</section>`,
      )
      .join("")}</section>`;
  const commit = (req, p, id) =>
    api("income/allocate", {
      request: req,
      digest: p.digest,
      expected_cents: p.amount_cents,
      request_id: id,
      confirm: true,
    });
  const consent = () => confirm("I checked the receipts, charges, patient names and amounts.");
  action("cm-review", async () => {
    const rows = visible().filter((r) => checked.has(r.patient_id));
    if (!rows.length) throw Error("Select an eligible account.");
    const v = { mode: q.mode, charts: rows.map(key) };
    const node = $("#cm-bulk"),
      epoch = window.enamelSessionEpoch;
    const preview = await api("income/preview", v);
    if (
      !node?.isConnected ||
      window.enamelSessionEpoch !== epoch ||
      q.mode !== v.mode ||
      JSON.stringify(rows.map(key)) !==
        JSON.stringify(
          visible()
            .filter((r) => checked.has(r.patient_id))
            .map(key),
        )
    )
      return;
    const request = requestId();
    dialog(
      "Review credit allocations",
      `<div class="wide">${details(preview)}</div>` +
        note(
          "Only the listed amounts will be applied. Any remaining credit stays on the same patient’s chart.",
        ) +
        consent(),
      () => commit(v, preview, request),
      "Apply credits",
      true,
    );
  });
  const splits = () =>
    [...document.querySelectorAll("#cm-entry input[data-charge]")]
      .filter((el) => el.value.trim() !== "" && Number(el.value) !== 0)
      .map((el) => ({ charge_id: Number(el.dataset.charge), amount_cents: cents(el.value) }));
  function invalidate() {
    if (!active || !$("#cm-preview")) return;
    active.token++;
    active.checked = null;
    $("#cm-preview").innerHTML = "";
    const c = $("#cm-check input");
    c.disabled = true;
    c.checked = false;
    try {
      const n = sum(splits(), "amount_cents");
      $("#cm-total").textContent = `Entered ${money(n)} · ${money(active.available - n)} remaining`;
    } catch {
      $("#cm-total").textContent = "Check the dollar amounts.";
    }
  }
  action("cm-choose", (id, creditId) => {
    const r = current.rows.find((x) => x.patient_id === +id);
    const c = r.credits.find((x) => x.credit_id === +creditId);
    const ctx = {
      token: 0,
      available: c.remaining_cents,
      request: requestId(),
      input: { mode: "manual", charts: [key(r)], credit_id: c.credit_id },
    };
    active = ctx;
    dialog(
      "Apply payment credit",
      note(
        `${r.name} #${r.patient_id} · Payment #${c.receipt_id} · ${money(c.remaining_cents)} available. ${c.payer === "insurance" ? `Only services on claim #${c.claim_id} and within the remaining reviewed payment are available.` : "Active installment charges use Payment plans. Check pending insurance before applying patient cash."}`,
      ) +
        `<div id="cm-entry" class="wide">${r.charges
          .map((l) => {
            const limit = allowedAmount(c, l);
            return `<div class="cm-part"><div><strong>#${l.charge_id} · ${esc(label(l))} · ${money(l.open_cents)} open</strong>${tag(`${l.service_date} · ${l.provider || "Unassigned"} · ${l.site || "No location"}`)}${reason(l) ? tag(reason(l)) : ""}</div>${limit ? field("part" + l.charge_id, `Apply to #${l.charge_id}`, "text", "", `data-charge="${l.charge_id}" inputmode="decimal" autocomplete="off" placeholder="Up to ${money(limit)}"`) : tag("Unavailable")}</div>`;
          })
          .join(
            "",
          )}</div><div class="wide cm-top"><strong id="cm-total" aria-live="polite"></strong>${b("Preview split", "cm-preview", "")}</div><div class="wide" id="cm-preview" aria-live="polite"></div><div id="cm-check" class="wide">${consent()}</div>`,
      (d) => {
        if (
          !d.confirm ||
          !ctx.checked ||
          active !== ctx ||
          JSON.stringify(splits()) !== JSON.stringify(ctx.checked.req.splits)
        )
          throw Error("Preview the current split before applying.");
        return commit(ctx.checked.req, ctx.checked.preview, ctx.request);
      },
      "Apply credit",
      true,
    );
    invalidate();
  });
  action("cm-preview", async () => {
    invalidate();
    const ctx = active,
      token = ctx.token,
      node = $("#cm-preview");
    const valid = () => active === ctx && ctx.token === token && node.isConnected;
    try {
      const req = { ...ctx.input, splits: splits() };
      if (!req.splits.length) throw Error("Enter at least one amount to apply.");
      node.innerHTML = notice("Checking the chart and service amounts…");
      const preview = await api("income/preview", req);
      if (!valid()) return;
      node.innerHTML = details(preview);
      ctx.checked = { req, preview };
      $("#cm-check input").disabled = false;
    } catch (error) {
      if (!valid()) return;
      node.innerHTML = notice(error.message);
    }
    node.scrollIntoView({ block: "nearest" });
  });
  action("cm-history", () => {
    const runs = plans().slice().reverse();
    paper(
      "Allocation history",
      `<article><h2>Credit allocations</h2>${
        runs.length
          ? table(
              ["Day", "Staff", "Method", "Charts", "Applied", "Receipt"],
              runs.map((r) =>
                row([
                  esc(r.day),
                  esc(r.recorded_by.name),
                  esc(modes[r.mode]),
                  r.charts.length,
                  money(r.amount_cents),
                  b(`Review #${r.id}`, `cm-receipt:${r.id}`),
                ]),
              ),
            )
          : notice("No credits have been applied through Credit manager.")
      }</article>`,
    );
  });
  action("cm-receipt", (id) => {
    const run = byId("credit_allocation_runs", id);
    const reversed = run.charts
      .flatMap((x) => x.splits)
      .filter((l) => byId("allocations", l.allocation_id)?.status === "reversed");
    paper(
      "Credit allocation record",
      `<article><h2>Allocation record #${run.id}</h2><p>Recorded by ${esc(run.recorded_by.name)} · ${esc(new Date(run.created_at).toLocaleString())}</p>${reversed.length ? notice(`${reversed.length} of the original allocations have been reversed. Check current account balances before using this record.`) : ""}${details(run)}</article>`,
      b("All records", "cm-history"),
    );
  });
})();

"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    actions,
    select,
    role,
    remote,
    notice,
    dialog,
    summary,
    check,
    paper,
    download,
    go,
  } = workspace;
  const model = window.enamelProviderAR;
  const groups = {
    provider: "Provider",
    site: "Service location",
    patient: "Patient",
    procedure: "Procedure code",
  };
  const categories = {
    gross: "Charge",
    credit: "Unapplied credit",
    adjustment: "Adjustment",
    patient: "Patient payment",
    insurance: "Insurance payment",
    settlement: "Refund or transfer",
    carry: "Carried balance",
  };
  const types = {
    all: "All accounts",
    open: "Outstanding charges",
    credits: "Credit side only",
    debits: "Charge side only",
    active: "Activity in period",
    collections: "With collections",
    released: "Allocation released",
  };
  const movements = { posted: "Posted", applied: "Applied", released: "Released" };
  const title = "Provider A/R",
    pageSize = 25;
  const presetLabels = {
    current: "This month",
    prior: "Previous month",
    year: "Year to date",
    today: "Today",
    custom: "Custom dates",
  };
  const getFrom = (d) => d.slice(0, 8) + "01";
  const defaults = () => ({ from: getFrom(localDate()), through: localDate(), preset: "current" });
  const scopeNames = { providers: "Providers", sites: "Offices", codes: "Procedure codes" };
  const small = (s) => `<small>${esc(s)}</small>`;
  const ratio = (t) => (t.rate === null ? "—" : `${t.rate.toFixed(1)}%`);
  let dates, q, data, output, mode, page, gPage;
  function reset() {
    data = null;
    output = null;
    dates = null;
    mode = "activity";
    q = model.defaults();
    page = gPage = 0;
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  const allowed = () => role("admin", "billing", "read_only");
  function draw() {
    data = null;
    output = null;
    const today = localDate();
    dates ||= defaults();
    return `<div id="par-report">
       ${toolbar(title, "Trace receivables by treating provider. Collections move on the date of application or release.", actions(b("Credit manager", "jump:Finance:0:Credit manager"), b("Income allocation", "jump:Reports:0:Income allocation")))}
       <div id="par-period" class="par-filters">
       ${select("preset", "Period", Object.entries(presetLabels), dates.preset)}
       ${field("from", "From", "date", dates.from, `required max="${today}"`)}
       ${field("through", "Through", "date", dates.through, `required max="${today}"`)}
       ${b("Run report", "par-run", "")}</div>
       <div id="par-body">${fetchPeriod()}</div></div>`;
  }
  section("Reports", "Practice reports", title, draw, allowed);
  const fetchPeriod = () =>
    remote("income/receivables", view, { from: dates.from, through: dates.through });
  const pick = (k) => document.querySelector(`#par-period [name="${k}"]`);
  document.addEventListener("change", (e) => {
    if (e.target.closest("#par-period")) {
      const p = pick("preset"),
        t = localDate();
      if (e.target !== p) p.value = "custom";
      if (p.value !== "custom") {
        const end = p.value === "prior" ? dayOffset(getFrom(t), -1) : t;
        pick("from").value =
          p.value === "year" ? t.slice(0, 4) + "-01-01" : p.value === "today" ? t : getFrom(end);
        pick("through").value = end;
      }
      data = output = null;
      $("#par-body").innerHTML = notice("Run the report to apply these dates.");
    }
    if (!e.target.closest("#par-filters")) return;
    q[e.target.name] = e.target.value;
    clearFocus();
    refresh();
  });
  document.addEventListener("input", (e) => {
    if (e.target.id !== "par-search") return;
    q.term = e.target.value;
    clearFocus();
    refresh();
  });
  action("par-run", () => {
    const from = pick("from").value,
      through = pick("through").value;
    if (!from || !through || from > through || through > localDate())
      throw Error("Choose a period ending today or earlier.");
    dates = { from, through, preset: pick("preset").value };
    clearFocus();
    data = output = null;
    $("#par-body").innerHTML = fetchPeriod();
  });
  function clearFocus() {
    q.focus = null;
    page = gPage = 0;
  }
  function view(d) {
    data = d;
    clearFocus();
    const balanced = !d.opening_difference_cents && !d.closing_difference_cents;
    return `<div class="par-check${balanced ? "" : " par-warning"}"><div><strong>${balanced ? "Ledger reconciled" : "Check differences"}</strong>${small(`Whole practice · ${d.from} – ${d.through}`)}</div>
      <div>${small("Opening")}${money(d.opening_cents)}</div>
      <div>${small("Open charges")}${money(d.aging.reduce((a, n) => a + n, 0))}</div>
      <div>${small("Unapplied credits")}${money(d.credit_cents)}</div>
      <div>${small("Closing")}${money(d.closing_cents)}</div>
      ${!balanced ? `<div>${small("Opening and closing differences")}${money(d.opening_difference_cents)} / ${money(d.closing_difference_cents)}</div>` : ""}
      ${b("How it balances", "par-guide")}</div>${filters()}<section id="par-results">${results()}</section>`;
  }
  function filters() {
    return `<div id="par-filters" class="par-filters">
    ${field("term", "Patient or number", "search", q.term, 'id="par-search" autocomplete="off" placeholder="Name or #ID"')}
    ${select("group", "Group by", Object.entries(groups), q.group)}
    ${select("account", "Activity", Object.entries(types), q.account)}
    ${select("age", "Closing age", [["all", "All ages"], ...model.bucketLabels.map((v, i) => [i, v])], q.age)}
    ${select(
      "sort",
      "Sort groups",
      [
        ["closing", "Largest balance"],
        ["production", "Most production"],
        ["collected", "Most collected"],
        ["name", "Alphabetical"],
      ],
      q.sort,
    )}
    </div>`;
  }
  function choices() {
    const optionList = (list, k, label) =>
      [...new Map(list.map((r) => [k(r), label(r)]))].sort((a, b) => a[1].localeCompare(b[1]));
    const charges = data.rows.filter((r) => !r.credit);
    return {
      providers: optionList(charges, model.providerKey, model.providerName),
      sites: optionList(data.rows, model.siteKey, model.officeName),
      codes: optionList(
        charges,
        (r) => r.code,
        (r) => r.code || "Other entries",
      ),
    };
  }
  const scopeText = () => {
    const options = choices();
    return Object.entries(options)
      .filter(([k]) => q[k].length)
      .map(
        ([k, a]) =>
          `${scopeNames[k]} · ${q[k].map((v) => a.find(([key]) => key === v)?.[1] || v || "Unassigned").join(", ")}`,
      );
  };
  const excludes = () =>
    q.providers.length ||
    q.codes.length ||
    q.age !== "all" ||
    ["debits", "open", "collections"].includes(q.account);
  const creditText = () =>
    excludes()
      ? "Credits outside the selected charge filters"
      : q.credits
        ? "Unapplied credits shown separately"
        : "Unapplied credits hidden";
  action("par-scope", () => {
    const scope = choices();
    dialog(
      "Limit report",
      `<div class="wide">${notice("Leave a list empty to include every option. Credits stay separate from provider and procedure balances and are hidden when either filter is set.")}
    <div class="par-options">${Object.entries(scope)
      .map(
        ([k, list]) =>
          `<fieldset><legend>${scopeNames[k]}</legend>${list.length ? list.map(([id, label], i) => check(`${k}-${i}`, label, q[k].includes(id) ? "checked" : "")).join("") : small("No options in this period.")}</fieldset>`,
      )
      .join("")}</div>
    ${check("credits", "Include unapplied credits when the filters allow them", q.credits ? "checked" : "")}</div>`,
      (d) => {
        for (const [k, a] of Object.entries(scope))
          q[k] = a.filter((_, i) => d[`${k}-${i}`]).map(([id]) => id);
        q.credits = !!d.credits;
        clearFocus();
        refresh();
        return { skipReload: true };
      },
      "Apply filters",
      true,
    );
  });
  action("par-clear", () => {
    q = model.defaults();
    $("#par-body").innerHTML = view(data);
  });
  const help = () => `<article><h2>How the provider report balances</h2>
   <p>Opening + net production − applied collections + other changes = closing. The whole-practice check includes every patient, office and unapplied credit even when the table is filtered.</p>
   <h3>Production and collections</h3><p>Gross includes posted charges. Net adds debit adjustments and subtracts applied noncash credits. Collections use patient and payer payments assigned to each charge, including transferred cash. Releasing an allocation reverses its effect on the release day.</p>
   <p>The collection rate divides applied collections by positive net production. It can exceed 100% when collecting on prior work. Periods with no positive production show a dash.</p>
   <h3>Credits and aging</h3><p>Other changes include carried balances and movement in unused credits. An unapplied receipt reduces practice receivables without assigning the payment to a provider. Applying it increases the credit row and reduces the charge by the same amount.</p>
   <p>The aging view groups remaining charges by age at the closing date. Imported balances retain their original age. Credits appear separately. Location filters use the posting location for unapplied credits and the service location for charges.</p></article>`;
  action("par-guide", () => paper("Report guide", help()));
  const metrics = (t) =>
    summary([
      ["Opening", money(t.opening), `${t.patients} patient${t.patients === 1 ? "" : "s"}`],
      ["Net production", money(t.production), `${money(t.adjustment)} adjustments`],
      [
        "Applied collections",
        money(t.collected),
        t.rate === null ? "No positive production" : `${ratio(t)} of net production`,
      ],
      ["Closing", money(t.closing), `${money(t.credits)} unused credit`],
    ]);
  const groupCells = (t) =>
    mode === "aging"
      ? [...t.aging.map(money), money(t.credits), `<strong>${money(t.closing)}</strong>`]
      : [
          money(t.opening),
          money(t.production),
          money(t.collected),
          money(t.other),
          `<strong>${money(t.closing)}</strong>`,
          ratio(t),
        ];
  function groupTable(print = false) {
    const result = output;
    const cols =
      mode === "aging"
        ? [...model.bucketLabels, "Unused credits", "Closing"]
        : ["Opening", "Net production", "Collected", "Other", "Closing", "Rate"];
    const start = print ? 0 : gPage * pageSize;
    const groupsShown = result.groups.slice(start, print ? undefined : start + pageSize);
    return table(
      [groups[q.group], ...cols],
      groupsShown.map((g, i) =>
        row([print ? esc(g.name) : b(g.name, `par-focus:${i + start}`), ...groupCells(g.total)]),
      ),
    );
  }
  const pager = (n, p, where) =>
    n <= pageSize
      ? ""
      : `<div class="par-pager">${p ? b("Previous", `par-page:${where}:-1`) : ""}<span>${p * pageSize + 1}–${Math.min(n, p * pageSize + pageSize)} of ${n}</span>${(p + 1) * pageSize < n ? b("Next", `par-page:${where}:1`) : ""}</div>`;
  const label = (r) => r.code || categories[r.category];
  const details = (print = false) => {
    const rows = print ? output.rows : output.rows.slice(page * pageSize, (page + 1) * pageSize);
    return table(
      ["Patient", "Entry", "Provider", "Opening", "Change", "Closing"],
      rows.map((r) =>
        row([
          print ? esc(model.patientName(r)) : b(model.patientName(r), `par-chart:${r.patient_id}`),
          (print
            ? esc(`#${r.id} · ${label(r)}`)
            : b(`#${r.id} · ${label(r)}`, `par-posting:${r.id}`)) +
            small(
              `${r.day}${!r.credit && r.closing_cents ? ` · ${r.age} day${r.age === 1 ? "" : "s"} old` : ""}`,
            ),
          (r.credit ? "Credit" : esc(model.providerName(r))) + small(model.officeName(r)),
          money(r.opening_cents),
          money(r.closing_cents - r.opening_cents),
          `<strong>${money(r.closing_cents)}</strong>`,
        ]),
      ),
    );
  };
  function results() {
    output = model.report(data.rows, q);
    const { groups: items, focus, rows, total: t } = output;
    const filters = scopeText();
    const label = focus
      ? `${focus} · ${rows.length} ${rows.length === 1 ? "entry" : "entries"}`
      : "Source entries";
    return `<div class="par-head">
        <div class="par-switch" role="group" aria-label="Report view">${Object.entries({
          activity: "Activity",
          aging: "Aging",
        })
          .map(([key, text]) =>
            b(
              text,
              `par-mode:${key}`,
              mode === key ? "" : "secondary",
              `aria-pressed="${mode === key}"`,
            ),
          )
          .join("")}</div>
        ${actions(b("Limit report", "par-scope"), b("Clear filters", "par-clear"), ...(rows.length ? [b("Print report", "par-print"), b("Export entries", "par-csv")] : []))}
      </div>
      <div class="par-status">${[...filters, creditText()].map((x) => `<span>${esc(x)}</span>`).join("")}</div>
      ${
        rows.length
          ? `${focus ? actions(b(`All groups · ${focus}`, "par-back")) : ""}${metrics(t)}
      ${t.difference ? notice("Reported changes do not reconcile. Check the dated ledger and source entries.") : ""}
      ${!focus ? panel(`${groups[q.group]} ${mode}`, groupTable() + pager(items.length, gPage, "groups"), small("Choose a group to inspect its entries")) : mode === "aging" ? panel("Closing age", table([...model.bucketLabels, "Unused credits"], [row([...t.aging.map(money), money(t.credits)])])) : ""}
      ${panel(esc(label), details() + pager(rows.length, page, "items"), small("Choose an entry for its movements"))}`
          : notice("No ledger entries match this selection. Check the period or clear the filters.")
      }`;
  }
  function refresh() {
    if (data && $("#par-results")) $("#par-results").innerHTML = results();
  }
  action("par-mode", (m) => {
    mode = m;
    refresh();
  });
  action("par-page", (what, n) => {
    if (what === "groups") gPage += +n;
    else page += +n;
    refresh();
  });
  action("par-focus", (i) => {
    q.focus = output.groups[+i].id;
    page = 0;
    refresh();
  });
  action("par-back", () => {
    q.focus = null;
    page = 0;
    refresh();
  });
  action("par-chart", (id) => go("Account", "Ledger & insurance", Number(id)));
  action("par-posting", (id) => {
    const r = output.rows.find((x) => x.id === +id);
    const description = (l) =>
      [
        categories[l.category],
        l.counterpart_id && l.counterpart_id !== l.receipt_id ? `Entry #${l.counterpart_id}` : "",
        l.receipt_id ? `Receipt #${l.receipt_id}` : "",
      ]
        .filter(Boolean)
        .join(" · ");
    let running = r.opening_cents;
    paper(
      "Account movement",
      `<article><h2>${esc(model.patientName(r))} · #${r.id}</h2><p>${esc(label(r))} · ${r.day} · ${money(r.original_cents)}</p>
     <p>${r.credit ? "Unapplied credit" : esc(model.providerName(r))} · ${esc(model.officeName(r))}</p>
     <h3>${data.from} – ${data.through}</h3>
     ${table(
       ["Date", "Event", "Source", "Change", "Open"],
       [
         row(["", "Opening", "", "", money(r.opening_cents)]),
         ...r.events.map((l) => {
           running += l.change_cents;
           return row([
             l.day,
             esc(movements[l.kind]) +
               (l.allocation_id ? small("Allocation #" + l.allocation_id) : ""),
             esc(description(l)),
             money(l.change_cents),
             money(running),
           ]);
         }),
         row(["", "Closing", "", "", `<strong>${money(r.closing_cents)}</strong>`]),
       ],
     )}
     ${!r.credit && r.closing_cents ? `<p>Aging from ${r.age_day} · ${model.bucketLabels[r.bucket]}</p>` : ""}</article>`,
    );
  });
  action("par-print", () => {
    const t = output.total;
    paper(
      title,
      `<article><h2>${title} · ${esc(output.focus || groups[q.group])}</h2>
       <p>${data.from} – ${data.through} · ${mode === "aging" ? "Closing age" : "Applied activity"}</p>
       <p>${esc([types[q.account], model.bucketLabels[q.age], q.term, ...scopeText(), creditText()].filter(Boolean).join(" · "))}</p>
       <p>${money(t.opening)} opening + ${money(t.production)} net production − ${money(t.collected)} applied + ${money(t.other)} other = ${money(t.closing)} closing</p>
       ${mode === "aging" ? table([...model.bucketLabels, "Credits", "Closing"], [row(groupCells(t))]) : ""}
       ${!output.focus ? groupTable(true) : ""}
       <h3>Source entries</h3>${details(true)}</article>`,
    );
  });
  action("par-csv", () =>
    download(
      "provider-receivables",
      [
        [
          "From",
          "Through",
          "Patient",
          "Chart",
          "Entry",
          "Date",
          "Category",
          "Code",
          "Provider",
          "Site",
          "Aging from",
          "Age group",
          "Opening cents",
          "Gross cents",
          "Adjustments cents",
          "Applied patient cents",
          "Applied insurance cents",
          "Other cents",
          "Closing cents",
        ],
        ...output.rows.map((r) => [
          data.from,
          data.through,
          r.patient,
          r.patient_id,
          r.id,
          r.day,
          categories[r.category],
          r.code,
          r.provider,
          r.site || "",
          r.age_day,
          r.credit || !r.closing_cents ? "" : model.bucketLabels[r.bucket],
          ...model.keys.map((k) => r[k + "_cents"]),
        ]),
      ],
      "csv",
    ),
  );
})();

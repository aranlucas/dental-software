"use strict";
(() => {
  const {
    role,
    section,
    action,
    byId: get,
    records: rows,
    button: b,
    summary,
    notice,
    select,
    facts,
    actions,
    dialog,
    requestId,
    confirm,
    download,
    go,
    paper,
    cents,
  } = workspace;
  const { fileData } = window.enamelMigration;
  const admin = () => role("admin"),
    sources = () => [...new Set(rows("patient_source_ids").map((l) => l.source))];
  const fmt = (n) => (n / 100).toFixed(2),
    amount = (id, title, value = "") =>
      `<label>${esc(title)}<input type="text" autocomplete="off" id="${id}" value="${esc(value)}" placeholder="0.00" maxlength="18"></label>`;
  function signed(input, limit = 100000000) {
    const text = input.trim();
    if (!/^[+-]?\d+(?:\.\d{1,2})?$/.test(text))
      throw Error("Use signed dollar amounts with up to two decimals, such as 125.00 or -30.");
    return (text.startsWith("-") ? -1 : 1) * cents(text.replace(/^[+-]/, ""), limit);
  }
  const columns = ["external_id", "line_id", "aging_date", "amount"];
  function parse({ headers, lines }) {
    const names = headers.map((h) => h.toLowerCase()),
      indices = columns.map((k) => names.indexOf(k));
    if (indices.includes(-1) || names.length !== 4)
      throw Error("Use the four headers from the opening balance template.");
    return lines.map((line, i) => {
      const [external_id, line_id, aging_date, amount] = indices.map((j) => line[j].trim());
      try {
        return { external_id, line_id, aging_date, amount_cents: signed(amount) };
      } catch (e) {
        throw Error(`Row ${i + 2} · ${e.message}`);
      }
    });
  }
  const totals = (r) =>
    summary([
      ["Charts", r.patient_count, "Matched by source ID"],
      ["Debits", money(r.debit_cents)],
      ["Credits", money(r.credit_cents)],
      ["Net opening", money(r.net_cents), r.cutover],
    ]);
  const lines = (r) =>
    table(
      ["Patient · source ID", "Guarantor", "Source line", "Age from", "Amount"],
      r.items.map((i) =>
        row([
          `<b>${esc(i.name)} · #${i.patient_id}</b><br>${esc(i.external_id)} · ${esc(i.dob || "No DOB")}`,
          esc(i.guarantor),
          esc(i.line_id),
          esc(i.aging_date),
          money(i.amount_cents),
        ]),
      ),
    );
  const changes = (id) => rows("opening_corrections").filter((v) => v.ledger_id === id);
  const revised = (i) => changes(i.ledger_id).at(-1)?.corrected_cents ?? i.amount_cents;
  const sourceChoices = (source) =>
    rows("patient_source_ids")
      .filter((i) => i.source === source)
      .map((i) => [
        i.external_id,
        `${i.external_id} · ${patient(i.patient_id)?.name} · #${i.patient_id}`,
      ]);
  let correcting = 0,
    manual = false;
  const reset = () => {
    correcting = 0;
    manual = false;
  };
  window.addEventListener("enamel-logout", reset);
  function form() {
    const current = sources().at(-1);
    return `<div class="migrate-card"><h3>${manual ? "Enter one opening line" : "Bring in a set of opening balances"}</h3>
  <p>Enter positive amounts for money owed and negative amounts for credits. Load every outstanding item for a chart in the same batch. A chart with ledger history is ineligible.</p>
  <div class="migrate-entry">${select("balance_source", "Source system", sources(), current, "id=balance-source")}${field("cutover", "Opening date", "date", localDate(), `id=balance-date max="${localDate()}"`)}
  ${amount("balance-total", "Prior system net total ($)")}</div>
  <div class="migrate-entry">${
    manual
      ? `${select("balance_patient", "Source patient", sourceChoices(current), "", "id=balance-patient")}${field("line_reference", "Source line ID", "text", "", "id=balance-reference maxlength=64")}${field("aging", "Age from", "date", localDate(), `id=balance-aging max="${localDate()}"`)}${amount("balance-amount", "Signed line amount ($)")}`
      : `<label>Balance file<input type="file" id="balance-file" accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values"></label>`
  }
   ${b("Review balances", "balance-review", "")}</div>
   ${actions(b(manual ? "Use a file" : "Enter a single line", "balance-toggle"), b("Open patient import", "balance-roster"))}
   <details><summary>How these entries affect reports</summary>
   <p>The opening date is the first day these amounts appear in the account. Each line keeps its original date for aging. The net changes patient receivables and opening equity. Opening entries are excluded from production, collections and deposits. Only post after reconciling to your fictional prior system and checking each chart.</p></details></div>`;
  }
  function history() {
    const runs = rows("opening_batches").slice().reverse();
    if (!runs.length) return "";
    return panel(
      "Opening history",
      runs
        .map(
          (
            r,
          ) => `<details class="work-details"><summary>${esc(r.source)} · ${esc(r.cutover)} · ${r.items.length} entries · ${money(r.net_cents)}</summary>
    <p>Posted by ${esc(r.recorded_by?.name)} · ${esc(date(r.created_at))}</p>
    ${actions(b("Print batch", `balance-print:${r.id}`), b("Export entries", `balance-export:${r.id}`))}
    ${table(
      ["Source ID · patient", "Original entry", "Age from", "Original", "Corrected", ""],
      r.items.map((i) =>
        row([
          `${esc(i.external_id)} · ${esc(i.name)}`,
          `${esc(i.line_id)} · #${i.ledger_id}`,
          esc(i.aging_date),
          money(i.amount_cents),
          money(revised(i)),
          actions(
            b("Correct", `balance-change:${i.ledger_id}`),
            b("Account", `jump:Account:${i.patient_id}`),
          ),
        ]),
      ),
    )}</details>`,
        )
        .join(""),
    );
  }
  function correction() {
    const line = get("ledger", correcting),
      edits = changes(correcting);
    return `<div class="migrate-card">
     <h3>${esc(patient(line.patient_id)?.name)} · Opening #${line.id}</h3>
     ${facts({ "Original amount": money(line.amount_cents), "Opening date": line.service_date, "Age from": line.aging_date, "Current opening": money(revised({ ledger_id: line.id, amount_cents: line.amount_cents })) })}
     <p>Enter the correct total for this item. The adjustment posts today, leaving previous entries intact. A reduction can only use the amount still open. Keep the original sign or enter zero.</p>
     <div class="migrate-entry">${amount("balance-corrected", "Correct opening ($)", fmt(edits.at(-1)?.corrected_cents ?? line.amount_cents))}${field("reason", "Reason for correction", "text", "", "id=balance-reason maxlength=300")}</div>
     ${actions(b("Review correction", "balance-change-review", ""), b("Back to balances", "balance-cancel"))}</div>
     ${
       edits.length
         ? panel(
             "Previous corrections",
             table(
               ["Date · author", "Adjustment", "Corrected opening", "Reason"],
               edits.map((s) =>
                 row([
                   `${esc(s.day)} · ${esc(s.recorded_by?.name)}`,
                   money(s.delta_cents),
                   money(s.corrected_cents),
                   esc(s.reason),
                 ]),
               ),
             ),
           )
         : ""
     }`;
  }
  function draw() {
    return `<div class="migration" id="balance-workflow">${toolbar("Opening balances", "Reconcile carried amounts before regular checkout begins.", b("Download balance template", "balance-template"))}${!sources().length ? notice("Start by importing or linking fictional patients.") + b("Open patient import", "balance-roster", "") : correcting ? correction() : form() + history()}</div>`;
  }
  section("Manage", "Practice setup", "Opening balances", draw, admin);
  const redraw = () => go("Manage", "Opening balances");
  action("balance-toggle", () => {
    manual = !manual;
    redraw();
  });
  action("balance-roster", () => go("Manage", "Patient import"));
  action("balance-change", (id) => {
    correcting = Number(id);
    redraw();
  });
  action("balance-cancel", () => {
    reset();
    redraw();
  });
  document.addEventListener("change", (e) => {
    if (e.target.id !== "balance-source" || !manual || !$("#balance-patient")) return;
    $("#balance-patient").innerHTML = sourceChoices(e.target.value)
      .map(([id, label]) => `<option value="${esc(id)}">${esc(label)}</option>`)
      .join("");
  });
  action("balance-template", () =>
    download(
      "opening-balances",
      [
        columns,
        ["A001", "INV-001", dayOffset(localDate(), -90), 125.5],
        ["A002", "CR-01", dayOffset(localDate(), -12), -25],
      ],
      "csv",
    ),
  );
  action("balance-print", (id) => {
    const run = get("opening_batches", id);
    paper(
      "Opening balance receipt",
      `<article><h2>${esc(run.source)} · Batch #${run.id}</h2>${totals(run)}<p>Posted by ${esc(run.recorded_by?.name)} · Original batch before any corrections.</p>${lines(run)}</article>`,
    );
  });
  action("balance-export", (id) => {
    const r = get("opening_batches", id);
    return download(
      `opening-${id}`,
      [
        [
          "system",
          "external_id",
          "chart_id",
          "patient",
          "line_id",
          "ledger_id",
          "cutover",
          "aging_date",
          "amount",
          "corrected",
          "correction_ids",
        ],
        ...r.items.map((i) => [
          r.source,
          i.external_id,
          i.patient_id,
          i.name,
          i.line_id,
          i.ledger_id,
          r.cutover,
          i.aging_date,
          i.amount_cents / 100,
          revised(i) / 100,
          changes(i.ledger_id)
            .map((x) => x.adjustment_id)
            .join(", "),
        ]),
      ],
      "csv",
    );
  });
  async function review(plan, box) {
    if (!box.isConnected || !admin()) return;
    const { review: r, digest } = await api("migration/balances/preview", plan);
    if (!box.isConnected || !admin()) return;
    const edit = plan.operation === "correction",
      request_id = requestId();
    const body = edit
      ? `<h3>${esc(r.name)} · #${r.patient_id}</h3>${facts({ "Original ledger entry": `#${r.ledger_id}`, "Previous opening": money(r.previous_cents), "Corrected opening": money(r.corrected_cents), "Signed adjustment": money(r.delta_cents), "Balance before": money(r.before_cents), "Balance after": money(r.after_cents), Reason: r.reason })}`
      : `<h3>${esc(r.source)} · ${esc(r.cutover)}</h3>${totals(r)}${lines(r)}`;
    dialog(
      edit ? "Confirm opening adjustment" : "Confirm opening balances",
      `<div class="wide" tabindex="0" autofocus>${body}</div>${confirm("I matched these fictional balances to the correct charts and reviewed the amounts.")}`,
      async () => {
        await api("migration/balances/apply", { plan, digest, confirm: true, request_id });
        reset();
      },
      edit ? "Post adjustment" : "Post opening balances",
      true,
    );
    $("#fields").scrollTop = 0;
  }
  action("balance-review", async () => {
    const box = $("#balance-workflow"),
      plan = {
        operation: "opening",
        source: $("#balance-source").value,
        cutover: $("#balance-date").value,
        source_total_cents: signed($("#balance-total").value, 50000000000),
      };
    plan.rows = manual
      ? [
          {
            external_id: $("#balance-patient").value,
            line_id: $("#balance-reference").value,
            aging_date: $("#balance-aging").value,
            amount_cents: signed($("#balance-amount").value),
          },
        ]
      : parse((await fileData($("#balance-file"))).data);
    await review(plan, box);
  });
  action("balance-change-review", () =>
    review(
      {
        operation: "correction",
        ledger_id: correcting,
        corrected_cents: signed($("#balance-corrected").value),
        reason: $("#balance-reason").value.trim(),
      },
      $("#balance-workflow"),
    ),
  );
})();

"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    actions,
    go,
    dialog,
    requestId,
    paper,
    select,
    records,
    byId,
    role,
    note,
    notice,
    confirm,
    check,
  } = workspace;
  const name = "Family statements",
    write = () => role("admin", "billing");
  const { methods, labels } = cycleModel;
  const batches = () => records("family_statement_runs"),
    copies = () => records("family_statements"),
    events = () => records("family_statement_events");
  const cash = (n) => `<strong>${money(n)}</strong>`;

  function reductions(p) {
    if (!p.pending_cents && !p.future_cents && !p.installments_due_cents) return "";
    return `${p.pending_cents ? `<tr><td colspan="2">Estimated insurance payment</td><td>${money(-p.pending_cents)}</td></tr>` : ""}
      ${p.future_cents ? `<tr><td colspan="2">Installments due later</td><td>${money(-p.future_cents)}</td></tr>` : ""}
      <tr><td colspan="2">${p.pending_cents ? "Estimated portion" : "Portion due"}${p.installments_due_cents ? ` · includes ${money(p.installments_due_cents)} in installments due` : ""}</td><td>${cash(p.request_cents)}</td></tr>`;
  }
  function documentBody(s, id) {
    const office = s.office;
    const heading = `<div class="fbs-top"><div><h2>${esc(office.name)}</h2>${[
      office.address,
      office.phone,
    ]
      .filter(Boolean)
      .map((x) => `<p>${esc(x)}</p>`)
      .join(
        "",
      )}</div><div><h2>Statement${id ? ` #${id}` : ""}</h2><p>${esc(s.as_of)}</p></div></div>`;
    const address = s.address ? `<p>${s.address.filter(Boolean).map(esc).join("<br>")}</p>` : "";
    const period = s.from
      ? `Activity from ${esc(s.from)} through ${esc(s.as_of)}`
      : "Activity since each account last had a zero balance";
    const activity = s.people
      .map(
        (
          p,
        ) => `<section><h3>${esc(p.name)}</h3><table><thead><tr><th>Date</th><th>Account activity</th><th>Amount</th></tr></thead><tbody>
   ${s.from ? `<tr><td></td><td>Balance forward</td><td>${money(p.prior_cents)}</td></tr>` : ""}
   ${p.lines.map((l) => `<tr><td>${esc(l.day)}</td><td>${esc(l.label)}</td><td>${money(l.amount_cents)}</td></tr>`).join("")}
   <tr><td colspan="2">Open balance</td><td>${cash(p.balance_cents)}</td></tr>${reductions(p)}</tbody></table></section>`,
      )
      .join("");
    return `<article data-fixed-letterhead class="fbs-page">${heading}
   <div class="fbs-amount"><div><small>For</small><strong>${esc(s.name)}</strong>${address}</div><div><small>${s.pending_cents ? "Estimated amount" : "Amount"} due by ${esc(s.due_date)}</small><h2>${money(s.net_due_cents)}</h2></div></div>
   <p>${period}</p>${activity}
   <h3>Balance by age${s.pending_cents || s.future_cents ? " before reductions" : ""}</h3>
   <div class="fbs-ages">${labels.map((label, i) => `<div><small>${label}</small><b>${money(s.aging[i])}</b></div>`).join("")}</div>
   ${s.pending_cents ? "<p>Insurance amounts are estimates. Your portion may change after the plan responds.</p>" : ""}<p>Only accounts with an open balance are shown. Credits remain on the individual account.</p>
   ${s.message ? `<p class="fbs-message">${esc(s.message)}</p>` : ""}
   ${s.notice ? `<p class="fbs-message stm-reminder ${s.emphasis === "strong" ? "stm-bold" : ""}">${esc(s.notice)}</p>` : ""}
   <div class="fbs-slip"><b>Payment slip · ${esc(office.name)}</b><p>${esc(s.name)} · ${esc(s.as_of)}${id ? ` · Statement #${id}` : ""}</p>
   <p>${s.pending_cents ? "Estimated due" : "Due"} ${esc(s.due_date)} · ${cash(s.net_due_cents)} &nbsp; Amount enclosed __________________</p></div>
   ${office.footer ? `<p>${esc(office.footer)}</p>` : ""}<small>Fictional statement · For demonstration only</small></article>`;
  }
  let draft = null;
  const live = (d) =>
    d &&
    draft === d &&
    d.epoch === window.enamelSessionEpoch &&
    $("#dialog").open &&
    $("#fbs-review");
  window.addEventListener("enamel-logout", () => {
    draft = null;
  });
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) draft = null;
  });
  function collect() {
    const fields = $("#form").elements;
    const period = fields.period.value;
    return {
      patient_ids: [...document.querySelectorAll("#fbs-included input:checked")].map(
        (el) => +el.value,
      ),
      period,
      from: period === "custom" ? fields.from.value : null,
    };
  }
  function invalidate(d) {
    d.sequence++;
    d.review = null;
    const form = $("#form").elements;
    form.from.disabled = form.period.value !== "custom";
    form.confirm.checked = false;
    form.confirm.disabled = true;
    $("#fbs-sign").hidden = true;
    $("#fbs-review").innerHTML = "";
  }
  action("fbs-start", () => {
    const list = window.enamelBillingCycles.filtered().filter((r) => r.status === "ready");
    if (!write() || !list.length) throw Error("Filter to eligible households first.");
    const d = { id: requestId(), epoch: window.enamelSessionEpoch, sequence: 0, review: null };
    draft = d;
    dialog(
      "Prepare family statements",
      note(
        "Select up to 50 eligible households from the filtered list. Check each copy before saving. This creates a local statement and records its billing date.",
      ) +
        `<div class="wide" id="fbs-scope"><div id="fbs-included">${list.map((r) => check("head", `${r.name} · #${r.patient_id} · ${methods[r.settings.method]} · ${money(r.request_cents)}`, `value="${r.patient_id}"`)).join("")}</div>
 ${actions(b("Select first 50", "fbs-select:all"), b("Clear selection", "fbs-select:none"))}
 <div class="fbs-range">${select(
   "period",
   "Activity period",
   [
     ["activity", "Use each billing cycle"],
     ["since_zero", "Since last zero balance"],
     ["custom", "Custom start date"],
   ],
   "activity",
 )}${field("from", "Activity from", "date", localDate(), "disabled required")}</div>
 ${b("Review copies", "fbs-preview", "")}</div>
 <div class="wide" id="fbs-review" aria-live="polite"></div>` +
        field(
          "reference",
          "Run reference",
          "text",
          `Families ${localDate()} · ${batches().length + 1}`,
          "required maxlength=80",
        ) +
        `<div class="wide" hidden id="fbs-sign">${confirm("I verified each recipient, family, statement and amount due.")}</div>`,
      async (f) => {
        if (!live(d) || !d.review || !f.confirm || JSON.stringify(collect()) !== d.review.key)
          throw Error("Review the current statements before saving.");
        await api("cycles/prepare", {
          form: d.review.form,
          digest: d.review.digest,
          reference: f.reference,
          confirm: true,
          request_id: d.id,
        });
        if (live(d)) {
          search = "";
          status = "";
          go("Finance", name);
        }
      },
      "Save family statements",
      true,
    );
    $("#fbs-scope").addEventListener("input", () => {
      if (live(d)) invalidate(d);
    });
    invalidate(d);
  });
  action("fbs-select", (kind) => {
    const d = draft;
    if (!live(d)) return;
    [...document.querySelectorAll("#fbs-included input")].forEach((box, i) => {
      box.checked = i < 50 && kind === "all";
    });
    invalidate(d);
  });
  action("fbs-preview", async () => {
    const d = draft;
    if (!live(d)) return;
    invalidate(d);
    const sequence = d.sequence,
      form = collect();
    if (!form.patient_ids.length || form.patient_ids.length > 50)
      throw Error("Select 1–50 guarantors.");
    const review = await api("cycles/preview", form);
    if (!live(d) || d.sequence !== sequence) return;
    d.review = { form, digest: review.digest, key: JSON.stringify(form) };
    $("#form-error").textContent = "";
    $("#fbs-review").innerHTML =
      `<h3>Review · ${review.copies.length} ${review.copies.length === 1 ? "statement" : "statements"} · ${money(review.total_cents)}</h3>` +
      review.copies
        .map(
          (v, i) =>
            `<details ${i ? "" : "open"}><summary>${esc(v.snapshot.name)} · ${methods[v.method]} · ${money(v.snapshot.net_due_cents)}</summary>${documentBody(v.snapshot)}</details>`,
        )
        .join("");
    $("#fbs-sign").hidden = false;
    $("#form").elements.confirm.disabled = false;
    $("#fbs-review").scrollIntoView({ block: "start" });
  });
  let search = "",
    status = "";
  window.addEventListener("enamel-logout", () => {
    search = "";
    status = "";
  });
  const titles = {
    prepared: "Prepared",
    printed: "Printed",
    delivered: "Delivered",
    withdrawn: "Withdrawn",
  };
  const actionable = (v) => ["prepared", "printed"].includes(v.status);
  function index() {
    const changes = new Map(),
      runs = new Map(batches().map((r) => [r.id, r])),
      notes = new Map(records("family_statement_updates").map((r) => [r.id, r]));
    for (const e of events()) {
      if (!changes.has(e.copy_id)) changes.set(e.copy_id, []);
      changes.get(e.copy_id).push({ ...e, note: notes.get(e.change_id)?.note });
    }
    return copies()
      .map((c) => {
        const history = changes.get(c.id) || [];
        return {
          ...c,
          status: history.at(-1)?.status || "prepared",
          history,
          run: runs.get(c.batch_id),
        };
      })
      .reverse();
  }
  function filteredCopies() {
    const s = search.toLowerCase().trim();
    return index().filter(
      (v) =>
        (!status || v.status === status) &&
        (!s ||
          [
            v.run.reference,
            v.snapshot.name,
            "#" + v.id,
            ...v.snapshot.people.map((p) => p.name),
          ].some((x) => x.toLowerCase().includes(s))),
    );
  }
  function buttons(rows) {
    const active = rows.filter(actionable);
    if (!write() || !active.length) return "";
    const ids = active.map((x) => x.id).join(",");
    return actions(
      b("Preview for print", `fbs-print:${ids}`, ""),
      b("Record handling", `fbs-log:${ids}`),
    );
  }
  function report() {
    const groups = new Map();
    for (const item of filteredCopies()) {
      if (!groups.has(item.batch_id)) groups.set(item.batch_id, []);
      groups.get(item.batch_id).push(item);
    }
    if (!groups.size)
      return notice("No matching statements. Review eligible households in Billing cycles.");
    return Array.from(groups.values(), (items) => {
      const run = items[0].run,
        open = items.filter(actionable);
      const title = `${esc(run.reference)} · ${esc(run.as_of)}`;
      return panel(
        title,
        `<div class="body"><p>${items.length} of ${run.count} shown · ${open.length} available for handling · Run total ${money(run.total_cents)}</p>` +
          items
            .map((v) => {
              const s = v.snapshot;
              const history = v.history
                .map(
                  (e) =>
                    `<p>${titles[e.status]} · ${esc(date(e.created_at))} · ${esc(e.recorded_by.name)}<br>${esc(e.note || "")}</p>`,
                )
                .join("");
              return `<section class="fbs-record"><div><strong>#${v.id} · ${esc(s.name)}</strong> ${badge(v.status)}<small>${money(s.net_due_cents)} · Due ${esc(s.due_date)} · ${methods[v.method]}</small>
        <details><summary>Handling history</summary><p>Prepared ${esc(date(v.created_at))} · ${esc(v.recorded_by.name)}</p>${history}</details></div>
        <div>${buttons([v])}${b("Account", `jump:Account:${v.patient_id}`)}</div></section>`;
            })
            .join("") +
          "</div>",
        open.length > 1 && write()
          ? actions(
              b(`Preview ${open.length} copies`, `fbs-print:${open.map((x) => x.id).join(",")}`),
              b(`Handle ${open.length} copies`, `fbs-log:${open.map((x) => x.id).join(",")}`),
            )
          : "",
      );
    }).join("");
  }
  function draw() {
    return `<div id="fbs-work">${toolbar(name, "Prepared statements and handling recorded by staff. Each active copy is checked again before printing.", actions(b("Refresh", "refresh"), b("Billing cycles", "jump:Finance:0:Billing cycles", "")))}
 <div class="rcm-filters">${field("fbs_search", "Find a statement", "search", search, 'autocomplete="off" placeholder="Name, run or #statement"')}${select("fbs_status", "Handling status", [["", "All statuses"], ...Object.entries(titles)], status)}</div>
 <div id="fbs-history">${report()}</div></div>`;
  }
  section("Finance", "Checkout", name, draw, () => write() || role("read_only"));
  document.addEventListener("input", (event) => {
    const field = event.target;
    if (!field.closest?.("#fbs-work")) return;
    if (field.name === "fbs_search") search = field.value;
    else if (field.name === "fbs_status") status = field.value;
    else return;
    $("#fbs-history").innerHTML = report();
  });
  function chosen(ids) {
    if (!write()) throw Error("Billing access required.");
    const allowed = filteredCopies();
    const items = ids.split(",").map((i) => allowed.find((v) => v.id === +i && actionable(v)));
    if (!items.length || items.some((v) => !v)) throw Error("Review the refreshed statements.");
    return {
      copies: items,
      items: items.map((v) => ({ copy_id: v.id, last_id: v.history.at(-1)?.id ?? null })),
    };
  }
  action("fbs-print", async (ids) => {
    const el = $("#fbs-history"),
      epoch = window.enamelSessionEpoch;
    const { copies, items } = chosen(ids);
    const validate = async () => {
      const data = await api("cycles/check", { items });
      if (
        data.copies.length !== copies.length ||
        data.copies.some((x, i) => x.id !== copies[i].id || x.digest !== copies[i].digest)
      )
        throw Error("The statement copies changed. Reload them first.");
      return data.copies;
    };
    const current = await validate();
    if (el.isConnected && epoch === window.enamelSessionEpoch)
      paper(name, current.map((v) => documentBody(v.snapshot, v.id)).join(""), "", validate);
  });
  action("fbs-log", (ids) => {
    const { copies, items } = chosen(ids),
      req = requestId();
    const options = [
      ...(copies.every((v) => v.status === "prepared") ? [["printed", "Printed"]] : []),
      ["delivered", "Delivered outside Enamel"],
      ["withdrawn", "Withdraw from use"],
    ];
    dialog(
      "Record statement handling",
      note(
        "Record only what happened outside the app. Withdrawal keeps the original and releases the cycle for review.",
      ) +
        `<div class="wide">${copies.map((v) => `<p>#${v.id} · ${esc(v.snapshot.name)} · ${methods[v.method]} · ${money(v.snapshot.net_due_cents)}</p>`).join("")}</div>` +
        select(
          "status",
          "Handling action",
          [["", "Choose an action"], ...options],
          "",
          "required",
        ) +
        field("note", "Internal handoff note", "textarea", "", "required maxlength=500") +
        confirm("I verified this action for each listed statement."),
      (f) =>
        api("cycles/record", {
          items,
          status: f.status,
          note: f.note,
          request_id: req,
          confirm: !!f.confirm,
        }),
      "Record action",
    );
  });
})();

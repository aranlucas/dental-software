"use strict";
(() => {
  const {
    role,
    section,
    remote,
    records: rows,
    button: b,
    go,
    action,
    dialog,
    actions,
    select,
    confirm,
    check,
    notice,
    note,
    facts,
    requestId,
    summary,
    paper,
    download,
  } = workspace;
  const name = "Plan manager",
    base = "financing/",
    edit = () => role("admin", "billing"),
    visible = () => edit() || role("read_only");
  const frequency = {
    weekly: "Weekly",
    biweekly: "Every two weeks",
    monthly: "Monthly",
    quarterly: "Quarterly",
  };
  const model = accountPlans;
  let data,
    query = {},
    chosen = new Set(),
    page = 0,
    dirty = false;
  const size = 40;
  function reset() {
    chosen = new Set();
    page = 0;
    dirty = false;
  }
  window.addEventListener("enamel-logout", () => {
    data = null;
    query = {};
    reset();
  });
  const filtered = () => model.select(data.plans, query);
  function results() {
    const view = filtered(),
      list = view.list;
    const controls = actions(
      b("Print list", "pm-print"),
      b("Export CSV", "pm-export"),
      edit()
        ? b(`Assign follow-up (${chosen.size})`, "pm-assign", "", chosen.size ? "" : "disabled")
        : "",
    );
    const start = page * size;
    return (
      summary([
        [
          "Plan balances",
          money(view.remaining),
          `${list.length} active ${list.length === 1 ? "plan" : "plans"} · ${view.patients} ${view.patients === 1 ? "patient" : "patients"}`,
        ],
        ["Due now", money(view.due), "Includes overdue amounts"],
        [
          "Past due",
          money(view.overdue),
          `${list.filter((x) => x.overdue_cents > 0).length} overdue plans`,
        ],
        ["Interest review", money(view.review), "Excluded from balances"],
      ]) +
      panel(
        "Active payment plans",
        `<div class="body">${edit() ? actions(b("Select this page", "pm-page-select"), b("Clear selection", "pm-none")) : ""}
    ${
      list.length
        ? list
            .slice(start, start + size)
            .map(entry)
            .join("")
        : notice("No active plans match these filters.")
    }
    ${list.length > size ? `<div class="pm-pages">Showing ${start + 1}–${Math.min(list.length, start + size)} of ${list.length}${actions(page ? b("Previous", "pm-page:-1") : "", start + size < list.length ? b("Next", "pm-page:1") : "")}</div>` : ""}</div>`,
        list.length ? controls : "",
      )
    );
  }
  function entry(r) {
    const charge = model.status(r),
      open = r.open_task,
      last = r.last_payment;
    const hold =
      r.hold || r.status !== "active" || r.patient_status !== "active" || r.household_changed;
    const stamp = open
      ? `<small>Follow-up · ${esc(open.owner || "Unassigned")} · ${esc(open.due)}</small>`
      : "";
    return `<div class="pm-row">
      <div class="pm-card">${edit() ? `<div>${check("id_" + r.id, `Select plan #${r.id}`, `data-account-plan="${r.id}" ${open ? "disabled" : chosen.has(r.id) ? "checked" : ""}`)}</div>` : ""}
      <div class="pm-who"><strong>${esc(r.name)}</strong><small>${esc(r.title)} · #${r.id}</small>
      <small>${esc(r.office || "No home office")} · ${esc(frequency[r.frequency])}</small></div>
      <div>${badge(model.labels[charge])}${r.days_past_due ? `<small>${r.days_past_due} days overdue</small>` : ""}${r.hold ? badge("Statement hold") : ""}${r.household_changed ? badge("Verify guarantor") : ""}${r.interest_review_cents && charge !== "review" ? badge("Interest review") : ""}${stamp}</div>
      <div><strong>${money(r.due_cents)} due</strong><small>${money(r.overdue_cents)} past due</small><small>${money(r.remaining_cents)} left</small></div>
      <div><b>Next · ${r.next ? esc(r.next.date) : "—"}</b><small>${r.next ? money(r.next.amount_cents) + " scheduled" : ""}</small><small>${last ? `Applied ${money(last.amount_cents)} · ${esc(last.date)}` : "No patient payments applied"}</small></div></div>
      <div class="pm-bottom"><details><summary>Guarantor & plan</summary>${facts({ "Current guarantor": r.signer, "Phone on file": hold ? "Review account before contact" : r.phone || "Missing", Start: r.started, "Scheduled principal": money(r.principal_cents), Applied: money(r.paid_cents), "Outside plan": money(r.outside_cents), "Nominal rate": `${(r.rate_bps / 100).toFixed(2)}%`, "Interest awaiting review": money(r.interest_review_cents), "Last patient payment": last ? `#${last.id} · ${money(last.amount_cents)} applied to this plan` : "None" })}</details>
      ${actions(b("Open plan", `pm-open:${r.id}`), b("Account", `pm-account:${r.id}`), edit() ? b("Log follow-up", `cash-contact:${r.patient_id}`) : "")}</div>
    </div>`;
  }
  function draw(r) {
    data = r;
    reset();
    const offices = [
      ...new Map(r.plans.filter((p) => p.site_id).map((p) => [p.site_id, p.office])).entries(),
    ];
    const awaiting = rows("financing_offers").filter((p) => p.status === "signed");
    return `<div id="pm-page">${toolbar(name, `Active schedules · ${esc(r.today)} · Current home office`, actions(b("Refresh", "pm-refresh")))}
     ${awaiting.length ? `<details class="work-details"><summary>Signed choices awaiting activation · ${awaiting.length}</summary>${awaiting.map((x) => `<div class="pm-signed"><div><strong>${esc(x.snapshot.patient_name)}</strong><small>Offer #${x.id} · ${money(x.snapshot.principal_cents)} · ${x.snapshot.valid_through < r.today ? "Expired" : "Valid through " + esc(x.snapshot.valid_through)}</small></div>${b("Review offer", `jump:Account:${x.patient_id}:Financing`)}</div>`).join("")}</details>` : ""}
     <details class="pm-filters" ${matchMedia("(min-width: 641px)").matches ? "open" : ""}><summary>Filter & sort plans</summary><form id="pm-filter" class="rcm-filters">
       ${field("search", "Find a patient or plan", "search", query.search || "", 'placeholder="Name, phone, plan or #"')}
       ${select(
         "state",
         "Payment status",
         [
           ["", "All active"],
           ["attention", "Needs review"],
           ["due", "Amount due"],
           ["overdue", "Past due"],
           ["review", "Interest for review"],
           ["week", "Due in 7 days"],
           ["paid", "Paid in full"],
           ["outside", "Outside balance"],
         ],
         query.state,
       )}
       ${select(
         "attention",
         "Follow-up",
         [
           ["", "Any"],
           ["hold", "Statement hold"],
           ["guarantor", "Verify guarantor"],
           ["callback", "Assigned task"],
           ["contact", "Active with phone"],
         ],
         query.attention,
       )}
       ${select("office", "Home office", [["", "All offices"], ["0", "Unassigned"], ...offices], query.office)}
       ${select("frequency", "Frequency", [["", "Any interval"], ...Object.entries(frequency)], query.frequency)}
       ${field("start", "Plan start from", "date", query.start || "")}${field("end", "Plan start through", "date", query.end || "")}
       ${select(
         "sort",
         "Sort",
         [
           ["", "Earliest due"],
           ["name", "Patient"],
           ["amount", "Amount due"],
           ["recent", "Most recent"],
         ],
         query.sort,
       )}
       <div class="actions"><button type="submit">Apply filters</button>${b("Reset", "pm-reset")}</div>
     </form></details>
     <div id="pm-message" role="status"></div><div id="pm-results">${results()}</div></div>`;
  }
  section(
    "Finance",
    "Checkout",
    name,
    () => {
      data = null;
      return remote(base + "list", draw);
    },
    visible,
  );
  const update = () => {
    const el = $("#pm-results");
    if (el && data) el.innerHTML = results();
  };
  function changed() {
    if (dirty) return;
    dirty = true;
    $("#pm-results").inert = true;
    $("#pm-message").textContent = "Apply the updated filters to use these results.";
  }
  document.addEventListener("input", (e) => {
    if (e.target.closest("#pm-filter")) changed();
  });
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "pm-filter") return;
    e.preventDefault();
    const values = Object.fromEntries(new FormData(e.target));
    if (values.start && values.end && values.start > values.end) {
      $("#pm-message").textContent = "Choose a range in chronological order.";
      return;
    }
    query = values;
    reset();
    $("#pm-results").inert = false;
    $("#pm-message").textContent = "";
    update();
  });
  document.addEventListener("change", (e) => {
    if (!e.target.matches("[data-account-plan]") || dirty) return;
    const id = Number(e.target.dataset.accountPlan);
    if (e.target.checked) chosen.add(id);
    else chosen.delete(id);
    const assign = $('[data-work="pm-assign"]');
    assign.disabled = !chosen.size;
    assign.textContent = `Assign follow-up (${chosen.size})`;
  });
  action("pm-refresh", async () => {
    const box = $("#pm-page");
    if (!box) return;
    box.inert = true;
    try {
      await load();
    } finally {
      if (box.isConnected) box.inert = false;
    }
  });
  action("pm-reset", () => {
    query = {};
    reset();
    go("Finance", name);
  });
  action("pm-page", (n) => {
    page += Number(n);
    update();
    $("#pm-results").scrollIntoView();
  });
  action("pm-page-select", () => {
    for (const x of filtered().list.slice(page * size, (page + 1) * size))
      if (!x.open_task) chosen.add(x.id);
    update();
  });
  action("pm-none", () => {
    chosen.clear();
    update();
  });
  const one = (id) => data.plans.find((p) => p.id === Number(id));
  action("pm-account", (id) => go("Account", "Ledger & insurance", one(id).patient_id));
  action("pm-open", async (id) => {
    const plan = one(id);
    go("Account", "Financing", plan.patient_id);
    await openPaymentPlan(plan.id);
  });
  action("pm-assign", () => {
    const selected = filtered().list.filter((x) => chosen.has(x.id));
    if (!selected.length || selected.length > 100)
      throw Error("Select one to 100 plans without open tasks.");
    const items = selected.map((x) => ({
        patient_id: x.patient_id,
        plan_id: x.id,
        digest: x.digest,
      })),
      req = requestId();
    const patients = new Set(items.map((x) => x.patient_id));
    dialog(
      "Assign billing review",
      note(
        `Create ${patients.size} ${patients.size === 1 ? "task" : "tasks"} covering ${selected.length} ${selected.length === 1 ? "plan" : "plans"}. One task per patient, with no balance or guarantor details. No message will be sent.`,
      ) +
        select(
          "assignee_id",
          "Billing team member",
          [
            ["", "Choose staff"],
            ...rows("team")
              .filter((x) => ["admin", "billing"].includes(x.role))
              .map((x) => [x.id, x.name]),
          ],
          "",
          "required",
        ) +
        field("due_date", "Review date", "date", data.today, `required min="${data.today}"`) +
        `<div class="wide">${selected.map((x) => `<p>${esc(x.name)} · Plan #${x.id} ${x.hold ? "· Statement hold" : ""}</p>`).join("")}</div>` +
        confirm("I reviewed these plans for internal follow-up."),
      (d) =>
        api(base + "followup", {
          items,
          assignee_id: Number(d.assignee_id),
          due_date: d.due_date,
          request_id: req,
          confirm: !!d.confirm,
        }),
      "Assign review",
    );
  });

  async function currentReport() {
    const container = $("#pm-page"),
      epoch = window.enamelSessionEpoch,
      source = data,
      filters = query;
    if (dirty || !container || !source) throw Error("Apply the current filters before exporting.");
    const latest = await api(base + "list", undefined, "GET");
    if (
      !container.isConnected ||
      source !== data ||
      filters !== query ||
      epoch !== window.enamelSessionEpoch ||
      dirty
    )
      return null;
    const next = model.select(latest.plans, query),
      prev = filtered();
    if (
      latest.today !== data.today ||
      next.list.length !== prev.list.length ||
      next.list.some((p, i) => p.digest !== prev.list[i].digest)
    )
      throw Error("The plan list changed. Refresh and review it before exporting.");
    return next;
  }
  action("pm-export", async () => {
    const s = await currentReport();
    if (!s) return;
    const header = [
      "Plan",
      "Patient",
      "Office",
      "Current guarantor",
      "Phone",
      "Contact review",
      "Start",
      "Frequency",
      "Principal",
      "Due",
      "Overdue",
      "Remaining",
      "Interest to review",
      "Last patient payment",
      "Applied",
      "Next installment",
      "Next amount",
      "Task",
    ];
    const usd = (n) => (n / 100).toFixed(2);
    await download(
      `active-plans-${data.today}`,
      [
        header,
        ...s.list.map((x) => {
          const hold =
            x.hold || x.household_changed || x.status !== "active" || x.patient_status !== "active";
          return [
            x.id,
            x.name,
            x.office || "",
            x.signer,
            hold ? "" : x.phone,
            hold ? "Review account" : "",
            x.started,
            frequency[x.frequency],
            usd(x.principal_cents),
            usd(x.due_cents),
            usd(x.overdue_cents),
            usd(x.remaining_cents),
            usd(x.interest_review_cents),
            x.last_payment?.date || "",
            x.last_payment ? usd(x.last_payment.amount_cents) : "",
            x.next?.date || "",
            x.next ? usd(x.next.amount_cents) : "",
            x.open_task?.id || "",
          ];
        }),
      ],
      "csv",
    );
  });
  action("pm-print", async () => {
    const s = await currentReport();
    if (!s) return;
    paper(
      "Active plans",
      `<article class="pm-paper"><p>Staff copy · ${esc(data.today)} · ${s.list.length} payment plans</p><h2>Active payment plans</h2>
    <p>${money(s.due)} due · ${money(s.overdue)} overdue · ${money(s.remaining)} remaining</p>
    ${table(
      ["Patient & plan", "Status", "Due", "Past due", "Left", "Next"],
      s.list.map((r) =>
        row([
          `${esc(r.name)} · #${r.id}`,
          esc(model.labels[model.status(r)]) + (r.hold ? " · Hold" : ""),
          money(r.due_cents),
          money(r.overdue_cents),
          money(r.remaining_cents),
          esc(r.next?.date || "—"),
        ]),
      ),
    )}
      <p>Unposted interest is excluded. Review the current account and contact permissions before follow-up.</p></article>`,
    );
  });
})();

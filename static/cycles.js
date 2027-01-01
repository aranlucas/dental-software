"use strict";
(() => {
  const {
    role,
    section,
    remote,
    records,
    select,
    button: b,
    action,
    actions,
    notice,
    summary,
    dialog,
    confirm,
    requestId,
    note,
    cents,
    paper,
    download,
  } = workspace;
  const { labels, methods, statuses } = cycleModel;
  const heading = "Billing cycles";
  const write = () => role("admin", "billing");
  const site = (id) => window.enamelOffice.siteName(id);
  let data = null,
    page = 0,
    query = {};
  const reset = () => {
    data = null;
    page = 0;
    query = { sort: "status" };
  };
  reset();
  window.addEventListener("enamel-logout", reset);
  const types = () =>
    Array.from(new Set(data.rows.map((r) => r.settings?.billing_type).filter(Boolean))).sort();
  const find = (id) => {
    const r = data?.rows.find((r) => r.patient_id === +id);
    if (!r) throw Error("Refresh the family worklist.");
    return r;
  };
  const filtered = () => cycleModel.selected(data.rows, query);
  function controls() {
    const choices = (name, label, options) => select("bcy_" + name, label, options, query[name]);
    const sites = records("office_sites");
    return `<div class="rcm-filters" id="bcy-controls">${field("bcy_search", "Find a family member", "search", query.search || "", 'autocomplete="off" placeholder="Name or #chart"')}
 ${choices("category", "Billing status", [["", "All households"], ["owing", "Positive balances"], ...Object.entries(statuses)])}
 ${choices("age", "Oldest balance", [
   ["", "Any age"],
   ["1", "31+ days"],
   ["2", "61+ days"],
   ["3", "91+ days"],
 ])}
 ${choices("type", "Billing type", [["", "All billing types"], ...Array.from(new Set([...types(), query.type].filter(Boolean)))])}
 ${choices("method", "Method", [["", "Any method"], ...Object.entries(methods)])}
 ${sites.length ? choices("office", "Guarantor location", [["", "All locations"], ["none", "Unassigned"], ...sites.map((s) => [s.id, s.name])]) : ""}
 ${choices("sort", "Sort families", [
   ["status", "Status"],
   ["name", "Guarantor"],
   ["amount", "Highest balance"],
   ["oldest", "Oldest balance"],
   ["cycle", "Earliest cycle"],
 ])}
 ${b("Reset filters", "bcy-reset")}</div>`;
  }
  function people(r, print = false) {
    return `<div class="bcy-members">${r.members
      .map(
        (m) => `<div><b>${esc(m.name)} · #${m.patient_id}</b>
 <span>${money(m.balance_cents)}</span><small>${[
   m.patient_id === r.patient_id ? "Guarantor" : "",
   m.status === "active" ? "" : "Check status",
   m.hold ? "Statement hold" : "",
   m.open_claim ? "Open claim" : "",
   m.payment_plan ? "Active payment plan" : "",
 ]
   .filter(Boolean)
   .join(
     " · ",
   )}</small>${print ? "" : actions(b("Account", `jump:Account:${m.patient_id}`), m.open_claim ? b("Benefits", `jump:Account:${m.patient_id}:Benefit balances`) : "", m.payment_plan ? b("Plans", `jump:Finance:${m.patient_id}:Plan manager`) : "")}${m.portion ? `<p class="bcy-breakdown">Expected insurance ${money(m.portion.pending_cents)} · Future installments ${money(m.portion.future_cents)} · Current installments ${money(m.portion.installments_due_cents)} · Calculated portion ${money(m.portion.request_cents)}</p>` : ""}</div>`,
      )
      .join("")}</div>`;
  }
  function family(r) {
    const t = r.settings,
      h = r.patient_id;
    const history = records("billing_cycles")
      .filter((x) => x.patient_id === h)
      .reverse();
    const age = r.aging
      .map((n, i) => `<div><small>${labels[i]}</small><b>${money(n)}</b></div>`)
      .join("");
    return `<article class="bcy-family">
 <div class="bcy-head">
 <div><h3>${esc(r.name)} <small>#${h}</small></h3><p>${esc(site(r.site_id))}</p>
 <p>${esc(t?.billing_type || "No billing type")} · ${methods[t?.method] || "Choose delivery"}</p></div>
 <div><b>${money(r.net_due_cents)}</b><small>Open balances</small>${r.request_cents != null && r.net_due_cents !== r.request_cents ? `<small class="bcy-request">${money(r.request_cents)} due now</small>` : ""}${r.excess_credit_cents ? `<small>${money(r.excess_credit_cents)} separate credit</small>` : ""}</div>
 <div><b class="bcy-status ${esc(r.status)}">${statuses[r.status]}</b><small>Last statement ${r.last || "—"}</small><small>${r.cycle ? `Cycle from ${r.cycle}` : r.next ? `First cycle ${r.next}` : "Monthly cycle unset"}</small></div>
 ${actions(write() ? b(t ? "Edit billing" : "Set up billing", `bcy-edit:${h}`, t ? "secondary" : "") : "", b("Checkout", `jump:Finance:${h}:Checkout`))}</div>
 ${r.issues.length ? `<p class="bcy-issue">${r.issues.map(esc).join(" · ")}</p>` : ""}
 <details><summary>Review ${r.members.length === 1 ? "account" : `family of ${r.members.length}`} and aging</summary>
 <div class="bcy-aging">${age}</div>${people(r)}
 ${t ? `<p>First cycle ${esc(t.starts_on)} · Next ${r.next} · Minimum ${money(t.minimum_cents)} · ${t.interval_days} days between statements</p><p>Show ${t.activity_days} days of activity · Due in ${t.due_days} days</p>${t.message ? `<p>${esc(t.message)}</p>` : ""}` : ""}
 ${t?.include_notice ? (r.notice ? `<div class="stm-selected"><b>${esc(r.notice.name)} · Priority ${r.notice.priority}</b><p>${esc(r.notice.body)}</p></div>` : "<p>Statement reminders enabled · No current match</p>") : ""}
 ${history.length ? `<details><summary>Billing history</summary>${history.map((p) => `<p>${esc(date(p.created_at))} · ${esc(p.recorded_by.name)} · ${esc(p.settings.billing_type)} · ${methods[p.settings.method]} · ${money(p.settings.minimum_cents)} minimum · ${esc(p.settings.starts_on)}</p>`).join("")}</details>` : ""}
 </details></article>`;
  }
  function results() {
    const all = filtered(),
      ready = all.filter((r) => r.status === "ready");
    if (!all.length)
      return notice(
        data.rows.length
          ? "No households match these filters."
          : "Add a patient to review their billing cycle.",
      );
    const sum = (rows, key) => rows.reduce((t, r) => r[key] + t, 0);
    const start = page * 25,
      items = all.slice(start, start + 25);
    return (
      summary([
        ["Households", all.length, "Matching filters"],
        ["Open balances", money(sum(all, "net_due_cents")), "Before claim or plan review"],
        ["Separate credits", money(sum(all, "excess_credit_cents")), "Held on individual accounts"],
        ["Ready", money(sum(ready, "request_cents")), `${ready.length} eligible to review`],
      ]) +
      `<div class="bcy-tools"><span>${start + 1}–${start + items.length} of ${all.length}</span>${actions(start ? b("Previous", "bcy-page:-1") : "", start + items.length < all.length ? b("Next", "bcy-page:1") : "", write() && ready.length ? b("Prepare families", "fbs-start", "") : "", b("Print worklist", "bcy-report"), b("Export CSV", "bcy-csv"))}</div>` +
      items.map(family).join("")
    );
  }
  window.enamelBillingCycles = { filtered };
  function loaded(response) {
    data = response;
    page = 0;
    return `<div id="bcy-work">${toolbar(heading, `Family accounts as of ${esc(data.as_of)}. Review each guarantor before combining balances.`, actions(b("Family statements", "jump:Finance:0:Family statements"), b("Review reminders", "jump:Finance:0:Statement messages"), b("Individual statements", "jump:Finance:0:Statements"), b("Refresh", "refresh")))}
 ${controls()}<div id="bcy-results">${results()}</div></div>`;
  }
  section(
    "Finance",
    "Checkout",
    heading,
    () => remote("cycles/board", loaded),
    () => write() || role("read_only"),
  );
  const update = () => {
    if ($("#bcy-results")) $("#bcy-results").innerHTML = results();
  };
  document.addEventListener("input", (event) => {
    const el = event.target;
    if (!el.closest?.("#bcy-controls") || !el.name?.startsWith("bcy_")) return;
    query[el.name.slice(4)] = el.value;
    page = 0;
    update();
  });
  action("bcy-page", (by) => {
    page = Math.max(0, page + Number(by));
    update();
    $("#bcy-results").scrollIntoView({ block: "start" });
  });
  action("bcy-reset", () => {
    reset();
    render();
  });
  action("bcy-report", () =>
    paper(
      heading,
      `<article><h2>Family billing worklist</h2><p>${esc(data.as_of)} · Staff only · Before payment plan or insurance review.</p>` +
        table(
          ["Guarantor", "Type", "Stage", "Open balances", "Separate credits", "Review"],
          filtered().map((r) =>
            row([
              esc(r.name),
              esc(r.settings?.billing_type || "—"),
              statuses[r.status],
              money(r.net_due_cents),
              money(r.excess_credit_cents),
              r.issues.map(esc).join(" · "),
            ]),
          ),
        ) +
        "</article>",
    ),
  );
  action("bcy-csv", () =>
    download("billing-cycles-" + data.as_of, cycleModel.csv(filtered(), site), "csv"),
  );
  action("bcy-edit", (id) => {
    if (!write()) throw Error("Billing access required.");
    const r = find(id),
      t = r.settings || {},
      req = requestId();
    const num = (key, label, n, max, min = 1) =>
      field(key, label, "number", t[key] ?? n, `min=${min} max=${max} required step=1`);
    dialog(
      "Family billing preferences",
      `<div class="wide"><h3>${esc(r.name)} · Guarantor #${r.patient_id}</h3>${notice(r.address.filter(Boolean).join(", ") || "No mailing address recorded.")}${people(r, true)}</div>` +
        field(
          "billing_type",
          "Billing type",
          "text",
          t.billing_type || "Standard",
          'list="bcy-types" required maxlength=50',
        ) +
        select("method", "Statement method", Object.entries(methods), t.method || "hand") +
        field(
          "starts_on",
          "First monthly cycle",
          "date",
          t.starts_on || data.as_of,
          'min="1900-01-01" max="9998-12-31" required',
        ) +
        field(
          "minimum",
          "Minimum balance ($)",
          "text",
          ((t.minimum_cents ?? 100) / 100).toFixed(2),
          'inputmode="decimal" required',
        ) +
        num("interval_days", "Minimum days between statements", 21, 90, 0) +
        num("due_days", "Days until due", 30, 180) +
        num("activity_days", "Days of account activity", 60, 365) +
        `<datalist id="bcy-types">${types()
          .map((x) => `<option value="${esc(x)}"></option>`)
          .join("")}</datalist>` +
        '<div class="wide bcy-options">' +
        workspace.check(
          "estimate_pending",
          "Include submitted claims with reviewed insurance estimates",
          t.estimate_pending ? "checked" : "",
        ) +
        workspace.check(
          "defer_future",
          "Include payment plans and exclude future installments",
          t.defer_future ? "checked" : "",
        ) +
        "</div>" +
        workspace.check(
          "include_notice",
          "Add one matching practice reminder to this household’s statements",
          t.include_notice ? "checked" : "",
        ) +
        field("message", "Message on statement", "textarea", t.message || "", "maxlength=500") +
        note(
          "By default, claims and plans stay in review. Opt in only after checking estimates and allocations. Short months use the last day. Later months return to the original date. Billing cycles only identify families for staff review. No statements are sent automatically.",
        ) +
        confirm(
          "I reviewed the recipient, household members and permission to combine their statements for this method.",
        ),
      (f) =>
        api("cycles/preferences", {
          patient_id: r.patient_id,
          last_id: r.preference_id,
          identity: r.identity,
          settings: {
            billing_type: f.billing_type,
            method: f.method,
            starts_on: f.starts_on,
            minimum_cents: cents(f.minimum),
            due_days: +f.due_days,
            interval_days: +f.interval_days,
            activity_days: +f.activity_days,
            message: f.message,
            estimate_pending: !!f.estimate_pending,
            defer_future: !!f.defer_future,
            include_notice: !!f.include_notice,
          },
          confirm: !!f.confirm,
          request_id: req,
        }),
      "Save billing preferences",
      true,
    );
  });
})();

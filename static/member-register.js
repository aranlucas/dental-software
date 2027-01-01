"use strict";
(() => {
  const {
      role,
      byId,
      button: b,
      action,
      section,
      remote,
      summary,
      notice,
      actions,
      select,
      facts,
      paper,
      download,
      dialog,
      note,
      confirm,
      requestId,
    } = workspace,
    model = memberRegister,
    title = "Membership register",
    write = () => role("admin", "billing"),
    see = () => write() || role("read_only");
  let data = null,
    q = {},
    page = 0;
  const limit = 30;
  const reset = () => {
    data = null;
    q = {};
    page = 0;
  };
  window.addEventListener("enamel-logout", reset);
  const names = (list, any) => [["", any], ...Object.entries(list)];
  const filtered = () => model.select(data.rows, q);
  function controls() {
    const plans = new Map(data.rows.map((r) => [r.code, `${r.code} · ${r.name}`])),
      offices = new Map(data.rows.map((r) => [r.office_id || 0, r.office || "Unassigned"]));
    const advanced = [
      "office",
      "window",
      "to",
      "from",
      "billing",
      "cycle",
      "savings",
      "sort",
    ].filter((k) => q[k] && q[k] !== "end").length;
    return `<form id="mbr-filter"><div class="rcm-filters">
    ${field("search", "Member, signer or plan", "search", q.search || "")}
    ${select("code", "Plan code", [["", "All plans"], ...plans], q.code)}
    ${select("state", "Term status", names(model.state, "All statuses"), q.state)}
    ${select("renewal", "Renewal", names(model.renewal, "All renewals"), q.renewal)}
    <button type="submit">Apply filters</button></div>
    <details class="work-details"><summary>Office, dates, billing & sort${advanced ? ` · ${advanced} applied` : ""}</summary><div class="rcm-filters">
    ${select("office", "Member’s home office", [["", "All offices"], ...offices], q.office)}
    ${select(
      "window",
      "Current terms ending",
      [
        ["", "Any time"],
        ["7", "Within 7 days"],
        ["30", "Within 30 days"],
        ["60", "Within 60 days"],
        ["90", "Within 90 days"],
      ],
      q.window,
    )}
    ${field("from", "Contract end from", "date", q.from || "")}${field("to", "Contract end through", "date", q.to || "")}
    ${select("billing", "Agreement billing", names(model.billing, "All billing statuses"), q.billing)}
    ${select(
      "cycle",
      "Billing cycle",
      [
        ["", "All cycles"],
        ["monthly", "Monthly"],
        ["once", "In full"],
      ],
      q.cycle,
    )}
    ${select(
      "savings",
      "Benefit use",
      [
        ["", "Any usage"],
        ["used", "Savings applied"],
        ["unused", "No savings used"],
      ],
      q.savings,
    )}
    ${select(
      "sort",
      "Sort members",
      [
        ["end", "Earliest end date"],
        ["member", "Member name"],
        ["savings", "Highest savings"],
        ["balance", "Largest balance"],
      ],
      q.sort,
    )}
    <button type="submit">Apply all filters</button></div></details></form>`;
  }
  function render(x) {
    const bill = x.bill,
      preference = byId("membership_preferences", x.preference_id),
      open = !["void", "ended"].includes(x.status);
    return `<div class="member-offer mbr-row"><div class="member-heading"><div><small>${esc(x.code)} v${x.edition} · Agreement #${x.offer_id} · Term #${x.id}</small><h3>${esc(x.member)}</h3></div>${badge(model.state[x.status])}</div>
       <p>${esc(x.name)} · ${esc(x.start)} – ${esc(x.through)}${x.end_on ? ` · Ended ${esc(x.end_on)}` : ""}</p>
       ${facts({ "Member’s office": x.office || "Unassigned", "Member fee": money(x.price_cents), "Services with savings": `${x.discounted} of ${x.services}`, Savings: money(x.saved_cents), Renewal: model.renewal[x.renewal], "Open offer": x.pending ? "#" + x.pending.id : null })}
       <details><summary>Agreement billing · ${esc(model.billing[bill.status])}</summary>
         ${facts({ "Responsible person": x.signer, Schedule: `#${bill.payment_plan_id} · ${bill.cycle === "once" ? "In full" : "Monthly"}`, "Original fee": money(bill.price_cents), Outstanding: money(bill.balance_cents), Due: money(bill.due_cents), "Past due": money(bill.late_cents) })}
         ${actions(b("Open payment plan", `mbt-plan:${bill.signup_id}`), b("Account", `jump:Account:${bill.payer_id}:Ledger & insurance`))}
       </details>
       ${x.hold ? notice("Review the account and responsible person before further contact.") : ""}
       ${preference ? `<details><summary>Renewal preference</summary><p>${esc(preference.reason)} · ${esc(preference.recorded_by.name)} · ${esc(date(preference.created_at))}</p></details>` : ""}
       ${actions(
         b("Member benefits", `jump:Account:${x.patient_id}:Membership benefits`),
         write() && x.renewal === "ready" ? b("Prepare renewal", `mbo-new:${x.id}`, "") : "",
         x.pending ? b("Review offer", `jump:Account:${x.patient_id}:Membership offers`) : "",
         open && write() && x.renewal !== "renewed"
           ? b(x.stop ? "Resume renewal review" : "Stop renewal review", `mbr-choice:${x.id}`)
           : "",
       )}
    </div>`;
  }
  function content() {
    const view = filtered(),
      size = Math.ceil(view.list.length / limit);
    page = Math.max(0, Math.min(size - 1, page));
    return `<div id="mbr-counts">${summary([
      [
        "Members",
        view.people,
        `${view.list.length} term${view.list.length === 1 ? "" : "s"} · ${view.current} current`,
      ],
      ["Renewals", view.ready, "Ready to review"],
      [
        "Service savings",
        money(view.savings),
        `${view.used} of ${view.services} service${view.services === 1 ? "" : "s"}`,
      ],
      [
        "Fees due",
        money(view.due),
        `${view.bills.length} agreement${view.bills.length === 1 ? "" : "s"} · ${money(view.balance)} open`,
      ],
    ])}</div>
    <p class="muted">Each agreement’s full balance is counted once, even if only one member matches.</p>
    ${view.list.length ? actions(b("Print summary", "mbr-print"), b("Member CSV", "mbr-export:members"), b("Agreement CSV", "mbr-export:agreements")) : ""}
    ${size > 1 ? `<div class="actions">${page ? b("Previous", "mbr-page:back") : ""}<span>Page ${page + 1} of ${size}</span>${page < size - 1 ? b("Next", "mbr-page:next") : ""}</div>` : ""}
    <div class="member-catalog">${
      view.list
        .slice(limit * page, limit * (page + 1))
        .map(render)
        .join("") || notice("No terms match these filters.")
    }</div>`;
  }
  function loaded(value) {
    data = value;
    page = 0;
    return `<div id="mbr-page">${toolbar(title, `As of ${esc(data.today)} · Review eligibility before renewal`, actions(b("Reset", "mbr-reset"), b("Refresh", "refresh"), b("View offers", "jump:Finance:0:Membership offers")))}
     ${controls()}<p role="status" class="muted" id="mbr-status"></p><div id="mbr-results">${content()}</div></div>`;
  }
  section("Finance", "Checkout", title, () => remote("memberships/register", loaded), see);
  const update = () => {
    $("#mbr-results").innerHTML = content();
  };
  action("mbr-page", (dir) => {
    page += dir === "next" ? 1 : -1;
    update();
    $("#mbr-results").scrollIntoView({ block: "start" });
  });
  document.addEventListener("input", (e) => {
    if (e.target.closest("#mbr-filter")) {
      $("#mbr-status").textContent = "Apply filters to update the report.";
      $("#mbr-results").hidden = true;
    }
  });
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "mbr-filter") return;
    e.preventDefault();
    const next = Object.fromEntries(new FormData(e.target));
    if (next.from && next.to && next.to < next.from) {
      $("#mbr-status").textContent = "Use an end date on or after the first date.";
      return;
    }
    page = 0;
    q = next;
    $("#mbr-status").textContent = "";
    $("#mbr-filter").outerHTML = controls();
    $("#mbr-results").hidden = false;
    update();
  });
  action("mbr-reset", () => {
    q = {};
    $("#mbr-page").outerHTML = loaded(data);
  });
  action("mbr-export", (kind) =>
    download(
      `membership-${kind}-${data.today}`,
      model.csv(filtered(), kind === "agreements"),
      "csv",
    ),
  );
  action("mbr-print", () => {
    const totals = filtered(),
      groups = new Map();
    for (const x of totals.list) {
      const key = x.code + " v" + x.edition;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(x);
    }
    const rows = [...groups].map(([name, list]) => {
      const v = model.select(list);
      return row([
        esc(name),
        String(v.list.length),
        String(v.current),
        money(v.price),
        money(v.fees),
        money(v.savings),
      ]);
    });
    paper(
      "Membership summary",
      `<article class="member-print"><small>Enamel · ${esc(data.today)} · Fictional practice</small>
     <h2>Membership summary</h2><p>Filtered totals · ${totals.people} distinct member${totals.people === 1 ? "" : "s"} · ${totals.list.length} term${totals.list.length === 1 ? "" : "s"} · ${totals.ready} ready for renewal review</p>
     ${table(["Version", "Terms", "Current", "Member fees", "Service fees", "Savings"], rows)}
     <h3>Member results</h3>${facts({ "Member fees": money(totals.price), "Service fees": money(totals.fees), "Services with savings": `${totals.used} of ${totals.services}`, Savings: money(totals.savings) })}
     <h3>Agreement balances</h3>${facts({ Agreements: String(totals.bills.length), Outstanding: money(totals.balance), "Due today or earlier": money(totals.due), "Past due": money(totals.late) })}
     <p>Balances include the full agreement for each household shown, once per agreement. Closed schedules with an outstanding fee count toward the open balance only. Voided fees are excluded from member cost.</p></article>`,
    );
  });
  action("mbr-choice", (id) => {
    const x = data.rows.find((r) => r.id === Number(id)),
      key = requestId();
    dialog(
      x.stop ? "Resume renewal review" : "Stop renewal review",
      note(
        `${x.member} · ${x.name} · ${x.through}. This controls renewal review for this person and term. It does not cancel benefits, collect fees or authorize contact. Withdraw any open renewal offer separately.`,
      ) +
        field("reason", "Preference source or reason", "textarea", "", "required maxlength=1000") +
        confirm("I confirmed the member’s preference."),
      (d) =>
        api("memberships/preference", {
          patient_id: x.patient_id,
          term_id: x.id,
          prior_id: x.preference_id,
          preference: x.stop ? "review" : "stop",
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Save preference",
    );
  });
})();

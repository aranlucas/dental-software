"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    role,
    actions,
    summary,
    notice,
    note,
    dialog,
    facts,
    select,
    requestId,
    cents,
    confirm,
    byId: get,
    records: rows,
  } = workspace;
  const title = "Payment requests",
    path = "payment-requests/",
    K = "payment_requests";
  const visible = () => role("admin", "billing", "read_only"),
    editable = () => role("admin", "billing");
  const labels = {
    offered: "Awaiting response",
    expired: "Expired",
    declined: "Declined",
    reported: "Reported",
    help: "Help requested",
    withdrawn: "Withdrawn",
    recorded: "Recorded",
  };
  const reasons = {
    resolved: "Help provided",
    replaced: "Replaced",
    duplicate: "Duplicate",
    canceled: "Canceled",
    expired: "Expired",
    unverified: "Could not verify",
  };
  const open = (r) => ["reported", "offered", "help"].includes(r.status);
  const status = (r) =>
    r.status === "offered" && r.snapshot.expires_on < localDate() ? "expired" : r.status;
  const purpose = (r) => (r.purpose === "deposit" ? "Visit deposit" : "Account payment");
  const requestFields = (r) => ({ patient_id: r.patient_id, id: r.id, revision: r.revision });
  const personLabel = (p) => `${p.name} · chart #${p.id}`;
  const heading = (r) =>
    `${personLabel(patient(r.patient_id))} · ${purpose(r.snapshot)} · ${money(r.snapshot.amount_cents)}`;
  const allocations = (r) =>
    r.allocations
      ?.map((item) => `Charge #${item.charge_id} · ${money(item.amount_cents)}`)
      .join(", ");
  let filter = { queue: "open", search: "" };
  window.addEventListener("enamel-logout", () => {
    filter = { queue: "open", search: "" };
  });
  function item(r) {
    const s = r.snapshot,
      result = get("payment_matches", r.result_id);
    return `<div class="payment-request" data-payment-request="${r.id}"><div class="pq-heading"><div>${person(patient(r.patient_id))}<small>Request #${r.id} · ${purpose(s)} · ${esc(r.created_on)}</small></div>${badge(labels[status(r)])}<b>${money(s.amount_cents)}</b></div>
     <div class="pq-info"><span>Through ${esc(s.expires_on)}</span>${s.start ? `<span>Visit ${esc(date(s.start))}</span>` : ""}${r.reported_on ? `<span>Reported payment date ${esc(r.reported_on)}</span>` : ""}${result ? `<span>${result.summary.mode === "link" ? "Matched existing payment" : "New receipt"} · Ledger #${result.payment_id}</span>` : ""}</div>
     ${r.status === "reported" ? notice("The patient reported a payment. Verify the receipt with an independent record before posting or matching.") : ""}
     ${actions(
       r.status === "reported" && editable() ? b("Verify payment", `pqr-match:${r.id}`, "") : "",
       status(r) === "offered" && role("admin")
         ? b("Open patient portal", `jump:Inbox:${r.patient_id}:Patient portal`, "")
         : "",
       r.status === "help" && editable()
         ? b("Follow up", `jump:Inbox:${r.patient_id}:Patient portal`, "")
         : "",
       b("Review account", `jump:Account:${r.patient_id}:Ledger & insurance`),
       result?.family_receipt_id
         ? b("View receipt", `cash-receipt:${result.family_receipt_id}`)
         : "",
       open(r) && editable() ? b("Close request", `pqr-withdraw:${r.id}`) : "",
     )}
       <details><summary>Request history</summary>
        <p>Prepared by ${esc(r.recorded_by.name)} · ${esc(date(r.created_at))}</p>
        ${s.purpose === "deposit" ? notice("An approved deposit is recorded as unapplied credit.") : facts({ "Requested allocation": allocations(s) })}
        ${r.events.map((e) => `<p>${esc(date(e.recorded_at))} · ${esc(labels[e.status])}${e.reason ? " · " + esc(reasons[e.reason]) : ""} · ${esc(e.recorded_by?.name)}</p>`).join("")}
       </details></div>`;
  }
  const source = () =>
    rows(K)
      .filter((r) => tab !== "Account" || r.patient_id === patientId)
      .reverse();
  function results() {
    const q = filter.search.toLowerCase().trim();
    const items = source()
      .filter((r) => !q || `${patient(r.patient_id).name} #${r.id}`.toLowerCase().includes(q))
      .filter(
        (r) =>
          filter.queue === "all" ||
          (filter.queue === "open"
            ? open(r)
            : filter.queue === "done"
              ? !open(r)
              : status(r) === filter.queue),
      );
    return panel(
      `Requests · ${items.length}`,
      `<div class="body">${items.map(item).join("") || notice("No requests match this view.")}</div>`,
    );
  }
  function draw() {
    const all = source(),
      checks = all.filter((r) => r.status === "reported"),
      offered = all.filter((r) => status(r) === "offered");
    return `<div id="pq-page">${toolbar(title, tab === "Account" ? esc(current()?.name || "Select a patient") : "Outside payments and appointment deposits", actions(b("Refresh", "refresh"), editable() ? b("New payment request", "pqr-new", "") : ""))}
      ${summary([
        ["Awaiting response", offered.length, "Check pass and validity"],
        ["Help requested", all.filter((r) => r.status === "help").length, "Contact the patient"],
        ["Reported", checks.length, "Awaiting verification"],
        [
          "Amount reported",
          money(checks.reduce((n, r) => n + r.snapshot.amount_cents, 0)),
          "No receipt verified yet",
        ],
      ])}
      ${notice("Ask for one amount on an administrator-issued patient pass. No message is sent and no money is collected. Verify reported results before posting to the account.")}
      <form id="pq-filter" class="rcm-filters">${field("search", "Patient or request number", "search", filter.search)}${select(
        "queue",
        "Show",
        [
          ["open", "Open"],
          ["reported", "Reported"],
          ["help", "Needs help"],
          ["offered", "Waiting"],
          ["expired", "Expired"],
          ["done", "Closed"],
          ["all", "All requests"],
        ],
        filter.queue,
      )}<button>Apply filters</button></form><div id="pq-list">${results()}</div></div>`;
  }
  window.enamelWorkday?.source(
    "payments",
    title,
    "Billing",
    () =>
      rows(K)
        .filter(open)
        .map((r) => ({
          id: r.id,
          pid: r.patient_id,
          label: purpose(r.snapshot),
          detail: labels[status(r)],
          due: r.status === "offered" ? r.snapshot.expires_on : "",
          priority: r.status === "offered" ? "" : "priority",
          action: `wd-pay:${r.id}`,
        })),
    visible,
  );
  action("wd-pay", (id) => {
    const r = get(K, id);
    if (!r) return;
    filter = { queue: "open", search: `#${r.id}` };
    workspace.go("Account", title, r.patient_id);
    document.querySelector(`[data-payment-request="${r.id}"]`)?.scrollIntoView({ block: "center" });
  });
  section("Finance", "Checkout", title, draw, visible);
  section("Account", "Ledger & insurance", title, draw, visible);
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "pq-filter") return;
    e.preventDefault();
    filter = Object.fromEntries(new FormData(e.target));
    $("#pq-list").innerHTML = results();
  });
  function reviewDialog({
    heading,
    intro,
    fields,
    read,
    endpoint,
    preview,
    submit,
    confirmation,
    init,
  }) {
    const key = requestId(),
      epoch = window.enamelSessionEpoch;
    let choice = null,
      version = 0;
    dialog(
      heading,
      note(intro) +
        `<div class="wide" id="pq-box">${fields}</div><div class="wide"><button id="pq-check" class="secondary" type="button">Review details</button></div><div class="wide" aria-live="polite" id="pq-proof"></div>`,
      async (d) => {
        if (!choice || !d.confirm) throw Error("Review and confirm the current details.");
        await api(path + endpoint, { ...choice, request_id: key, confirm: true });
        filter = { search: "", queue: endpoint === "create" ? "open" : "all" };
      },
      submit,
      true,
    );
    const root = $("#pq-box"),
      out = $("#pq-proof"),
      btn = $("#pq-check"),
      form = $("#form");
    const invalidate = () => {
      version++;
      choice = null;
      out.replaceChildren();
      $("#form-error").textContent = "";
    };
    root.addEventListener("change", invalidate);
    root.addEventListener("input", invalidate);
    init?.(root);
    btn.addEventListener("click", async () => {
      invalidate();
      if (!form.reportValidity()) return;
      const v = version,
        valid = () =>
          out.isConnected &&
          v === version &&
          epoch === window.enamelSessionEpoch &&
          $("#dialog").open;
      btn.disabled = true;
      try {
        const selection = read(Object.fromEntries(new FormData(form)));
        const reply = await api(path + preview, selection);
        if (!valid()) return;
        const r = reply.review || reply;
        choice = { selection, digest: reply.digest };
        out.innerHTML =
          facts({
            Patient: personLabel(patient(selection.patient_id)),
            Purpose: purpose(r),
            Amount: money(r.amount_cents),
            Through: r.expires_on,
            Visit: r.start ? date(r.start) : null,
            "Existing payment": r.payment_id ? `#${r.payment_id}` : null,
            "Post to ledger": r.posted_cents != null ? money(r.posted_cents) : null,
            "Applied to": allocations(r),
            Unapplied: r.unallocated_cents != null ? money(r.unallocated_cents) : null,
            Receipt: r.reference
              ? `${r.method === "eft" ? "EFT" : r.method} · ${r.reference}`
              : null,
            "Balance after": r.balance_after_cents != null ? money(r.balance_after_cents) : null,
          }) + confirm(confirmation);
        out.querySelector("input[name=confirm]").focus({ preventScroll: true });
        out.scrollIntoView({ block: "center" });
      } catch (err) {
        if (valid()) $("#form-error").textContent = err.message;
      } finally {
        btn.disabled = false;
      }
    });
    $("#dialog").addEventListener(
      "close",
      () => {
        version++;
        choice = null;
        root.replaceChildren();
        out.replaceChildren();
      },
      { once: true },
    );
  }
  action("pqr-new", () => {
    const who = state.patients.filter(
      (p) =>
        p.status === "active" &&
        (!p.guarantor_id || p.guarantor_id === p.id) &&
        (tab !== "Account" || p.id === patientId),
    );
    if (!who.length) throw Error("Select a personally responsible, active patient.");
    reviewDialog({
      heading: "New payment request",
      intro:
        "A balance request excludes active installment plans. A visit deposit is held as unapplied credit. Share the prepared amount through a separate patient pass.",
      fields:
        (tab !== "Account" && window.enamelChartPicker.large()
          ? window.enamelChartPicker.field({scope:"responsible"})
          : select(
              "patient_id",
              "Patient",
              who.map((p) => [p.id, personLabel(p)]),
              patientId,
              "required",
            )) +
        select("purpose", "Request for", [
          ["balance", "Account payment"],
          ["deposit", "Visit deposit"],
        ]) +
        `<div id="pq-visit"></div>` +
        field(
          "amount",
          "Requested amount ($)",
          "number",
          "",
          "min=0.01 max=1000000 step=0.01 required",
        ) +
        field(
          "expires_on",
          "Accept reports through",
          "date",
          localDate(),
          `required min="${localDate()}" max="${dayOffset(localDate(), 30)}"`,
        ),
      read: (d) => ({
        patient_id: Number(d.patient_id),
        purpose: d.purpose,
        appointment_id: Number(d.appointment_id) || null,
        amount_cents: cents(d.amount),
        expires_on: d.expires_on,
      }),
      endpoint: "create",
      preview: "preview",
      submit: "Create request",
      confirmation:
        "I verified the patient and purpose. This prepares the request without collecting money.",
      init: (root) => {
        const set = () => {
          const holder = $("#pq-visit"),
            id = Number(root.querySelector("[name=patient_id]").value);
          holder.hidden = root.querySelector("[name=purpose]").value !== "deposit";
          const visits = rows("appointments")
            .filter(
              (x) =>
                x.patient_id === id &&
                x.status === "scheduled" &&
                !x.arrived_at &&
                new Date(x.start) > new Date(),
            )
            .sort((a, b) => a.start.localeCompare(b.start));
          holder.innerHTML = holder.hidden
            ? ""
            : select(
                "appointment_id",
                "Future appointment",
                [
                  ["", visits.length ? "Choose a visit" : "No upcoming visits"],
                  ...visits.map((v) => [v.id, `${date(v.start)} · ${v.provider}`]),
                ],
                "",
                "required",
              );
        };
        set();
        root.addEventListener("change", (e) => {
          if (["patient_id", "purpose"].includes(e.target.name)) set();
        });
      },
    });
  });
  action("pqr-match", (id) => {
    const r = get(K, id),
      s = r.snapshot;
    const choices = rows("ledger").filter(
      (l) =>
        l.patient_id === r.patient_id &&
        l.kind === "payment" &&
        !l.claim_id &&
        l.amount_cents === -s.amount_cents &&
        l.id > (s.latest_entry || 0) &&
        (l.service_date || l.created_at.slice(0, 10)) === r.reported_on,
    );
    reviewDialog({
      heading: "Verify payment",
      intro: `${heading(r)} · Reported for ${r.reported_on}. Check the date, amount and source independently. Never enter bank or card details.`,
      fields:
        select(
          "mode",
          "Source",
          [
            ["link", "Match existing payment"],
            ["post", "Record verified receipt"],
          ],
          choices.length ? "link" : "post",
        ) +
        select(
          "payment_id",
          "Existing payment",
          [
            ["", choices.length ? "Select a matching entry" : "No matching payments"],
            ...choices.map((l) => [
              l.id,
              `#${l.id} · ${money(-l.amount_cents)} · ${l.payment_method || "Patient payment"}`,
            ]),
          ],
          "",
          "required",
        ) +
        select("method", "Payment method", [
          ["card", "Card"],
          ["eft", "EFT"],
          ["check", "Check"],
        ]) +
        field(
          "reference",
          "Outside receipt reference",
          "text",
          "",
          "required minlength=4 maxlength=36 autocomplete=off",
        ),
      read: (d) => ({
        ...requestFields(r),
        mode: d.mode,
        ...(d.mode === "link"
          ? { payment_id: Number(d.payment_id) }
          : { method: d.method, reference: d.reference }),
      }),
      endpoint: "post",
      preview: "match",
      submit: "Confirm match",
      confirmation:
        "I independently verified this receipt and checked for duplicates, refunds and allocations.",
      init: (root) => {
        const select = root.querySelector("[name=mode]");
        const sync = () => {
          for (const k of ["payment_id", "reference", "method"]) {
            const field = root.querySelector(`[name=${k}]`);
            field.disabled = field.parentElement.hidden =
              (k === "payment_id") !== (select.value === "link");
          }
        };
        sync();
        select.addEventListener("change", sync);
      },
    });
  });
  action("pqr-withdraw", (id) => {
    const r = get(K, id);
    dialog(
      "Close payment request",
      note(`${heading(r)}. Close this request without recording money or modifying the visit.`) +
        select(
          "reason",
          "Reason for closing",
          [["", "Choose reason"], ...Object.entries(reasons)],
          "",
          "required",
        ) +
        confirm("I checked the payment history and any patient report."),
      (d) =>
        api(path + "withdraw", { ...requestFields(r), reason: d.reason, confirm: !!d.confirm }),
      "Close request",
    );
  });
})();

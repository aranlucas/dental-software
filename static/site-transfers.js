"use strict";
(() => {
  const {
    role,
    byId: get,
    records: rows,
    action,
    actions,
    button: b,
    dialog,
    note,
    notice,
    confirm,
    select,
    summary,
    paper,
    facts,
    requestId,
    download,
    go,
    section,
  } = workspace;
  const canSee = () => role("admin", "clinician", "read_only"),
    admin = () => role("admin"),
    canChange = () =>
      role("admin", "clinician") &&
      !state.my_permissions?.blocked?.some((x) => x.key === "supplies");
  const { key, sites } = window.enamelSiteStock;
  const shipments = () => rows("supply_transfers").slice().reverse();
  const status = {
    requested: "Requested",
    transit: "In transit",
    partial: "Partially reconciled",
    received: "Received",
    resolved: "Resolved",
    withdrawn: "Withdrawn",
    declined: "Declined",
  };
  const verbs = {
    dispatch: "Approve and dispatch",
    withdraw: "Withdraw",
    decline: "Decline",
    receive: "Receive units",
    return: "Return to source",
    loss: "Record loss",
  };
  const stock = (r) => get("supply_lots", r.lot_id);
  const blocked = (r) =>
    !!(
      (r.expiry && r.expiry < localDate()) ||
      rows("supply_holds").findLast((h) => h.item_id === r.item_id && key(h.batch) === key(r.batch))
        ?.held
    );
  const qty = (q, u) => `${q} × ${u}`;
  const route = (r) => r.source.site_name + " → " + r.destination.site_name;
  const shelf = (p) => `${p.site_name} · ${p.location}`;
  const line = (r) => `#${r.id} · ${r.sku} · ${r.name}`;
  const active = (r) => ["requested", "transit", "partial"].includes(r.status);
  const textField = (n, label) => field(n, label, "textarea", "", "required maxlength=750");
  const number = (n, label, value, max) =>
    field(n, label, "number", value, `required min=1 max=${max} step=1`);
  const start = () => ({ scope: "working", status: "open", term: "", page: 0 });
  let filter = start();
  window.addEventListener("enamel-logout", () => {
    filter = start();
  });
  const scope = () =>
    filter.scope === "working" ? window.enamelOfficePicker?.selected() || "" : filter.scope;
  function matches() {
    const s = scope();
    return shipments().filter(
      (r) =>
        (!s || [r.source.site_id, r.destination.site_id].includes(Number(s))) &&
        (filter.status === "all" ||
          (filter.status === "open" && active(r)) ||
          (filter.status === "incoming" &&
            r.pending > 0 &&
            (!s || Number(s) === r.destination.site_id)) ||
          (filter.status === "overdue" && active(r) && r.due < localDate()) ||
          (filter.status === "closed" && !active(r)) ||
          filter.status === r.status) &&
        (!filter.term ||
          key(
            [r.reference, line(r), r.batch, shelf(r.source), shelf(r.destination)].join(" "),
          ).includes(filter.term)),
    );
  }
  function controls() {
    return `<div class="body ss-controls">
   ${select("tx-office", "Transfer office", [["working", "Working office or all"], ["", "All offices"], ...sites()], filter.scope)}
   ${select(
     "tx-status",
     "Shipment status",
     [
       ["open", "Open"],
       ["requested", "Awaiting dispatch"],
       ["incoming", "Inbound"],
       ["partial", "Partially reconciled"],
       ["overdue", "Overdue"],
       ["closed", "Closed"],
       ["all", "All transfers"],
     ],
     filter.status,
   )}
   ${field("tx-query", "Reference, item, batch or office", "search", filter.term)}
   ${b("Filter transfers", "tx-filter")}</div>`;
  }
  action("tx-filter", () => {
    const read = (id) => $(".tx-wrap [name=tx-" + id + "]").value;
    filter = { scope: read("office"), status: read("status"), term: key(read("query")), page: 0 };
    render();
  });
  action("tx-next", (step) => {
    filter.page = Math.max(0, filter.page + Number(step));
    render();
  });
  function buttons(r) {
    const apply = (kind, main = false) =>
      b(verbs[kind], `tx-action:${r.id}:${kind}`, main ? "" : "secondary");
    const writable = active(r) && canChange(),
      depart = r.status === "requested";
    return actions(
      b("Transfer details", `tx-details:${r.id}`),
      writable && depart && admin() ? apply("dispatch", true) : "",
      writable && depart && r.recorded_by.id === window.enamelStaff.id ? apply("withdraw") : "",
      writable && depart && admin() ? apply("decline") : "",
      writable && !depart ? apply("receive", true) : "",
      writable && !depart && admin() ? apply("return") + apply("loss") : "",
      b("Trace lot", `stock-trace:${r.lot_id}`),
    );
  }
  function draw() {
    const list = matches(),
      open = list.filter(active),
      count = list.length,
      limit = 30;
    filter.page = Math.max(0, Math.min(filter.page, Math.ceil(count / limit) - 1));
    const start = limit * filter.page,
      slice = list.slice(start, start + limit);
    const pending = open.reduce((q, x) => q + x.pending, 0);
    const levels = summary([
      [
        "Awaiting dispatch",
        open.filter((r) => r.status === "requested").length,
        "Requests do not reserve units",
      ],
      ["In transit", pending, "Units away from both offices"],
      ["Overdue", open.filter((r) => r.due < localDate()).length, "Open past expected arrival"],
      ["Unavailable", open.filter((r) => blocked(r)).length, "Open with a hold or expiry"],
    ]);
    const data = count
      ? table(
          ["Transfer · item", "From / to", "Status", "Reconciliation", ""],
          slice.map((r) =>
            row([
              `<b>${esc(line(r))}</b><small>${esc(r.batch)} · ${esc(qty(r.quantity, r.unit))}</small><small>${esc(r.reference || "No dispatch yet")}</small>`,
              `${esc(shelf(r.source))}<small>→ ${esc(shelf(r.destination))}</small>`,
              `<b>${esc(status[r.status])}</b><small class="${active(r) && r.due < localDate() ? "ss-low" : ""}">Due ${esc(r.due)}</small>${blocked(r) && active(r) ? '<small class="ss-low">Held or expired</small>' : ""}`,
              `${r.pending} in transit<small>${r.received} received · ${r.returned} returned · ${r.lost} lost</small>`,
              buttons(r),
            ]),
          ),
        ) +
        `<div class="body ss-foot"><span>${start + 1}–${start + slice.length} of ${count}</span>${actions(b("Previous", "tx-next:-1", "secondary", start ? "" : "disabled"), b("Next", "tx-next:1", "secondary", start + limit < count ? "" : "disabled"))}</div>`
      : `<div class="body">${notice("No matching transfers. Assign shelves at two offices in Office stock to start moving supplies.")}</div>`;
    return `<div class="ss-wrap tx-wrap">${toolbar("Office transfers", "Request stock, dispatch a lot and account for each unit on arrival.", actions(b("Office levels", "tx-levels"), canChange() ? b("Request transfer", "tx-request", "") : ""))}${levels}
      ${panel("Transfer queue", controls() + data, actions(count ? b("Export transfers", "tx-export") : "", b("Refresh", "refresh")))}
      <p class="muted">Each dispatch removes units from the sending shelf. Receive them at the destination or record units that came back. A loss resolves missing units without adding stock.</p></div>`;
  }
  action("tx-levels", () => go("Supplies", "Office stock"));
  action("tx-export", () =>
    download(
      "stock-transfers-" + localDate(),
      [
        [
          "Transfer",
          "SKU",
          "Item",
          "Batch",
          "Expiry",
          "Unit",
          "Source office",
          "Source location",
          "Receiving office",
          "Receiving location",
          "Due",
          "Status",
          "Reference",
          "Requested",
          "In transit",
          "Received",
          "Returned",
          "Lost",
        ],
        ...matches().map((r) => [
          r.id,
          r.sku,
          r.name,
          r.batch,
          r.expiry,
          r.unit,
          r.source.site_name,
          r.source.location,
          r.destination.site_name,
          r.destination.location,
          r.due,
          status[r.status],
          r.reference || "",
          r.quantity,
          r.pending,
          r.received,
          r.returned,
          r.lost,
        ]),
      ],
      "csv",
    ),
  );
  const compact = (r) =>
    facts({
      Supply: line(r),
      From: shelf(r.source),
      To: shelf(r.destination),
      Batch: r.batch,
      Expires: r.expiry || "No expiry",
      Quantity: qty(r.quantity, r.unit),
      Due: r.due,
      Reference: r.reference,
      Status: status[r.status],
      "In transit": r.pending,
      Received: r.received,
      Returned: r.returned,
      Lost: r.lost,
    });
  action("tx-details", (id) => {
    const r = get("supply_transfers", id);
    const steps = rows("supply_transfer_actions").filter((x) => x.transfer_id === r.id);
    const history = steps
      .map(
        (s) =>
          `<h4>${esc(verbs[s.action])} · ${s.quantity} ${esc(r.unit)}</h4><p>${esc(new Date(s.created_at).toLocaleString())} · ${esc(s.recorded_by.name)}</p><p>${esc(s.reason)}</p>${s.movement_id ? `<p>Movement #${s.movement_id} · Lot #${s.lot_id}${s.unavailable ? " · Held or expired at arrival" : ""}</p>` : ""}`,
      )
      .join("");
    paper(
      "Transfer details",
      `<article><h2>Stock transfer #${r.id}</h2>${compact(r)}<p>Requested by ${esc(r.recorded_by.name)} · ${esc(new Date(r.created_at).toLocaleString())}</p><p>${esc(r.reason)}</p>
    <p>Source lot #${r.lot_id} · ${money(r.unit_cents)} per ${esc(r.unit)} · ${money(r.quantity * r.unit_cents)} total</p>
    ${history ? `<h3>Transfer history</h3>${history}` : ""}
    ${active(r) ? `<h3>Handoff</h3><p>Units packed __________ Sent by __________________ Date __________</p><p>Units received _________ Received by ______________ Date __________</p><p>Condition and discrepancies _____________________________________</p>` : ""}
    </article>`,
    );
  });
  const candidates = (d, s, i) =>
    d.levels.filter(
      (x) =>
        x.active &&
        x.site_id &&
        x.usable > 0 &&
        (!s || x.site_id !== Number(s)) &&
        (!i || x.item_id === Number(i)) &&
        d.locations.some((y) => y.site_id && y.site_id !== x.site_id),
    );
  function suggest(x, data) {
    if (!canChange() || !x.order_units || !data.locations.some((s) => s.site_id === x.site_id))
      return "";
    const donors = candidates(data, x.site_id, x.item_id).filter((t) => t.surplus > 0);
    if (!donors.length) return "";
    const excess = donors.reduce((q, t) => q + t.surplus, 0);
    return b(
      `Request from another office (${excess} spare)`,
      `tx-request:${x.site_id}:${x.item_id}`,
    );
  }
  action("tx-request", async (s, i) => {
    if (!canChange()) return;
    const epoch = window.enamelSessionEpoch;
    const d = await api("supplies/sites", {});
    if (
      epoch !== window.enamelSessionEpoch ||
      !canChange() ||
      tab !== "Supplies" ||
      $("#dialog").open
    )
      return;
    const donors = candidates(d, s, i).filter((x) => !s || x.surplus);
    const lots = donors
      .flatMap((x) =>
        x.lots.filter((l) => !l.held && !l.expired && l.quantity > 0).map((l) => ({ l, x })),
      )
      .sort((a, b) => (a.l.expiry || "9999").localeCompare(b.l.expiry || "9999"));
    if (!lots.length)
      throw Error(
        "No transferable stock. Assign shelves at two offices and check holds, expiry and balances.",
      );
    const choices = lots.map(({ l, x }) => [
      l.id,
      `${x.site_name} · ${l.location} · ${x.sku} ${x.name} · ${l.batch} · ${l.quantity} available (#${l.id})`,
    ]);
    const html =
      note(
        "A request does not reserve stock. An administrator will verify the current balance again before dispatch.",
      ) +
      `<div class="wide">${select("lot", "Source lot", choices, choices[0][0], "required")}</div>` +
      '<div class="wide" id="tx-shelves"></div><div id="tx-info" class="wide"></div>' +
      number("quantity", "Units requested", 1, 1000000) +
      field(
        "due",
        "Expected arrival",
        "date",
        dayOffset(d.day, 1),
        `required min=${d.day} max=${dayOffset(d.day, 365)}`,
      ) +
      textField("reason", "Reason for transfer") +
      confirm("I checked the lot, both offices and expected arrival.");
    const token = requestId();
    dialog(
      "Request stock transfer",
      html,
      async (input) => {
        const source = lots.find((z) => z.l.id === Number(input.lot)),
          from = d.locations.find((p) => key(p.location) === key(source.l.location)),
          to = d.locations.find((p) => p.last === Number(input.dest));
        await api("supplies/transfers", {
          lot_id: source.l.id,
          revision: source.l.revision,
          source_id: from.last,
          destination: to.location,
          destination_id: to.last,
          quantity: Number(input.quantity),
          due: input.due,
          reason: input.reason,
          confirm: !!input.confirm,
          request_id: token,
        });
        filter = { ...start(), scope: "" };
        go("Supplies", "Office transfers");
      },
      "Save transfer request",
      true,
    );
    const f = $("#form").elements;
    function suggestUnits() {
      const { l, x } = lots.find((z) => z.l.id === Number(f.lot.value)),
        place = d.locations.find((p) => p.last === Number(f.dest.value));
      const other = d.levels.find((t) => t.site_id === place.site_id && t.item_id === x.item_id);
      const recommended = Math.min(l.quantity, x.surplus, other?.order_units || 0);
      $("#tx-info").innerHTML = facts({
        "Source usable": x.usable,
        "Above source target": x.target == null ? "No target" : x.surplus,
        "Batch expiry": l.expiry || "No expiry",
        "Destination usable": other?.usable || 0,
        "Reorder suggested": other?.order_units || 0,
        "Already requested": other?.requested || 0,
        Units: x.unit,
      });
      f.quantity.max = l.quantity;
      f.quantity.value = recommended || 1;
      f.due.value = l.expiry && l.expiry <= d.day ? d.day : dayOffset(d.day, 1);
      f.confirm.checked = false;
    }
    function refresh() {
      const { x } = lots.find((z) => z.l.id === Number(f.lot.value)),
        options = d.locations.filter(
          (p) => p.site_id && p.site_id !== x.site_id && (!s || p.site_id === Number(s)),
        );
      const initial = options.find((p) => p.site_id === Number(scope()));
      $("#tx-shelves").innerHTML = select(
        "dest",
        "Receiving shelf",
        options.map((p) => [p.last, shelf(p)]),
        initial?.last || options[0].last,
        "required",
      );
      f.dest.onchange = suggestUnits;
      suggestUnits();
    }
    f.lot.onchange = refresh;
    refresh();
  });
  action("tx-action", (id, kind) => {
    const r = get("supply_transfers", id),
      l = stock(r),
      unavailable = blocked(r),
      dispatch = kind === "dispatch",
      arrival = ["receive", "return"].includes(kind),
      reconcile = arrival || kind === "loss";
    if (!canChange()) return;
    const token = requestId();
    if (dispatch && (l.quantity < r.quantity || unavailable))
      throw Error(
        "This lot is held, expired or short of units. Check the lot or decline this transfer.",
      );
    const info = {
      dispatch: `${l.quantity} at the source. Sending ${r.quantity} leaves ${l.quantity - r.quantity}. Stock will be unavailable until arrival.`,
      receive: `Check the units physically received at ${shelf(r.destination)}. Any remainder stays in transit.`,
      return: `Count only units physically returned to ${shelf(r.source)}. Any remainder stays in transit.`,
      loss: "Close the reported shortage permanently. No units will be added to a shelf.",
      decline: "Declining this request leaves stock where it is.",
      withdraw: "Withdrawing this request leaves stock where it is.",
    };
    const html =
      `<div class="wide">${compact(r)}</div>` +
      note(info[kind]) +
      (dispatch
        ? field("reference", "Dispatch reference", "text", "", "maxlength=120 required")
        : "") +
      (reconcile
        ? number(
            "quantity",
            kind === "loss"
              ? "Units lost"
              : kind === "receive"
                ? "Units received"
                : "Units returned",
            r.pending,
            r.pending,
          )
        : "") +
      textField("reason", "Transfer note") +
      confirm(
        arrival && unavailable
          ? "This batch is held or expired. I will keep it unavailable for use."
          : `I confirm this action for transfer #${r.id}.`,
      );
    dialog(
      `${verbs[kind]} · #${r.id}`,
      html,
      (input) =>
        api("supplies/transfers/action", {
          id: r.id,
          revision: r.revision,
          action: kind,
          reason: input.reason,
          request_id: token,
          confirm: !!input.confirm,
          ...(dispatch ? { lot_revision: l.revision, reference: input.reference } : {}),
          ...(reconcile ? { quantity: Number(input.quantity) } : {}),
          ...(arrival ? { unavailable } : {}),
        }),
      {
        receive: "Confirm receipt",
        return: "Confirm return",
        dispatch: "Confirm dispatch",
        decline: "Confirm decline",
        withdraw: "Withdraw request",
        loss: "Confirm loss",
      }[kind],
      true,
    );
  });
  section("Supplies", "Inventory", "Office transfers", draw, canSee);
  action("tx-open", (id) => {
    filter = { ...start(), scope: "", status: "all", term: "#" + id + " ·" };
    go("Supplies", "Office transfers");
  });
  window.enamelWorkday?.source(
    "transfers",
    "Office transfers",
    "Team",
    () =>
      shipments()
        .filter(active)
        .map((r) => ({
          id: r.id,
          label: `${status[r.status]} · ${r.name}`,
          detail: `${route(r)} · ${r.batch} · ${r.pending || r.quantity} ${r.unit}`,
          due: r.due,
          priority: blocked(r) ? "urgent" : "",
          action: `tx-open:${r.id}`,
        })),
    canSee,
  );
  window.enamelShipments = { suggest, blocked };
})();

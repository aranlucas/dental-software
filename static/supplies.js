"use strict";
(() => {
  const {
    role,
    section,
    addTab,
    action,
    go,
    dialog,
    button: b,
    check,
    confirm,
    note,
    notice,
    actions,
    summary,
    select,
    facts,
    cents,
    download,
    events,
    requestId,
    paper,
    byId: get,
    records: rows,
  } = workspace;
  const admin = () => role("admin"),
    clinical = () => role("admin", "clinician"),
    view = () => role("admin", "clinician", "read_only"),
    finance = () => role("admin", "billing", "read_only");
  const suppliers = () => rows("suppliers"),
    allItems = () => rows("supply_items"),
    allLots = () => rows("supply_lots");
  const item = (id) => get("supply_items", id),
    supplier = (id) => get("suppliers", id),
    lot = (id) => get("supply_lots", id);
  const vendors = (active = true) =>
    suppliers()
      .filter((s) => !active || s.active)
      .map((s) => [s.id, s.name]);
  const compact = (value, sub) =>
    `<b>${esc(value)}</b><small class="stock-sub">${esc(sub)}</small>`;
  const number = (name, title, value, extra = "") =>
    field(name, esc(title), "number", value, `step=1 min=0 max=1000000 ${extra}`);
  const dollars = (name, title, n, extra = "") =>
    field(
      name,
      esc(title),
      "number",
      n === null ? "" : (n / 100).toFixed(2),
      `min=0 step=0.01 ${extra}`,
    );
  const short = (name, title, value = "", extra = "required") =>
    field(name, title, "text", value, `maxlength=120 ${extra}`);
  const idFields = (r) => (r ? { id: r.id, revision: r.revision } : {});
  const total = (list, f) => list.reduce((n, r) => n + f(r), 0);
  const isOpen = (o) => ["draft", "ordered", "partial"].includes(o.status);
  const isExpired = (l) => l.expiry && l.expiry < localDate();
  const hold = (l) =>
    rows("supply_holds").findLast(
      (h) => l.item_id === h.item_id && h.batch.toLowerCase() === l.batch.toLowerCase(),
    );
  const held = (l) => !!hold(l)?.held;
  const usable = (l) => l.quantity > 0 && !isExpired(l) && !held(l);
  const expiring = (l) => usable(l) && l.expiry && l.expiry <= dayOffset(localDate(), 30);
  const status = (l) =>
    !l.quantity
      ? "Depleted"
      : held(l)
        ? "On hold"
        : isExpired(l)
          ? "Expired"
          : expiring(l)
            ? "Expires soon"
            : "Available";
  const lotStatus = (l) =>
    `<span class="stock-status ${!usable(l) && l.quantity ? "stop" : expiring(l) ? "watch" : ""}">${esc(status(l))}</span>`;
  const lots = (id) =>
    allLots()
      .filter((l) => l.item_id === id)
      .sort((a, b) => (a.expiry || "~").localeCompare(b.expiry || "~") || a.id - b.id);
  const moveRows = (id) =>
    rows("supply_moves")
      .filter((m) => !id || m.item_id === id)
      .slice()
      .reverse();
  const vendorFilter = (key, id) =>
    select(key, "Supplier", [["", "All suppliers"], ...vendors(false)], id);
  const visibleLots = () => allLots().filter((l) => l.quantity > 0);
  let focus = 0,
    inventoryStatus = "all",
    vendorId = "",
    term = "",
    orderFilter = "open",
    orderVendor = "",
    moveSearch = "",
    moveType = "",
    labFilter = "open",
    labVendor = "",
    invoiceFilter = "open";
  window.addEventListener("enamel-logout", () => {
    focus = 0;
    inventoryStatus = "all";
    term = vendorId = orderVendor = moveSearch = moveType = labVendor = "";
    orderFilter = labFilter = invoiceFilter = "open";
  });
  function levels() {
    const onOrder = new Map(),
      draft = new Map();
    for (const o of rows("supply_orders").filter(isOpen))
      for (const l of o.lines) {
        const counts = o.status === "draft" ? draft : onOrder;
        counts.set(l.item_id, (counts.get(l.item_id) || 0) + l.quantity - l.received);
      }

    const inbound = new Map();
    for (const r of rows("supply_transfers")) {
      if (r.pending && !window.enamelShipments.blocked(r))
        inbound.set(r.item_id, (inbound.get(r.item_id) || 0) + r.pending);
    }
    return allItems().map((i) => {
      const batches = lots(i.id),
        available = total(batches.filter(usable), (l) => l.quantity),
        physical = total(batches, (l) => l.quantity);
      const ordered = onOrder.get(i.id) || 0,
        proposed = draft.get(i.id) || 0,
        transit = inbound.get(i.id) || 0,
        low = i.active && available <= i.reorder;
      return {
        ...i,
        physical,
        available,
        low,
        ordered,
        proposed,
        batches,
        transit,
        restock: low ? Math.max(0, i.target - available - ordered - proposed - transit) : 0,
      };
    });
  }
  function itemList(list) {
    const key = term.toLowerCase().trim();
    const filtered = list.filter((i) => {
      if (vendorId && Number(vendorId) !== i.supplier_id) return false;
      if (inventoryStatus === "archived" ? i.active : !i.active) return false;
      if (inventoryStatus === "low" && !i.low) return false;
      if (inventoryStatus === "blocked" && i.physical === i.available) return false;
      if (inventoryStatus === "expiry" && !i.batches.some(expiring)) return false;
      return (
        !key ||
        [
          i.sku,
          i.barcode,
          i.category,
          i.supplier_sku,
          i.name,
          i.location,
          ...i.batches.flatMap((l) => [l.batch, l.location]),
        ].some((text) => text?.toLowerCase().includes(key))
      );
    });
    if (!filtered.length)
      return notice(
        list.length
          ? "No supplies match those filters."
          : "Add a supplier and a stock item, then enter opening counts or receive an order.",
      );
    return table(
      ["Supply", "Available", "Reorder at", "On order", "Suggested", ""],
      filtered.map((i) =>
        row([
          compact(i.name, `${i.sku} · ${i.category} · ${i.unit}`),
          compact(i.available, `${i.physical} on hand`),
          compact(i.reorder, `Target ${i.target}`),
          compact(
            i.ordered,
            `${i.proposed} in draft${i.transit ? ` · ${i.transit} in transit` : ""}`,
          ),
          i.restock
            ? `<span class="stock-status watch">Order ${i.restock}</span>`
            : i.low
              ? "Pending"
              : "—",
          b("View lots", `stock-detail:${i.id}`),
        ]),
      ),
    );
  }
  function stock() {
    if (focus && item(focus)) return stockDetail(levels().find((i) => i.id === focus));
    const list = levels(),
      live = list.filter((i) => i.active),
      batches = visibleLots();
    return (
      toolbar(
        "Supply inventory",
        "Find stock by code, barcode, location or lot. Available quantities exclude held and expired units.",
        b("Export counts", "stock-export") +
          (admin()
            ? vendors().length
              ? b("New supply", "stock-new", "")
              : b("Add supplier", "vendor-save", "")
            : ""),
      ) +
      summary([
        [
          "Usable stock",
          money(total(batches.filter(usable), (l) => l.quantity * l.unit_cents)),
          `${live.length} active ${live.length === 1 ? "item" : "items"}`,
        ],
        ["Low stock", live.filter((i) => i.low).length, "At or below reorder point"],
        ["Expiring soon", batches.filter(expiring).length, "Lots within 30 days"],
        [
          "Unavailable",
          total(
            batches.filter((l) => !usable(l)),
            (l) => l.quantity,
          ),
          "Units held or expired",
        ],
      ]) +
      panel(
        "Stock levels",
        `<div class="rcm-filters">${field("stock_find", "Search or scan", "search", term, 'placeholder="SKU, name, lot, barcode"')}${vendorFilter("stock_supplier", vendorId)}${select(
          "stock_status",
          "Show",
          [
            ["all", "Active items"],
            ["low", "Low stock"],
            ["expiry", "Expiring soon"],
            ["blocked", "Held or expired"],
            ["archived", "Archived"],
          ],
          inventoryStatus,
        )}${b("Reset", "stock-reset")}</div><div id="stock-list">${itemList(list)}</div>`,
        clinical() && vendors().length && live.length
          ? b("Build reorder", "stock-order:start")
          : "",
      ) +
      (batches.some((l) => !usable(l) || expiring(l))
        ? panel(
            "Lot alerts",
            table(
              ["Supply", "Lot", "Location", "On hand", "Status", ""],
              batches
                .filter((l) => !usable(l) || expiring(l))
                .map((l) =>
                  row([
                    esc(l.name),
                    compact(l.batch, l.expiry || "No expiry"),
                    esc(l.location),
                    esc(l.quantity),
                    lotStatus(l),
                    b("Trace lot", `stock-trace:${l.id}`),
                  ]),
                ),
            ),
          )
        : "")
    );
  }
  addTab(
    "Supplies",
    '<path d="m12 3 9 5v9l-9 5-9-5V8l9-5Zm0 10 9-5m-9 5L3 8m9 5v9M7 6l9 5"/>',
    stock,
    view,
  );
  action("stock-reset", () => {
    focus = 0;
    term = vendorId = "";
    inventoryStatus = "all";
    render();
  });
  action("stock-detail", (id) => {
    focus = Number(id);
    go("Supplies", "Inventory");
  });
  action("stock-back", () => {
    focus = 0;
    go("Supplies", "Inventory");
  });
  action("stock-export", () =>
    download(
      `stock-${localDate()}`,
      [
        [
          "SKU",
          "Name",
          "Unit",
          "Location",
          "Lot",
          "Expires",
          "Status",
          "On hand",
          "Available",
          "Unit cost USD",
        ],
        ...allLots().map((l) => [
          l.sku,
          l.name,
          l.unit,
          l.location,
          l.batch,
          l.expiry,
          status(l),
          l.quantity,
          usable(l) ? l.quantity : 0,
          l.unit_cents / 100,
        ]),
      ],
      "csv",
    ),
  );
  function supplierView() {
    return (
      toolbar(
        "Suppliers",
        "Catalog contacts and preferred suppliers. References are for a fictional practice.",
        admin() ? b("New supplier", "vendor-save", "") : "",
      ) +
      panel(
        "Directory",
        suppliers().length
          ? suppliers()
              .map(
                (
                  s,
                ) => `<details class="work-details"><summary>${esc(s.name)} · ${allItems().filter((i) => i.supplier_id === s.id).length} preferred items ${badge(s.active ? "active" : "archived")}</summary>${facts({ Contact: s.contact, Phone: s.phone, Email: s.email, Address: s.address, "Account reference": s.account })}
     ${actions(admin() ? b("Edit supplier", `vendor-save:${s.id}`) : "", admin() && s.active ? b("New supply", `stock-new:${s.id}`) : "", clinical() && s.active && allItems().some((i) => i.active) ? b("Draft order", `stock-order:blank:${s.id}`) : "")}</details>`,
              )
              .join("")
          : notice("Add a supplier to begin a supply catalog."),
      )
    );
  }
  section("Supplies", "Inventory", "Suppliers", supplierView);
  action("vendor-save", (id) => {
    const s = supplier(id);
    dialog(
      s ? "Edit supplier" : "New supplier",
      short("name", "Supplier name", s?.name) +
        short("contact", "Contact person", s?.contact, "") +
        field("phone", "Supplier phone", "tel", s?.phone) +
        field("email", "Supplier email", "email", s?.email) +
        short("account", "Account reference", s?.account, "") +
        (s
          ? select(
              "active",
              "Status",
              [
                ["yes", "Active"],
                ["no", "Archived"],
              ],
              s.active ? "yes" : "no",
            )
          : "") +
        field("address", "Address", "textarea", s?.address),
      (d) => api("supplies/suppliers", { ...d, ...idFields(s), active: d.active !== "no" }),
      "Save supplier",
    );
  });
  function itemForm(i, vendor) {
    const choices = vendors(false).filter(([id]) => supplier(id).active || i?.supplier_id === id);
    dialog(
      i ? "Edit supply" : "New supply",
      short("name", "Supply name", i?.name) +
        short("sku", "Stock code", i?.sku, i ? "readonly" : "required") +
        short("barcode", "Barcode", i?.barcode, "") +
        short("category", "Category", i?.category) +
        short(
          "unit",
          "Stock unit",
          i?.unit,
          i ? "readonly" : 'required placeholder="Box, tray, pair"',
        ) +
        short("location", "Default location", i?.location) +
        select("supplier_id", "Preferred supplier", choices, i?.supplier_id || vendor) +
        short("supplier_sku", "Supplier product number", i?.supplier_sku, "") +
        dollars("unit_price", "Unit cost ($)", i?.unit_cents ?? null, "required") +
        number("reorder", "Reorder at", i?.reorder ?? 2, "required") +
        number("target", "Target stock", i?.target ?? 10, "required") +
        (i
          ? select(
              "active",
              "Status",
              [
                ["yes", "Active"],
                ["no", "Archived"],
              ],
              i.active ? "yes" : "no",
            )
          : "") +
        check(
          "track_expiry",
          "Require expiration date",
          `${i ? "disabled" : ""} ${i?.track_expiry ? "checked" : ""}`,
        ) +
        note(
          "The stock code, unit and expiration tracking stay fixed to keep past movements comparable.",
        ),
      (d) => {
        const { unit_price, ...fields } = d;
        return api("supplies/items", {
          ...fields,
          ...idFields(i),
          active: d.active !== "no",
          track_expiry: i ? i.track_expiry : !!d.track_expiry,
          supplier_id: Number(d.supplier_id),
          reorder: Number(d.reorder),
          target: Number(d.target),
          unit_cents: cents(unit_price),
        });
      },
      "Save supply",
      true,
    );
  }
  action("stock-new", (vendor) => itemForm(null, Number(vendor) || Number(vendorId)));
  action("stock-edit", (id) => itemForm(item(id)));

  function priceHistory(i) {
    const history = [];
    for (const order of rows("supply_orders").slice().reverse()) {
      if (!order.ordered_on) continue;
      const line = order.lines.find((l) => l.item_id === i.id);
      if (line) history.push({ order, line });
    }
    if (!history.length) return "";
    return panel(
      "Price history",
      table(
        ["Supplier", "Ordered", "Product", "Recorded unit price", "vs. catalog"],
        history.map(({ order, line }) =>
          row([
            compact(order.supplier.name, order.reference),
            esc(order.ordered_on),
            esc(line.supplier_sku || line.sku),
            money(line.unit_cents),
            money(line.unit_cents - i.unit_cents),
          ]),
        ),
      ),
    );
  }
  function stockDetail(i) {
    const active = i.batches.filter((l) => l.quantity > 0);
    return (
      toolbar(
        esc(i.name),
        `${esc(i.sku)} · ${esc(i.unit)} · ${esc(i.location)} · ${esc(supplier(i.supplier_id)?.name)}`,
        b("All supplies", "stock-back") +
          (admin()
            ? b("Edit supply", `stock-edit:${i.id}`) +
              (i.active ? b("Opening count", `stock-opening:${i.id}`, "") : "")
            : ""),
      ) +
      summary([
        ["Available", i.available, `${i.physical} on hand`],
        ["Unit cost", money(i.unit_cents), "Preferred supplier"],
        ["On order", i.ordered, `${i.proposed} draft units · ${i.transit} in transit`],
        ["Suggested order", i.restock, `Reorder at ${i.reorder} · Target ${i.target}`],
      ]) +
      panel(
        "Lots by expiration",
        active.length
          ? table(
              ["Lot", "Location", "On hand", "Status", "Actions"],
              active.map((l) =>
                row([
                  compact(l.batch, l.expiry || "No expiry"),
                  esc(l.location),
                  compact(l.quantity, `${money(l.unit_cents)} / ${l.unit}`),
                  lotStatus(l),
                  actions(
                    usable(l) && clinical() ? b("Record use", `stock-use:${l.id}`, "") : "",
                    admin() ? b("Adjust", `stock-move:${l.id}`) : "",
                    clinical() && (!held(l) || (admin() && !window.enamelNotices?.blocks(l)))
                      ? b(held(l) ? "Release" : "Hold", `stock-hold:${l.id}`)
                      : "",
                    b("Trace", `stock-trace:${l.id}`),
                    window.enamelNotices?.links(l, true) || "",
                  ),
                ]),
              ),
            )
          : notice("No units on hand. Receive an order or enter an opening count."),
        i.active && clinical() && supplier(i.supplier_id)?.active
          ? b("Order item", `stock-order:item:${i.supplier_id}:${i.id}`)
          : "",
      ) +
      panel("Movement history", movementTable(moveRows(i.id))) +
      priceHistory(i) +
      (i.batches.some((l) => !l.quantity)
        ? panel(
            "Depleted lots",
            table(
              ["Batch", "Location", "Expiry", "Actions"],
              i.batches
                .filter((l) => !l.quantity)
                .map((l) =>
                  row([
                    esc(l.batch),
                    esc(l.location),
                    esc(l.expiry || "—"),
                    actions(
                      b("Trace", `stock-trace:${l.id}`),
                      clinical() && (!held(l) || (admin() && !window.enamelNotices?.blocks(l)))
                        ? b(held(l) ? "Release" : "Hold", "stock-hold:" + l.id)
                        : "",
                      window.enamelNotices?.links(l, true) || "",
                      i.active && admin() ? b("Correct count", `stock-move:${l.id}`) : "",
                    ),
                  ]),
                ),
            ),
          )
        : "")
    );
  }
  const lotFields = (i, suffix = "", required = true) =>
    short("batch" + suffix, "Lot number", undefined, required ? "required" : "") +
    field(
      "expiry" + suffix,
      "Expiration date" + (i.track_expiry ? " · required" : ""),
      "date",
      "",
      i.track_expiry && required ? "required" : "",
    ) +
    short("location" + suffix, "Location", i.location, required ? "required" : "");
  action("stock-opening", (id) => {
    const i = item(id),
      key = requestId();
    dialog(
      `Opening count · ${i.name}`,
      note(
        "Use an opening count for supplies already on the shelf. Record purchases by receiving their order.",
      ) +
        number("quantity", "Units counted", 1, "required") +
        dollars("price", "Unit cost ($)", i.unit_cents, "required") +
        lotFields(i) +
        field("note", "Count reference", "textarea", "", "required"),
      (d) =>
        api("supplies/opening", {
          item_id: i.id,
          request_id: key,
          quantity: Number(d.quantity),
          batch: d.batch,
          expiry: d.expiry,
          location: d.location,
          unit_cents: cents(d.price),
          note: d.note,
        }),
      "Record count",
    );
  });
  action("stock-hold", (id) => {
    const l = lot(id),
      last = hold(l),
      held = !!last?.held,
      key = requestId();
    dialog(
      `${held ? "Release" : "Hold"} lot ${l.batch}`,
      note(
        `${l.name} · This applies to every location with lot number ${l.batch}.${held ? " Prior reason · " + last.reason : " The lot will be unavailable for issue."}`,
      ) + field("reason", "Reason", "textarea", "", "required"),
      (d) =>
        api("supplies/holds", {
          lot_id: l.id,
          last_id: last?.id ?? null,
          held: !held,
          reason: d.reason,
          request_id: key,
        }),
      held ? "Release lot" : "Hold lot",
    );
  });
  action("stock-move", (id) => {
    const l = lot(id),
      key = requestId();
    dialog(
      `Adjust ${l.name} · ${l.batch}`,
      note(
        `${l.quantity} ${l.unit} on hand at ${l.location}. A count sets the new balance. Other movements remove the entered quantity. Use Office transfers for another office. Record supplier credits separately.`,
      ) +
        select("kind", "Movement", [
          ["count", "Physical count"],
          ["transfer", "Move to another location"],
          ["waste", "Write off or discard"],
          ["return", "Return to supplier"],
        ]) +
        number("quantity", "Units", l.quantity, "required") +
        short("location", "Destination", "", "") +
        field("note", "Movement reason", "textarea", "", "required"),
      (d) =>
        api("supplies/move", {
          ...d,
          request_id: key,
          lot_id: l.id,
          revision: l.revision,
          quantity: Number(d.quantity),
        }),
      "Save movement",
    );
    const kind = $("#fields [name=kind]"),
      location = $("#fields [name=location]");
    function sync() {
      location.closest("label").hidden = kind.value !== "transfer";
      location.required = kind.value === "transfer";
    }
    kind.addEventListener("change", sync);
    sync();
  });
  action("stock-use", openUsage);
  function openUsage(id, link) {
    const l = lot(id),
      key = requestId(),
      p = current();
    dialog(
      `Record use · ${l.name}`,
      note(
        `${l.batch} · ${l.location} · ${l.quantity} ${l.unit} available. This records stock use without charging a patient.`,
      ) +
        number("quantity", "Units used", 1, "required") +
        (p
          ? check("patient", `Link to ${p.name}`, link ? "checked" : "") +
            `<div id="stock-links" class="wide work-grid">${select("appointment", "Visit", [
              ["", "No visit"],
              ...related("appointments")
                .filter((a) => a.status !== "cancelled")
                .map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.reason}`]),
            ])}
       ${select("procedure", "Treatment", [
         ["", "No treatment"],
         ...related("procedures")
           .filter((t) => t.status !== "declined")
           .map((t) => [t.id, `${t.code} · ${t.description} · ${t.status}`]),
       ])}</div>`
          : "") +
        field("note", "Usage note", "textarea"),
      (d) =>
        api("supplies/use", {
          lot_id: l.id,
          revision: l.revision,
          quantity: Number(d.quantity),
          note: d.note,
          request_id: key,
          patient_id: d.patient ? p.id : null,
          procedure_id: d.patient && d.procedure ? Number(d.procedure) : null,
          appointment_id: d.patient && d.appointment ? Number(d.appointment) : null,
        }),
      "Save usage",
    );
    if (p) {
      const link = $("#fields [name=patient]");
      const sync = () => {
        $("#stock-links").hidden = !link.checked;
      };
      link.addEventListener("change", sync);
      sync();
    }
  }
  function movementTable(list, links = true) {
    return list.length
      ? table(
          ["When", "Supply · Lot", "Movement", "Location", "Units", "Details"],
          list.map((m) =>
            row([
              compact(date(m.created_at), m.recorded_by?.name),
              compact(m.name, m.batch),
              badge(m.kind),
              esc(m.destination ? `${m.location} → ${m.destination}` : m.location),
              compact(
                m.change > 0 ? "+" + m.change : m.change,
                `${m.quantity_before} → ${m.quantity_after}`,
              ),
              (m.patient_id
                ? compact(
                    patient(m.patient_id)?.name,
                    [
                      m.appointment_id ? `Visit #${m.appointment_id}` : "",
                      m.procedure_id ? `Procedure #${m.procedure_id}` : "",
                    ]
                      .filter(Boolean)
                      .join(" · "),
                  )
                : "") +
                `<span>${esc(m.note || get("supply_receipts", m.receipt_id)?.reference || "")}</span>` +
                (links
                  ? actions(
                      b("Trace", `stock-trace:${m.lot_id}`),
                      m.count_id ? b("Count #" + m.count_id, "sc-open:" + m.count_id) : "",
                      m.transfer_id
                        ? b("Transfer #" + m.transfer_id, `tx-open:${m.transfer_id}`)
                        : "",
                      m.patient_id ? b("Patient", `jump:Chart:${m.patient_id}:Materials`) : "",
                    )
                  : ""),
            ]),
          ),
        )
      : notice("No stock movements to display.");
  }
  function logRows() {
    const term = moveSearch.toLowerCase().trim();
    return moveRows().filter(
      (m) =>
        (!moveType || moveType === m.kind) &&
        [
          m.name,
          m.batch,
          m.location,
          m.destination,
          m.recorded_by?.name,
          patient(m.patient_id)?.name,
          item(m.item_id)?.sku,
        ].some((t) => t?.toLowerCase().includes(term)),
    );
  }
  section(
    "Supplies",
    "Inventory",
    "Movement log",
    () =>
      toolbar(
        "Stock movements",
        "Search receipts, transfers, counts, returns and patient usage.",
        b("Export CSV", "stock-move-csv"),
      ) +
      panel(
        "Activity",
        `<div class="rcm-filters">${field("move_find", "Search activity", "search", moveSearch)}${select("move_type", "Type", [["", "All movements"], "receipt", "opening", "use", "transfer", ["dispatch", "Office dispatch"], ["transfer_receipt", "Office receipt"], ["transfer_return", "Office return"], "count", "waste", "return"], moveType)}</div><div id="move-list">${movementTable(logRows())}</div>`,
      ) +
      panel(
        "Lot hold history",
        rows("supply_holds").length
          ? table(
              ["Date", "Item", "Lot", "Action", "Reason", "Staff"],
              rows("supply_holds")
                .slice()
                .reverse()
                .map((h) =>
                  row([
                    esc(date(h.created_at)),
                    esc(item(h.item_id)?.name),
                    esc(h.batch),
                    badge(h.held ? "Held" : "Released"),
                    esc(h.reason),
                    esc(h.recorded_by?.name),
                  ]),
                ),
            )
          : notice("No lot holds have been recorded."),
      ),
  );
  action("stock-move-csv", () =>
    download(
      "stock-activity",
      [
        [
          "Timestamp",
          "Staff",
          "Stock code",
          "Lot",
          "Action",
          "From",
          "To",
          "Quantity change at source",
          "Patient ID",
          "Note",
        ],
        ...logRows().map((m) => [
          m.created_at,
          m.recorded_by?.name,
          item(m.item_id)?.sku,
          m.batch,
          m.kind,
          m.location,
          m.destination,
          m.change,
          m.patient_id,
          m.note,
        ]),
      ],
      "csv",
    ),
  );
  action("stock-trace", (id) => {
    const l = lot(id),
      same = (i) => i.item_id === l.item_id && i.batch.toLowerCase() === l.batch.toLowerCase(),
      batch = allLots().filter(same),
      moves = moveRows(l.item_id).filter(same);
    const patients = new Set(moves.filter((m) => m.patient_id).map((m) => m.patient_id));
    paper(
      "Lot history",
      `<article><small>${esc(l.sku)} · ${esc(l.unit)}</small><h2>${esc(l.name)} · Lot ${esc(l.batch)}</h2>${facts({ "Expiration date": l.expiry || "No expiry", Status: held(l) ? "On hold" : isExpired(l) ? "Expired" : "No hold", "Last hold action": hold(l)?.reason, "Linked patients": patients.size })}
    ${table(
      ["Stock entry", "Receipt", "Location", "Units", "Status"],
      batch.map((t) =>
        row([
          `#${t.id}`,
          esc(get("supply_receipts", t.receipt_id)?.reference || "Opening"),
          esc(t.location),
          esc(t.quantity),
          lotStatus(t),
        ]),
      ),
    )}
    <h3>All movements</h3>${movementTable(moves, false)}</article>`,
      window.enamelNotices?.links(l, true) || "",
    );
  });
  function patientMaterials() {
    if (!current()) return notice("Choose a patient to review linked materials.");
    const used = moveRows().filter((m) => m.patient_id === patientId),
      flagged = used.filter((m) => held(m));
    const selectLots = allItems()
      .flatMap((i) => lots(i.id).filter(usable))
      .map((l) => [
        l.id,
        `${l.sku} · ${l.name} · ${l.batch} · ${l.location} · ${l.quantity} available`,
      ]);
    return (
      toolbar(
        "Materials",
        `Stock issued to ${esc(current().name)} and current lot holds.`,
        b("Inventory", "stock-back"),
      ) +
      (flagged.length ? panel("Held lots linked to this patient", movementTable(flagged)) : "") +
      (clinical() && selectLots.length
        ? `<div class="rcm-filters stock-use-picker">${select("stock_lot", "Available lots", selectLots)}${b("Record use", "stock-issue-selected", "")}</div>`
        : "") +
      panel("Materials used", movementTable(used))
    );
  }
  section("Chart", "Chart & history", "Materials", patientMaterials, view);
  action("stock-issue-selected", () => {
    const id = $("#content [name=stock_lot]")?.value;
    if (id) openUsage(id, true);
  });
  function poLines(o) {
    return table(
      ["Supply", "Product no.", "Price", "Ordered", "Received", "Total"],
      o.lines.map((l) =>
        row([
          compact(l.name, l.sku),
          esc(l.supplier_sku || "—"),
          money(l.unit_cents),
          esc(`${l.quantity} ${l.unit}`),
          esc(l.received),
          money(l.unit_cents * l.quantity),
        ]),
      ),
    );
  }
  function orderDetails(o) {
    return (
      facts({
        Supplier: o.supplier.name,
        "Account reference": o.supplier.account,
        Contact: [o.supplier.contact, o.supplier.email, o.supplier.phone]
          .filter(Boolean)
          .join(" · "),
        Address: o.supplier.address,
        "Deliver to": o.destination,
        Expected: o.expected,
        Placed: o.ordered_on,
        Status: o.status,
        Total: money(o.total_cents),
        Notes: o.note,
      }) + poLines(o)
    );
  }
  function orderPage() {
    const all = rows("supply_orders").slice().reverse(),
      open = all.filter(isOpen),
      late = open.filter((o) => o.status !== "draft" && o.expected < localDate());
    const list = all.filter(
      (o) =>
        (!orderVendor || o.supplier_id === Number(orderVendor)) &&
        (orderFilter === "all" ||
          (orderFilter === "open" && isOpen(o)) ||
          (orderFilter === "late" && late.includes(o)) ||
          o.status === orderFilter),
    );
    const value = total(
      open.filter((o) => o.status !== "draft"),
      (o) => total(o.lines, (l) => (l.quantity - l.received) * l.unit_cents),
    );
    const supplyReady = clinical() && vendors().length && allItems().some((i) => i.active);
    return (
      toolbar(
        "Purchasing",
        "Record orders placed outside Enamel. Receive partial shipments and close backorders.",
        supplyReady ? b("New order", "stock-order:blank", "") : "",
      ) +
      summary([
        ["Open commitments", money(value), "Unreceived items"],
        ["Awaiting review", open.filter((o) => o.status === "draft").length, "Draft orders"],
        ["Backorders", open.filter((o) => o.status === "partial").length, "Partial deliveries"],
        ["Past due", late.length, "Awaiting delivery"],
      ]) +
      panel(
        "Purchase orders",
        `<div class="rcm-filters">${vendorFilter("order_supplier", orderVendor)}${select("order_filter", "Order status", [["open", "Open orders"], ["all", "All orders"], ["late", "Late deliveries"], "draft", "ordered", "partial", "received", "closed", "cancelled"], orderFilter)}</div>` +
          (list
            .map(
              (o) =>
                `<details class="work-details"><summary>${esc(o.reference)} · ${esc(o.supplier.name)} · ${money(o.total_cents)} ${badge(o.status)} <small>Due ${esc(o.expected)}</small></summary>${orderDetails(o)}${actions(
                  b("Print order", `stock-print:${o.id}`),
                  admin() && o.status === "draft"
                    ? b("Mark ordered", `stock-status:${o.id}:ordered`, "")
                    : "",
                  admin() && ["ordered", "partial"].includes(o.status)
                    ? b("Receive stock", `stock-receive:${o.id}`, "")
                    : "",
                  admin() && isOpen(o)
                    ? o.status === "partial"
                      ? b("Close backorder", `stock-status:${o.id}:closed`)
                      : b("Cancel order", `stock-status:${o.id}:cancelled`)
                    : "",
                )}${events(o)}</details>`,
            )
            .join("") ||
            notice(
              supplyReady
                ? "No orders match these filters."
                : "Add a supplier and supply item before drafting an order.",
            )),
      ) +
      panel(
        "Deliveries",
        rows("supply_receipts")
          .slice()
          .reverse()
          .filter((r) => !orderVendor || r.supplier_id === Number(orderVendor))
          .map(
            (r) =>
              `<details class="work-details"><summary>${esc(r.reference)} · ${esc(get("supply_orders", r.order_id)?.reference)} · ${esc(r.received_on)} · ${money(r.total_cents)}</summary>${receiptRows(r)}${facts({ Received: r.recorded_by?.name, Note: r.note })}</details>`,
          )
          .join("") || notice("Packing slips appear here when an order is received."),
      )
    );
  }
  function receiptRows(r) {
    return table(
      ["Supply", "Units", "Lot", "Expiry", "Location", "Cost"],
      r.lines.map((l) =>
        row([
          esc(l.name),
          esc(l.quantity),
          esc(l.batch),
          esc(l.expiry || "—"),
          esc(l.location),
          money(l.quantity * l.unit_cents),
        ]),
      ),
    );
  }
  section("Supplies", "Inventory", "Orders", orderPage);
  action("stock-print", (id) => {
    const o = get("supply_orders", id);
    paper(
      "Purchase order",
      `<article><small>Fictional practice · ${esc(o.status)}</small><h2>Purchase order ${esc(o.reference)}</h2>${orderDetails(o)}</article>`,
    );
  });
  action("stock-order", (mode, id, itemId) => {
    const list = levels().filter((i) => i.active),
      available = vendors();
    const suggested = list.filter((i) => i.restock && supplier(i.supplier_id)?.active);
    if (mode === "start" && !suggested.length)
      throw Error("No items need reordering after pending orders and drafts.");
    const vendor =
        Number(id) ||
        (mode === "start"
          ? suggested.find((i) => i.supplier_id === Number(vendorId))?.supplier_id ||
            suggested[0]?.supplier_id
          : Number(orderVendor)) ||
        available[0]?.[0],
      key = requestId();
    if (!vendor || !list.length) throw Error("Add an active supplier and supply item first.");
    const base = mode === "item" ? Number(itemId) : 0;
    function fields(sid) {
      return list
        .slice()
        .sort((a, b) => Number(b.supplier_id === sid) - Number(a.supplier_id === sid))
        .map((i) => {
          const preferred = i.supplier_id === sid;
          const amount =
            mode === "start" && preferred ? i.restock : base === i.id ? i.restock || 1 : 0;
          return `<div class="stock-order-line" data-line="${i.id}"><div>${compact(i.name, `${i.sku} · ${preferred ? "Preferred supplier" : "Alternate supplier"} · ${i.available} available · ${i.restock} suggested`)}</div>${number(`qty_${i.id}`, `Order ${i.sku}`, amount || "")}${dollars(`price_${i.id}`, "Unit cost ($)", i.unit_cents)}${short(`vendor_${i.id}`, "Supplier code", preferred ? i.supplier_sku : "", "")}</div>`;
        })
        .join("");
    }
    dialog(
      "Draft purchase order",
      select("supplier", "Supplier", available, vendor) +
        short("reference", "Order reference") +
        short("destination", "Deliver to", "Main office") +
        field("expected", "Expected date", "date", dayOffset(localDate(), 7), "required") +
        note(
          "Enter units for this supplier only. Changing suppliers keeps separate quantities until the dialog closes. A product code is required for an alternate supplier.",
        ) +
        `<div class="wide" id="stock-order-lines">${fields(vendor)}</div><strong id="stock-total" class="wide" role="status"></strong>` +
        field("note", "Order notes", "textarea"),
      async (d) => {
        const items = list
          .filter((i) => Number(d[`qty_${i.id}`]) > 0)
          .map((i) => ({
            item_id: i.id,
            revision: i.revision,
            quantity: Number(d[`qty_${i.id}`]),
            unit_cents: cents(d[`price_${i.id}`]),
            supplier_sku: d[`vendor_${i.id}`],
          }));
        if (!items.length) throw Error("Enter an order quantity for at least one item.");
        await api("supplies/orders", {
          request_id: key,
          reference: d.reference,
          supplier_id: Number(d.supplier),
          items,
          expected: d.expected,
          destination: d.destination,
          note: d.note,
        });
        orderVendor = "";
        orderFilter = "open";
        focus = 0;
        go("Supplies", "Orders");
      },
      "Save order",
      true,
    );
    const lines = $("#stock-order-lines");
    function update() {
      const form = new FormData($("#form"));
      const sum = total(
        list,
        (i) =>
          Math.round(Number(form.get(`price_${i.id}`)) * 100) * Number(form.get(`qty_${i.id}`)),
      );
      $("#stock-total").textContent = `Order total · ${money(sum)}`;
    }
    lines.addEventListener("input", update);
    const drafts = new Map();
    let selected = String(vendor);
    $("#fields [name=supplier]").addEventListener("change", (e) => {
      drafts.set(selected, new FormData($("#form")));
      selected = e.target.value;
      lines.innerHTML = fields(Number(selected));
      const prior = drafts.get(selected);
      if (prior)
        for (const input of lines.querySelectorAll("input"))
          input.value = prior.get(input.name) || "";
      update();
    });
    update();
  });
  action("stock-status", (id, status) => {
    const o = get("supply_orders", id),
      title = { ordered: "Mark ordered", cancelled: "Cancel order", closed: "Close backorder" }[
        status
      ];
    dialog(
      `${title} · ${o.reference}`,
      note(
        `${o.supplier.name} · ${money(o.total_cents)}. ${status === "closed" ? "Received stock stays on hand." : "This records a manual action without contacting the supplier."}`,
      ) +
        field(
          "note",
          status === "ordered" ? "Supplier confirmation" : "Reason",
          "textarea",
          "",
          "required",
        ) +
        confirm("I checked the order and supplier response."),
      (d) =>
        api(`supplies/orders/${id}/status`, {
          status,
          note: d.note,
          revision: o.revision,
          confirm: !!d.confirm,
        }),
      title,
    );
  });
  action("stock-receive", (id) => {
    const o = get("supply_orders", id),
      open = o.lines.filter((l) => l.quantity > l.received),
      key = requestId();
    dialog(
      `Receive ${o.reference}`,
      short("reference", "Packing slip") +
        note(
          "Leave units blank on any item still in transit. Separate lots can be recorded on separate receiving lines.",
        ) +
        `<div id="stock-pack" class="wide"></div>` +
        field("note", "Receiving note", "textarea") +
        confirm("I verified units, lot numbers, expiration dates and locations."),
      (d) => {
        const lines = [...document.querySelectorAll("[data-stock-receive]")]
          .filter((el) => Number(d["units_" + el.dataset.stockReceive]) > 0)
          .map((el) => {
            const key = "_" + el.dataset.stockReceive;
            return {
              item_id: Number(el.dataset.itemId),
              quantity: Number(d["units" + key]),
              batch: d["batch" + key],
              expiry: d["expiry" + key],
              location: d["location" + key],
            };
          });
        return api(`supplies/orders/${id}/receive`, {
          revision: o.revision,
          request_id: key,
          reference: d.reference,
          note: d.note,
          lines,
          confirm: !!d.confirm,
        });
      },
      "Save delivery",
      true,
    );
    let seq = 0;
    function pack(line, initial) {
      const i = item(line.item_id),
        n = ++seq,
        block = document.createElement("div");
      block.className = "stock-packing";
      block.dataset.stockReceive = n;
      block.dataset.itemId = i.id;
      block.innerHTML =
        `<div class="wide work-line">${compact(line.name, `${line.sku} · ${line.quantity - line.received} remaining · ${line.unit}`)}<button type="button" class="secondary">${initial ? "Split lot" : "Remove lot"}</button></div>` +
        number("units_" + n, "Units received", initial ? line.quantity - line.received : "") +
        lotFields(o.site_restock ? { ...i, location: o.destination } : i, "_" + n, false);
      block.querySelector("button").onclick = () => (initial ? pack(line, false) : block.remove());
      $("#stock-pack").append(block);
    }
    for (const line of open) pack(line, true);
  });
  const invoices = () => rows("supply_invoices");
  const outstanding = (i) => (i.status === "void" ? 0 : i.total_cents - i.paid_cents);
  const unmatched = () => {
    const used = new Set(
      invoices()
        .filter((i) => i.status !== "void")
        .flatMap((i) => i.receipt_ids),
    );
    return rows("supply_receipts").filter((r) => !used.has(r.id));
  };
  const invoiceRows = (i) =>
    i.category === "laboratory"
      ? window.enamelLabBills.lines(i)
      : i.receipt_ids
          .map((id) => get("supply_receipts", id))
          .map(
            (r) =>
              `<h4>Packing slip ${esc(r.reference)} · ${esc(r.received_on)}</h4>${receiptRows(r)}`,
          )
          .join("");
  function paymentRows(i, buttons) {
    const entries = rows("supply_settlements").filter((e) => e.invoice_id === i.id);
    if (!entries.length) return "";
    return table(
      ["Date", "Reference", "Action", "Amount", "Recorded by", ""],
      entries.map((e) =>
        row([
          esc(e.day),
          compact(e.reference, e.note),
          badge(e.kind),
          money(e.amount_cents),
          esc(e.recorded_by?.name),
          buttons && admin() && e.kind === "payment" && !entries.some((u) => u.payment_id === e.id)
            ? b("Reverse payment", `stock-settle:${i.id}:reverse:${e.id}`)
            : "",
        ]),
      ),
    );
  }
  window.enamelSupplies = { payments: paymentRows };
  const invoiceFacts = (i) =>
    facts({
      Supplier: i.supplier_name,
      "Invoice date": i.day,
      Due: i.due,
      Status: i.status,
      "Tax and freight": money(i.charges_cents),
      "Invoice total": money(i.total_cents),
      "Amount due": money(outstanding(i)),
      Notes: i.note,
    });
  function payablePage() {
    const open = invoices().filter((i) => outstanding(i) > 0),
      late = open.filter((i) => i.due < localDate()),
      available = unmatched();
    const filtered = invoices()
      .filter(
        (i) =>
          invoiceFilter === "all" ||
          (invoiceFilter === "late" && late.includes(i)) ||
          (invoiceFilter === "open" && open.includes(i)) ||
          i.status === invoiceFilter,
      )
      .sort((a, b) => a.due.localeCompare(b.due));
    return (
      toolbar(
        "Supplier invoices",
        "Match receipts to an invoice. Payments record a transaction completed outside Enamel.",
        b("Lab invoice list", "lb-queue") +
          b("Export payables", "stock-payables") +
          (admin() && available.length ? b("Match invoice", "stock-match", "") : ""),
      ) +
      summary([
        ["Open balance", money(total(open, outstanding)), `${open.length} open invoices`],
        ["Past due", money(total(late, outstanding)), `${late.length} late invoices`],
        [
          "Unbilled deliveries",
          money(total(available, (r) => r.total_cents)),
          `${available.length} packing slips`,
        ],
        ["Paid to date", money(total(invoices(), (i) => i.paid_cents)), "Net of reversals"],
      ]) +
      panel(
        "Accounts payable",
        filtered
          .map(
            (i) =>
              `<details class="work-details"><summary>${esc(i.reference)} · ${esc(i.supplier_name)} · ${money(outstanding(i))} due ${esc(i.due)} ${badge(i.status)}</summary>${invoiceFacts(i)}${actions(b("Print invoice", `stock-invoice:${i.id}`), admin() && outstanding(i) > 0 ? b("Record supplier payment", `stock-settle:${i.id}:payment`, "") : "", admin() && ["open", "no_charge"].includes(i.status) ? b("Void invoice", `stock-settle:${i.id}:void`) : "")}${paymentRows(i, true)}${invoiceRows(i)}</details>`,
          )
          .join("") || notice("No invoices match this view."),
        select(
          "invoice_filter",
          "Invoice status",
          [
            ["open", "Outstanding"],
            ["late", "Overdue"],
            ["all", "All invoices"],
            "paid",
            ["no_charge", "No charge"],
            "void",
          ],
          invoiceFilter,
        ),
      ) +
      panel(
        "Awaiting invoice",
        available.length
          ? table(
              ["Supplier", "Order", "Packing slip", "Received", "Goods total", ""],
              available.map((r) =>
                row([
                  esc(supplier(r.supplier_id)?.name),
                  esc(get("supply_orders", r.order_id)?.reference),
                  esc(r.reference),
                  esc(r.received_on),
                  money(r.total_cents),
                  admin() ? b("Match", `stock-match:${r.supplier_id}:${r.id}`) : "",
                ]),
              ),
            )
          : notice("No unmatched packing slips."),
      )
    );
  }
  section("Supplies", "Inventory", "Invoices", payablePage, finance);
  section("Finance", "Checkout", "Payables", payablePage, finance);
  action("stock-payables", () =>
    download(
      "payables-" + localDate(),
      [
        [
          "Supplier",
          "Invoice",
          "Date",
          "Due date",
          "Status",
          "Total USD",
          "Paid USD",
          "Outstanding USD",
        ],
        ...invoices().map((i) => [
          i.supplier_name,
          i.reference,
          i.day,
          i.due,
          i.status,
          i.total_cents / 100,
          i.paid_cents / 100,
          outstanding(i) / 100,
        ]),
      ],
      "csv",
    ),
  );
  action("stock-invoice", (id) => {
    const i = get("supply_invoices", id);
    paper(
      "Supplier invoice",
      `<article><small>Fictional supplier invoice</small><h2>${esc(i.reference)}</h2>${invoiceFacts(i)}${invoiceRows(i)}${paymentRows(i, false)}</article>`,
    );
  });
  action("stock-match", (vendor, receipt) => {
    const available = unmatched(),
      options = vendors(false).filter(([id]) => available.some((r) => r.supplier_id === id)),
      key = requestId();
    dialog(
      "Match supplier invoice",
      select("supplier", "Supplier", options, vendor) +
        short("reference", "Invoice number") +
        field("day", "Invoice date", "date", localDate(), `required max="${localDate()}"`) +
        field("due", "Due date", "date", dayOffset(localDate(), 30), "required") +
        `<div id="stock-unbilled" class="wide"></div>` +
        dollars("charges", "Tax and freight ($)", 0, "required") +
        dollars("amount", "Invoice total ($)", null, "required") +
        `<b class="wide" id="match-total" role="status"></b>` +
        field("note", "Invoice note", "textarea") +
        confirm("I verified these goods and charges against the supplier invoice."),
      async (d) => {
        await api("supplies/invoices", {
          request_id: key,
          supplier_id: Number(d.supplier),
          reference: d.reference,
          receipt_ids: checkedIds("stock_slip"),
          day: d.day,
          due: d.due,
          charges_cents: cents(d.charges),
          total_cents: cents(d.amount, 1e12),
          note: d.note,
          confirm: !!d.confirm,
        });
        invoiceFilter = "open";
      },
      "Post invoice",
      true,
    );
    const s = $("#fields [name=supplier]");
    function refresh() {
      $("#stock-unbilled").innerHTML = available
        .filter((r) => r.supplier_id === Number(s.value))
        .map((r) =>
          check(
            "stock_slip",
            `${r.reference} · ${get("supply_orders", r.order_id)?.reference} · ${r.received_on} · ${money(r.total_cents)}`,
            `value="${r.id}" ${r.id === Number(receipt) ? "checked" : ""}`,
          ),
        )
        .join("");
      balance();
    }
    function balance() {
      const selected = checkedIds("stock_slip");
      const goods = total(
        available.filter((r) => selected.includes(r.id)),
        (r) => r.total_cents,
      );
      const amount = goods + Math.round(Number($("#fields [name=charges]").value) * 100);
      $("#match-total").textContent = `Goods ${money(goods)} · Expected total ${money(amount)}`;
    }
    s.addEventListener("change", refresh);
    refresh();
    $("#stock-unbilled").addEventListener("change", balance);
    $("#fields [name=charges]").addEventListener("input", balance);
  });
  action("stock-settle", (id, kind, paymentId) => {
    const inv = get("supply_invoices", id),
      payment = get("supply_settlements", paymentId),
      key = requestId();
    const verb = { payment: "Record payment", reverse: "Reverse payment", void: "Void invoice" }[
      kind
    ];
    const banks = [
      ["1000", "1000 · Operating bank"],
      ...rows("journal_accounts")
        .filter((a) => a.category === "bank")
        .map((a) => [a.code, `${a.code} · ${a.name}`]),
    ];
    const amount = kind === "reverse" ? payment.amount_cents : outstanding(inv);
    dialog(
      `${verb} · ${inv.reference}`,
      note(
        amount
          ? `${inv.supplier_name} · ${money(amount)}. This creates journal entries. No money will move.`
          : "Void this no-charge match and release its receipts. No money will move.",
      ) +
        short("reference", "Settlement reference") +
        field(
          "day",
          "Posting date",
          "date",
          localDate(),
          `min="${inv.day}" max="${localDate()}" required`,
        ) +
        (kind === "payment"
          ? select("bank", "Bank account", banks) +
            dollars("amount", "Amount paid ($)", amount, "required")
          : "") +
        field("note", "Reason or confirmation", "textarea", "", "required") +
        confirm("I verified the amount and posting date."),
      async (d) => {
        await api(`supplies/invoices/${id}/settle`, {
          request_id: key,
          kind,
          revision: inv.revision,
          reference: d.reference,
          bank: d.bank || null,
          amount_cents: kind === "payment" ? cents(d.amount, 1e12) : amount,
          payment_id: payment?.id ?? null,
          note: d.note,
          confirm: !!d.confirm,
          day: d.day,
        });
        invoiceFilter = "all";
      },
      verb,
    );
  });
  function labView() {
    const preview = window.enamelLabwork?.preview();
    if (preview) return preview;
    const all = rows("lab_cases"),
      active = all.filter((c) => !["cancelled", "delivered"].includes(c.status)),
      waiting = active.filter((c) => c.status !== "received"),
      overdue = waiting.filter((c) => c.due_date < localDate());
    const visit = (c) => get("appointments", c.appointment_id),
      risk = active.filter(
        (c) =>
          visit(c) &&
          !window.enamelLabTracking.ready(c) &&
          !["cancelled", "broken", "completed"].includes(visit(c).status) &&
          visit(c).start.slice(0, 10) >= localDate() &&
          visit(c).start.slice(0, 10) <= dayOffset(localDate(), 7),
      );
    const filtered = all
      .filter(
        (c) =>
          (!labVendor || c.laboratory_id === Number(labVendor)) &&
          (labFilter === "all" ||
            (labFilter === "open" && active.includes(c)) ||
            (labFilter === "late" && overdue.includes(c)) ||
            (labFilter === "upcoming" && risk.includes(c)) ||
            labFilter === c.status),
      )
      .sort((a, b) => a.due_date.localeCompare(b.due_date));
    return (
      toolbar(
        "Laboratory work",
        "Review due dates across the practice. Check the case before sending a printed order.",
        actions(
          b("Tracking list", "lt-board"),
          b("Service catalog", "lw-directory"),
          clinical()
            ? b("New lab case", "stock-new-lab") + b("Detailed order", "lw-start", "")
            : "",
        ),
      ) +
      summary([
        ["Open cases", active.length, "Across laboratories"],
        ["Overdue", overdue.length, "Waiting for return"],
        ["Upcoming visits", risk.length, "Waiting on lab · 7 days"],
        [
          "Ready to deliver",
          active.filter(window.enamelLabTracking.ready).length,
          "Simple receipts or approved orders",
        ],
      ]) +
      panel(
        "Case list",
        `<div class="rcm-filters">${select("lab_vendor", "Laboratory", [["", "All laboratories"], ...rows("laboratories").map((s) => [s.id, s.name])], labVendor)}${select("lab_filter", "Case status", [["open", "Open cases"], ["late", "Overdue"], ["upcoming", "Upcoming visits"], ["all", "All cases"], "draft", "sent", "received", "delivered", "cancelled"], labFilter)}</div>` +
          (filtered.length
            ? table(
                ["Patient", "Case", "Due", "Next visit", "Actions"],
                filtered.map((c) =>
                  row([
                    compact(patient(c.patient_id)?.name, c.lab_snapshot?.name),
                    compact(
                      c.description,
                      c.slip_id ? window.enamelLabTracking.stage(c) : c.status,
                    ),
                    esc(c.due_date) + (overdue.includes(c) ? badge("Overdue") : ""),
                    esc(visit(c)?.start?.replace("T", " ") || "—"),
                    actions(
                      b("Open case", `stock-lab-open:${c.id}`),
                      b("Work order", `stock-lab-print:${c.id}`),
                    ),
                  ]),
                ),
              )
            : notice(
                "No matching laboratory cases. Set up laboratories in Manage and create a case for the selected patient.",
              )),
      )
    );
  }
  section("Supplies", "Inventory", "Lab work", labView, view);
  action("stock-new-lab", () => act("lab-create"));
  action("stock-lab-open", (id) => {
    const c = get("lab_cases", id);
    if (c.slip_id) return window.enamelLabwork.open(id);
    go("Chart", "Chart & history", c.patient_id);
    return act(`lab-view:${id}`);
  });
  action("stock-lab-print", (id) => {
    const c = get("lab_cases", id);
    if (c.slip_id) return window.enamelLabwork.print(c.slip_id);
    paper(
      "Laboratory work order",
      `<article><small>Fictional material only · Work order #${c.id}</small><h2>${esc(c.lab_snapshot?.name)}</h2>${facts({ Patient: patient(c.patient_id)?.name, Due: c.due_date, Status: c.status, Case: c.description, Instructions: c.instructions, "Linked visit": get("appointments", c.appointment_id)?.start?.replace("T", " "), "Ordered by": c.history[0]?.actor_name })}
    ${
      c.procedure_ids.length
        ? table(
            ["Treatment", "Tooth", "Surfaces"],
            c.procedure_ids
              .map((id) => get("procedures", id))
              .filter(Boolean)
              .map((p) => row([esc(p.description), esc(p.tooth), esc(p.surfaces)])),
          )
        : ""
    }
    ${c.document_ids.length ? `<p>Document list · ${c.document_ids.map((id) => esc(get("documents", id)?.name)).join(", ")}</p>` : ""}<p>Checked by _____________________ &nbsp; Date ______________</p></article>`,
    );
  });
  document.addEventListener("input", (e) => {
    if (e.target.name === "stock_find") {
      term = e.target.value;
      $("#stock-list").innerHTML = itemList(levels());
    }
    if (e.target.name === "move_find") {
      moveSearch = e.target.value;
      $("#move-list").innerHTML = movementTable(logRows());
    }
  });
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || e.target.name !== "stock_find") return;
    e.preventDefault();
    const match = allItems().find(
      (i) =>
        i.active &&
        term.trim() &&
        [i.sku, i.barcode].some((k) => k.toLowerCase() === term.trim().toLowerCase()),
    );
    if (match) {
      focus = match.id;
      render();
    }
  });
  document.addEventListener("change", (e) => {
    const { name, value } = e.target;
    if (name === "stock_status") inventoryStatus = value;
    else if (name === "stock_supplier") vendorId = value;
    else if (name === "move_type") moveType = value;
    else if (name === "order_filter") orderFilter = value;
    else if (name === "order_supplier") orderVendor = value;
    else if (name === "invoice_filter") invoiceFilter = value;
    else if (name === "lab_vendor") labVendor = value;
    else if (name === "lab_filter") labFilter = value;
    else return;
    render();
  });
})();

"use strict";
(() => {
  const {
    action,
    actions,
    button: b,
    records: rows,
    byId: get,
    role,
    section,
    select,
    paper,
    dialog,
    remote,
    summary,
    notice,
    note,
    facts,
    check,
    confirm,
    cents,
    requestId,
    download,
  } = workspace;
  const admin = () => role("admin"),
    staff = () =>
      role("admin", "clinician") &&
      !state.my_permissions?.blocked?.some((x) => x.key === "supplies");
  const visible = () => role("admin", "clinician", "read_only");
  const supplies = () =>
    rows("supply_items")
      .filter((i) => i.active)
      .sort((a, b) => a.name.localeCompare(b.name));
  const sites = () => rows("office_sites").filter((x) => x.active);
  const siteList = () => sites().map((x) => [x.id, `${x.code} · ${x.name}`]);
  const itemList = () => supplies().map((i) => [i.id, `${i.sku} · ${i.name} (${i.unit})`]);
  const key = (name) => name.trim().replace(/[A-Z]/g, (c) => c.toLowerCase());
  const unit = (name, label, value, max = 1000000, minimum = 0) =>
    field(name, label, "number", value, `required step=1 min=${minimum} max=${max}`);
  const name = (x) => x.site_name || "Unassigned";
  const product = (x) => `${x.sku} · ${x.name}`;
  const reason = () => field("reason", "Reason", "textarea", "", "required maxlength=500");
  const blank = () => ({ site: "working", search: "", status: "all", page: 0 });
  let ui = blank(),
    data = null;
  window.addEventListener("enamel-logout", () => {
    ui = blank();
    data = null;
  });
  const batch = 35;
  const selected = () =>
    ui.site === "working" ? String(window.enamelOfficePicker?.selected() || "") : ui.site;
  function matches() {
    return (data?.levels || []).filter(
      (x) =>
        (!selected() || String(x.site_id) === selected()) &&
        (!ui.search ||
          key(
            [x.name, x.sku, name(x), ...x.lots.map((r) => r.location + " " + r.batch)].join(" "),
          ).includes(ui.search)) &&
        (ui.status === "all" ||
          (ui.status === "low" && x.low) ||
          (ui.status === "order" && x.order_units) ||
          (ui.status === "expiry" && x.expiring) ||
          (ui.status === "blocked" && x.unusable) ||
          (ui.status === "surplus" && x.surplus) ||
          (ui.status === "none" && x.target == null)),
    );
  }
  const find = (s, i) =>
    data.levels.find((x) => x.site_id === Number(s) && x.item_id === Number(i));
  const places = (id) => data.locations.filter((p) => p.site_id === Number(id));
  const flag = (x) =>
    !x.active
      ? "Archived"
      : x.target == null
        ? "No target"
        : x.low
          ? `<span class="ss-low">${x.order_units ? "Order " + x.order_units : "Pending"}</span>`
          : x.surplus
            ? `<span class="ss-more">${x.surplus} spare</span>`
            : "In range";
  function filters() {
    return `<div class="body ss-controls">
   ${select("ss-office", "Office", [["working", "Working office or all"], ["", "All offices"], ["0", "Unassigned"], ...siteList()], ui.site)}
   ${select(
     "ss-status",
     "Stock status",
     [
       ["all", "All items"],
       ["low", "At or below minimum"],
       ["order", "Reorder suggested"],
       ["expiry", "Expiring in 30 days"],
       ["blocked", "Held or expired"],
       ["surplus", "Above target"],
       ["none", "No local target"],
     ],
     ui.status,
   )}
   ${field("ss-find", "Item, SKU, batch or shelf", "search", ui.search)}
   ${b("Apply filters", "ss-filter")}
   </div>`;
  }
  action("ss-filter", () => {
    const read = (n) => $(".ss-controls [name=ss-" + n + "]").value;
    ui = { site: read("office"), status: read("status"), search: key(read("find")), page: 0 };
    render();
  });
  action("ss-page", (dir) => {
    ui.page = Math.max(0, ui.page + Number(dir));
    render();
  });
  function shelfTable() {
    if (!data.locations.length)
      return notice(
        "Assign a shelf or record an opening balance or delivery to see storage locations.",
      );
    return table(
      ["Stock location", "Office", "On hand", "Outstanding units", ""],
      data.locations.map((s, index) =>
        row([
          `<b>${esc(s.location)}</b>`,
          esc(name(s)),
          s.units,
          s.pending,
          actions(
            admin() ? b(s.site_id ? "Reassign" : "Assign shelf", `ss-assign:${index}`) : "",
            s.last ? b("History", `ss-shelf-history:${index}`) : "",
          ),
        ]),
      ),
    );
  }
  function body(result) {
    data = result;
    const list = matches(),
      total = list.length,
      sum = (f) => list.reduce((n, x) => n + f(x), 0);
    ui.page = Math.max(0, Math.min(ui.page, Math.ceil(total / batch) - 1));
    const start = ui.page * batch,
      subset = list.slice(start, start + batch);
    const totalCost = sum((r) => r.value_cents);
    const summaryBox = summary([
      ["Items at or below minimum", sum((r) => +r.low), `${total} matching office and item rows`],
      ["Usable", sum((r) => r.usable), `${sum((r) => r.unusable)} held or expired`],
      ["Expiring within 30 days", sum((r) => r.expiring), "Usable stock expiring soon"],
      [
        "On hand",
        Number.isSafeInteger(totalCost) ? money(totalCost) : "See individual values",
        "Includes held and expired units",
      ],
    ]);
    const actionsFor = (x) => {
      const id = `${x.site_id}:${x.item_id}`;
      const loc = places(x.site_id);
      return actions(
        b("Inspect", `ss-detail:${id}`),
        admin() && x.site_id && x.active ? b("Target", `ss-target:${id}`) : "",
        x.order_units && staff() && loc.length ? b("Draft order", `ss-order:${id}`, "") : "",
        window.enamelShipments.suggest(x, result),
        b("View lots", "stock-detail:" + x.item_id),
      );
    };
    const levels = total
      ? table(
          ["Office / item", "On hand", "Reorder / target", "30-day use", "Pending", "Status", ""],
          subset.map((x) =>
            row([
              `<b>${esc(name(x))}</b><small>${esc(product(x))}</small>`,
              `${x.usable} ${esc(x.unit)} usable<small>${x.physical} total · ${money(x.value_cents)}</small>` +
                (x.unusable || x.expiring
                  ? `<small class="ss-low">${x.unusable} unavailable · ${x.expiring} expiring</small>`
                  : ""),
              x.target == null ? "—" : `${x.minimum} / ${x.target}`,
              x.used,
              `${x.ordered} on order<small>${x.draft} in drafts</small>${x.requested ? `<small>${x.requested} requested</small>` : ""}${x.inbound ? `<small>${x.inbound} in transit</small>` : ""}${x.blocked_inbound ? `<small class="ss-low">${x.blocked_inbound} inbound unavailable</small>` : ""}`,
              flag(x),
              actionsFor(x),
            ]),
          ),
        ) +
        `<div class="body ss-foot"><span>${start + 1}–${start + subset.length} of ${total}</span>${actions(b("Previous", "ss-page:-1", "secondary", start ? "" : "disabled"), b("Next", "ss-page:1", "secondary", start + batch < total ? "" : "disabled"))}</div>`
      : `<div class="body">${notice("No matching levels. A shelf with stock, a pending order or a target creates a row.")}</div>`;
    const custom = sites().length && admin();
    const noOffices = sites().length
      ? ""
      : `<div class="body">${notice("Set up an office in Manage to assign stock locations and targets.")}</div>`;
    return `<div class="ss-wrap">${toolbar("Office stock", "Office-specific levels by shelf, including pending purchases and 30-day use.", actions(custom ? b("Assign location", "ss-assign") : "", custom && supplies().length ? b("Set stock target", "ss-target", "") : ""))}
      ${panel("Stock by office", filters() + `<div class="ss-summary">${summaryBox}</div>` + levels, actions(total ? b("Print levels", "ss-print") : "", total ? b("Export levels", "ss-download") : "", b("Refresh", "refresh")))}
      ${panel("Storage locations", noOffices + shelfTable())}
      <p class="muted">Only mapped shelves count toward office targets. Use without an office at the time it was recorded stays unassigned. The practice inventory tab uses its own overall thresholds.</p></div>`;
  }
  section(
    "Supplies",
    "Inventory",
    "Office stock",
    () => remote("supplies/sites", body, {}),
    visible,
  );
  const labels = [
    "Office",
    "SKU",
    "Supply",
    "Unit",
    "On hand",
    "Usable",
    "Held or expired",
    "Expiring in 30 days",
    "Used in 30 days",
    "Minimum",
    "Target",
    "Draft",
    "On order",
    "Transfer requested",
    "Inbound usable",
    "Inbound unavailable",
    "Suggested",
    "Surplus",
    "Value in cents",
  ];
  const values = (x) => [
    name(x),
    x.sku,
    x.name,
    x.unit,
    x.physical,
    x.usable,
    x.unusable,
    x.expiring,
    x.used,
    x.minimum ?? "",
    x.target ?? "",
    x.draft,
    x.ordered,
    x.requested,
    x.inbound,
    x.blocked_inbound,
    x.order_units,
    x.surplus,
    x.value_cents,
  ];
  action("ss-download", () =>
    download("office-stock-" + data.day, [labels, ...matches().map(values)], "csv"),
  );
  action("ss-print", () =>
    paper(
      "Office stock",
      `<article><h2>Office stock · ${esc(data.day)}</h2><p>Current filters · Pending units include drafts, orders and usable inbound transfers. Held and expired units are unavailable.</p>${table(
        ["Office", "Supply", "Usable / total", "Minimum / target", "Pending", "Suggested"],
        matches().map((x) =>
          row([
            esc(name(x)),
            esc(product(x)),
            `${x.usable} / ${x.physical} ${esc(x.unit)}`,
            x.target == null ? "—" : `${x.minimum} / ${x.target}`,
            x.draft + x.ordered + x.inbound,
            x.order_units,
          ]),
        ),
      )}</article>`,
    ),
  );
  function recordLine(x) {
    return `<div class="work-event"><b>${esc(new Date(x.created_at).toLocaleString())} · ${esc(x.recorded_by?.name)}</b><p>${esc(x.reason)}</p></div>`;
  }
  action("ss-shelf-history", (index) => {
    const place = data.locations[index];
    const items = rows("supply_bin_assignments")
      .filter((r) => key(r.location) === key(place.location))
      .reverse();
    paper(
      "Storage history",
      `<article><h2>${esc(place.location)}</h2>${items.map((x) => `<h3>${esc(x.site_name || "Unassigned")} · ${x.units} units</h3>${recordLine(x)}`).join("")}</article>`,
    );
  });
  action("ss-detail", (s, i) => {
    const x = find(s, i);
    const history = rows("supply_site_targets")
      .filter((r) => r.item_id === x.item_id && r.site_id === x.site_id)
      .reverse();
    const details = table(
      ["Shelf", "Batch", "Expiry", "Units", "Value", "Availability"],
      x.lots.map((l) =>
        row([
          esc(l.location),
          esc(l.batch),
          esc(l.expiry || "—"),
          l.quantity,
          money(l.quantity * l.unit_cents),
          esc(
            [l.held ? "On hold" : "", l.expired ? "Expired" : l.expiring ? "Expiring soon" : ""]
              .filter(Boolean)
              .join(" · ") || "Usable",
          ),
        ]),
      ),
    );
    paper(
      "Office stock detail",
      `<article><h2>${esc(product(x))}</h2><h3>${esc(name(x))}</h3>${facts({ "On hand": x.physical, Usable: x.usable, "Held or expired": x.unusable, Expiring: x.expiring, "Usage in 30 days": x.used, "Pending purchases": x.draft + x.ordered, "Transfers requested": x.requested, "Usable inbound": x.inbound, "Unavailable inbound": x.blocked_inbound, "Reorder point": x.minimum, Target: x.target, "Suggested order": x.order_units, "Above target": x.surplus })}<h3>Lots in stock</h3>${x.lots.length ? details : "No stock on hand."}${history.length ? "<h3>Target history</h3>" : ""}${history.map((r) => `<p>${r.target == null ? "Target cleared" : `Minimum ${r.minimum}, target ${r.target}`}</p>${recordLine(r)}`).join("")}</article>`,
    );
  });
  action("ss-assign", (index) => {
    if (!admin()) return;
    const existing = index == null ? null : data.locations[index];
    const token = requestId(),
      options = siteList();
    if (existing?.site_id) options.unshift(["", "Unassign"]);
    const content =
      note(
        "Use the shelf or delivery location exactly as recorded on lots and purchases. The first assignment includes existing units. Past movements stay as recorded.",
      ) +
      field(
        "location",
        "Storage label",
        "text",
        existing?.location || "",
        "required maxlength=120 " + (existing ? "readonly" : ""),
      ) +
      select("site", "Stock office", options, existing?.site_id || selected()) +
      (existing
        ? note(
            `${existing.units} units on hand · ${existing.pending} units pending. Empty this shelf before changing an existing office.`,
          )
        : "") +
      reason() +
      confirm("I checked the storage label and office.");
    dialog(
      "Assign stock location",
      content,
      (d) => {
        const site = get("office_sites", d.site);
        const last = rows("supply_bin_assignments").findLast(
          (x) => key(x.location) === key(d.location),
        );
        if (!existing && last?.site_id)
          throw Error("This shelf already has an office. Open Reassign to change it.");
        return api("supplies/sites/assign", {
          location: d.location,
          site_id: site?.id || null,
          site_revision: site?.revision || null,
          previous_id: existing ? existing.last : last?.id || null,
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: token,
        });
      },
      "Save assignment",
    );
  });
  action("ss-target", (s, i) => {
    if (!admin()) return;
    const token = requestId(),
      options = siteList();
    const html =
      select("site", "Stock office", options, s || selected(), "required") +
      select("supply", "Supply", itemList(), i, "required") +
      `<div class="wide" id="ss-current"></div>` +
      unit("minimum", "Reorder at or below", 0) +
      unit("target", "Restock to", 1, 1000000, 1) +
      `<div class="wide" id="ss-clear"></div>` +
      reason() +
      confirm("I checked these unit quantities for this office.");
    let prior;
    dialog(
      "Office stock target",
      html,
      (d) => {
        const item = get("supply_items", d.supply),
          site = get("office_sites", d.site);
        return api("supplies/sites/target", {
          item_id: item.id,
          item_revision: item.revision,
          site_id: site.id,
          site_revision: site.revision,
          previous_id: prior?.id || null,
          minimum: d.clear ? null : Number(d.minimum),
          target: d.clear ? null : Number(d.target),
          confirm: !!d.confirm,
          request_id: token,
          reason: d.reason,
        });
      },
      "Save target",
    );
    const f = $("#form").elements;
    const fill = () => {
      const item = get("supply_items", f.supply.value);
      prior = rows("supply_site_targets").findLast(
        (v) => v.item_id === item.id && v.site_id === Number(f.site.value),
      );
      const summary = find(f.site.value, item.id);
      $("#ss-current").innerHTML = notice(
        `${summary?.usable || 0} ${item.unit} usable. ${prior?.target != null ? "Current minimum " + prior.minimum + " · target " + prior.target : "No office target. Starting values come from the practice item."}`,
      );
      f.minimum.value = prior?.minimum ?? item.reorder;
      f.target.value = prior?.target ?? item.target;
      f.minimum.disabled = f.target.disabled = false;
      $("#ss-clear").innerHTML =
        prior?.target != null ? check("clear", "Remove this local target") : "";
      if (f.clear)
        f.clear.onchange = () => {
          f.minimum.disabled = f.target.disabled = f.clear.checked;
        };
      f.confirm.checked = false;
    };
    f.site.onchange = f.supply.onchange = fill;
    fill();
  });
  action("ss-order", (s, i) => {
    if (!staff()) return;
    const x = find(s, i),
      p = get("supply_items", x.item_id),
      vendor = get("suppliers", p.supplier_id);
    if (!vendor?.active || !p.active || p.revision !== x.item_revision)
      throw Error("Refresh the item and check its preferred supplier.");
    const options = places(s),
      token = requestId();
    const html =
      note(`${name(x)} · ${product(x)} · ${vendor.name}`) +
      `<div class="wide">${facts({ Usable: x.usable, Draft: x.draft, "On order": x.ordered, "Usable inbound": x.inbound, "Transfers requested": x.requested, Target: x.target, Suggested: x.order_units + " " + x.unit })}</div>` +
      select(
        "shelf",
        "Deliver to",
        options.map((r) => [r.last, r.location]),
        options[0].last,
        "required",
      ) +
      field("reference", "Order reference", "text", "", "maxlength=120 required") +
      unit("quantity", "Units to order", x.order_units, x.order_units, 1) +
      field(
        "price",
        "Unit price ($)",
        "number",
        (p.unit_cents / 100).toFixed(2),
        "required step=0.01 min=0.01 max=1000000",
      ) +
      field("expected", "Expected date", "date", dayOffset(localDate(), 7), "required") +
      field("note", "Order notes", "textarea") +
      note(
        "Save a draft in Orders. Transfer requests count toward the target only after dispatch. The app rechecks quantity on save. No order is sent.",
      );
    dialog(
      "Draft office order",
      html,
      async (d) => {
        const loc = options.find((place) => place.last === Number(d.shelf));
        await api("supplies/orders", {
          supplier_id: p.supplier_id,
          reference: d.reference,
          expected: d.expected,
          destination: loc.location,
          note: d.note,
          items: [
            {
              item_id: p.id,
              revision: p.revision,
              quantity: Number(d.quantity),
              unit_cents: cents(d.price),
              supplier_sku: p.supplier_sku,
            },
          ],
          request_id: token,
          site_restock: {
            site_id: x.site_id,
            item_id: p.id,
            stamp: x.stamp,
            assignment_id: loc.last,
          },
        });
        notify("Purchase draft saved in Orders.");
      },
      "Save office draft",
    );
  });
  window.enamelSiteStock = { name, key, sites: siteList, items: itemList };
})();

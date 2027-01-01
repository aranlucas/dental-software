"use strict";
(() => {
  const {
    byId: get,
    records,
    role,
    section,
    go,
    button: b,
    actions,
    action,
    requestId,
    notice,
    dialog,
    check,
    confirm,
    note,
    select,
    summary,
  } = workspace;
  const title = "Instrument setup",
    catalog = "instrument_catalog";
  const names = { device: "Machine", program: "Cycle type", item: "Instrument", pack: "Pack type" };
  const read = () => role("admin", "clinician", "read_only");
  const write = () => role("admin", "clinician");
  const root = (r) => r.entry_id || r.id;
  const latest = () => [...new Map(records(catalog).map((r) => [root(r), r])).values()];
  const current = (kind) =>
    latest()
      .filter((r) => r.details.kind === kind && !r.archived)
      .sort((a, b) => a.details.name.localeCompare(b.details.name));
  const at = (id) => get(catalog, id);
  const label = (r) => (r ? `${r.details.code} · ${r.details.name}` : "Unavailable");
  const siteName = (id) => (id ? get("office_sites", id)?.name || `Office #${id}` : "All offices");
  const outdated = (r, ids) =>
    r.details.kind === "pack" && r.details.contents.some((x) => !ids.has(x.item_id));
  const packs = () => {
    const ids = new Set(current("item").map((x) => x.id));
    return current("pack").filter((r) => !outdated(r, ids));
  };
  function describe(r) {
    const d = r.details;
    if (d.kind === "device") return `${esc(d.serial)}<small>${esc(siteName(d.site_id))}</small>`;
    if (d.kind === "program") return d.test ? "Test record, no packs" : "Instrument load";
    if (d.kind === "pack")
      return d.contents
        .map((item) => `${item.quantity} × ${esc(label(at(item.item_id)))}`)
        .join("<br>");
    return "Reusable instrument";
  }
  let kind = "",
    term = "",
    historyId = null;
  const header = (r) =>
    `<strong>${esc(r.details.name)}</strong><small>${esc(r.details.code)} · ${esc(names[r.details.kind])}</small>`;
  function history() {
    const item = at(historyId);
    const versions = records(catalog)
      .filter((e) => root(e) === root(item))
      .reverse();
    return (
      toolbar("Directory history", esc(label(item)), b("Directory", "idir-home")) +
      panel(
        "Signed versions",
        table(
          ["Version", "Item", "Contents or details", "Change", "Recorded by"],
          versions.map((v) =>
            row([
              `#${v.id}<small>${v.archived ? "Retired" : "Active at save"}</small>`,
              header(v),
              describe(v),
              esc(v.reason),
              `${esc(v.recorded_by.name)}<small>${esc(new Date(v.created_at).toLocaleString())}</small>`,
            ]),
          ),
        ),
      )
    );
  }
  function draw() {
    if (historyId) return `<div class="inst">${history()}</div>`;
    const currentRows = latest();
    const rows = currentRows.filter(
      (r) =>
        (!kind || kind === r.details.kind) &&
        [r.details.name, r.details.serial, r.details.code].some((s) =>
          s?.toLowerCase().includes(term.toLowerCase()),
        ),
    );
    const ids = new Set(current("item").map((v) => v.id));
    const info = summary([
      ["Machines", current("device").length, "Active equipment"],
      ["Cycle types", current("program").length, "Load and test records"],
      ["Instruments", ids.size, "For pack definitions"],
      ["Pack types", packs().length, "Current contents"],
    ]);
    const add = role("admin")
      ? `<div class="inst-add">${Object.entries(names)
          .map(([key, name], i) =>
            b("Add " + name.toLowerCase(), "idir-new:" + key, i === 0 ? "" : "secondary"),
          )
          .join("")}</div>`
      : "";
    const details = rows.length
      ? table(
          ["Name and code", "Contents or details", "Status", "Actions"],
          rows.map((r) =>
            row([
              header(r),
              describe(r),
              r.archived
                ? badge("Retired")
                : outdated(r, ids)
                  ? `<span class="inst-flag">Review contents</span>`
                  : badge("Active"),
              actions(
                b("History", "idir-history:" + r.id),
                role("admin") ? b(r.archived ? "Restore" : "Edit", "idir-edit:" + r.id) : "",
                role("admin") && !r.archived ? b("Retire", "idir-retire:" + r.id) : "",
              ),
            ]),
          ),
        )
      : notice(
          currentRows.length
            ? "No directory entries match."
            : "Start with a machine and a cycle type. Add instruments before defining their packs.",
        );
    return `<div class="inst">${toolbar(title, "Machine and pack versions stay attached to the loads that used them.", b("View loads", "idir-loads"))}
        ${info}${add}
        <div class="rcm-filters" id="idir-fields">${field("search", "Name, serial or code", "search", term)}
         ${select("type", "Directory section", [["", "All entries"], ...Object.entries(names)], kind)}
         ${actions(b("Search directory", "idir-filter"), b("Clear", "idir-clear"))}</div>
         ${panel("Equipment directory", details)}
         ${notice("Revising an instrument marks its packs for review. Confirm their updated contents before recording another load.")}</div>`;
  }
  section("Supplies", "Inventory", title, draw, read);
  action("idir-home", () => {
    historyId = null;
    go("Supplies", title);
  });
  action("idir-loads", () => window.enamelInstruments.list());
  action("idir-history", (id) => {
    historyId = +id;
    render();
  });
  action("idir-clear", () => {
    kind = term = "";
    render();
  });
  action("idir-filter", () => {
    term = $("#idir-fields [name=search]").value.trim();
    kind = $("#idir-fields [name=type]").value;
    render();
  });
  function detailsForm(type, d, prior) {
    switch (type) {
      case "device":
        return (
          field(
            "serial",
            "Machine serial",
            "text",
            d.serial || "",
            `required maxlength="64" ${prior ? "readonly" : ""}`,
          ) +
          select(
            "site",
            "Office",
            [
              ["", "All offices"],
              ...records("office_sites")
                .filter((s) => s.active)
                .map((s) => [s.id, s.name]),
            ],
            d.site_id || "",
          )
        );
      case "program":
        return prior
          ? note(d.test ? "Test record, no packs" : "Instrument load")
          : check("test", "Test record only, with no packs");
      case "pack": {
        const items = current("item");
        if (!items.length) throw Error("Add a current instrument before defining packs.");
        const before = new Map((d.contents || []).map((x) => [root(at(x.item_id)), x.quantity]));
        const warn = d.contents?.some((x) => !items.some((r) => r.id === x.item_id));
        return `<fieldset class="wide inst-contents"><legend>Instruments in one pack</legend>${warn ? notice("One or more instruments changed or retired. Review each quantity. The new version includes only current instruments.") : ""}
           <div class="inst-counts">${items.map((r) => field("item_" + r.id, esc(label(r)), "number", before.get(root(r)) || "", `min="0" max="100" step="1" placeholder="0"`)).join("")}</div></fieldset>`;
      }
      default:
        return "";
    }
  }
  function edit(type, previous) {
    const d = previous?.details || {},
      key = requestId(),
      desc = names[type].toLowerCase();
    const items = current("item");
    dialog(
      `${previous ? (previous.archived ? "Restore" : "Edit") : "Add"} ${desc}`,
      field("name", "Name", "text", d.name || "", 'required maxlength="64"') +
        field(
          "code",
          "Directory code",
          "text",
          d.code || "",
          `required maxlength="32" ${previous ? "readonly" : ""}`,
        ) +
        detailsForm(type, d, previous) +
        field("reason", "Directory note", "textarea", "", "required") +
        confirm("I reviewed this equipment record."),
      async (data) => {
        const details = { kind: type, name: data.name, code: data.code };
        if (type === "device") {
          details.site_id = +data.site || null;
          details.serial = data.serial;
        }
        if (type === "program") details.test = previous ? d.test : !!data.test;
        if (type === "pack")
          details.contents = items
            .map((r) => ({ item_id: r.id, quantity: +data["item_" + r.id] || 0 }))
            .filter((r) => r.quantity);
        await api("instruments/directory", {
          previous_id: previous?.id || null,
          details,
          archived: false,
          reason: data.reason,
          request_id: key,
          confirm: !!data.confirm,
        });
        term = kind = "";
      },
      "Save entry",
      type === "pack",
    );
  }
  action("idir-new", (key) => edit(key));
  action("idir-edit", (id) => edit(at(id).details.kind, at(id)));
  action("idir-retire", (id) => {
    const previous = at(id),
      key = requestId();
    dialog(
      "Retire entry",
      note(
        label(previous) + " will no longer be available for new loads. Previous records are kept.",
      ) +
        field("reason", "Retirement reason", "textarea", "", "required") +
        confirm("Retire this directory entry."),
      (data) =>
        api("instruments/directory", {
          previous_id: previous.id,
          archived: true,
          reason: data.reason,
          request_id: key,
          confirm: !!data.confirm,
        }),
      "Retire entry",
    );
  });
  window.addEventListener("enamel-logout", () => {
    kind = term = "";
    historyId = null;
  });
  window.enamelInstrumentDirectory = {
    at,
    read,
    write,
    root,
    current,
    packs,
    label,
    siteName,
    describe,
    home: () => {
      historyId = null;
      go("Supplies", title);
    },
  };
})();

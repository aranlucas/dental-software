"use strict";
(() => {
  const { find, write } = window.enamelSurgery;
  const { editable, base, effective, revision, timeField, nowButton, extensions, fmt } =
    window.enamelSurgery.timeline;
  const { button: b, action, confirm, note, facts, notice, select, dialog } = workspace;
  const types = { medication: "Medication", local: "Local anesthetic", fluid: "Fluid", gas: "Gas" };
  const units = [
    "mg",
    "mcg",
    "g",
    "mL",
    "L",
    "units",
    "cartridge",
    "tablet",
    "puff",
    "drop",
    "ampule",
  ];
  const gasUnits = ["%", "L/min"];
  const unit = (key, chosen = "") =>
    select(
      "unit",
      "Recorded unit",
      [["", "Choose unit"], ...(key === "gas" ? gasUnits : units)],
      chosen,
      "required",
    );
  const byId = (c, id) =>
    effective(c).find((r) => r.id === Number(id) && r.action === "administration");
  const help = {};
  const line = (c, r) => {
    const a = r.agent;
    return `<p><b>${esc(a.name)} · ${esc(a.amount)} ${esc(a.unit)}</b>${a.category === "gas" ? (r.until ? ` · ${r.minutes} min` : " · End time not recorded") : ""}</p>${facts(
      {
        Formulation: a.formulation,
        Route: a.route,
        Site: a.site,
        "Administered by": a.provider,
        Lot: a.lot,
        Expiry: a.expiry,
        "Material use": r.stock ? `#${r.stock.id} · ${r.stock.name} · Lot ${r.stock.batch}` : "",
        Panel: r.panel ? r.panel.title + " · v" + r.panel.version : "",
        "Earlier entry": r.repeat_id ? `#${r.repeat_id}` : "",
      },
    )}`;
  };
  function summary(c, list) {
    const administrations = list.filter((r) => r.agent);
    if (!administrations.length) return "";
    const totals = c.timing.agents;
    const gases = administrations.filter((r) => r.agent.category === "gas");
    const pending = totals.open_gases;
    return `<section class="surgery-agents"><h3>Recorded administrations</h3>
   ${
     totals.amounts.length
       ? `<p class="muted">Totals group the same agent, category, formulation, unit and route. No unit conversion.</p>${table(
           ["Agent", "Formulation", "Route", "Entries", "Recorded total"],
           totals.amounts.map((t) =>
             row([
               `<b>${esc(t.name)}</b><br><small>${esc(types[t.category])}</small>`,
               esc(t.formulation),
               esc(t.route),
               t.count,
               `<b>${esc(t.total + " " + t.unit)}</b>`,
             ]),
           ),
         )}`
       : ""
   }
   ${
     gases.length
       ? `<h4>Gas settings</h4>${pending ? notice(`${pending} without an end time. Review the timeline before signing the report.`) : ""}${table(
           ["Gas", "Setting", "Start", "End", "Elapsed"],
           gases.map((r) =>
             row([
               esc(r.agent.name),
               esc(`${r.agent.amount} ${r.agent.unit}`),
               esc(fmt(r.at)),
               esc(fmt(r.until) || "Unrecorded"),
               r.until ? `${r.minutes} min` : "—",
             ]),
           ),
         )}`
       : ""
   }</section>`;
  }
  function button(c, r) {
    return (
      b("Correct record", `surgery-agent-edit:${c.id}:${r.id}`) +
      (r.agent.category === "gas" && !r.until
        ? b("Record stop", `surgery-gas-stop:${c.id}:${r.id}`)
        : b("Repeat agent", `surgery-agent-repeat:${c.id}:${r.id}`))
    );
  }
  function edit(c, old, repeat, suggestion) {
    if (!c || !editable(c)) return;
    const original = old?.agent || {};
    const data = repeat?.agent || suggestion?.agent || original;
    const q = base(c, old);
    const stock = related("supply_moves").filter(
      (m) => m.kind === "use" && m.appointment_id === c.appointment_id && m.change < 0,
    );
    const fixed = !!(repeat || suggestion);
    const lock = fixed ? " readonly" : "";
    dialog(
      old
        ? "Correct administration"
        : repeat
          ? "Record another administration"
          : "Record administration",
      note(
        `${current().name} · ${c.procedure} · Time out ${fmt(c.timing.timeout)}. Record only fictional administrations already given. No prescribing, dosing advice, interaction checks or stock deductions.`,
      ) +
        (repeat
          ? note(
              `Repeat of #${repeat.id}. Enter the actual amount, time and administrator separately.`,
            )
          : "") +
        (suggestion ? note(suggestion.label) : "") +
        select(
          "category",
          "Entry type",
          Object.entries(types),
          data.category || "medication",
          fixed ? "disabled" : "required",
        ) +
        field(
          "name",
          "Agent as recorded",
          "text",
          data.name || "",
          "required maxlength=150" + lock,
        ) +
        field(
          "formulation",
          "Formulation or concentration",
          "text",
          data.formulation || "",
          "maxlength=200" + lock,
        ) +
        field("route", "Route", "text", data.route || "", "required maxlength=120" + lock) +
        timeField(c, "at", "Administration time", old?.at) +
        nowButton(c, "at") +
        `<div id="surgery-stop" class="wide">${timeField(c, "until", "End time (optional)", old?.until)}</div>` +
        field(
          "amount",
          "Amount or setting",
          "text",
          original.amount || "",
          'required maxlength=13 inputmode="decimal" autocomplete=off',
        ) +
        `<div id="surgery-unit">${unit(data.category, data.unit)}</div>` +
        field(
          "provider",
          "Administered by",
          "text",
          original.provider || "",
          "required maxlength=150",
        ) +
        field("site", "Administration site", "text", original.site || "", "maxlength=200") +
        field("lot", "Recorded lot", "text", original.lot || "", "maxlength=120") +
        field("expiry", "Recorded expiry", "date", original.expiry || "") +
        select(
          "use_id",
          "Linked material use",
          [
            ["", "No material link"],
            ...stock.map((s) => [s.id, `#${s.id} · ${s.name} · Lot ${s.batch}`]),
          ],
          old?.stock?.id,
        ) +
        field("notes", "Administration notes", "textarea", old?.notes || "", "maxlength=2000") +
        revision(old) +
        confirm(
          "I verified this administration, time, amount and unit against the source. Sign the record.",
        ),
      async (v) => {
        const category = fixed ? data.category : v.category;
        await api("surgery/administration", {
          ...q,
          action: "administration",
          at: v.at,
          until: category === "gas" ? v.until || null : null,
          notes: v.notes,
          use_id: Number(v.use_id) || null,
          repeat_id: repeat?.id ?? null,
          ...suggestion?.reference,
          agent: {
            name: v.name,
            formulation: v.formulation,
            route: v.route,
            category,
            amount: v.amount,
            unit: fixed ? data.unit : v.unit,
            provider: v.provider,
            site: v.site,
            lot: v.lot,
            expiry: v.expiry,
          },
          reason: v.reason || "",
          confirm: !!v.confirm,
        });
      },
      old ? "Sign correction" : "Sign administration",
      true,
    );
    const f = $("#form").elements;
    const render = (reset = false) => {
      const gas = f.category.value === "gas";
      if (reset) $("#surgery-unit").innerHTML = unit(f.category.value);
      f.unit.disabled = fixed;
      f.until.required = false;
      f.until.disabled = !gas;
      $("#surgery-stop").hidden = !gas;
      f.formulation.required = !gas;
    };
    f.category.addEventListener("change", () => render(true));
    render();
  }
  action("surgery-agent", (id) => edit(find(id)));
  action("surgery-agent-edit", (id, k) => {
    const c = find(id),
      old = c && byId(c, k);
    if (old) edit(c, old);
  });
  action("surgery-agent-repeat", (id, k) => {
    const c = find(id),
      old = c && byId(c, k);
    if (old) edit(c, null, old);
  });
  action("surgery-gas-stop", (id, k) => {
    const c = find(id),
      old = c && byId(c, k);
    if (!old || !write() || !editable(c)) return;
    const q = base(c, old);
    dialog(
      "Record gas stop",
      note(
        `${current().name} · ${old.agent.name} · ${old.agent.amount} ${old.agent.unit} · Started ${fmt(old.at)}`,
      ) +
        timeField(c, "until", "Stopped at") +
        nowButton(c, "until") +
        confirm("I reviewed the start and stop time for this gas entry."),
      async (d) =>
        api("surgery/administration", {
          ...q,
          action: "stop",
          until: d.until,
          confirm: !!d.confirm,
        }),
      "Sign stop",
    );
  });
  extensions.administration = {
    button,
    line,
    summary,
    tools: (c) => b("Record administration", `surgery-agent:${c.id}`) + (help.tools?.(c) || ""),
    edit,
    help,
    types,
    unit,
    units,
    gasUnits,
  };
})();

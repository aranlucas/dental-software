"use strict";
(() => {
  const {
    role,
    records,
    byId,
    button: b,
    actions,
    select,
    dialog,
    confirm,
    check,
    note,
    notice,
    action,
    section,
    download,
    paper,
    summary,
  } = workspace;
  const P = enamelPivot;
  const help = {
    appointments:
      "Visits use the appointment start date. Kept visit % divides completed visits by completed plus broken visits. Open and cancelled visits are excluded from this rate. First visits use the earliest completed appointment on file. Booked minutes exclude cancellations and broken visits.",
    ledger:
      "Uses the service date. Net production is charges plus signed adjustments. Net collections are payments less refunds. Opening balances and adjustments against openings are excluded. Payments keep the provider on the ledger entry.",
    claims:
      "Claims use the service date and their latest status. Fees are included once per claim, including drafts and voids unless filtered. Claims for multiple coverage levels can refer to the same care. Use the ledger for posted revenue.",
    procedures:
      "Completed treatment uses the local completion day. Other procedures use the day entered. Listed fees include all statuses, even previously existing work. Use the ledger for posted production.",
    recalls:
      "Each row is a recall cycle on its due date. Overdue counts open cycles due before today. A patient with several active recalls is counted once in Distinct patients.",
    communications:
      "Each contact uses the local date it was recorded. Inbound and outbound contacts include portal messages and staff-recorded activity. No message text is included.",
  };
  const periods = [
    ["today", "Today"],
    ["week", "Week to date"],
    ["month", "Month to date"],
    ["previous", "Previous month"],
    ["quarter", "Quarter to date"],
    ["year", "Year to date"],
    ["next", "Next 30 days"],
    ["custom", "Custom dates"],
  ];
  const defaultLayout = (source) => {
    const [group, measure] = {
      appointments: ["provider", "count"],
      ledger: ["provider", "production"],
      procedures: ["code", "count"],
      claims: ["carrier", "count"],
      recalls: ["kind", "count"],
      communications: ["channel", "count"],
    }[source];
    return {
      source,
      rows: [group],
      metrics: [measure],
      column: null,
      period: "month",
      filters: [],
      order: "descending",
      display: "both",
    };
  };
  let layout = defaultLayout("appointments"),
    result = null,
    shown = 0,
    drill = null,
    expanded = new Set(),
    draft = false;
  const allowed = () => state.analysis_sources?.[layout.source];
  const write = () => !role("read_only");
  const views = () => records("analysis_views");
  const currentView = () => byId("analysis_views", shown);
  function clear() {
    result = null;
    expanded.clear();
    drill = null;
  }
  function start(next, key = 0) {
    layout = structuredClone(next);
    shown = key;
    draft = false;
    clear();
  }
  window.addEventListener("enamel-logout", () => start(defaultLayout("appointments")));
  const labelValue = (key, v) =>
    v === null
      ? "—"
      : P.amount(key)
        ? money(v)
        : P.percentage(key)
          ? `${Number(v).toFixed(1)}%`
          : v.toLocaleString();
  const csvValue = (key, v) =>
    v === null ? "" : P.amount(key) ? (v / 100).toFixed(2) : P.percentage(key) ? +v.toFixed(4) : v;
  const csvTitle = (k) => allowed().measures[k] + (P.amount(k) ? " (USD)" : "");
  const dims = () => allowed().dims;
  const first = () => layout.metrics[0];
  const choices = (object) => Object.entries(object).sort((a, b) => a[1].localeCompare(b[1]));
  function starters() {
    return `<div class="pv-saved">${select("pv_view", "Saved reports", [["", "New report"], ...views().map((v) => [v.id, (v.shared ? "Team" : "Mine") + " · " + v.name])], shown || "")}${b("Start over", "pv-new")}
 ${currentView() && write() && (!currentView().shared || role("admin")) ? b("Remove saved report", "pv-archive") : ""}</div>`;
  }
  function controls() {
    const opts = allowed(),
      pairs = choices(opts.dims);
    const groups = (name, label, value, exclude, optional) =>
      select(
        name,
        label,
        [...(optional ? [["", "None"]] : []), ...pairs.filter(([k]) => !exclude.includes(k))],
        value || "",
      );
    const fields = layout.filters
      .map(
        (f, i) => `<div class="pv-filter">
 ${select("pv_field_" + i, "Field " + (i + 1), pairs, f.field)}
 ${select(
   "pv_op_" + i,
   "Match " + (i + 1),
   [
     ["is", "Is"],
     ["is_not", "Is not"],
     ["contains", "Contains"],
     ["excludes", "Does not contain"],
   ],
   f.op,
 )}
 ${field("pv_value_" + i, "Filter text " + (i + 1), "text", f.value, `maxlength="500" list="pv-values-${i}" autocomplete="off"`)}
 <datalist id="pv-values-${i}"></datalist>
 ${b("Remove", `pv-remove-filter:${i}`, "secondary", `aria-label="Remove filter ${i + 1}"`)}</div>`,
      )
      .join("");
    const values = layout.metrics
      .map(
        (k, i) =>
          `<div class="pv-value">${select(
            "pv_metric_" + i,
            `Value ${i + 1}`,
            choices(opts.measures).filter(([m]) => m === k || !layout.metrics.includes(m)),
            k,
          )}${layout.metrics.length > 1 ? b("×", `pv-remove-metric:${i}`, "secondary", `aria-label="Remove value ${i + 1}"`) : ""}</div>`,
      )
      .join("");
    return `<div class="pv-form body"><div class="pv-top">
 ${select("pv_source", "Report source", choices(Object.fromEntries(Object.entries(state.analysis_sources).map(([k, v]) => [k, v.label]))), layout.source)}
 ${select("pv_period", "Period", periods, layout.period)}
 ${layout.period === "custom" ? field("pv_from", "From", "date", layout.from, 'min="1900-01-01" max="9998-12-31"') + field("pv_to", "Through", "date", layout.to, 'min="1900-01-01" max="9998-12-31"') : ""}
 ${select(
   "pv_order",
   "Sort groups",
   [
     ["descending", "Largest value first"],
     ["ascending", "Smallest value first"],
     ["label", "By group name"],
   ],
   layout.order,
 )}
 ${select(
   "pv_display",
   "Display",
   [
     ["both", "Chart and table"],
     ["table", "Table"],
     ["bars", "Chart"],
   ],
   layout.display,
 )}</div>
 <div class="pv-groups">${groups("pv_row", "Group rows by", layout.rows[0], [layout.rows[1], layout.column], false)}
 ${groups("pv_nested", "Then group by", layout.rows[1], [layout.rows[0], layout.column], true)}
 ${groups("pv_column", "Across columns", layout.column, layout.rows, true)}
 ${layout.column ? b("Swap axes", "pv-swap") : ""}</div>
 <div class="pv-metrics">${values}${layout.metrics.length < Math.min(4, Object.keys(opts.measures).length) ? b("Add value", "pv-add-metric") : ""}</div>
 ${fields}
 <div class="pv-tools">${actions(layout.filters.length < 5 ? b("Add filter", "pv-add-filter") : "", layout.filters.length ? b("Clear filters", "pv-filter-clear") : "")}<small>All filters must match. Sort and chart use the first value.</small>${b("Build report", "pv-run", "")}</div>
 </div>`;
  }
  function data() {
    return P.records(state, layout.source, localDate(), window.enamelOffice);
  }
  function suggestions() {
    if (!layout.filters.length) return;
    queueMicrotask(() => {
      if (!$("#pv-fields")) return;
      try {
        const items = data();
        layout.filters.forEach((f, i) => {
          const node = $("#pv-values-" + i);
          if (!node) return;
          const values = [...new Set(items.map((r) => r.dims[f.field]))].sort().slice(0, 300);
          node.innerHTML = values.map((v) => `<option value="${esc(v)}"></option>`).join("");
        });
      } catch {
        /* Validation details appear when running the report. */
      }
    });
  }
  function mark(changed = true) {
    draft = true;
    clear();
    shown = 0;
    if (changed) {
      $("#pv-fields").innerHTML = controls();
      suggestions();
    }
    $("#pv-output").innerHTML = notice("Build the report to apply the current layout.");
    const saved = $("[name=pv_view]");
    if (saved) saved.value = "";
    $("#pv-saved").querySelector('[data-work="pv-archive"]')?.remove();
  }
  function run() {
    try {
      const today = localDate();
      result = P.build(data(), layout, today, allowed());
      draft = false;
      return output();
    } catch (error) {
      result = null;
      draft = true;
      return notice(error.message);
    }
  }
  function draw() {
    if (!allowed()) start(defaultLayout("appointments"));
    if (shown && !currentView()) start(defaultLayout("appointments"));
    clear();
    suggestions();
    return `<div id="pv-page">${toolbar("Report builder", "Summarize practice activity and open the records behind a total.", b("Refresh data", "refresh"))}
 <div id="pv-saved">${starters()}</div>
 ${panel("Report layout", `<div id="pv-fields">${controls()}</div>`)}
 <div id="pv-output" aria-live="polite">${draft ? notice("Build the report to apply the current layout.") : run()}</div></div>`;
  }
  section("Reports", "Practice reports", "Report builder", draw, () => !!state.analysis_sources);
  function input(event) {
    const target = event.target;
    if (!target.closest("#pv-page") || !target.name?.startsWith("pv_")) return;
    const [, key, i] = target.name.split("_"),
      val = target.value;
    if (key === "view") {
      const item = byId("analysis_views", val);
      start(item?.layout || defaultLayout("appointments"), Number(val));
      render();
      return;
    }
    switch (key) {
      case "source":
        start(defaultLayout(val));
        break;
      case "period": {
        const [from, to] = P.period(layout, localDate());
        layout.period = val;
        if (val === "custom") {
          layout.from = from;
          layout.to = to;
        } else {
          delete layout.from;
          delete layout.to;
        }
        break;
      }
      case "row":
        layout.rows[0] = val;
        break;
      case "nested":
        layout.rows = val ? [layout.rows[0], val] : [layout.rows[0]];
        break;
      case "column":
        layout.column = val || null;
        break;
      case "metric":
        layout.metrics[i] = val;
        break;
      case "op":
        layout.filters[i].op = val;
        break;
      case "field":
        layout.filters[i] = { field: val, op: layout.filters[i].op, value: "" };
        break;
      case "value":
        layout.filters[i].value = val;
        break;
      case "order":
      case "from":
      case "to":
      case "display":
        layout[key] = val;
        break;
      default:
        return;
    }
    mark(["period", "row", "nested", "column", "metric", "source", "field"].includes(key));
    if (target.tagName === "SELECT")
      document.querySelector(`[name="${target.name}"]`)?.focus({ preventScroll: true });
  }
  document.addEventListener("input", (e) => {
    if (e.target.tagName !== "SELECT") input(e);
  });
  document.addEventListener("change", (e) => {
    if (e.target.tagName === "SELECT") input(e);
  });
  action("pv-new", () => {
    start(defaultLayout("appointments"));
    render();
  });
  action("pv-add-filter", () => {
    layout.filters.push({ field: layout.rows[0], op: "is", value: "" });
    mark();
    $(`[name=pv_value_${layout.filters.length - 1}]`)?.focus();
  });
  action("pv-remove-filter", (i) => {
    layout.filters.splice(+i, 1);
    mark();
  });
  action("pv-filter-clear", () => {
    layout.filters = [];
    mark();
  });
  action("pv-add-metric", () => {
    layout.metrics.push(choices(allowed().measures).find(([k]) => !layout.metrics.includes(k))[0]);
    mark();
  });
  action("pv-remove-metric", (i) => {
    layout.metrics.splice(+i, 1);
    mark();
  });
  action("pv-swap", () => {
    [layout.rows[0], layout.column] = [layout.column, layout.rows[0]];
    mark();
  });
  action("pv-run", () => {
    clear();
    $("#pv-output").innerHTML = run();
    $("#pv-output").scrollIntoView({ block: "nearest" });
  });
  action("pv-save", () => {
    if (!result || draft) return;
    dialog(
      "Save analysis",
      field("name", "Report name", "text", currentView()?.name || "", "required maxlength=120") +
        note(
          "Saves the layout and filter values. Each run uses live data. Relative periods move with the calendar.",
        ) +
        (role("admin")
          ? `<div class="wide">${check("shared", "Share with staff who can access this source")}</div>` +
            note(
              "Staff with access will see the report name and filters. Leave patient names out of team reports.",
            )
          : ""),
      async (d) => {
        const saved = await api("analysis/save", { name: d.name, shared: !!d.shared, layout });
        shown = saved.id;
      },
      "Save analysis",
    );
  });
  action("pv-archive", () => {
    const v = currentView();
    dialog(
      "Remove saved report",
      confirm(
        `Remove “${v.name}”${v.shared ? " for all staff" : ""}? The underlying records stay in place.`,
      ),
      async () => {
        await api("analysis/archive", { id: v.id, revision: v.revision });
        start(defaultLayout(layout.source));
      },
      "Remove report",
    );
  });
  function title() {
    return currentView()?.name || `${allowed().label} by ${dims()[layout.rows[0]].toLowerCase()}`;
  }
  function description() {
    const ops = { is: "is", is_not: "is not", contains: "contains", excludes: "does not contain" };
    return (
      `${result.start} – ${result.end} · ${result.total.total.items.length} source records` +
      layout.filters.map((f) => ` · ${dims()[f.field]} ${ops[f.op]} “${f.value}”`).join("")
    );
  }
  function chart(printing = false) {
    const values = result.groups.map((g) => g.total.values[0]).filter((v) => v !== null);
    const max = Math.max(0, ...values),
      min = Math.min(...values, 0),
      range = max - min || 1,
      zero = (100 * -min) / range;
    const ratio = (value) => Math.min(100, (100 * Math.abs(value)) / range);
    const groups = result.groups.slice(0, 12);
    return `<div class="pv-chart"><h3>${esc(allowed().measures[first()])} by ${esc(dims()[layout.rows[0]].toLowerCase())}</h3>
 ${groups
   .map((g) => {
     const value = g.total.values[0],
       label = g.path[0],
       index = result.flat.indexOf(g),
       size = ratio(value || 0);
     const html = `<span>${esc(label)}</span><span class="pv-track" aria-hidden="true"><span class="pv-zero" style="left:${zero}%"></span><span class="pv-bar ${value < 0 ? "pv-negative" : ""}" style="left:${value < 0 ? zero - size : zero}%;width:${size}%"></span></span><strong>${esc(labelValue(first(), value))}</strong>`;
     return printing
       ? `<div class="pv-data">${html}</div>`
       : `<button type="button" class="pv-data" data-work="pv-drill:${index}:-1" aria-label="${esc(label)} · ${esc(labelValue(first(), value))} · view records">${html}</button>`;
   })
   .join("")}
 ${groups.length < result.groups.length ? `<small>First 12 of ${result.groups.length} groups. Use the table or CSV for all groups.</small>` : ""}</div>`;
  }
  function cell(entry, idx, column, label, printing) {
    return layout.metrics
      .map((key, i) => {
        if (!entry) return `<td class="pv-blank">—</td>`;
        const text = labelValue(key, entry.values[i]);
        const aria = `${label} · ${allowed().measures[key]} · ${text} · view records`;
        return `<td>${printing ? esc(text) : b(text, `pv-drill:${idx}:${column}`, "pv-cell", `aria-label="${esc(aria)}"`)}</td>`;
      })
      .join("");
  }
  function grid(printing = false) {
    const columns = result.columns,
      opts = allowed(),
      span = layout.metrics.length;
    const rowHeading = layout.rows.map((k) => dims()[k]).join(" / ");
    const head = layout.metrics
      .map((k) => `<th scope="col">${esc(opts.measures[k])}</th>`)
      .join("");
    const render = (group, index) => {
      const nested = group.path.length > 1,
        parent = group.children?.length > 0;
      const heading = group.path.at(-1) || "Total",
        label = group.path.join(" · ") || "Total";
      const opened = expanded.has(index);
      return `<tr class="${index === -1 ? "pv-total" : nested ? "pv-child" : parent ? "pv-parent" : ""}"><th scope="row">${!printing && parent ? b(`${opened ? "−" : "+"} ${heading}`, `pv-expand:${index}`, "pv-expand", `aria-expanded="${opened}"`) : esc(heading)}</th>
 ${group.cells.map((item, i) => cell(item, index, i, label + " · " + columns[i], printing)).join("")}
 ${cell(group.total, index, -1, label, printing)}</tr>`;
    };
    return `<div class="pv-scroll" tabindex="0" role="region" aria-label="Report values"><table class="pv-table"><thead>
 ${columns.length ? `<tr><th scope="col">${esc(dims()[layout.column])}</th>${[...columns, "Total"].map((c) => `<th scope="colgroup" colspan="${span}">${esc(c)}</th>`).join("")}</tr>` : ""}
 <tr><th scope="col">${esc(rowHeading)}</th>${head.repeat(columns.length + 1)}</tr></thead>
 <tbody>${result.groups
   .map((g) => {
     const i = result.flat.indexOf(g);
     return (
       render(g, i) +
       (printing || expanded.has(i) ? g.children.map((c, j) => render(c, i + j + 1)).join("") : "")
     );
   })
   .join("")}${render(result.total, -1)}</tbody></table></div>`;
  }
  function sourceCSV() {
    return [
      [
        "Source",
        "Record #",
        "Date",
        "Patient #",
        "Patient and ID",
        "Description",
        ...layout.metrics.map(csvTitle),
      ],
      ...drill.entry.items.map((r) => [
        layout.source,
        r.id,
        r.day,
        r.pid,
        r.person,
        r.details,
        ...layout.metrics.map((k) => csvValue(k, P.measure([r], k))),
      ]),
    ];
  }
  function detail() {
    const { entry, page, label } = drill;
    const items = entry.items.slice(page * 40, page * 40 + 40);
    return `<div id="pv-detail">${panel(
      "Source records",
      `<div class="body"><p><b>${esc(label)}</b> · ${entry.items.length} records</p>
 <p class="muted">${layout.metrics.map((k, i) => esc(allowed().measures[k] + " " + labelValue(k, entry.values[i]))).join(" · ")}</p></div>` +
        table(
          [
            "Date",
            "Source",
            "Patient",
            "Activity",
            ...layout.metrics.map((k) => allowed().measures[k]),
          ],
          items.map((r) =>
            row([
              esc(r.day),
              esc(allowed().label + " #" + r.id),
              b(r.person, `jump:Patients:${r.pid}:Overview`, "pv-link"),
              esc(r.details),
              ...layout.metrics.map((k) => esc(labelValue(k, P.measure([r], k)))),
            ]),
          ),
        ) +
        (entry.items.length > 40
          ? `<div class="pv-tools">${b("Previous records", "pv-step:-1", "secondary", page ? "" : "disabled")}<small>Page ${page + 1} of ${Math.ceil(entry.items.length / 40)}</small>${b("Next records", "pv-step:1", "secondary", (page + 1) * 40 < entry.items.length ? "" : "disabled")}</div>`
          : ""),
      actions(b("Save source CSV", "pv-detail-export"), b("Close records", "pv-hide")),
    )}</div>`;
  }
  function output() {
    const count = result.total.total.items.length;
    const groupCSV = count ? b("Save group CSV", "pv-csv") : "";
    const metrics = summary(
      layout.metrics.map((key, i) => [
        allowed().measures[key],
        labelValue(key, result.total.total.values[i]),
        "All matches",
      ]),
    );
    return `<div class="pv-heading"><div><h2>${esc(title())}</h2><p>${esc(description())}</p></div>${actions(write() ? b("Save layout", "pv-save") : "", groupCSV, count ? b("Print analysis", "pv-print") : "")}</div>
 <details class="pv-definition"><summary>How these figures are calculated</summary><p>${esc(help[layout.source])} Totals use all matching records. A patient in multiple groups is counted once in the overall patient total. A dash indicates no rows or an undefined rate.</p></details>
 ${
   count
     ? metrics +
       `<div id="pv-drill-area">${drill ? detail() : ""}</div>` +
       panel(
         "Results",
         `<div class="body">
 ${layout.display !== "table" ? chart() : ""}
 ${layout.display !== "bars" ? `<div class="pv-caption">Choose a value to see its source records. The CSV includes detail groups without subtotal rows.</div>${grid()}` : ""}</div>`,
         layout.rows.length > 1 && layout.display !== "bars"
           ? actions(b("Expand all", "pv-all"), b("Collapse all", "pv-none"))
           : "",
       )
     : notice("No matching records. Check the period and filters.")
 }`;
  }
  action("pv-drill", (i, c) => {
    const group = +i === -1 ? result.total : result.flat[+i],
      entry = +c === -1 ? group.total : group.cells[+c];
    const label = [...group.path, result.columns[+c]].filter(Boolean).join(" · ") || "Total";
    drill = { label, entry, page: 0 };
    $("#pv-drill-area").innerHTML = detail();
    $("#pv-detail").scrollIntoView({ block: "start" });
  });
  action("pv-hide", () => {
    drill = null;
    $("#pv-drill-area").innerHTML = "";
  });
  action("pv-step", (n) => {
    drill.page += +n;
    $("#pv-drill-area").innerHTML = detail();
  });
  action("pv-detail-export", () =>
    download("sources-" + layout.source + "-" + result.end, sourceCSV(), "csv"),
  );
  function updateGrid() {
    const box = $("#pv-output .pv-scroll");
    if (!box) return;
    const x = box.scrollLeft,
      y = box.scrollTop;
    box.outerHTML = grid();
    const updated = $("#pv-output .pv-scroll");
    updated.scrollLeft = x;
    updated.scrollTop = y;
  }
  action("pv-expand", (i) => {
    if (expanded.has(+i)) expanded.delete(+i);
    else expanded.add(+i);
    updateGrid();
    document.querySelector(`[data-work="pv-expand:${i}"]`)?.focus({ preventScroll: true });
  });
  action("pv-all", () => {
    expanded = new Set(result.flat.map((_, i) => i));
    updateGrid();
  });
  action("pv-none", () => {
    expanded.clear();
    updateGrid();
  });
  action("pv-csv", () => {
    const names = result.columns.length ? [...result.columns, "Total"] : [""];
    const rows = [
      [
        ...layout.rows.map((k) => dims()[k]),
        ...names.flatMap((name) =>
          layout.metrics.map((k) => (name ? name + " · " : "") + csvTitle(k)),
        ),
      ],
    ];
    for (const g of result.flat.filter((g) => g.path.length === layout.rows.length)) {
      rows.push([
        ...g.path,
        ...[...g.cells, g.total].flatMap((entry) =>
          layout.metrics.map((key, i) => (entry ? csvValue(key, entry.values[i]) : "")),
        ),
      ]);
    }
    return download("analysis-" + layout.source + "-" + result.end, rows, "csv");
  });
  action("pv-print", () => {
    if ((result.columns.length + 1) * layout.metrics.length > 7 && layout.display !== "bars")
      throw Error(
        "Choose seven or fewer value columns to fit the printed table, or save the full CSV.",
      );
    paper(
      title(),
      `<article class="pv-print"><h2>${esc(title())}</h2><p>${esc(description())}</p>
 <p>${esc(help[layout.source])}</p>
 ${layout.display !== "table" ? chart(true) : ""}
 ${layout.display !== "bars" ? grid(true) : ""}
 </article>`,
    );
  });
})();

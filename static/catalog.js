"use strict";
(() => {
  const {
    section,
    role,
    records: rows,
    button: b,
    action,
    actions,
    go,
    select,
    check,
    confirm,
    byId: get,
    notice,
    paper,
    dialog,
    requestId,
    download,
    summary,
  } = workspace;
  const admin = () => role("admin"),
    pricesAllowed = () => role("admin", "billing", "read_only");
  const model = catalogModel,
    prices = () => rows("fee_schedule_versions").slice().reverse(),
    all = currentProcedureCatalog;
  const codeVersions = () => rows("procedure_catalog_versions");
  const labels = {
    add: "Add",
    update: "Revise",
    deactivate: "Deactivate",
    reactivate: "Reactivate",
    same: "Unchanged",
    skip: "Keep current",
  };
  const rowsPerPage = 30;
  const defaults = () => ({
    q: "",
    active: "any",
    type: "any",
    category: "*",
    sort: "code",
    page: 0,
    selected: false,
  });
  const emptyPrices = () => ({ day: localDate(), provider: 0, clinic: 0, columns: [] });
  let filters = defaults(),
    fees = emptyPrices(),
    selected = new Map(),
    draft = null,
    review = null,
    info = "";
  function clear() {
    filters = defaults();
    fees = emptyPrices();
    selected = new Map();
    draft = null;
    review = null;
    info = "";
  }
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  function showCodes() {
    feeScheduleView = null;
    go("Manage", "Procedure codes");
  }
  const checked = (k, s, on = false, attrs = "") => check(k, s, (on ? "checked " : "") + attrs);
  function results() {
    const items = all().filter(
      (r) => model.matches(r, filters) && (!filters.selected || selected.has(r.code)),
    );
    if (filters.sort === "category")
      items.sort(
        (x, y) =>
          (x.category || "").localeCompare(y.category || "") || x.code.localeCompare(y.code),
      );
    if (filters.sort === "description")
      items.sort(
        (x, y) => x.description.localeCompare(y.description) || x.code.localeCompare(y.code),
      );
    return items;
  }
  const title = (v) =>
    `${v.name} · ${v.purpose === "billed" ? "Billed" : "Allowed"} · #${v.schedule_id} v${v.revision}`;
  const displayedFees = () =>
    pricesAllowed()
      ? fees.columns.map((id) => get("fee_schedule_versions", id)).filter(Boolean)
      : [];
  const pricing = () =>
    displayedFees().map((v) => model.priceMap(v, fees.day, fees.provider, fees.clinic));
  const name = (key, id) => get(key, id)?.name || "Default";
  function priceSummary(printing = false) {
    const list = displayedFees();
    if (!list.length) return "";
    return `<div class="pc-price-summary"><span>Exact prices · ${esc(fees.day)} · ${esc(name("providers", fees.provider))} provider · ${esc(name("clinics", fees.clinic))} clinic<br>${list.map((v, i) => `<strong>${i + 1}</strong> ${esc(title(v))}`).join(" · ")}</span>${printing ? "" : b("Hide prices", "pc-hide")}</div>`;
  }
  function paging(page, total, actionName) {
    return `<div class="pc-paging"><span>${total ? `${page * rowsPerPage + 1}–${Math.min(total, page * rowsPerPage + rowsPerPage)} of ${total}` : "0"} results</span>${actions(b("Previous", `${actionName}:-1`, "secondary", page ? "" : "disabled"), b("Next", `${actionName}:1`, "secondary", (page + 1) * rowsPerPage >= total ? "disabled" : ""))}</div>`;
  }
  function lineTable() {
    const list = results(),
      maps = pricing(),
      hasSelection = selected.size > 0;
    const page = (filters.page = Math.min(
      filters.page,
      Math.max(0, Math.ceil(list.length / rowsPerPage) - 1),
    ));
    const items = list.slice(page * rowsPerPage, (page + 1) * rowsPerPage);
    const controls = admin()
      ? `<div class="pc-selected"><div>${b("Select matches", "pc-all", "secondary", list.length && list.length <= 2000 ? "" : "disabled")}<span id="pc-count">${selected.size} selected</span></div>${actions(b(filters.selected ? "Show all" : "Show selected", "pc-show", "secondary", hasSelection || filters.selected ? "" : "disabled"), b("Clear selection", "pc-none", "secondary", hasSelection ? "" : "disabled"), b("Make chart button", "pc-button", "secondary", hasSelection && selected.size <= 12 ? "" : "disabled"), b("Edit selection", "pc-bulk", "", hasSelection ? "" : "disabled"))}</div>`
      : "";
    const sr = (code) =>
      `<input type="checkbox" data-pc-code="${esc(code)}" aria-label="Select ${esc(code)}"${selected.has(code) ? " checked" : ""}>`;
    return (
      controls +
      (list.length
        ? table(
            [
              ...(admin() ? [""] : []),
              "Procedure",
              "Description",
              "Timing",
              ...maps.map((_, i) => `Fee ${i + 1}`),
              "Status",
              "",
            ],
            items.map((v) =>
              row([
                ...(admin() ? [sr(v.code)] : []),
                `<strong>${esc(v.code)}</strong><small>${esc(v.category || "Uncategorized")}</small>`,
                `${esc(v.description)}${v.medical_code ? `<small>Medical · ${esc(v.medical_code)}</small>` : ""}`,
                `${v.time_pattern ? v.time_pattern.length * 5 + " min" : "—"}<small>${v.is_hygiene ? "Hygiene" : "Standard"}</small>`,
                ...maps.map((m) => (m.has(v.code) ? money(m.get(v.code)) : "—")),
                `${v.active ? badge("Active") : '<span class="badge gray">Inactive</span>'}<small>Revision ${v.revision}</small>`,
                actions(
                  b("History", `pc-history:${v.id}`),
                  admin() ? b("Edit", `pc-single:${v.id}`) : "",
                ),
              ]),
            ),
          )
        : `<div class="empty">No codes match the current filters.</div>`) +
      paging(page, list.length, "pc-page")
    );
  }
  function history() {
    const batches = new Map();
    for (const v of codeVersions().slice().reverse()) {
      if (!v.batch) continue;
      const group = batches.get(v.batch.id) || [];
      group.push(v);
      batches.set(v.batch.id, group);
    }
    if (!batches.size) return "";
    return panel(
      "Recent publications",
      table(
        ["Recorded by", "Type", "Changes", "Reason", ""],
        [...batches.values()].slice(0, 15).map((entries) => {
          const v = entries[0];
          return row([
            `${esc(v.actor?.name)}<small>${esc(date(v.created_at))}</small>`,
            v.batch.mode === "selection" ? "Selection" : "File",
            entries.length,
            esc(v.reason),
            b("Review batch", `pc-batch:${v.id}`),
          ]);
        }),
      ),
    );
  }
  function library() {
    const catalog = all(),
      categories = [...new Set(catalog.map((c) => c.category || ""))].sort();
    for (const code of selected.keys())
      if (!catalog.some((c) => c.code === code)) selected.delete(code);
    return (
      toolbar(
        "Procedure codes",
        "Search the practice catalog and review version history.",
        (pricesAllowed() && prices().length ? b("Compare prices", "pc-fees") : "") +
          (admin() ? b("Import codes", "pc-import") + b("Add code", "pc-single", "") : ""),
      ) +
      (info ? notice(info) : "") +
      (catalog.length
        ? panel(
            "Code directory",
            `<div class="pc-grid" id="pc-filter">${field("q", "Find codes", "search", filters.q, 'placeholder="Code, description, mapping…"')}${select("category", "Category", [["*", "All categories"], ...categories.map((s) => [s, s || "Uncategorized"])], filters.category)}${select(
              "active",
              "Status",
              [
                ["any", "All statuses"],
                ["true", "Active"],
                ["false", "Inactive"],
              ],
              filters.active,
            )}${select(
              "type",
              "Classification",
              [
                ["any", "All types"],
                ["true", "Hygiene"],
                ["false", "Standard"],
              ],
              filters.type,
            )}${select(
              "sort",
              "Sort by",
              [
                ["code", "Code"],
                ["category", "Category"],
                ["description", "Description"],
              ],
              filters.sort,
            )}${b("Reset", "pc-reset")}</div>${priceSummary()}<div id="pc-directory">${lineTable()}</div>`,
            actions(b("Print list", "pc-print"), b("Export matches", "pc-export")),
          )
        : `<div class="pc-start"><h3>Build your practice catalog</h3><p>Use fictional procedure descriptions, categories and timing. Publishing codes leaves existing patient records unchanged.</p>${admin() ? actions(b("Get sample file", "pc-example"), b("Import a catalog", "pc-import", "")) : ""}</div>`) +
      history()
    );
  }
  section(
    "Manage",
    "Practice setup",
    "Procedure codes",
    () => `<div class="pc">${review ? reviewPage() : draft ? editor() : library()}</div>`,
    () => role("admin", "clinician", "billing", "read_only"),
  );
  action("pc-open", showCodes);
  action("pc-home", () => {
    draft = null;
    review = null;
    info = "";
    showCodes();
  });
  action("pc-single", (id) => act(id ? `catalog-edit:${id}` : "catalog-new"));
  function update() {
    const box = $("#pc-directory");
    if (box) box.innerHTML = lineTable();
  }
  document.addEventListener("input", (e) => {
    const el = e.target;
    if (!el.closest("#pc-filter") || !el.name) return;
    filters[el.name] = el.value;
    filters.page = 0;
    update();
  });
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (!el.matches("#pc-directory [data-pc-code]") || !admin()) return;
    const code = el.dataset.pcCode;
    if (el.checked && selected.size >= 2000) {
      el.checked = false;
      notify("Choose up to 2,000 codes at a time.");
      return;
    }
    if (el.checked) selected.set(code, all().find((r) => r.code === code).id);
    else selected.delete(code);
    update();
    $(`#pc-directory [data-pc-code="${code}"]`)?.focus({ preventScroll: true });
  });
  action("pc-page", (step) => {
    filters.page = Math.max(0, filters.page + Number(step));
    update();
    $("#pc-filter").scrollIntoView();
  });
  action("pc-reset", () => {
    filters = defaults();
    render();
  });
  action("pc-all", () => {
    const items = results();
    if (new Set([...selected.keys(), ...items.map((r) => r.code)]).size > 2000)
      throw Error("Select up to 2,000 codes at a time.");
    for (const v of items) selected.set(v.code, v.id);
    update();
  });
  action("pc-show", () => {
    const turnOn = !filters.selected;
    filters = defaults();
    filters.selected = turnOn;
    render();
  });
  action("pc-none", () => {
    filters.selected = false;
    selected.clear();
    update();
  });
  const exportItems = (list, label = "procedure-codes") => {
    if (!list.length) throw Error("No codes to export.");
    if (list.length > 2000)
      throw Error("Filter to 2,000 codes or fewer to export a single reusable file.");
    return download(label, model.csv(list), "csv");
  };
  action("pc-export", () => exportItems(results()));
  action("pc-example", () =>
    exportItems(
      [
        {
          code: "DEMO-EXAM",
          description: "Practice examination",
          category: "Exams",
          time_pattern: "/XXX/",
          active: true,
        },
        {
          code: "DEMO-CLEAN",
          description: "Routine cleaning",
          category: "Preventive",
          time_pattern: "XXXXXX",
          is_hygiene: true,
          active: true,
        },
      ],
      "procedure-example",
    ),
  );
  const historical = (list) =>
    table(
      ["Recorded", "Procedure", "Description & category", "Timing & mapping", "Reason"],
      list.map((v) =>
        row([
          `${esc(date(v.created_at))}<small>${esc(v.actor?.name)}</small>`,
          `${esc(v.code)} · v${v.revision}<small>${v.active ? "Active" : "Inactive"}</small>`,
          `${esc(v.description)}<small>${esc(v.category)}</small>`,
          `${procedureTimingLabel(v)}<small>${esc(v.medical_code || "No mapping")}</small>`,
          esc(v.reason),
        ]),
      ),
    );
  action("pc-history", (id) => {
    const v = get("procedure_catalog_versions", id);
    const list = codeVersions()
      .filter((c) => c.code === v.code)
      .reverse();
    paper(
      "Code history",
      `<article><h2>${esc(v.code)} · revision history</h2>${historical(list)}</article>`,
    );
  });
  action("pc-batch", (id) => {
    const v = get("procedure_catalog_versions", id),
      list = codeVersions().filter((c) => c.batch?.id === v.batch.id);
    paper(
      "Published changes",
      `<article><h2>Published procedure codes</h2><p>${esc(v.reason)} · ${esc(date(v.created_at))}</p>${historical(list)}</article>`,
    );
  });
  action("pc-print", () => {
    const maps = pricing(),
      items = results();
    if (!items.length) throw Error("No matching rows.");
    paper(
      "Procedure list",
      `<article><h2>Procedure codes</h2><p>${items.length} results · ${esc(localDate())}</p>${priceSummary(true)}${table(
        [
          "Code",
          "Description",
          "Category",
          "Timing",
          "Mapping",
          "Status",
          ...maps.map((_, i) => `Fee ${i + 1}`),
        ],
        items.map((v) =>
          row([
            esc(v.code),
            esc(v.description),
            esc(v.category),
            procedureTimingLabel(v),
            esc(v.medical_code),
            v.active ? "Active" : "Inactive",
            ...maps.map((m) => (m.has(v.code) ? money(m.get(v.code)) : "—")),
          ]),
        ),
      )}${maps.length ? "<p>A dash means no entry for this exact scope and date.</p>" : ""}</article>`,
    );
  });
  action("pc-fees", () => {
    if (!pricesAllowed()) return;
    const lists = [["", "No price column"], ...prices().map((v) => [v.id, title(v)])],
      opts = (k) => [[0, "Default"], ...rows(k).map((v) => [v.id, v.name])];
    dialog(
      "Compare prices",
      `<p class="wide">Choose up to three versions, including older prices. A dash means no entry for that exact date, provider and clinic. Zero is an explicit price.</p>${[0, 1, 2].map((i) => select(`version_${i}`, `Price column ${i + 1}`, lists, fees.columns[i] || (i === 0 ? prices()[0].id : ""))).join("")}${field("day", "Service day", "date", fees.day, "required")}${select("provider", "Pricing provider", opts("providers"), fees.provider)}${select("clinic", "Pricing clinic", opts("clinics"), fees.clinic)}`,
      async (d) => {
        fees = {
          columns: [...new Set([+d.version_0, +d.version_1, +d.version_2].filter(Boolean))],
          day: d.day,
          provider: +d.provider,
          clinic: +d.clinic,
        };
        render();
        return { skipReload: true };
      },
      "Show prices",
      true,
    );
  });
  action("pc-hide", () => {
    fees = emptyPrices();
    render();
  });
  function newDraft(mode) {
    draft = {
      mode,
      form: {
        policy: "new_only",
        reason: "",
        active: "",
        hygiene: "",
        category: "",
        pattern: "",
        replace_category: false,
        replace_timing: false,
        clear: false,
      },
      file: null,
      columns: [],
      errors: [],
    };
    review = null;
    showCodes();
  }
  action("pc-import", () => newDraft("file"));

  action("pc-button", () => {
    if (!admin()) return;
    const catalog = all();
    const items = [...selected].map(([code, id]) =>
      catalog.find((v) => v.code === code && v.id === id && v.active),
    );
    if (!items.length || items.length > 12 || items.some((v) => !v))
      throw Error("Select one to twelve current, active codes.");
    window.enamelChartButtons.fromCatalog(items);
  });
  action("pc-bulk", () => {
    if (!selected.size || selected.size > 2000) throw Error("Choose 1–2,000 codes.");
    newDraft("selection");
  });
  function errors() {
    return draft.errors.length
      ? notice("Correct the listed rows and choose the file again.") +
          table(
            ["Row", "Code", "Problem"],
            draft.errors.map((r) => row([r.line, esc(r.code), esc(r.message)])),
          )
      : "";
  }
  function editor() {
    const { file, mode, form: v, columns } = draft,
      isFile = mode === "file";
    const title = isFile ? "Import procedure codes" : "Edit selected codes";
    const upload = !file
      ? panel(
          "Choose a file",
          `<div class="pc-grid"><label>Catalog file<input id="pc-file" type="file" accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values"></label>${actions(b("Map columns", "pc-load", ""), b("Get sample file", "pc-example"))}</div><p class="pc-hint">Choose UTF-8 CSV or tab-separated text with headers and up to 2,000 rows or 1.5 MB. New codes need a description. Use your own fictional entries.</p>`,
        )
      : panel(
          esc(file.filename),
          `<div class="pc-grid">${file.data.headers.map((h, i) => `<div>${select(`column_${i}`, h, [["", "Ignore this column"], ...Object.entries(model.fields)], columns[i], `data-column="${i}"`)}<small>${esc((file.data.lines.find((line) => line[i]?.trim())?.[i] || "No example").slice(0, 65))}</small></div>`).join("")}</div><div class="pc-grid">${select(
            "policy",
            "Existing codes",
            [
              ["new_only", "Keep existing versions"],
              ["import", "Revise from mapped fields"],
            ],
            v.policy,
          )}${checked("clear", "Clear category, medical code or timing when a mapped cell is empty", v.clear)}</div><p class="pc-hint">Only mapped columns are submitted. Empty values otherwise preserve existing details. Supply yes or no for hygiene and active. Each X or / in a timing pattern represents five minutes.</p>`,
          b("Change file", "pc-change"),
        );
    const bulk = panel(
      `${selected.size} selected`,
      `<div class="pc-selection">${[...selected.keys()].slice(0, 16).map(esc).join(" · ")}${selected.size > 16 ? ` · ${selected.size - 16} more` : ""}</div><div class="pc-grid">${select(
        "active",
        "Status",
        [
          ["", "Keep current"],
          ["activate", "Activate"],
          ["deactivate", "Deactivate"],
        ],
        v.active,
      )}${select(
        "hygiene",
        "Classification",
        [
          ["", "Keep current"],
          ["true", "Hygiene"],
          ["false", "Standard"],
        ],
        v.hygiene,
      )}
      <div>${checked("replace_category", "Set category", v.replace_category)}${field("category", "Category", "text", v.category, 'maxlength="100" ' + (v.replace_category ? "" : "disabled"))}</div>
      <div>${checked("replace_timing", "Set timing", v.replace_timing)}${field("pattern", "Timing pattern", "text", v.pattern, 'maxlength="288" ' + (v.replace_timing ? "" : "disabled"))}</div></div>
      <p class="pc-hint">Selecting Set with a blank value clears that setting. For timing use one X or / for each five-minute interval. Revisions affect future catalog selections.</p>`,
    );
    return (
      toolbar(
        title,
        "Review the proposed changes before publishing.",
        b("Cancel changes", "pc-home"),
      ) +
      `<form id="pc-editor">${isFile ? upload : bulk}${file || !isFile ? `<div class="pc-reason">${field("reason", "Reason for changes", "text", v.reason, 'required maxlength="2000"')}<button type="submit">Preview codes</button></div><div id="pc-errors" role="alert">${errors()}</div>` : ""}</form>`
    );
  }
  action("pc-change", () => {
    draft.file = null;
    draft.columns = [];
    draft.errors = [];
    render();
  });
  action("pc-load", async () => {
    const el = $("#pc-file"),
      before = draft,
      file = await window.enamelMigration.fileData(el, 2000);
    if (!el.isConnected || before !== draft) return;
    draft.file = file;
    draft.columns = file.data.headers.map(model.match);
    render();
  });
  function sync(e) {
    const el = e.target;
    if (!el.closest("#pc-editor") || !draft || !el.name) return;
    if (el.dataset.column !== undefined) {
      draft.columns[Number(el.dataset.column)] = el.value;
      return;
    }
    draft.form[el.name] = el.type === "checkbox" ? el.checked : el.value;
    if (el.name === "replace_category") $('#pc-editor [name="category"]').disabled = !el.checked;
    if (el.name === "replace_timing") $('#pc-editor [name="pattern"]').disabled = !el.checked;
  }
  document.addEventListener("input", sync);
  document.addEventListener("change", sync);
  function payload() {
    const { file, columns, form: v } = draft,
      reason = v.reason.trim();
    if (file) {
      const r = model.convert(file.data, columns, v.clear);
      draft.errors = r.errors;
      $("#pc-errors").innerHTML = errors();
      if (r.errors.length) {
        $("#pc-errors").scrollIntoView({ block: "nearest" });
        return;
      }
      return { reason, mode: v.policy, rows: r.rows };
    }
    const patch = {};
    if (v.active) patch.active = v.active === "activate";
    if (v.hygiene) patch.is_hygiene = v.hygiene === "true";
    if (v.replace_category) patch.category = v.category.trim();
    if (v.replace_timing) patch.time_pattern = v.pattern.trim().toUpperCase();
    if (!Object.keys(patch).length) throw Error("Choose at least one field to update.");
    return {
      mode: "selection",
      reason,
      rows: [...selected].map(([code, expected_version_id]) => ({
        code,
        expected_version_id,
        ...patch,
      })),
    };
  }
  document.addEventListener("submit", async (e) => {
    const form = e.target;
    if (form.id !== "pc-editor") return;
    e.preventDefault();
    if (!draft || !admin()) return;
    const submit = form.querySelector('[type="submit"]');
    if (!submit || submit.disabled) return;
    submit.disabled = true;
    notify("");
    try {
      const data = payload();
      if (!data) return;
      const r = await api("procedure-catalog/preview", { draft: data });
      if (!form.isConnected) return;
      if (JSON.stringify(data) !== JSON.stringify(payload()))
        throw Error("The editor changed while loading. Preview these codes again.");
      review = { data, r, filter: "", page: 0, key: requestId() };
      showCodes();
    } catch (err) {
      if (form.isConnected) {
        $("#pc-errors").innerHTML = notice(err.message);
        $("#pc-errors").scrollIntoView({ block: "nearest" });
      }
    } finally {
      submit.disabled = false;
    }
  });
  function desc(v) {
    return v
      ? `<strong>${esc(v.description)}</strong><small>${esc(v.category || "Uncategorized")} · ${v.active ? "Active" : "Inactive"} · ${v.is_hygiene ? "Hygiene" : "Standard"}</small><small>Mapping ${esc(v.medical_code || "—")} · Timing ${esc(v.time_pattern || "—")}</small>`
      : "—";
  }
  function reviewRows() {
    const { r, filter, page } = review,
      list = r.lines.filter((l) => !filter || l.action === filter),
      offset = page * rowsPerPage;
    return (
      (list.length
        ? table(
            ["Code", "Action", "Current", "Proposed"],
            list
              .slice(offset, offset + rowsPerPage)
              .map((l) =>
                row([
                  esc(l.code),
                  l.action === "deactivate"
                    ? '<span class="badge warm">Deactivate</span>'
                    : badge(labels[l.action]),
                  desc(l.before),
                  ["same", "skip"].includes(l.action) ? "Keep current" : desc(l.proposed),
                ]),
              ),
          )
        : `<div class="empty">No matching changes.</div>`) +
      paging(page, list.length, "pc-review-page")
    );
  }
  function affected(lines) {
    const updates = new Set(
      lines
        .filter((r) => r.previous_id && !["same", "skip"].includes(r.action))
        .map((r) => r.previous_id),
    );
    return rows("chart_buttons").filter(
      (b) => b.status === "active" && b.lines.some((line) => updates.has(line.catalog_version_id)),
    );
  }
  function reviewPage() {
    const { data, r, filter } = review;
    const count = (action) => r.lines.filter((l) => l.action === action).length;
    const warned = affected(r.lines);
    return (
      toolbar(
        "Review catalog changes",
        esc(data.reason),
        b("Edit changes", "pc-back") +
          b("Publish codes", "pc-publish", "", r.changes ? "" : "disabled"),
      ) +
      summary([
        ["New", count("add"), "New codes"],
        ["Revised", count("update") + count("reactivate"), `${count("reactivate")} reactivated`],
        ["Deactivate", r.deactivations, "Hidden from future selections"],
        ["Kept", count("same") + count("skip"), `${count("skip")} skipped`],
      ]) +
      (warned.length
        ? notice(
            `Update these chart buttons after publishing. They refer to older revisions and will be unavailable until updated. ${warned.map((b) => b.name).join(", ")}.`,
          )
        : "") +
      (r.changes ? "" : notice("There are no changes to publish.")) +
      panel(
        "Before and after",
        `<div class="pc-grid">${select("review_filter", "Show results", [["", "All actions"], ...Object.entries(labels).filter(([k]) => count(k))], filter, 'id="pc-review-filter"')}</div><div id="pc-changes">${reviewRows()}</div>`,
      )
    );
  }
  document.addEventListener("change", (e) => {
    if (e.target.id !== "pc-review-filter" || !review) return;
    review.filter = e.target.value;
    review.page = 0;
    $("#pc-changes").innerHTML = reviewRows();
  });
  action("pc-review-page", (step) => {
    review.page = Math.max(0, review.page + Number(step));
    $("#pc-changes").innerHTML = reviewRows();
    $("#pc-review-filter").scrollIntoView({ block: "center" });
  });
  action("pc-back", () => {
    review = null;
    showCodes();
  });
  action("pc-publish", () => {
    const state = review,
      { r, data, key } = state;
    const deactivating = !!r.deactivations;
    dialog(
      "Publish procedure codes",
      `<div class="wide"><p>${r.changes} revised or new. Existing procedures, scheduling patterns on booked visits and fees will stay as recorded.</p></div>${deactivating ? checked("deactivate", `Remove ${r.deactivations} from future catalog selection.`, false, "required") : ""}${confirm("I reviewed all proposed catalog changes.")}`,
      async (d) => {
        if (state !== review) throw Error("Open the current review again.");
        const saved = await api("procedure-catalog/publish", {
          request_id: key,
          draft: data,
          review: r.review,
          confirm: !!d.confirm,
          deactivate: !!d.deactivate,
        });
        if (state === review) {
          clear();
          info = `Published ${saved.changes} catalog ${saved.changes === 1 ? "change" : "changes"}.`;
          window.scrollTo(0, 0);
        }
      },
      "Confirm publication",
    );
  });
})();

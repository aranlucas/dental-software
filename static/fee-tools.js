"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    actions,
    action,
    go,
    dialog,
    confirm,
    notice,
    check,
    summary,
    facts,
    paper,
    records: rows,
    byId: get,
    select,
    requestId,
    download,
  } = workspace;
  const versions = () =>
    rows("fee_schedule_versions")
      .slice()
      .sort((a, b) => b.id - a.id);
  const version = (id) => get("fee_schedule_versions", id);
  const roots = () =>
    [...new Set(versions().map((v) => v.schedule_id))].map((id) =>
      versions().find((v) => v.schedule_id === id),
    );
  const kind = (v) => (v.purpose === "billed" ? "Billed" : "Allowed");
  const title = (v) => `${v.name} · ${kind(v)} · #${v.schedule_id} v${v.revision}`;
  const options = (list = versions()) => list.map((v) => [v.id, title(v)]);
  const writer = () => role("admin", "billing");
  const assignments = () => {
    const seen = new Set(),
      ids = [];
    for (const a of rows("billed_fee_assignments")
      .slice()
      .sort((a, b) => b.id - a.id)) {
      const key = a.scope + ":" + a.target_id;
      if (seen.has(key)) continue;
      seen.add(key);
      if (a.version_id) ids.push(a.version_id);
    }
    for (const p of rows("insurance_plans"))
      if (p.fee_schedule_version_id) ids.push(p.fee_schedule_version_id);
    return ids;
  };
  let draft = null,
    review = null,
    message = "",
    report = null;
  function reset() {
    draft = null;
    review = null;
    message = "";
    report = null;
  }
  window.addEventListener("enamel-logout", reset);
  window.addEventListener("pagehide", reset);
  const showTools = () => {
    feeScheduleView = null;
    go("Manage", "Fee tools");
  };
  section(
    "Manage",
    "Practice setup",
    "Fee tools",
    () =>
      `<div class="ft">${review ? preview() : draft ? editor() : report ? comparison() : home()}</div>`,
    () => role("admin", "billing", "read_only"),
  );
  action("ft-open", showTools);
  action("ft-home", () => {
    reset();
    showTools();
  });
  action("ft-assign", async () => {
    reset();
    go("Manage", "Practice setup");
    await act("fees-open");
  });
  function home() {
    const pinned = assignments(),
      latest = roots(),
      prior = pinned.filter((id) => !latest.some((v) => v.id === id));
    return (
      toolbar(
        "Fee tools",
        "Compare dated prices, import a price list or revise a published schedule.",
        b("Manage assignments", "ft-assign") + (writer() ? b("Import fees", "ft-import", "") : ""),
      ) +
      (message ? notice(message) : "") +
      summary([
        ["Billed", latest.filter((v) => kind(v) === "Billed").length, "Treatment pricing"],
        ["Allowed", latest.filter((v) => kind(v) === "Allowed").length, "Insurance estimates"],
        ["Assignments", pinned.length, "Pinned to a specific revision"],
        ["On older revisions", prior.length, "Review with each agreement"],
      ]) +
      (latest.length
        ? panel(
            "Current schedules",
            table(
              ["Schedule", "Prices", "Assigned", "Latest publication", ""],
              latest.map((v) => {
                const older = prior.filter(
                  (id) => version(id)?.schedule_id === v.schedule_id,
                ).length;
                return row([
                  `<strong>${esc(v.name)}</strong><small>${kind(v)} · #${v.schedule_id} v${v.revision}</small>`,
                  v.fees.length,
                  `${pinned.filter((id) => id === v.id).length}${older ? `<small>${older} on earlier prices</small>` : ""}`,
                  `${esc(date(v.created_at))}<small>${esc(v.actor?.name)} · ${esc(v.reason)}</small>`,
                  actions(
                    b("View", `ft-report:${v.id}`),
                    writer() ? b("Copy / adjust", `ft-copy:${v.id}`) : "",
                  ),
                ]);
              }),
            ),
            b(
              "Compare versions",
              `ft-report:${latest[0].id}:${latest[0].previous_id || latest[1]?.id || ""}`,
            ),
          )
        : `<div class="ft-welcome"><h3>Start a fee schedule</h3><p>Set billed fees for treatment or allowed fees for insurance estimates. Publish a revision first, then choose where to use it.</p>${actions(b("Get sample CSV", "ft-example"), b("Enter fees manually", "ft-assign"))}</div>`) +
      (versions().length
        ? panel(
            "Version library",
            `<div class="ft-layout">${select("ft-library", "Published version", options())}${actions(b("Open version", "ft-library"), b("Export CSV", "ft-export"), writer() ? b("Copy version", "ft-clone") : "")}</div>`,
          )
        : "") +
      notice(
        "Publishing keeps prior revisions, assigned prices, treatment, claims and ledger entries in place. Use Manage assignments to change which version applies.",
      )
    );
  }
  action("ft-example", () =>
    download(
      "fee-template",
      feeModel.csv([
        { code: "DEMO-EXAM", cents: 8500, effective_from: localDate(), effective_through: "" },
        { code: "DEMO-IMAGE", cents: 2500, effective_from: localDate(), effective_through: "" },
      ]),
      "csv",
    ),
  );
  const library = () => Number($('.ft [name="ft-library"]').value);
  action("ft-library", () => openReport(library()));
  action("ft-clone", () => start(library()));
  action("ft-export", (id) => {
    const v = version(id || library());
    return download(`prices-${v.schedule_id}-v${v.revision}`, feeModel.csv(v.fees), "csv");
  });
  function start(id) {
    if (!writer()) return;
    reset();
    const v = version(id);
    draft = {
      source: v || null,
      mode: v ? "version" : "import",
      file: null,
      values: {
        target: "",
        name: v ? `${v.name} copy` : "",
        purpose: v?.purpose || "billed",
        scope: v?.is_global ? "global" : "overrides",
        policy: "merge",
        period: "all",
        from: localDate(),
        through: "",
        as_of: localDate(),
        unit: "percent",
        amount: "0",
        round_to: 1,
        codes: "",
        reason: "",
      },
      mapping: [],
      errors: [],
    };
    showTools();
  }
  action("ft-copy", (id) => start(id));
  action("ft-import", () => start());
  function editor() {
    const d = draft,
      v = d.values,
      target = version(v.target),
      source = d.source;
    const tick = (key, label) => check(key, label, v[key] ? "checked" : "");
    const requiredDates = !source || v.period === "dated";
    const fields = d.file
      ? `<div class="migrate-map">${d.file.data.headers.map((label, i) => `<div>${select(`ft-col-${i}`, label, [["", "Ignore this column"], ...Object.entries(feeModel.fields)], d.mapping[i], `data-ft-column="${i}"`)}<small>${esc(d.file.data.lines.find((l) => l[i])?.[i]?.slice(0, 80) || "No value")}</small></div>`).join("")}</div>`
      : "";
    const ranges = requiredDates
      ? field(
          "from",
          source ? "New prices from" : "Default start date",
          "date",
          v.from,
          "required",
        ) + field("through", source ? "Through (optional)" : "Default end date", "date", v.through)
      : "";
    const upload = panel(
      d.file ? "Map fee columns" : "Choose a file",
      `<div class="ft-pad">${
        d.file
          ? `<p><b>${esc(d.file.filename)}</b> · ${d.file.data.lines.length} row${d.file.data.lines.length === 1 ? "" : "s"}. Select one price column. Only mapped values reach the review.</p>${fields}<div class="ft-layout">${ranges}${tick("skip_blank", "Skip blank prices")}</div><p>Dates in the file take priority. Empty date cells use the defaults. A zero price is explicit. Provider and pricing clinic accept exact names or local IDs.</p>`
          : `<p>Use fictional data. Select a UTF-8 CSV or tab file with headers, a procedure code and a price. Up to 2,000 rows or 1.5 MB.</p><div class="ft-layout"><label>Fee file<input type="file" id="ft-file" accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values"></label>${actions(b("Map columns", "ft-file", ""), b("Get sample CSV", "ft-example"))}</div>`
      }</div>`,
      d.file ? b("Change file", "ft-change") : "",
    );
    const fromSource = source
      ? panel(
          "Source prices",
          `<div class="ft-layout">${select("source_id", "Published version", options(), source.id)}${select(
            "period",
            "Price periods",
            [
              ["all", "Keep all dates"],
              ["dated", "Use prices on one date"],
            ],
            v.period,
          )}${requiredDates ? field("as_of", "Use fees on", "date", v.as_of, "required") : ""}${ranges}${field("codes", "Limit to codes (optional)", "text", v.codes, 'placeholder="DEMO-EXAM, DEMO-IMAGE"')}${tick("defaults_only", "Default prices only")}</div>`,
        )
      : upload;
    const destination = panel(
      "Destination",
      `<div class="ft-layout">${select("target", "Publish to", [["", "New schedule"], ...options(roots())], v.target)}
    ${field("name", "Schedule name", "text", v.name, 'required maxlength="200"')}
    ${
      target
        ? `<div><small>Purpose</small><strong>${kind(target)} · new revision ${target.revision + 1}</strong></div>`
        : select(
            "purpose",
            "Purpose",
            [
              ["billed", "Billed treatment prices"],
              ["allowed", "Insurance allowed fees"],
            ],
            v.purpose,
          )
    }
    ${
      v.purpose === "billed"
        ? select(
            "scope",
            "Pricing scope",
            [
              ["overrides", "Allow overrides"],
              ["global", "Global prices only"],
            ],
            v.scope,
          )
        : ""
    }
    ${
      target
        ? select(
            "policy",
            "When dates overlap",
            [
              ["merge", "Update only the supplied dates"],
              ["skip", "Skip a row that overlaps"],
              ["replace", "Replace entire schedule"],
            ],
            v.policy,
          )
        : ""
    }</div>` +
        (target
          ? notice(
              v.policy === "replace"
                ? "This revision will include only the incoming rows. Earlier assignments stay pinned."
                : v.policy === "skip"
                  ? "An incoming row is skipped in full if any day overlaps an existing price for the same code and scope."
                  : "Each incoming price replaces matching dates within its own provider and clinic scope. Existing prices outside those dates are preserved.",
            )
          : ""),
    );
    const adjustment = panel(
      "Price adjustment",
      `<div class="ft-layout">${select(
        "unit",
        "Adjustment type",
        [
          ["percent", "Percent"],
          ["dollars", "Fixed dollars"],
        ],
        v.unit,
      )}
    ${field("amount", v.unit === "percent" ? "Percent change" : "Dollar change", "text", v.amount, 'required inputmode="decimal"')}
    ${select(
      "round_to",
      "Round to nearest",
      [1, 5, 10, 25, 50, 100, 500, 1000].map((n) => [n, money(n)]),
      v.round_to,
    )}${tick("change_zero", "Include zero prices")}</div>
    <div class="ft-hint">Use a minus sign for a decrease. Zero keeps the original amount before rounding. Half increments round up.</div>`,
    );
    return (
      toolbar(
        source ? "Copy or adjust prices" : "Import fees",
        "Check all changes before publishing a revision.",
        b("Discard draft", "ft-home"),
      ) +
      `<form id="ft-form">${fromSource}${d.file || source ? destination + adjustment + `<div class="ft-source">${field("reason", "Source or reason", "text", v.reason, 'required maxlength="2000"')}<button type="submit">Review prices</button></div><div id="ft-errors" role="alert">${errorRows(d.errors)}</div>` : ""}</form>`
    );
  }
  function errorRows(list) {
    return list.length
      ? notice(
          `Correct ${list.length} row${list.length === 1 ? "" : "s"} and select the file again.`,
        ) +
          table(
            ["Row", "Code", "Problem"],
            list.map((r) => row([r.n, esc(r.code), esc(r.message)])),
          )
      : "";
  }
  action("ft-file", async () => {
    const s = draft,
      el = $("#ft-file"),
      file = await window.enamelMigration.fileData(el, 2000);
    if (s !== draft || !el.isConnected) return;
    draft.file = file;
    draft.mapping = file.data.headers.map(feeModel.match);
    render();
  });
  action("ft-change", () => {
    draft.file = null;
    draft.errors = [];
    render();
  });
  function edit(e) {
    if (!draft || !e.target.closest("#ft-form") || e.target.type === "file") return;
    const el = e.target,
      key = el.name,
      v = draft.values;
    if (el.dataset.ftColumn !== undefined) {
      draft.mapping[Number(el.dataset.ftColumn)] = el.value;
      return;
    }
    if (!key) return;
    v[key] = el.type === "checkbox" ? el.checked : el.value;
    if (
      !["source_id", "target", "unit", "policy", "period", "purpose"].includes(key) ||
      e.type !== "change"
    )
      return;
    if (key === "source_id") draft.source = version(v.source_id);
    if (key === "target" || key === "source_id") {
      const dest = version(v.target),
        fallback = dest || draft.source;
      v.name = dest?.name || (draft.source ? `${draft.source.name} copy` : "");
      v.purpose = fallback?.purpose || "billed";
      v.scope = fallback?.is_global ? "global" : "overrides";
      v.policy = "merge";
    }
    if (key === "unit") v.amount = "0";
    render();
    $(`#ft-form [name="${key}"]`)?.focus({ preventScroll: true });
  }
  document.addEventListener("input", edit);
  document.addEventListener("change", edit);
  function input() {
    const { values: v, file, mapping, source: s } = draft,
      a = feeModel.units(v.amount, true);
    let source,
      omitted = [];
    if (file) {
      const data = feeModel.rows(file.data, mapping, {
        providers: rows("providers"),
        clinics: rows("clinics"),
        from: v.from,
        through: v.through,
        skipBlank: v.skip_blank,
      });
      draft.errors = data.errors;
      $("#ft-errors").innerHTML = errorRows(data.errors);
      if (data.errors.length) {
        $("#ft-errors").scrollIntoView({ block: "nearest" });
        return null;
      }
      source = { kind: "import", rows: data.rows };
      omitted = data.omitted;
    } else {
      const dated = v.period === "dated";
      source = {
        kind: "version",
        version_id: s.id,
        as_of: dated ? v.as_of : "",
        effective_from: dated ? v.from : "",
        effective_through: dated ? v.through : "",
        defaults_only: !!v.defaults_only,
        codes: v.codes.split(/[\s,]+/).filter(Boolean),
      };
    }
    return {
      omitted,
      payload: {
        name: v.name.trim(),
        purpose: v.purpose,
        is_global: v.purpose === "allowed" || v.scope === "global",
        expected_version_id: Number(v.target) || null,
        policy: v.target ? v.policy : "merge",
        source,
        adjustment: {
          cents: v.unit === "dollars" ? a : 0,
          basis_points: v.unit === "percent" ? a : 0,
          round_to: Number(v.round_to),
          change_zero: !!v.change_zero,
        },
        reason: v.reason.trim(),
      },
    };
  }
  document.addEventListener("submit", async (e) => {
    if (e.target.id !== "ft-form" || !draft) return;
    e.preventDefault();
    const current = draft,
      el = e.target,
      button = el.querySelector('[type="submit"]');
    if (!button || button.disabled) return;
    button.disabled = true;
    notify("");
    try {
      const result = input();
      if (!result) return;
      const { payload, omitted } = result;
      const data = await api("insurance/fee-schedules/preview", { draft: payload });
      if (current !== draft || !el.isConnected) return;
      if (JSON.stringify(input()?.payload) !== JSON.stringify(payload))
        throw Error("The editor changed while loading. Review the new prices.");
      const prior = version(payload.expected_version_id);
      review = { payload, omitted, data, prior, key: requestId() };
      report = {
        a: prior,
        b: { ...data, purpose: payload.purpose, name: data.name },
        day: "",
        only: "Changed",
        search: "",
        page: 0,
        rows: feeModel.compare(prior?.fees || [], data.fees),
      };
      showTools();
    } catch (err) {
      if (el.isConnected) {
        $("#ft-errors").innerHTML = notice(err.message);
        $("#ft-errors").scrollIntoView({ block: "nearest" });
      }
    } finally {
      button.disabled = false;
    }
  });
  const formatPrice = (x) => (x === null ? "—" : money(x));
  const scope = (f) =>
    [
      f.provider_id ? get("providers", f.provider_id)?.name || `Provider #${f.provider_id}` : "",
      f.clinic_id ? get("clinics", f.clinic_id)?.name || `Clinic #${f.clinic_id}` : "",
    ]
      .filter(Boolean)
      .join(" · ") || "Default";
  const period = (r) =>
    `${r.effective_from}${r.effective_through === r.effective_from ? "" : ` – ${r.effective_through || "open"}`}`;
  const moneyChange = (r) => (r.diff === null ? "—" : (r.diff > 0 ? "+" : "") + money(r.diff));
  const filtered = () =>
    report.rows.filter(
      (r) =>
        (report.only === "All" ||
          (report.only === "Changed" ? r.change !== "Unchanged" : r.change === report.only)) &&
        (!report.search ||
          `${r.code} ${scope(r)}`.toLowerCase().includes(report.search.trim().toLowerCase())),
    );
  const tablePart = (items) =>
    items.length
      ? table(
          ["Code / scope", "Period", "Before", "After", "Difference", "Change"],
          items.map((r) =>
            row([
              `<strong>${esc(r.code)}</strong><small>${esc(scope(r))}</small>`,
              esc(period(r)),
              formatPrice(r.price),
              formatPrice(r.next),
              moneyChange(r),
              `<span class="ft-${r.change.toLowerCase()}">${esc(r.change)}</span>`,
            ]),
          ),
        )
      : `<div class="empty">No matching price periods. Try another date or filter.</div>`;
  function page() {
    const items = filtered(),
      offset = report.page * 50;
    return (
      tablePart(items.slice(offset, offset + 50)) +
      `<div class="ft-pages"><span>${items.length ? `${offset + 1}–${Math.min(items.length, offset + 50)} of ${items.length}` : "0"} price period${items.length === 1 ? "" : "s"}</span>${actions(b("Previous", "ft-page:-1", "secondary", offset ? "" : "disabled"), b("Next", "ft-page:1", "secondary", offset + 50 >= items.length ? "disabled" : ""))}</div>`
    );
  }
  function filters() {
    const count = (type) => report.rows.filter((r) => r.change === type).length;
    return (
      summary([
        ["Added", count("Added"), "New prices"],
        [
          "Changed",
          count("Increased") + count("Decreased"),
          `${count("Increased")} higher · ${count("Decreased")} lower`,
        ],
        ["Removed", count("Removed"), "No price for these dates"],
        ["Unchanged", count("Unchanged"), "Same price and scope"],
      ]) +
      panel(
        "Price periods",
        `<div class="ft-layout" id="ft-filters">${field("q", "Search code or scope", "search", report.search)}${select("only", "Changes", ["All", "Changed", "Added", "Increased", "Decreased", "Removed", "Unchanged"], report.only)}${actions(b("Export comparison", "ft-csv"), b("Print prices", "ft-print"))}</div><div id="ft-prices">${page()}</div>`,
      ) +
      notice(
        "Each row compares one code, pricing scope and date interval. A dash means no price for that exact scope. A zero means $0.00. These comparisons do not apply fallback pricing.",
      )
    );
  }
  document.addEventListener("input", (e) => {
    if (!report || !e.target.closest("#ft-filters")) return;
    if (e.target.name === "q") report.search = e.target.value;
    else report.only = e.target.value;
    report.page = 0;
    $("#ft-prices").innerHTML = page();
  });
  action("ft-page", (step) => {
    report.page += Number(step);
    $("#ft-prices").innerHTML = page();
    $("#ft-filters").scrollIntoView({ block: "start" });
  });
  function preview() {
    const { payload: p, omitted, data: r, prior } = review,
      a = p.adjustment;
    const skipped = r.skipped.length + omitted.length;
    return (
      toolbar(
        "Review prices",
        `${kind(p)} schedule · revision ${r.revision}`,
        b("Edit prices", "ft-back") + b("Publish revision", "ft-confirm", ""),
      ) +
      panel(
        esc(r.name),
        `<div class="ft-pad">${facts({ Previous: prior ? title(prior) : "New schedule", "New version": `${r.fees.length} dated fee${r.fees.length === 1 ? "" : "s"}`, Adjustment: a.cents ? money(a.cents) : `${a.basis_points / 100}%`, Rounding: money(a.round_to), Method: p.policy === "replace" ? "Replace all" : p.policy === "skip" ? "Skip overlaps" : "Update supplied dates", Skipped: skipped, "Source or reason": p.reason })}</div>`,
      ) +
      (skipped
        ? `<details class="ft-omitted"><summary>Skipped ${skipped} row${skipped === 1 ? "" : "s"}</summary>${table(["Code", "Reason", "Period / row"], [...r.skipped.map((f) => row([esc(f.code), "Overlapping dates", esc(period(f))])), ...omitted.map((f) => row([esc(f.code), "Blank price", f.n]))])}</details>`
        : "") +
      (report.rows.some((r) => r.change === "Removed")
        ? notice("This revision removes prices for some dates. Review Removed before publishing.")
        : "") +
      filters()
    );
  }
  action("ft-back", () => {
    review = null;
    report = null;
    showTools();
  });
  action("ft-confirm", () => {
    const active = review,
      { payload, data, prior, key } = active,
      replace = prior && payload.policy === "replace";
    const n = report.rows.filter((r) => r.change === "Removed").length;
    dialog(
      "Publish fee revision",
      `<div class="wide"><strong>${esc(data.name)} · revision ${data.revision}</strong><p>${data.fees.length} dated fee${data.fees.length === 1 ? "" : "s"} · ${n} removed period${n === 1 ? "" : "s"}. Current assignments and recorded charges will stay unchanged.</p></div>${replace ? check("replace", "Replace all prices in the new version, including omitted rows.", "required") : ""}${confirm("I reviewed the amounts, dates and pricing scope.")}`,
      async (d) => {
        if (active !== review) throw Error("Review the current prices again.");
        const saved = await api("insurance/fee-schedules/publish", {
          draft: payload,
          review: data.review,
          confirm: !!d.confirm,
          confirm_replace: !!d.replace,
          request_id: key,
        });
        if (active === review) {
          reset();
          message = `Published ${title(saved)}. Review assignments separately.`;
          window.scrollTo(0, 0);
        }
      },
      "Publish prices",
    );
  });
  function openReport(id, base = "") {
    reset();
    const a = version(base),
      v = version(id);
    report = {
      a,
      b: v,
      day: "",
      only: "All",
      search: "",
      page: 0,
      rows: feeModel.compare(a?.fees || [], v.fees),
    };
    showTools();
  }
  action("ft-report", openReport);
  function comparison() {
    const { a, b: v, day } = report;
    return (
      toolbar(
        "Compare fee schedules",
        "Compare two versions or inspect the full timeline for one.",
        b("All schedules", "ft-home") +
          b("Export version", `ft-export:${v.id}`) +
          (writer() ? b("Copy / adjust", `ft-copy:${v.id}`, "") : ""),
      ) +
      panel(
        "Choose prices",
        `<div class="ft-layout" id="ft-choose">${select("base", "Before", [["", "No baseline"], ...options()], a?.id || "")}${select("proposed", "After", options(), v.id)}${field("on", "Service day (optional)", "date", day)}${b("Compare", "ft-compare", "")}</div>`,
      ) +
      `<div class="ft-report-name"><h3>${esc(title(v))}</h3><p>${esc(a ? "Compared with " + title(a) : "No baseline")} · ${esc(day || "All dates")}</p><p>${esc(v.reason)} · ${esc(v.actor?.name)} · ${esc(date(v.created_at))}${v.bulk ? ` · ${v.bulk.source.kind === "version" ? "Copied from version #" + v.bulk.source.version_id : "Imported"} · ${v.bulk.skipped} skipped` : ""}</p></div>` +
      filters()
    );
  }
  action("ft-compare", () => {
    const base = version($('#ft-choose [name="base"]').value),
      target = version($('#ft-choose [name="proposed"]').value),
      day = $('#ft-choose [name="on"]').value;
    report = {
      a: base,
      b: target,
      day,
      only: "All",
      search: "",
      page: 0,
      rows: feeModel.compare(base?.fees || [], target.fees, day),
    };
    render();
  });
  function captions() {
    const { a, b, day } = report;
    return [
      a ? title(a) : "No baseline",
      review ? `${b.name} · draft v${b.revision}` : title(b),
      day || "All dates",
    ];
  }
  action("ft-csv", () => {
    const [before, after, day] = captions();
    return download(
      "fee-comparison",
      [
        [
          "Before version",
          "After version",
          "Service day",
          "Code",
          "Scope",
          "Provider ID",
          "Clinic ID",
          "From",
          "Through",
          "Before cents",
          "After cents",
          "Difference cents",
          "Change",
        ],
        ...filtered().map((r) => [
          before,
          after,
          day,
          r.code,
          scope(r),
          r.provider_id,
          r.clinic_id,
          r.effective_from,
          r.effective_through,
          r.price,
          r.next,
          r.diff,
          r.change,
        ]),
      ],
      "csv",
    );
  });
  action("ft-print", () =>
    paper(
      "Fee comparison",
      `<article><h2>${review ? "Proposed prices" : "Fee comparison"}</h2><p>${captions().map(esc).join(" → ")}</p><p>${esc(report.only)} · ${esc(report.search || "All codes and scopes")}</p>${tablePart(filtered())}</article>`,
    ),
  );
})();

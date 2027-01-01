"use strict";
(() => {
  const {
    role,
    records: rows,
    section,
    action,
    button: b,
    actions,
    dialog,
    confirm,
    download,
    notice,
    requestId,
    select,
    facts,
    summary,
    byId: get,
    go,
    paper,
  } = workspace;
  const model = migrationModel,
    admin = () => role("admin");
  let draft = null;
  const clear = () => {
    draft = null;
  };
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  const step = (caption, no) =>
    `<div class="migrate-steps" aria-label="Import steps">${["Select file", "Map fields", "Review matches", "Confirm"].map((n, i) => `<span ${i === no ? 'aria-current="step"' : ""}><b>${i + 1}</b>${esc(n)}</span>`).join("")}</div><h3>${esc(caption)}</h3>`;
  const fileBox = (fileId = "migration-file") =>
    `<label>Roster file<input type="file" id="${fileId}" accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values"></label>`;
  const sourceBox = (source = "") =>
    `<label>Source system<input id="migration-source" maxlength="64" placeholder="Example Practice" list="migration-sources" value="${esc(source)}"></label><datalist id="migration-sources">${[...new Set(rows("patient_source_ids").map((r) => r.source))].map((s) => `<option value="${esc(s)}"></option>`).join("")}</datalist>`;
  const history = () =>
    rows("patient_imports").length
      ? panel(
          "Completed imports",
          table(
            ["Source · completed by", "Date", "New", "Linked", "Prior", "Skipped", ""],
            rows("patient_imports")
              .slice()
              .reverse()
              .map((run) =>
                row([
                  `<strong>${esc(run.source)}</strong><br>${esc(run.recorded_by?.name)}`,
                  esc(date(run.created_at)),
                  run.counts.create,
                  run.counts.link,
                  run.counts.reuse,
                  run.counts.skip,
                  b("View import", `migration-history:${run.id}`),
                ]),
              ),
          ),
          b("Export ID map", "migration-map"),
        )
      : "";
  function start() {
    return `<div class="migrate-card">${step("Select a fictional patient roster", 0)}
 <p>Choose a CSV or tab-delimited file with a header and up to 500 rows. One source ID identifies one chart. Use the same system name for later imports.</p>
 <div class="migrate-entry">${sourceBox()}${fileBox()}${b("Map fields", "migration-load", "")}</div>
 <details><summary>File requirements</summary><p>Use UTF-8, dates like 1994-07-18, and a unique source ID per patient. Enter a full name or both first and last names. Leave the guarantor ID empty for a family head or enter the head’s own source ID. Dependents use the head’s source ID. Keep leading zeros. IDs ignore case.</p><p>Optional status values are active, inactive, prospective, archived and deceased. Text consent starts as unknown. This import never adds clinical details, credentials, payments or balances.</p></details></div>${history()}`;
  }
  function mapping() {
    const { data, source, filename } = draft;
    return `<div class="migrate-card">${step("Check where each column will go", 1)}<p>${esc(source)} · ${esc(filename)} · ${data.lines.length} row(s). Unmapped columns stay out of the import.</p>
    <div class="migrate-map">${data.headers.map((label, i) => `<div>${select(`dest_${i}`, label, [["", "Ignore this column"], ...Object.entries(model.fields)], draft.mapping[i], `data-map-col="${i}"`)}<small>${esc((data.lines.find((l) => l[i].trim())?.[i] || "No value").slice(0, 80))}</small></div>`).join("")}</div>
    ${actions(b("Check patients", "migration-scan", ""), b("Start over", "migration-start"))}</div>`;
  }
  function matches(r) {
    if (r.errors.length)
      return `<div class="migrate-error">${r.errors.map(esc).join("<br>")}</div>`;
    if (r.existing)
      return `<p><strong>Current link · #${r.existing.patient_id} ${esc(r.existing.name)}</strong> · ${esc(r.existing.dob || "No DOB")}<br>${r.existing.same_input ? "Same source row." : "Source details changed. Confirm this is the same person or skip. Existing details stay in place."}</p>`;
    let html = r.candidates
      .map(
        (p) =>
          `<p><strong>#${p.patient_id} ${esc(p.name)}</strong> · ${esc(p.dob || "No DOB")} · ${esc(p.status || "active")}<br>${esc(p.reasons.join(" · "))}</p>`,
      )
      .join("");
    if (r.peers.length)
      html += `<p>Also in this file · ${r.peers.map((p) => `${esc(p.name)} (${esc(p.external_id)}, ${p.same_name ? "similar name" : "shared contact"})`).join(", ")}</p>`;
    return html || "<p>New patient</p>";
  }
  function choices(r) {
    const opts = [["skip", "Skip this row"]];
    if (!r.errors.length) {
      if (r.existing) opts.unshift(["reuse", "Keep prior link"]);
      else
        opts.unshift(
          ["create", "Create separate chart"],
          ...r.candidates
            .filter((p) => p.can_link)
            .map((p) => [`link:${p.patient_id}`, `Link to #${p.patient_id} ${p.name}`]),
        );
      if (r.default === "review") opts.unshift(["review", "Choose a decision…"]);
    }
    return opts;
  }
  const matchedRow = (r) => {
    const i = r.index,
      decision = draft.choices[i],
      id = r.external_id;
    return `<section class="migrate-row" data-migration-index="${i}">
   <div><small>${esc(id)} · Row ${i + 2}</small><strong>${esc(r.name || "Invalid patient")}</strong><p>${esc(r.dob || "Birth date missing")}<br>${r.guarantor_id ? `Guarantor · ${esc(r.guarantor_id)} ${esc(r.parent_chart?.name || "")}` : "Family head"}</p><details><summary>Mapped fields</summary>${facts(Object.fromEntries(Object.entries(draft.plan.rows[i]).map(([k, v]) => [model.fields[k], v])))}</details></div>
   <div>${matches(r)}</div>
   <div>${select(`decision_${i}`, `Action for ${id}`, choices(r), decision.action, "data-migration-action")}
   ${r.default === "review" ? `<label>Reason for ${esc(id)}<input data-migration-reason maxlength="240" value="${esc(decision.reason)}" placeholder="How did you verify?" ${decision.action === "skip" ? "disabled" : ""}></label>` : ""}</div></section>`;
  };
  function metrics({ create, link, skip, reuse }) {
    return summary([
      ["New charts", create],
      ["Link existing", link],
      ["Prior links", reuse],
      ["Skip", skip],
    ]);
  }
  function counts() {
    const counts = { create: 0, skip: 0, link: 0, reuse: 0, review: 0 };
    for (const c of draft.choices) counts[c.action.split(":")[0]]++;
    return `${metrics(counts)}<p id="migration-remaining" role="status">${counts.review ? `${counts.review} decision(s) needed before preview` : "All rows have a decision"}</p>`;
  }
  function lineList() {
    const {
      report: { rows },
      page,
      filter,
    } = draft;
    const filtered = rows.filter(
      (r) =>
        filter === "all" ||
        (filter === "review" && r.default === "review") ||
        (filter === "errors" && r.errors.length),
    );
    return (
      filtered
        .slice(page * 20, page * 20 + 20)
        .map(matchedRow)
        .join("") +
      (filtered.length > 20
        ? actions(
            page > 0 ? b("Previous 20", "migration-page:-1") : "",
            `<span>Page ${page + 1} of ${Math.ceil(filtered.length / 20)}</span>`,
            (page + 1) * 20 < filtered.length ? b("Next 20", "migration-page:1") : "",
          )
        : "") +
      (filtered.length ? "" : notice("No rows match this filter."))
    );
  }
  function review() {
    return `<div class="migrate-card">${step(`${draft.report.source} · ${draft.report.rows.length} source rows`, 2)}
  <p>A shared contact or similar name needs review. Link to a chart only after checking the full name and birth date. Linking preserves the entire chart.</p>
  <div id="migration-totals">${counts()}</div>
  <div class="migrate-tools">${select(
    "filter",
    "View rows",
    [
      ["all", "All patients"],
      ["review", "Possible matches"],
      ["errors", "File errors"],
    ],
    draft.filter,
    "id=migration-filter",
  )}${actions(b("Edit mapping", "migration-edit"), b("Export review", "migration-report"), b("Preview import", "migration-preview", ""))}</div>
  <div id="migration-rows">${lineList()}</div>${actions(b("Start over", "migration-start"))}</div>`;
  }
  function draw() {
    return `<div class="migration">${toolbar("Patient import", "Create or link patient records and households from another system.", b("Download template", "migration-template"))}${!draft ? start() : draft.report ? review() : mapping()}</div>`;
  }
  section("Manage", "Practice setup", "Patient import", draw, admin);
  function refresh() {
    go("Manage", "Patient import");
  }
  action("migration-start", () => {
    clear();
    refresh();
  });
  action("migration-edit", () => {
    draft.report = null;
    refresh();
  });
  action("migration-template", () =>
    download(
      "patient-template",
      [
        Object.keys(model.fields),
        ...[
          {
            external_id: "A001",
            first_name: "Finley",
            last_name: "Walsh",
            dob: "1984-04-18",
            address: "12 Sample Way",
            status: "active",
          },
          {
            external_id: "A002",
            guarantor_id: "A001",
            first_name: "Quinn",
            last_name: "Walsh",
            dob: "2015-09-21",
            status: "active",
          },
        ].map((p) => Object.keys(model.fields).map((k) => p[k] || "")),
      ],
      "csv",
    ),
  );
  async function fileData(input, limit = 500) {
    const file = input.files[0];
    if (!file || file.size > 1500000) throw Error("Select a CSV or tab file up to 1.5 MB.");
    const text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
    return { filename: file.name, data: model.parse(text, limit) };
  }
  action("migration-load", async () => {
    const input = $("#migration-file"),
      source = $("#migration-source").value.trim();
    if (!source) throw Error("Enter the source system name.");
    const { filename, data } = await fileData(input);
    if (!input.isConnected || !admin()) return;
    draft = { filename, data, source, mapping: data.headers.map(model.match) };
    refresh();
  });
  action("migration-scan", async () => {
    const box = $(".migrate-map"),
      plan = { source: draft.source, rows: model.rows(draft.data, draft.mapping) };
    const report = await api("migration/scan", plan);
    if (!box.isConnected || !admin()) return;
    draft = {
      ...draft,
      report,
      plan: { ...plan, digest: report.digest },
      choices: report.rows.map((r) => ({ action: r.default, reason: "" })),
      filter: "all",
      page: 0,
    };
    refresh();
  });
  action("migration-page", (n) => {
    draft.page += Number(n);
    $("#migration-rows").innerHTML = lineList();
    $(".migrate-tools").scrollIntoView({ block: "center" });
  });
  document.addEventListener("input", (ev) => {
    const el = ev.target;
    if (!draft || !el.closest(".migration")) return;
    if (el.matches("[data-map-col]")) draft.mapping[Number(el.dataset.mapCol)] = el.value;
    if (el.id === "migration-filter") {
      draft.filter = el.value;
      draft.page = 0;
      $("#migration-rows").innerHTML = lineList();
    }
    const card = el.closest("[data-migration-index]");
    if (!card) return;
    const entry = draft.choices[Number(card.dataset.migrationIndex)];
    if (el.matches("[data-migration-action]")) {
      entry.action = el.value;
      const reason = card.querySelector("[data-migration-reason]");
      if (reason) reason.disabled = el.value === "skip";
      $("#migration-totals").innerHTML = counts();
    }
    if (el.matches("[data-migration-reason]")) entry.reason = el.value.trim();
  });
  action("migration-preview", async () => {
    const box = $("#migration-rows");
    const decisions = draft.choices.map((item, i) => {
      const [action, id] = item.action.split(":"),
        r = draft.report.rows[i];
      if (
        action === "review" ||
        (r.default === "review" && action !== "skip" && item.reason.length < 3)
      )
        throw Error(`Choose an action and enter your reason for ${r.external_id}.`);
      return {
        action,
        ...(id ? { patient_id: Number(id) } : {}),
        reason: action === "skip" ? "" : item.reason,
      };
    });
    const plan = { ...draft.plan, decisions };
    const { review, digest } = await api("migration/preview", plan);
    if (!box.isConnected || !admin()) return;
    const request_id = requestId();
    dialog(
      "Confirm patient import",
      `<div class="wide migration">${step(review.source, 3)}${metrics(review.counts)}
    <p>${review.counts.dependents} dependent(s) · No new balances or treatment. Existing charts keep their current details.</p>
    ${table(
      ["Source ID", "Patient · action", "Guarantor"],
      review.lines.map((l) =>
        row([
          esc(l.external_id),
          `${esc(l.name)} · ${esc(l.action)} ${l.patient_id ? `#${l.patient_id}` : ""}`,
          esc(l.guarantor_id || "Self"),
        ]),
      ),
    )}</div>${confirm("I reviewed the matches and family links. All data is fictional.")}`,
      async () => {
        await api("migration/apply", { plan, digest, request_id, confirm: true });
        clear();
      },
      "Import patients",
      true,
    );
  });
  action("migration-report", () =>
    download(
      "patient-review",
      [
        ["Source", "ID", "Name", "Guarantor", "Action", "Issue", "Matches"],
        ...draft.report.rows.map((r) => [
          draft.report.source,
          r.external_id,
          r.name,
          r.guarantor_id,
          draft.choices[r.index].action,
          r.errors.join(" / "),
          r.candidates.map((c) => `#${c.patient_id} ${c.name}`).join(" / "),
        ]),
      ],
      "csv",
    ),
  );
  action("migration-map", () =>
    download(
      "patient-id-map",
      [
        ["Source", "Source patient ID", "Chart ID", "Patient", "Action", "Batch"],
        ...rows("patient_source_ids").map((l) => [
          l.source,
          l.external_id,
          l.patient_id,
          patient(l.patient_id)?.name,
          l.action,
          l.batch_id,
        ]),
      ],
      "csv",
    ),
  );
  action("migration-history", (id) => {
    const run = get("patient_imports", id);
    paper(
      "Patient import",
      `<article><h2>${esc(run.source)} · #${run.id}</h2><p>${esc(date(run.created_at))} · ${esc(run.recorded_by?.name)}</p>${metrics(run.counts)}
    ${table(
      ["Source", "Linked chart", "Action", "Review"],
      run.items.map((l) =>
        row([
          esc(l.external_id),
          `#${l.patient_id} ${esc(patient(l.patient_id)?.name)}`,
          esc(l.action),
          esc(l.reason || "—"),
        ]),
      ),
    )}</article>`,
    );
  });
  window.enamelMigration = Object.freeze({ sourceBox, fileData });
})();

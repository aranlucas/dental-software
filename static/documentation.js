"use strict";
(() => {
  const {
    section,
    button: b,
    action,
    role,
    remote,
    records: rows,
    dialog,
    requestId,
    download,
    select,
    confirm,
    actions,
    notice,
    check,
    paper,
    note,
  } = workspace;
  const title = "Clinical notes",
    path = "care/documentation/",
    m = documentationModel;
  const canRead = () => role("admin", "clinician", "read_only"),
    canAssign = () => role("admin", "clinician");
  const scopes = [
    ["care", "Completed care"],
    ["visit", "Visits"],
    ["service", "Procedures"],
    ["notes", "All notes"],
    ["unlinked", "Unlinked notes"],
  ];
  const periodChoices = [
    ["today", "Today"],
    ["week", "Last 7 days"],
    ["month", "Last 30 days"],
    ["year", "Year to date"],
    ["custom", "Custom dates"],
  ];
  const statusChoices = [
    ["open", "Needs action"],
    ["all", "Any status"],
    ...Object.entries(m.states),
  ];
  let data, dates, q, page, groupPage, result, chosen;
  const pageSize = 20,
    groupSize = 12;
  const period = () => ({ from: dates.from, through: dates.through });
  const chooseDates = (preset = "week") => {
    const through = localDate();
    return {
      from:
        preset === "year"
          ? through.slice(0, 4) + "-01-01"
          : dayOffset(through, preset === "month" ? -29 : preset === "week" ? -6 : 0),
      through,
      preset,
    };
  };
  function clear() {
    page = groupPage = 0;
    chosen = new Map();
    result = null;
  }
  function reset() {
    q = m.defaults();
    dates = null;
    data = null;
    clear();
  }
  reset();
  window.addEventListener("enamel-logout", reset);
  const req = () =>
    remote(
      path + "report",
      (d) => {
        data = d;
        clear();
        return `<div id="dn-view">${filters()}<div id="dn-results">${results()}</div></div>`;
      },
      period(),
    );
  function draw() {
    data = null;
    clear();
    dates ||= chooseDates();
    return `<div id="dn-panel">${toolbar(
      title,
      "Review documentation for completed visits and services. Check drafts and signatures separately.",
      actions(
        b("Note review", "jump:Inbox:0:Note review"),
        role("admin") ? b("Excluded codes", "dn-policy") : "",
        b("How it counts", "dn-method"),
      ),
    )}
 <div class="dn-filters" id="dn-period">
 ${select("preset", "Period", periodChoices, dates.preset)}
 ${field("from", "From", "date", dates.from, "required")}
 ${field("through", "Through", "date", dates.through, "required")}
 ${b("Run report", "dn-run", "")}</div>
 <div id="dn-response">${req()}</div></div>`;
  }
  section("Reports", "Practice reports", title, draw, canRead);
  const dateField = (k) => document.querySelector(`#dn-period [name="${k}"]`);
  function loadPeriod() {
    data = null;
    clear();
    q.focus = null;
    dates = {
      from: dateField("from").value,
      through: dateField("through").value,
      preset: dateField("preset").value,
    };
    $("#dn-response").innerHTML = req();
  }
  action("dn-run", loadPeriod);
  document.addEventListener("change", (e) => {
    const t = e.target;
    if (t.closest("#dn-period")) {
      if (t.name === "preset" && t.value !== "custom") {
        const next = chooseDates(t.value);
        dateField("from").value = next.from;
        dateField("through").value = next.through;
        loadPeriod();
        return;
      }
      dateField("preset").value = "custom";
      data = null;
      clear();
      $("#dn-response").innerHTML = notice("Run the report to apply these dates.");
      return;
    }
    if (t.closest("#dn-filters") && t.tagName === "SELECT") {
      q[t.name] = t.value;
      if (t.name === "scope") {
        q.status = "open";
        $("#dn-filters [name=status]").value = "open";
      }
      q.focus = null;
      clear();
      refresh();
      return;
    }
    if (t.matches("[data-dn-item]")) {
      const item = result.selected.find((x) => m.key(x) === t.dataset.dnItem);
      if (t.checked && chosen.size >= 50) {
        t.checked = false;
        notify("Assign up to 50 missing records at a time.");
        return;
      }
      if (t.checked) chosen.set(m.key(item), item);
      else chosen.delete(m.key(item));
      $("#dn-action").innerHTML = assignmentControls();
    }
  });
  document.addEventListener("input", (e) => {
    if (e.target.id !== "dn-search") return;
    q.search = e.target.value;
    q.focus = null;
    clear();
    refresh();
  });
  const options = (rows, label, key, attr) => {
    const choices = [...new Map(rows.map((r) => [String(key(r)), attr(r)]))].sort((a, b) =>
      a[1].localeCompare(b[1]),
    );
    return [["", label], ...choices];
  };
  function filters() {
    const items = [...data.care, ...data.notes];
    const people = options(
      data.notes.filter((r) => r.owner),
      "Anyone",
      (r) => r.owner.id,
      (r) => r.owner.name,
    );
    const providers = options(items, "All providers", m.provider, m.provider);
    const sites = options(items, "All offices", (r) => r.site?.id || "none", m.office);
    for (const [name, list] of [
      ["owner", people],
      ["site", sites],
      ["provider", providers],
    ])
      if (!list.some(([k]) => k === q[name])) q[name] = "";
    return `<div id="dn-filters" class="dn-filters">
 ${select("scope", "Records", scopes, q.scope)}
 ${select("provider", "Provider", providers, q.provider)}
 ${select("site", "Office", sites, q.site)}
 ${select("owner", "Assigned to", people, q.owner)}
 ${field("search", "Find", "search", q.search, 'id="dn-search" placeholder="Patient or code"')}
 ${select(
   "by",
   "Group by",
   [
     ["provider", "Provider"],
     ["site", "Office"],
   ],
   q.by,
 )}
 ${select("status", "Show records", statusChoices, q.status)}
 ${b("Clear filters", "dn-clear")}</div>`;
  }
  const refresh = () => {
    $("#dn-results").innerHTML = results();
  };
  action("dn-clear", () => {
    q = m.defaults();
    clear();
    $("#dn-filters").outerHTML = filters();
    refresh();
  });
  const statuses = () =>
    Object.keys(m.states).filter((k) => !result.noteView || !["missing", "excluded"].includes(k));
  const sectionName = () => (q.by === "site" ? "Office" : "Provider");
  function statusTable(print = false) {
    const list = print
      ? result.summary
      : result.summary.slice(groupPage * groupSize, (groupPage + 1) * groupSize);
    const labels = statuses();
    return table(
      [sectionName(), ...labels.map((s) => m.states[s]), "Total"],
      list.map((g, i) => {
        const focus = (status, value) =>
          print || !value
            ? String(value)
            : b(
                String(value),
                `dn-cell:${groupPage * groupSize + i}:${status}`,
                "dn-number",
                `aria-label="${esc(`${g.name} · ${m.states[status] || "All records"} · ${value}`)}"`,
              );
        return row([
          `<b>${esc(g.name)}</b>`,
          ...labels.map((k) => focus(k, g.counts[k])),
          focus("all", g.items.length),
        ]);
      }),
    );
  }
  function pager(section, start, total, limit) {
    return total > limit
      ? actions(
          start ? b("Previous", "dn-page:" + section + ":prev") : "",
          `<span>Page ${start + 1} of ${Math.ceil(total / limit)}</span>`,
          (start + 1) * limit < total ? b("Next", "dn-page:" + section + ":next") : "",
        )
      : "";
  }
  action("dn-page", (key, direction) => {
    const d = direction === "next" ? 1 : -1;
    if (key === "groups") groupPage += d;
    else page += d;
    refresh();
    document
      .getElementById(key === "groups" ? "dn-groups" : "dn-detail")
      ?.scrollIntoView({ block: "start" });
  });
  action("dn-cell", (i, s) => {
    q.focus = result.summary[+i].id;
    q.status = s;
    page = 0;
    chosen.clear();
    $("#dn-filters [name=status]").value = s;
    refresh();
    $("#dn-detail")?.scrollIntoView({ block: "start" });
  });
  action("dn-all", () => {
    q.focus = null;
    page = 0;
    chosen.clear();
    refresh();
  });
  const chooseTitle = (r) => `${m.recordName(r)} #${r.id}`;
  function recordLinks(r, printing = false) {
    const notes = result.noteView ? [r] : r.notes.map((i) => data.notes[i]);
    const links = notes.map((n) => {
      const owner = n.owner?.name || n.author?.name || "";
      const label = `${m.noteName(n)} #${n.id}`;
      const link =
        n.kind === "examinations"
          ? `jump:Chart:${n.patient_id}:Exams & health`
          : `pn-open:${n.patient_id}:${n.id}`;
      return `<div class="dn-link">${printing ? esc(label) : b(label, link)}<small>${esc(owner)}</small></div>`;
    });
    if (r.prior?.length) {
      const prior = r.prior
        .map((id) => (printing ? `#${id}` : b(`#${id}`, `pn-open:${r.patient_id}:${id}`)))
        .join(" ");
      links.push(`<small>Prior or other date</small>${prior}`);
    }
    if (!printing && !result.noteView)
      links.push(b("Chart", `jump:Chart:${r.patient_id}:Progress notes`));
    return links.join("") || "—";
  }
  function itemDetails(r) {
    return [
      r.kind === "visit" ? r.time.slice(11, 16) : "",
      r.tooth ? "Tooth " + r.tooth : "",
      r.missing ? `${r.missing} required answers` : "",
      r.empty ? "No wording yet" : "",
      r.changes ? "Review changed service" : "",
      r.linked !== undefined ? `${r.linked} completed links` : "",
    ]
      .filter(Boolean)
      .join(" · ");
  }
  function detailRows(list, print = false) {
    return table(
      ["Service date", "Patient", "Record", "Status", "Provider", "Documentation"],
      list.map((r) => {
        const choose =
          !print && canAssign() && r.status === "missing"
            ? `<input type="checkbox" aria-label="${esc(`Select ${chooseTitle(r)} for ${r.patient}`)}" data-dn-item="${m.key(r)}" ${chosen.has(m.key(r)) ? "checked" : ""}>`
            : "";
        const details = itemDetails(r);
        const n = result.noteView ? [] : r.notes.map((i) => data.notes[i]);
        const changed = n.some((item) => item.changes);
        return row([
          `<span class="dn-when">${choose}${esc(r.day)}</span>`,
          `<b>${esc(r.patient)}</b><small>Chart #${r.patient_id}</small>`,
          `${esc(chooseTitle(r))}${details ? `<small>${esc(details)}</small>` : ""}`,
          `<b class="dn-status dn-${r.status}">${esc(m.states[r.status])}</b>${changed ? "<small>Service changed</small>" : ""}`,
          `${esc(m.provider(r))}<small>${esc(m.office(r))}</small>`,
          recordLinks(r, print),
        ]);
      }),
    );
  }
  const assignedItems = () => [...chosen.values()];
  function assignmentControls() {
    if (!canAssign() || !result.selected.some((x) => x.status === "missing")) return "";
    return `<div class="dn-actions"><span>${chosen.size} selected</span>${actions(
      b("Select missing", "dn-select"),
      chosen.size
        ? b("Clear selection", "dn-clear-picks") + b("Assign drafts", "dn-assign", "")
        : "",
    )}</div>`;
  }
  action("dn-clear-picks", () => {
    chosen.clear();
    refresh();
  });
  action("dn-select", () => {
    const available = result.selected.filter((r) => r.status === "missing");
    for (const r of available) {
      if (chosen.size === 50) break;
      chosen.set(m.key(r), r);
    }
    if (available.length > 50)
      notify("Selected up to the 50-record limit. Review these records before assigning.");
    refresh();
  });
  function results() {
    result = m.derive(data, q);
    const { summary, selected, total, open, patients, focus } = result;
    const recordLabel = (result.noteView ? "note" : "completed record") + (total === 1 ? "" : "s");
    const description = `${total} ${recordLabel} · ${open} ${open === 1 ? "needs" : "need"} action for ${patients} ${patients === 1 ? "patient" : "patients"}`;
    const details = selected.slice(page * pageSize, (page + 1) * pageSize);
    const current = focus ? `${esc(focus)} · ` : "";
    return `<div id="dn-groups">${panel(
      description,
      summary.length
        ? statusTable() + pager("groups", groupPage, summary.length, groupSize)
        : `<div class="body muted">No matching ${recordLabel} for this period.</div>`,
      summary.length ? b("Export counts", "dn-csv") : "",
    )}</div>
 <div id="dn-detail">${panel(
   `${current}${selected.length} ${selected.length === 1 ? "record" : "records"} · ${esc(statusChoices.find((x) => x[0] === q.status)[1])}`,
   `<div id="dn-action">${assignmentControls()}</div>` +
     (details.length
       ? detailRows(details) + pager("items", page, selected.length, pageSize)
       : `<div class="body muted">No items match the selected status. Select any count above to view its records.</div>`),
   actions(
     focus ? b("All groups", "dn-all") : "",
     selected.length ? b("Print records", "dn-print") : "",
   ),
 )}</div>
 <p class="muted dn-help">Each completed visit and procedure counts once. A note can cover several records. Select All notes to count the individual notes, including additional drafts or second signatures. Exclusions affect missing procedure notes only.</p>`;
  }
  function checkReport() {
    const snapshot = JSON.stringify(data);
    const range = period();
    return async () => {
      const fresh = await api(path + "report", range);
      if (JSON.stringify(fresh) !== snapshot)
        throw Error("Documentation changed. Run the report again before printing or exporting.");
    };
  }
  action("dn-print", () => {
    const label = Object.fromEntries(scopes)[q.scope];
    const status = Object.fromEntries(statusChoices)[q.status];
    paper(
      "Clinical note review",
      `<article class="dn-sheet"><h2>Documentation review</h2><p>${esc([dates.from + " – " + dates.through, label, status, result.focus, q.provider, q.search ? `Search “${q.search}”` : "", result.selected.length + " records"].filter(Boolean).join(" · "))}</p>${detailRows(result.selected, true)}</article>`,
      "",
      checkReport(),
    );
  });
  action("dn-csv", async () => {
    const epoch = window.enamelSessionEpoch;
    const keys = statuses();
    const csv = [
      ["From", "Through", "Records", sectionName(), ...keys.map((k) => m.states[k]), "Total"],
      ...result.summary.map((g) => [
        dates.from,
        dates.through,
        Object.fromEntries(scopes)[q.scope],
        g.name,
        ...keys.map((k) => g.counts[k]),
        g.items.length,
      ]),
    ];
    await checkReport()();
    if (epoch === window.enamelSessionEpoch) await download("documentation-counts", csv, "csv");
  });
  action("dn-assign", () => {
    if (!canAssign() || !chosen.size || !data) return;
    const items = assignedItems();
    const grouped = m.groupCount(items, true);
    const versions = rows("progress_templates"),
      past = new Set(versions.map((t) => t.previous_id));
    const templates = versions
      .filter((t) => t.active && !past.has(t.id))
      .map((t) => [t.id, `${t.name} · v${t.version}`]);
    const ownerOptions = window.enamelClinicalLinks.owners();
    const rowsText = items
      .map(
        (r) =>
          `<li><b>${esc(r.patient)}</b> · #${r.patient_id} · ${esc(r.day)} · ${esc(m.provider(r))} · ${esc(chooseTitle(r))}</li>`,
      )
      .join("");
    const request = requestId();
    const targets = items.map(({ id, kind, digest }) => ({ id, kind, digest }));
    const range = period();
    dialog(
      "Assign missing documentation",
      note(
        "Create blank drafts for these completed records. The assigned clinician supplies the text, checks the linked records and signs each draft.",
      ) +
        select(
          "assignee_id",
          "Responsible clinician",
          ownerOptions,
          window.enamelStaff.id,
          "required",
        ) +
        select("template_id", "Note template", [["", "Free text"], ...templates]) +
        (grouped < items.length
          ? `<div class="wide">${check("group", `Group by linked visit and provider · ${grouped} drafts instead of ${items.length}`, "checked")}<small>Only matching visit links, patient, provider and service date are grouped.</small></div>`
          : "") +
        `<div class="wide"><b>${items.length} selected</b><ul class="dn-selected">${rowsText}</ul></div>` +
        confirm("I reviewed the patients, completed work and assignment."),
      async (d) => {
        await api(path + "assign", {
          period: range,
          items: targets,
          group: !!d.group,
          template_id: +d.template_id || null,
          assignee_id: +d.assignee_id,
          confirm: !!d.confirm,
          request_id: request,
        });
        q.status = "open";
        clear();
      },
      "Create drafts",
      true,
    );
  });
  action("dn-policy", () => {
    if (!role("admin")) return;
    const rules = rows("documentation_policies");
    const current = rules.at(-1);
    const id = requestId();
    dialog(
      "Excluded procedure codes",
      note(
        "Enter up to 100 practice codes, one per line. This reporting preference applies to all dates. It never hides existing notes, visits or signatures. Clear the list to include all codes.",
      ) +
        field("codes", "Excluded codes", "textarea", current?.codes.join("\n") || "", "rows=4") +
        field(
          "reason",
          "Reason for changing the report",
          "textarea",
          "",
          "required maxlength=500",
        ) +
        (rules.length
          ? `<details class="wide work-details"><summary>Earlier settings · ${rules.length}</summary>${rules
              .toReversed()
              .map(
                (r) =>
                  `<p><b>${esc(r.codes.join(", ") || "No codes")}</b><br>${esc(date(r.created_at))} · ${esc(r.recorded_by.name)} · ${esc(r.reason)}</p>`,
              )
              .join("")}</details>`
          : "") +
        confirm("I reviewed these reporting exclusions."),
      (d) =>
        api(path + "policy", {
          previous_id: current?.id ?? null,
          codes: d.codes.split(/\s+/).filter(Boolean),
          reason: d.reason,
          request_id: id,
          confirm: !!d.confirm,
        }),
      "Save exclusions",
      true,
    );
  });
  action("dn-method", () =>
    paper(
      "Documentation report",
      `<article><h2>Reading the report</h2>
 <p><strong>Completed care</strong> includes a row for every completed visit and procedure. Visit dates use the appointment day. Procedure dates use the day of completion in the local time zone. Visits use the room assignment on that day and procedures retain the office recorded at completion.</p>
 <p>A signed exam or progress note must link to the visit on the same patient and service day. For a procedure the note must name the completed service on its completion day. Earlier references to planned care and references from other dates appear separately. A matching date or provider alone is insufficient.</p>
 <p><strong>Incomplete</strong> includes blank drafts, unanswered required questions or linked services completed since drafting. <strong>Unsigned</strong> means draft wording is present and those checks passed. A signed note awaiting a second signature appears as <strong>Co-signature</strong>. Open the note to check current evidence before signing.</p>
 <p>One signed item covers the linked record for these counts. Otherwise a co-signature comes first, followed by an incomplete draft and then an unsigned one. <strong>All notes</strong> counts each note separately, including additional drafts. <strong>Unlinked notes</strong> shows notes with no matching completed record. Discarded drafts stay in the chart history.</p>
 <p>Group totals include every status. Select a count to inspect the details, or change Show records below the date fields. Export counts produces the full grouped table without patient names. Printing includes selected patient records. These are documentation checks and do not assess the clinical content.</p></article>`,
    ),
  );
})();

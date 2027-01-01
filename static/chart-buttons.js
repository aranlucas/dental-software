"use strict";
(() => {
  const {
    section,
    button: b,
    actions,
    role,
    action,
    go,
    dialog,
    confirm,
    check,
    byId: get,
    records: rows,
    paper,
    select,
    cents,
    notice,
    summary,
  } = workspace;
  const writer = () => role("admin", "clinician"),
    buttons = () => rows("chart_buttons"),
    byId = (id) => get("chart_buttons", id),
    model = chartButtonModel;
  const types = [
    "present",
    "missing",
    "unerupted",
    "implant",
    "caries",
    "restoration",
    "fracture",
    "other",
  ];
  const locationLabel = {
    mouth: "Once · whole mouth",
    tooth: "Per tooth · required",
    selection: "Use selection or whole mouth",
  };
  const lookup = () => currentProcedureCatalog();
  const problems = (s) => model.issues(s, lookup());
  let draft = null,
    filter = "active",
    q = "",
    info = "",
    returnToChart = false;
  function clear() {
    draft = null;
    filter = "active";
    q = "";
    info = "";
    returnToChart = false;
  }
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  function show() {
    go("Manage", "Chart buttons");
  }
  action("cb-open", () => {
    returnToChart = tab === "Chart";
    show();
  });
  action("cb-return", () => {
    if (!draft) returnToChart = false;
    go("Chart", "Quick chart");
  });
  function begin(v, copy = false) {
    if (!writer()) return;
    draft = {
      base: copy ? null : v,
      name: v ? v.name + (copy ? " copy" : "") : "",
      category: v?.category || "",
      favorite: v?.favorite || false,
      lines: structuredClone(v?.lines || []),
    };
    info = "";
    show();
  }

  function fromCatalog(items) {
    if (!role("admin")) return;
    if (draft) throw Error("Finish the current draft in Chart buttons first.");
    dialog(
      "Set button defaults",
      `<p class="wide">Set a planned fee for each selected code. Choose the default placement, then refine individual entries in the editor.</p>` +
        field("name", "Button name", "text", "", 'required maxlength="80"') +
        select("placement", "Where to apply", Object.entries(locationLabel), "selection") +
        items
          .map(
            (entry, i) =>
              `<label>${esc(entry.code)} fee ($)<input name="fee_${i}" required inputmode="decimal" aria-describedby="cb-choice-${i}"><small id="cb-choice-${i}">${esc(entry.description)}</small></label>`,
          )
          .join(""),
      (form) => {
        const lines = items.map((entry, i) => ({
          kind: "procedure",
          code: entry.code,
          description: entry.description,
          catalog_version_id: entry.id,
          priority: 1,
          status: "planned",
          fee_cents: cents(form[`fee_${i}`]),
          ...(form.placement !== "selection" ? { placement: form.placement } : {}),
        }));
        returnToChart = false;
        draft = {
          base: null,
          name: form.name.trim(),
          category:
            items.every((x) => x.category === items[0].category) && items[0].category?.length <= 60
              ? items[0].category
              : "",
          favorite: true,
          lines,
        };
        show();
        return { skipReload: true };
      },
      "Open editor",
      true,
    );
  }
  window.enamelChartButtons = Object.freeze({ fromCatalog });
  action("cb-fix", (id) => {
    returnToChart = tab === "Chart";
    begin(byId(id));
  });
  action("cb-new", () => begin(null));
  action("cb-copy", (id) => begin(byId(id), true));
  action("cb-cancel", () => {
    draft = null;
    show();
  });
  const label = (x) =>
    x.kind === "finding" ? `Finding · ${x.finding}` : `${x.code} · ${x.description}`;
  const status = (x) => (x.kind === "finding" ? "Finding" : `${x.status} · priority ${x.priority}`);
  const hint = (x) =>
    x.kind === "finding"
      ? ""
      : x.catalog_version_id
        ? `Catalog #${x.catalog_version_id}`
        : "Manual";
  function lineRows(lines, editing = false) {
    const stale = new Map(model.issues({ lines }, lookup()).map((r) => [r.i, r]));
    return table(
      ["Entry", "Placement", "Default", ...(editing ? [""] : [])],
      lines.map((l, i) => {
        const issue = stale.get(i),
          entry = issue?.entry,
          canUpdate = !!entry?.active;
        const problem = issue
          ? `<div class="cb-issue">${canUpdate ? `Updated entry · ${esc(entry.description)} · v${entry.revision}` : "Retired code. Replace or remove this entry."}${editing && canUpdate ? b("Use current code", `cb-current:${i}`) : ""}</div>`
          : "";
        return row([
          `<strong>${i + 1}. ${esc(label(l))}</strong><small>${esc(hint(l))}</small>${problem}`,
          locationLabel[model.placement(l)],
          l.kind === "finding"
            ? "—"
            : `${esc(status(l))}<small>${l.status === "planned" ? money(l.fee_cents) : "No fee"}</small>`,
          ...(editing
            ? [
                actions(
                  b(
                    "↑",
                    `cb-up:${i}`,
                    "secondary",
                    `aria-label="Move entry ${i + 1} up" ${i ? "" : "disabled"}`,
                  ),
                  b(
                    "↓",
                    `cb-down:${i}`,
                    "secondary",
                    `aria-label="Move entry ${i + 1} down" ${i + 1 < lines.length ? "" : "disabled"}`,
                  ),
                  b("Edit", `cb-line:${i}`),
                  b("Remove", `cb-remove:${i}`),
                ),
              ]
            : []),
        ]);
      }),
    );
  }
  function openButtons() {
    const catalog = lookup(),
      list = buttons();
    const source =
      filter === "archived"
        ? list.filter((s) => s.status === "archived")
        : model
            .shelf(list, "", filter === "favorites")
            .filter((s) => filter !== "stale" || model.issues(s, catalog).length);
    const shown = source.filter((s) =>
      [s.name, s.category, ...s.lines.map(label)]
        .join(" ")
        .toLowerCase()
        .includes(q.trim().toLowerCase()),
    );
    return shown.length
      ? table(
          ["Button", "Entries", "Revision", ""],
          shown.map((s) => {
            const issue = model.issues(s, catalog),
              active = s.status === "active";
            const editActions = writer()
              ? [
                  b(active ? "Edit" : "Restore", `cb-fix:${s.id}`),
                  b("Copy", `cb-copy:${s.id}`),
                  active ? b("Archive", `cb-archive:${s.id}`) : "",
                ]
              : [];
            return row([
              `<strong>${s.favorite ? "★ " : ""}${esc(s.name)}</strong><small>${esc(s.category || "Uncategorized")}</small>${issue.length ? `<span class="cb-flag">${issue.length} to update</span>` : ""}`,
              s.lines.map((l) => esc(label(l))).join("<br>"),
              `v${s.revision}<small>${esc(s.events?.at(-1)?.recorded_by?.name || s.recorded_by?.name)}</small>`,
              actions(b("History", `cb-history:${s.id}`), ...editActions),
            ]);
          }),
        )
      : notice("No chart buttons match this view.");
  }
  function library() {
    const catalog = lookup(),
      list = buttons().filter((s) => s.status === "active");
    return (
      toolbar(
        "Chart buttons",
        "Create reusable findings and procedures for Quick chart.",
        (returnToChart || current() ? b("Open Quick chart", "cb-return") : "") +
          (writer() ? b("New button", "cb-new", "") : ""),
      ) +
      (info ? notice(info) : "") +
      summary([
        ["Active", list.length, "Available to the team"],
        ["Favorites", list.filter((s) => s.favorite).length, "First on the shelf"],
        [
          "Need review",
          list.filter((s) => model.issues(s, catalog).length).length,
          "Catalog changed",
        ],
        ["Archived", buttons().length - list.length, "Kept for history"],
      ]) +
      panel(
        "Practice library",
        `<div class="cb-controls" id="cb-filter">${field("q", "Search buttons", "search", q, 'placeholder="Name, category or procedure"')}${select(
          "filter",
          "Show",
          [
            ["active", "Active"],
            ["favorites", "Favorites"],
            ["stale", "Needs review"],
            ["archived", "Archived"],
          ],
          filter,
        )}</div><div id="cb-directory">${openButtons()}</div>`,
      ) +
      notice(
        "Only practice defaults belong here. Keep personal information in the patient record. Applying a button adds entries to a draft for review.",
      )
    );
  }
  function editor() {
    const d = draft,
      base = d.base,
      restore = base?.status === "archived",
      bad = problems(d);
    const heading = restore ? "Restore button" : base ? "Edit button" : "New button";
    const total = (mode) =>
      d.lines
        .filter((l) => l.kind === "procedure" && model.placement(l) === mode)
        .reduce((n, l) => n + l.fee_cents, 0);
    return (
      toolbar(
        heading,
        "Set up to 12 entries. Place a finding above the procedures it should be linked to.",
        b("Cancel changes", "cb-cancel") +
          b(
            "Review button",
            "cb-review",
            "",
            "" + (!d.lines.length || bad.length ? "disabled" : ""),
          ),
      ) +
      panel(
        "Button details",
        `<div class="cb-controls" id="cb-identity">${field("name", "Button name", "text", d.name, 'required maxlength="80"')}${field("category", "Category", "text", d.category, 'maxlength="60"')}${check("favorite", "Practice favorite", d.favorite ? "checked" : "")}</div>`,
      ) +
      panel(
        `Entries · ${d.lines.length} of 12`,
        (bad.length
          ? notice(
              "Review every changed code. Adopting a current catalog entry keeps the button fee. Check amounts separately.",
            )
          : "") +
          (d.lines.length
            ? lineRows(d.lines, true)
            : `<div class="empty">Add a catalog code, a manual procedure or a finding.</div>`),
        actions(
          b("Add finding", "cb-finding", "secondary", d.lines.length >= 12 ? "disabled" : ""),
          b("Add procedure", "cb-procedure", "", d.lines.length >= 12 ? "disabled" : ""),
        ),
      ) +
      `<div class="cb-fees"><strong>Planned fees</strong><span>Whole mouth · ${money(total("mouth"))}</span><span>Per tooth · ${money(total("tooth"))}</span><span>Follows selection · ${money(total("selection"))}</span></div>` +
      notice(
        "Whole-mouth services are added once per use. Per-tooth entries require a selection and repeat for each selected tooth. Entries that follow the selection apply once when no teeth are selected.",
      )
    );
  }
  section(
    "Manage",
    "Practice setup",
    "Chart buttons",
    () => `<div class="cb">${draft ? editor() : library()}</div>`,
    () => writer() || role("read_only"),
  );
  function sync(e) {
    const el = e.target;
    if (!el.name) return;
    if (el.closest("#cb-filter")) {
      if (el.name === "filter") filter = el.value;
      else q = el.value;
      $("#cb-directory").innerHTML = openButtons();
      return;
    }
    if (draft && el.closest("#cb-identity"))
      draft[el.name] = el.type === "checkbox" ? el.checked : el.value;
  }
  document.addEventListener("input", sync);
  document.addEventListener("change", sync);
  const change = (ix, step) => {
    const i = Number(ix),
      lines = draft.lines;
    if (i + step < 0 || i + step >= lines.length) return;
    [lines[i], lines[i + step]] = [lines[i + step], lines[i]];
    render();
  };
  action("cb-up", (i) => change(i, -1));
  action("cb-down", (i) => change(i, 1));
  action("cb-remove", (i) => {
    draft.lines.splice(Number(i), 1);
    render();
  });
  action("cb-current", (i) => {
    const { entry } = problems(draft).find((r) => r.i === Number(i)) || {};
    if (!entry?.active) throw Error("Choose a different active code.");
    const line = draft.lines[Number(i)];
    Object.assign(line, {
      catalog_version_id: entry.id,
      code: entry.code,
      description: entry.description,
    });
    render();
  });
  function replace(line, index) {
    if (index == null) draft.lines.push(line);
    else draft.lines[index] = line;
    render();
    return { skipReload: true };
  }
  function finding(index) {
    const before = draft.lines[index];
    dialog(
      before ? "Edit finding" : "Add finding",
      select("finding", "Finding", types, before?.finding),
      (form) => replace({ kind: "finding", finding: form.finding }, index),
      "Save entry",
    );
  }
  function procedure(index) {
    const before = draft.lines[index],
      available = lookup().filter((v) => v.active),
      oldId = before?.catalog_version_id,
      outdated = !!oldId && !available.some((v) => v.id === oldId);
    const choices = [
      ...(outdated ? [["obsolete", "Choose a current entry…"]] : []),
      ["", "Manual code"],
      ...available.map((v) => [v.id, `${v.code} · ${v.description}`]),
    ];
    dialog(
      before ? "Edit procedure" : "Add procedure",
      select(
        "catalog",
        "Catalog entry",
        choices,
        outdated ? "obsolete" : oldId || "",
        'id="cb-catalog"',
      ) +
        select(
          "placement",
          "Where to apply",
          Object.entries(locationLabel),
          before?.placement || "selection",
        ) +
        field("code", "Procedure code", "text", before?.code || "", 'required maxlength="60"') +
        field(
          "description",
          "Description",
          "text",
          before?.description || "",
          'required maxlength="500"',
        ) +
        select(
          "status",
          "Status",
          ["planned", "existing", "referred"],
          before?.status || "planned",
          'id="cb-status"',
        ) +
        field(
          "fee",
          "Default fee ($)",
          "text",
          before ? (before.fee_cents / 100).toFixed(2) : "",
          'required inputmode="decimal"',
        ) +
        field("priority", "Priority", "number", before?.priority || 1, 'min="1" max="9" required') +
        `<p class="wide muted">A whole-mouth entry has no selected tooth or surface. Existing and referred procedures have no charge. Only planned entries have a proposed fee.</p>`,
      (d) => {
        if (d.catalog === "obsolete")
          throw Error("Choose an active catalog entry or explicitly select manual entry.");
        const item = {
          kind: "procedure",
          placement: d.placement,
          status: d.status,
          code: d.code.trim(),
          description: d.description.trim(),
          priority: Number(d.priority),
          fee_cents: d.status === "planned" ? cents(d.fee) : 0,
        };
        if (d.catalog) item.catalog_version_id = Number(d.catalog);
        if (!item.code || !item.description) throw Error("Enter a procedure code and description.");
        if (item.placement === "selection") delete item.placement;
        return replace(item, index);
      },
      "Save entry",
      true,
    );
    const form = $("#form").elements;
    function update() {
      const item = available.find((v) => v.id === Number(form.catalog.value));
      if (item) {
        form.code.value = item.code;
        form.description.value = item.description;
      }
      form.code.readOnly = !!item;
      form.description.readOnly = !!item;
      form.fee.disabled = form.status.value !== "planned";
    }
    form.catalog.addEventListener("change", update);
    form.status.addEventListener("change", update);
    update();
  }
  action("cb-finding", () => finding());
  action("cb-procedure", () => procedure());
  action("cb-line", (i) =>
    draft.lines[i].kind === "finding" ? finding(Number(i)) : procedure(Number(i)),
  );
  action("cb-review", () => {
    const s = draft,
      v = s.base,
      restore = v?.status === "archived";
    if (!s.name.trim()) throw Error("Name this button first.");
    if (!s.lines.length || s.lines.length > 12 || problems(s).length)
      throw Error("Review the entries and update any changed catalog codes.");
    const definition = {
      name: s.name.trim(),
      category: s.category.trim(),
      favorite: s.favorite,
      lines: s.lines,
    };
    dialog(
      restore ? "Restore chart button" : v ? "Review revision" : "Review chart button",
      `<div class="wide cb"><h3>${esc(s.name)}</h3><p>${esc(s.category || "Uncategorized")}${s.favorite ? " · Favorite" : ""} · ${s.lines.length} ${s.lines.length === 1 ? "entry" : "entries"}</p>${lineRows(s.lines)}</div>` +
        (v
          ? field("reason", "Reason for change", "textarea", "", 'required maxlength="2000"')
          : "") +
        confirm("These practice defaults contain no patient details or notes."),
      async (d) => {
        if (s !== draft) throw Error("This draft is no longer available.");
        const root = "care/chart-buttons";
        const saved = v
          ? await api(`${root}/${v.id}/revise`, {
              ...definition,
              revision: v.revision,
              reason: d.reason,
              restore,
            })
          : await api(root, definition);
        if (s === draft) {
          draft = null;
          filter = "active";
          q = "";
          info = `Saved ${saved.name} · revision ${saved.revision}.`;
          window.scrollTo(0, 0);
        }
      },
      restore ? "Restore button" : v ? "Save revision" : "Save button",
      true,
    );
  });
  action("cb-archive", (id) => {
    const v = byId(id),
      epoch = window.enamelSessionEpoch;
    dialog(
      "Archive chart button",
      `<p class="wide">${esc(v.name)} will be hidden in Quick chart. Entries already recorded and open drafts stay unchanged.</p>` +
        field("reason", "Reason for archiving", "textarea", "", 'required maxlength="2000"') +
        confirm("Remove this button from future selection."),
      async (d) => {
        await api(`care/chart-buttons/${id}/archive`, { revision: v.revision, reason: d.reason });
        if (epoch === window.enamelSessionEpoch) info = `Archived ${v.name}.`;
      },
      "Archive button",
    );
  });
  action("cb-history", (id) => {
    const v = byId(id);
    const events = (v.events || [])
      .slice()
      .reverse()
      .map(
        (e, i) =>
          `<section><h3>Revision ${v.revision - i} · ${e.restore ? "Restored" : e.status === "archived" ? "Archived" : "Edited"}</h3><p>${esc(date(e.recorded_at))} · ${esc(e.recorded_by?.name)} · ${esc(e.note)}</p>${e.before ? `<h4>Previous button · ${esc(e.before.name)} · ${esc(e.before.category || "Uncategorized")}${e.before.favorite ? " · Favorite" : ""}</h4>${lineRows(e.before.lines)}` : ""}</section>`,
      )
      .join("");
    paper(
      "Chart button history",
      `<article class="cb"><h2>${esc(v.name)}</h2><p>${esc(v.category || "Uncategorized")} · ${esc(v.status)} · revision ${v.revision}${v.favorite ? " · Favorite" : ""}</p>${lineRows(v.lines)}${events}<p>Created by ${esc(v.recorded_by?.name)} · ${esc(date(v.created_at))}</p></article>`,
    );
  });
})();

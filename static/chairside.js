"use strict";
(() => {
  const {
    role,
    records: rows,
    byId: get,
    action,
    section,
    go,
    button: b,
    actions,
    note,
    check,
    confirm,
    dialog,
    select,
    notice,
    paper,
    cents,
    requestId,
  } = workspace;
  const edit = () => role("clinician", "admin"),
    visible = () => edit() || role("read_only");
  const drafts = new Map();
  const blank = () => ({
    pid: patientId,
    type: defaultDentition() === "permanent" ? "permanent" : "primary",
    selected: new Map(),
    lines: [],
    day: localDate(),
    provider:
      related("appointments").find(
        (a) => a.start.startsWith(localDate()) && !["cancelled", "broken"].includes(a.status),
      )?.provider || "",
    category: "",
    request: requestId(),
  });
  const draft = () => {
    if (!drafts.has(patientId)) drafts.set(patientId, blank());
    return drafts.get(patientId);
  };
  const labels = {
    M: "Mesial",
    O: "Occlusal",
    D: "Distal",
    B: "Buccal",
    L: "Lingual",
    F: "Facial",
    I: "Incisal",
  };
  const codes = Object.keys(labels);
  const findingChoices = [
    "present",
    "missing",
    "unerupted",
    "implant",
    "caries",
    "restoration",
    "fracture",
    "other",
  ];
  const toList = () => [...draft().selected].map(([tooth, surfaces]) => ({ tooth, surfaces }));
  const part = ({ tooth, surfaces }) =>
    tooth
      ? `${window.enamelNotation?.report(tooth) || "#" + tooth}${surfaces ? " · " + surfaces : ""}`
      : "Whole mouth";
  const kind = (x) => (x.kind === "finding" ? x.finding : `${x.code} · ${x.description}`);
  const shorthand = (x) =>
    esc(kind(x)) + (x.status ? `<small>${esc(x.status)} · ${money(x.fee_cents)}</small>` : "");
  const buttons = () => rows("chart_buttons").filter((b) => b.status === "active");
  const versions = () =>
    [...new Map(rows("procedure_catalog_versions").map((v) => [v.code, v])).values()].filter(
      (c) => c.active,
    );
  function refresh(focus) {
    const view = $("#quick-chart");
    if (!view) return;
    const offset = view.querySelector(".qc-arches")?.scrollLeft || 0;
    view.outerHTML = sheet();
    const scroll = $("#quick-chart .qc-arches");
    if (scroll) scroll.scrollLeft = offset;
    if (focus)
      document.querySelector(`[data-work="${CSS.escape(focus)}"]`)?.focus({ preventScroll: true });
  }
  function toggle(number) {
    const picks = draft().selected;
    if (picks.has(number)) picks.delete(number);
    else picks.set(number, "");
  }
  function selection({ type }) {
    const selected = draft().selected;
    const cls = type === "primary" ? "primary" : "permanent";
    const teeth = (upper) => archSequence(type === "primary", upper);
    const tooth = (n) => {
      const info = toothInfo(n),
        r = toothRecord(n),
        chosen = selected.has(n),
        s = selected.get(n) || "";
      const center = ["incisor", "canine"].includes(info.kind) ? "I" : "O",
        outer = center === "O" ? "B" : "F";
      const parts = {
        top: info.upper ? outer : "L",
        bottom: info.upper ? "L" : outer,
        left: info.right ? "D" : "M",
        right: info.right ? "M" : "D",
        center,
      };
      const areas = {
        top: "M4 4 H40 L30 14 H14 Z",
        right: "M40 4 V40 L30 30 V14 Z",
        bottom: "M40 40 H4 L14 30 H30 Z",
        left: "M4 40 V4 L14 14 V30 Z",
        center: "M14 14 H30 V30 H14 Z",
      };
      const shape = Object.entries(parts)
        .map(
          ([pos, letter]) =>
            `<path d="${areas[pos]}" class="${s.includes(letter) ? "applied" : ""}"/>`,
        )
        .join("");
      const tooltip = [
        info.name,
        ...r.findings.map((f) => f.finding + " " + f.surfaces),
        ...r.procedures.map((p) => p.code + " " + p.status),
      ].join(" · ");
      return `<button type="button" class="qc-tooth${window.enamelNotation?.code(n).length > 2 ? " nt-wide" : ""}${r.state === "missing" ? " qc-missing" : ""}" data-work="qc-tooth:${esc(n)}" aria-label="${esc(window.enamelNotation?.full(n) || "Tooth " + n)}" aria-description="${esc([tooltip, s].filter(Boolean).join(" · "))}" aria-pressed="${chosen}" title="${esc(tooltip + (window.enamelNotation?.summary(n) || ""))}"><span>${esc(window.enamelNotation?.code(n) || n)}</span><svg viewBox="0 0 44 44" aria-hidden="true">${shape}${r.state === "missing" ? '<path class="qc-cross" d="M4 4L40 40 M40 4L4 40"/>' : ""}</svg><small>${esc(s || "")}</small><i>${r.findings.length ? '<em class="observed"></em>' : ""}${r.planned ? '<em class="planned"></em>' : ""}${r.completed ? '<em class="done"></em>' : ""}</i></button>`;
    };
    return `<div class="qc-arches"><div class="qc-arch ${cls}" role="group" aria-label="Upper arch">${teeth(true).map(tooth).join("")}</div><div class="qc-mid"><span>Patient’s right</span><span>Patient’s left</span></div><div class="qc-arch ${cls}" role="group" aria-label="Lower arch">${teeth(false).map(tooth).join("")}</div></div>`;
  }
  function selectionPanel(q) {
    const resets = actions(
      b("Permanent", "qc-type:permanent", "secondary", `aria-pressed="${q.type === "permanent"}"`),
      b("Primary", "qc-type:primary", "secondary", `aria-pressed="${q.type === "primary"}"`),
      b("Additional teeth", "qc-additional"),
      b("Clear teeth", "qc-clear"),
    );
    const quick = [
      ["Upper right", "ur"],
      ["Upper left", "ul"],
      ["Lower right", "lr"],
      ["Lower left", "ll"],
      ["All visible", "all"],
    ]
      .map(([title, zone]) => b(title, "qc-zone:" + zone))
      .join("");
    const picks = toList();
    const surfaces = codes
      .map((code) =>
        b(
          code,
          `qc-surface:${code}`,
          "secondary",
          `aria-pressed="${!!picks.length && picks.every((p) => p.surfaces.includes(code))}" title="${labels[code]}" aria-label="${labels[code]}" ${!picks.length ? "disabled" : ""}`,
        ),
      )
      .join("");
    return panel(
      "Select teeth",
      `<div class="qc-pad">${window.enamelNotation?.controls(false) || ""}<div class="qc-pick">${quick}<span class="muted">Arrow keys move between teeth. Space selects. Type a surface to mark one tooth.</span></div>${selection(q)}<div class="qc-legend"><span><em class="observed"></em> Finding</span><span><em class="planned"></em> Open care</span><span><em class="done"></em> Completed or existing</span></div><div class="qc-line"><span>Surfaces</span>${surfaces}${b("Reset surfaces", "qc-surface:clear")}</div><div class="qc-picks"><b>${picks.length ? "Selected" : "No teeth selected"}</b>${picks.map((p) => b(part(p) + " ×", `qc-tooth:${p.tooth}`, "secondary", `aria-label="Remove tooth ${esc(p.tooth)}"`)).join("")}</div></div>`,
      resets,
    );
  }

  document.addEventListener("keydown", (event) => {
    const cell = event.target.closest(".qc-tooth");
    if (!cell || event.altKey || event.ctrlKey || event.metaKey || !edit()) return;
    const arch = cell.closest(".qc-arch"),
      row = [...arch.querySelectorAll(".qc-tooth")],
      i = row.indexOf(cell);
    const neighbor = (direction) =>
      arch.parentElement.querySelectorAll(".qc-arch")[direction].querySelectorAll(".qc-tooth")[i];
    const dest = {
      ArrowUp: neighbor(0),
      ArrowDown: neighbor(1),
      ArrowRight: row[i + 1],
      ArrowLeft: row[i - 1],
      Home: row[0],
      End: row.at(-1),
    }[event.key];
    const tooth = cell.dataset.work.split(":")[1],
      map = draft().selected;
    const code = event.key.toUpperCase();
    if (dest) {
      event.preventDefault();
      if (event.shiftKey) {
        const other = dest.dataset.work.split(":")[1];
        for (const t of [tooth, other]) if (!map.has(t)) map.set(t, "");
        refresh(dest.dataset.work);
        document.activeElement?.scrollIntoView({ block: "nearest", inline: "nearest" });
      } else dest.focus();
    } else if (codes.includes(code) || event.key === "Backspace") {
      event.preventDefault();
      if (event.repeat) return;
      const current = map.get(tooth) || "";
      map.set(
        tooth,
        event.key === "Backspace"
          ? ""
          : current.includes(code)
            ? current.replace(code, "")
            : current + code,
      );
      refresh(cell.dataset.work);
    }
  });
  action("qc-tooth", (tooth) => {
    toggle(tooth);
    refresh("qc-tooth:" + tooth);
  });
  action("qc-zone", (zone) => {
    const primary = draft().type === "primary",
      numbers = [...archSequence(primary, true), ...archSequence(primary, false)].filter((n) => {
        const t = toothInfo(n);
        return zone === "all" || zone === (t.upper ? "u" : "l") + (t.right ? "r" : "l");
      });
    const s = draft().selected;
    for (const n of numbers) if (!s.has(n)) s.set(n, "");
    refresh("qc-zone:" + zone);
  });
  action("qc-additional", () => {
    dialog(
      "Additional tooth",
      select("tooth", "Universal number", supernumeraryTeeth),
      (d) => {
        if (!draft().selected.has(d.tooth)) draft().selected.set(d.tooth, "");
        refresh();
        return { skipReload: true };
      },
      "Select tooth",
    );
  });
  action("qc-clear", () => {
    draft().selected.clear();
    refresh();
  });
  action("qc-type", (type) => {
    draft().type = type;
    refresh("qc-type:" + type);
  });
  action("qc-surface", (code) => {
    const selected = draft().selected;
    const remove = [...selected.values()].every((v) => v.includes(code));
    for (const [n, s] of selected)
      selected.set(
        n,
        code === "clear" ? "" : remove ? s.replace(code, "") : s.includes(code) ? s : s + code,
      );
    refresh("qc-surface:" + code);
  });
  function groupLink(item) {
    if (item.finding_id) return `Finding #${item.finding_id}`;
    if (item.finding_line != null) return `Draft finding ${item.finding_line + 1}`;
    return "";
  }
  function lineTable(list, editable = false) {
    return table(
      ["Line", "Area", "Chart entry", "Linked finding or note", ...(editable ? [""] : [])],
      list.map((v, i) =>
        row([
          i + 1,
          esc(part(v)),
          shorthand(v),
          esc(v.note || groupLink(v) || "—"),
          ...(editable ? [actions(b("Edit", `qc-edit:${i}`), b("Remove", `qc-remove:${i}`))] : []),
        ]),
      ),
    );
  }
  const ready = (id) => {
    const p = get("procedures", id);
    return (
      p?.patient_id === patientId &&
      ["planned", "accepted"].includes(p.status) &&
      !related("appointments").some(
        (a) =>
          !["completed", "cancelled", "broken"].includes(a.status) && a.procedure_ids?.includes(id),
      ) &&
      !related("appointment_queue").some(
        (q) => ["planned", "unscheduled"].includes(q.status) && q.procedure_ids.includes(id),
      ) &&
      !related("recalls").some(
        (r) => ["due", "scheduled"].includes(r.status) && r.procedure_ids.includes(id),
      )
    );
  };
  const pending = (s) =>
    s.entries.filter((e) => e.kind === "procedures" && ready(e.id)).map((e) => e.id);
  function recent() {
    const sessions = related("chart_sessions").toReversed();
    return sessions.length
      ? panel(
          "Saved groups",
          sessions
            .map((s, i) => {
              const ids = pending(s);
              return `<details class="work-details" ${i === 0 ? "open" : ""}><summary>${esc(s.observed_date)} · Group #${s.id} · ${s.entries.length} entries · ${esc(s.recorded_by?.name || "Staff")}</summary><div class="rcm-commands">${edit() && ids.length ? b(`Schedule ${ids.length} ${ids.length === 1 ? "procedure" : "procedures"}`, `qc-book:${s.id}`) : ""}${edit() && ids.length ? b("Attach to visit", `qc-attach:${s.id}`) : ""}${window.enamelNotes?.groupButton?.(s) || ""}${b("Print group", `qc-paper:${s.id}`)}</div>${savedTable(s)}</details>`;
            })
            .join(""),
        )
      : notice("Saved chart groups for this patient will appear here.");
  }
  function savedTable(s) {
    return table(
      ["Record", "Area", "At entry", "Linked finding"],
      s.entries.map((e, i) =>
        row([
          `${e.kind === "procedures" ? "Procedure" : "Finding"} #${e.id}`,
          esc(part(e)),
          shorthand(s.request.draft.lines[i]),
          e.finding_id ? `#${e.finding_id}` : esc(s.request.draft.lines[i].note || "—"),
        ]),
      ),
    );
  }
  function buttonShelf() {
    const set = buttons(),
      q = draft(),
      groups = [...new Set(set.map((s) => s.category).filter(Boolean))].sort();
    if (!groups.includes(q.category)) q.category = "";
    const favorites = set.filter((s) => s.favorite);
    if (!favorites.length) q.pinned = false;
    const active = chartButtonModel.shelf(set, q.category, q.pinned),
      catalog = currentProcedureCatalog();
    const controls = active
      .map((s) => {
        const problem = chartButtonModel.issues(s, catalog).length > 0;
        const text = (s.favorite ? "★ " : "") + s.name + (problem ? " · Update" : "");
        return b(
          text,
          problem ? "cb-fix:" + s.id : "qc-apply:" + s.id,
          "secondary" + (problem ? " cb-warning" : ""),
          'aria-label="' +
            esc(s.name + (problem ? " · Update" : "")) +
            '" title="' +
            esc(s.lines.map(kind).join(" · ")) +
            '"',
        );
      })
      .join("");
    return (
      '<div class="qc-shelf">' +
      (groups.length
        ? select(
            "qc-category",
            "Category",
            [["", "All categories"], ...groups],
            q.category,
            'id="qc-category"',
          )
        : "") +
      (favorites.length
        ? b("Favorites", "qc-pinned", "secondary", 'aria-pressed="' + !!q.pinned + '"')
        : "") +
      (controls ||
        '<span class="muted">' +
          (set.length
            ? "No buttons in this filter."
            : "Build reusable groups here or save entries from your draft.") +
          "</span>") +
      b("Manage buttons", "cb-open") +
      "</div>"
    );
  }
  action("qc-pinned", () => {
    draft().pinned = !draft().pinned;
    refresh("qc-pinned");
  });
  function sheet() {
    if (!current()) return notice("Select a patient to start charting.");
    const q = draft();
    const visibleProviders = rows("providers")
      .filter((v) => v.active !== false)
      .map((v) => v.name);
    const input = visibleProviders.length
      ? select("qc-provider", "Provider", [["", "Unassigned"], ...visibleProviders], q.provider)
      : field("qc-provider", "Provider", "text", q.provider);
    const total = q.lines.reduce((n, l) => n + (l.fee_cents || 0), 0);
    const alerts = current().medical_alerts,
      h = related("health_reviews").at(-1);
    return `<div id="quick-chart">${toolbar("Quick chart", esc(current().name) + " · Review changes before saving. A draft stays in this window until reload or sign-out.", actions(b("Full chart", "qc-full"), b("Treatment", "jump:Treatment:" + patientId + ":")))}
 ${alerts || h ? `<div class="qc-alert">${alerts ? `<strong>Medical alert · ${esc(alerts)}</strong>` : ""}${h ? `<span>Health review ${esc(h.reviewed_on)} · Allergies ${esc(h.allergies)}</span>` : ""}${b("Health record", "qc-health")}</div>` : ""}
 ${
   edit()
     ? selectionPanel(q) +
       panel(
         "Add to draft",
         `<div class="rcm-filters" id="qc-settings">${field("qc-day", "Observation date", "date", q.day, `max="${localDate()}" required`)}${input}${b("Add finding", "qc-finding", "")}${b("Add procedure", "qc-procedure", "")}</div>${buttonShelf()}`,
       ) +
       panel(
         `Draft · ${q.lines.length} entries · ${money(total)}`,
         q.lines.length
           ? lineTable(q.lines, true)
           : notice(
               "Select teeth and surfaces, then add a finding or procedure. For a whole-mouth procedure, leave teeth unselected.",
             ),
         q.lines.length
           ? actions(
               b("Save as button", "qc-favorite"),
               b("Clear draft", "qc-discard"),
               b("Review group", "qc-preview", ""),
             )
           : "",
       )
     : ""
 }${recent()}</div>`;
  }
  section("Chart", "Chart & history", "Quick chart", sheet, visible);
  action("qc-full", () => go("Chart"));
  action("qc-health", () => go("Chart", "Exams & health"));
  action("qc-from", (n, site) => {
    if (!edit()) return;
    const q = draft();
    const prior = q.selected.get(n) || "";
    q.selected.set(n, codes.includes(site) && !prior.includes(site) ? prior + site : prior);
    q.type = toothInfo(n).primary ? "primary" : "permanent";
    go("Chart", "Quick chart");
  });
  window.enamelChairside = {
    surface: (n, site) =>
      edit() && codes.includes(site)
        ? b("Chart " + labels[site].toLowerCase() + " surface", "qc-from:" + n + ":" + site)
        : "",
    tooth: (n) => (edit() ? b("Add to quick chart", `qc-from:${n}`) : ""),
  };
  document.addEventListener("input", ({ target }) => {
    if (target.name === "qc-day") draft().day = target.value;
    if (target.name === "qc-provider") draft().provider = target.value;
  });
  document.addEventListener("change", ({ target }) => {
    if (target.id === "qc-category") {
      draft().category = target.value;
      refresh();
    }
  });
  window.addEventListener("enamel-logout", () => drafts.clear());
  const chosen = (original) =>
    original ? [{ tooth: original.tooth, surfaces: original.surfaces }] : toList();
  const assertRoom = (count) => {
    if (draft().lines.length + count > 100)
      throw Error("Review and save up to 100 entries at a time.");
  };
  function stage(next, ix) {
    if (ix == null) {
      assertRoom(next.length);
      draft().lines.push(...next);
    } else draft().lines[ix] = next[0];
    draft().request = requestId();
    refresh();
    return { skipReload: true };
  }
  function hint(items) {
    return note("Targets · " + items.map(part).join(", "));
  }
  function editFinding(ix) {
    const old = draft().lines[ix],
      items = chosen(old);
    if (!items.length) throw Error("Select at least one tooth for a finding.");
    dialog(
      old ? "Edit finding" : "Add finding",
      hint(items) +
        select(
          "finding",
          "Finding",
          findingChoices.map((k) => [k, k.slice(0, 1).toUpperCase() + k.slice(1)]),
          old?.finding,
        ) +
        field("note", "Observation note", "textarea", old?.note, 'maxlength="2000"'),
      (v) =>
        stage(
          items.map((item) => ({
            ...item,
            kind: "finding",
            finding: v.finding,
            note: v.note.trim(),
          })),
          ix,
        ),
      old ? "Update draft" : "Add to draft",
    );
  }
  action("qc-finding", () => editFinding());
  function linkCandidates(tooth, ix = draft().lines.length) {
    const recent = draft()
      .lines.slice(0, ix)
      .flatMap((l, i) =>
        l.kind === "finding" && l.tooth === tooth
          ? [[`draft-${i}`, `Draft ${i + 1} · ${l.finding} ${l.surfaces}`]]
          : [],
      )
      .reverse();
    const previous = currentFindings()
      .filter((f) => f.tooth === tooth)
      .toReversed()
      .map((f) => [`saved-${f.id}`, `#${f.id} · ${f.finding} ${f.surfaces} · ${f.observed_date}`]);
    return [...recent, ...previous];
  }
  function linked(value) {
    if (!value) return {};
    const [key, id] = value.split("-");
    return key === "saved" ? { finding_id: +id } : { finding_line: +id };
  }
  function editProcedure(ix) {
    const old = draft().lines[ix],
      items = chosen(old);
    if (!items.length) items.push({ tooth: "", surfaces: "" });
    const catalog = versions(),
      showCatalog = catalog.length > 0 || !!old?.catalog_version_id;
    const itemLink = (target, i) => {
      const links = linkCandidates(target.tooth, ix);
      if (!links.length) return "";
      const current = old?.finding_id
        ? `saved-${old.finding_id}`
        : old?.finding_line != null
          ? `draft-${old.finding_line}`
          : "";
      return select(
        "link" + i,
        `Finding for #${target.tooth}`,
        [["", "No linked finding"], ...links],
        old ? current : links[0][0].startsWith("draft") ? links[0][0] : "",
      );
    };
    dialog(
      old ? "Edit procedure" : "Add procedure",
      hint(items) +
        (showCatalog
          ? select(
              "catalog",
              "Procedure catalog",
              [
                ["", "Enter manually"],
                ...catalog.map((c) => [c.id, `${c.code} · ${c.description}`]),
              ],
              old?.catalog_version_id,
              'id="qc-catalog"',
            )
          : "") +
        select(
          "status",
          "Procedure status",
          [
            ["planned", "Planned"],
            ["existing", "Existing"],
            ["referred", "Referred"],
          ],
          old?.status,
          'id="qc-status"',
        ) +
        field("code", "Procedure code", "text", old?.code, 'required maxlength="60"') +
        field("description", "Description", "text", old?.description, 'required maxlength="500"') +
        field(
          "fee",
          "Fee per procedure ($)",
          "number",
          old ? (old.fee_cents / 100).toFixed(2) : "",
          'required step="0.01" min="0" max="1000000"',
        ) +
        field(
          "priority",
          "Priority",
          "number",
          old?.priority || 1,
          'required step="1" min="1" max="9"',
        ) +
        items.map(itemLink).join("") +
        note(
          "Planned fees use the amount entered here. Existing and referred services have no fee. Review catalog timing or refresh prices in Treatment.",
        ),
      (d) => {
        const fee = d.status === "planned" ? cents(d.fee) : 0;
        if (!d.description.trim() || !d.code.trim()) throw Error("Enter the code and description.");
        return stage(
          items.map((target, i) => ({
            ...target,
            kind: "procedure",
            status: d.status,
            code: d.code.trim(),
            description: d.description.trim(),
            fee_cents: fee,
            priority: +d.priority,
            ...(d.catalog ? { catalog_version_id: +d.catalog } : {}),
            ...linked(d["link" + i]),
          })),
          ix,
        );
      },
      old ? "Update draft" : "Add to draft",
      true,
    );
    syncProcedure();
  }
  function syncProcedure() {
    const status = $("#qc-status");
    if (!status) return;
    const fee = $("#fields [name=fee]");
    fee.readOnly = status.value !== "planned";
    if (fee.readOnly) fee.value = "0.00";
    const v = get("procedure_catalog_versions", $("#qc-catalog")?.value);
    for (const key of ["code", "description"]) {
      const field = $("#fields [name=" + key + "]");
      field.readOnly = !!v;
      if (v) field.value = v[key];
    }
  }
  document.addEventListener("change", ({ target }) => {
    if (target.id === "qc-catalog" || target.id === "qc-status") syncProcedure();
  });
  action("qc-procedure", () => editProcedure());
  action("qc-edit", (ix) =>
    draft().lines[+ix].kind === "finding" ? editFinding(+ix) : editProcedure(+ix),
  );
  action("qc-remove", (ix) => {
    const q = draft();
    q.lines.splice(+ix, 1);
    for (const item of q.lines) {
      if (item.finding_line === +ix) delete item.finding_line;
      else if (item.finding_line > +ix) item.finding_line--;
    }
    q.request = requestId();
    refresh();
  });
  action("qc-discard", () =>
    dialog(
      "Clear draft",
      confirm(`Discard unsaved entries for ${current().name}?`),
      () => {
        drafts.delete(patientId);
        refresh();
        return { skipReload: true };
      },
      "Discard draft",
    ),
  );
  function pattern(lines) {
    const unique = new Map();
    for (const line of lines) {
      const { kind, status, code, description, priority, fee_cents, catalog_version_id, finding } =
        line;
      const entry =
        kind === "finding"
          ? { kind, finding }
          : { kind, status, code, description, fee_cents, priority, catalog_version_id };
      unique.set(JSON.stringify(entry), entry);
    }
    return [...unique.values()];
  }
  action("qc-favorite", () => {
    const lines = pattern(draft().lines);
    if (!lines.length || lines.length > 12)
      throw Error("Choose 1–12 different entries for a button.");
    dialog(
      "Save a practice button",
      note(
        "This button repeats each distinct entry once per selected tooth. Tooth numbers, surfaces, links and finding notes are omitted. Only include reusable procedure descriptions.",
      ) +
        field("name", "Button name", "text", "", "required maxlength=80") +
        field("category", "Category", "text", "", "maxlength=60") +
        `<div class="wide">${table(
          ["Defaults", "Type"],
          lines.map((s) => row([shorthand(s), esc(s.kind)])),
        )}</div>` +
        confirm("These defaults contain no patient information."),
      (d) => api("care/chart-buttons", { name: d.name, category: d.category, lines }),
      "Save button",
    );
  });
  action("qc-apply", async (id) => {
    const group = get("chart_buttons", id);
    if (!group || group.status !== "active") throw Error("This button has been archived.");
    const q = draft(),
      items = toList(),
      epoch = window.enamelSessionEpoch,
      key = q.request;
    const result = await api("care/chart-buttons/" + id + "/use", { revision: group.revision });
    if (
      epoch !== window.enamelSessionEpoch ||
      tab !== "Chart" ||
      !$("#quick-chart") ||
      $("#dialog").open ||
      q.pid !== patientId ||
      draft() !== q
    )
      return;
    if (q.request !== key || JSON.stringify(items) !== JSON.stringify(toList()))
      throw Error("The selection changed. Apply the button again.");
    stage(chartButtonModel.expand(result.lines, items, q.lines.length));
  });
  function duplicateNotes(list) {
    return list.length
      ? note(
          list
            .map(
              (v) =>
                `Line ${v.index + 1} may repeat ${v.existing_id ? "record #" + v.existing_id : "line " + (v.other_line + 1)}.`,
            )
            .join(" "),
        ) +
          `<div class="wide">${check("duplicate", "I verified each repeated entry is intentional.", "required")}</div>`
      : "";
  }
  action("qc-preview", async () => {
    const q = draft(),
      epoch = window.enamelSessionEpoch;
    const payload = {
      patient_id: q.pid,
      observed_date: q.day,
      provider: q.provider,
      lines: structuredClone(q.lines),
    };
    const id = q.request;
    const review = await api("care/quick-chart/preview", payload);
    if (
      epoch !== window.enamelSessionEpoch ||
      patientId !== q.pid ||
      tab !== "Chart" ||
      !$("#quick-chart") ||
      $("#dialog").open
    )
      return;
    if (
      draft() !== q ||
      q.request !== id ||
      q.provider !== payload.provider ||
      q.day !== payload.observed_date
    )
      throw Error("This draft changed. Review it again.");
    const h = related("health_reviews").at(-1);
    const lists = window.enamelMedical?.snapshot(patientId);
    if (
      (h?.id ?? null) !== review.health_review_id ||
      (lists &&
        (lists.review_id !== review.medical_snapshot.review_id ||
          lists.entry_ids.join(",") !== review.medical_snapshot.entry_ids.join(",")))
    ) {
      await load();
      throw Error("Health history changed. Read the latest review and check the group again.");
    }
    const title = `${review.patient_name} · ${review.observed_date} · ${review.provider || "Unassigned provider"}`;
    dialog(
      "Review chart group",
      note(title) +
        (window.enamelMedical?.evidence(review.medical_snapshot) || "") +
        (review.medical_alerts ? note("Medical alert · " + review.medical_alerts) : "") +
        (h ? note(`Health review ${h.reviewed_on} · ${h.allergies}`) : "") +
        `<div class="wide">${lineTable(payload.lines)}<p><b>Planned fees · ${money(review.total_cents)}</b></p><p>No ledger entries are created when charting.</p></div>` +
        duplicateNotes(review.duplicates) +
        confirm("I verified the patient, findings, teeth, linked treatment and fees."),
      async (d) => {
        const result = await api("care/quick-chart", {
          draft: payload,
          request_id: id,
          expected: review,
          confirm: true,
          allow_duplicates: !!d.duplicate,
        });
        if (epoch === window.enamelSessionEpoch && drafts.get(q.pid) === q) drafts.delete(q.pid);
        return result;
      },
      "Save chart group",
      true,
    );
  });
  const session = (id) => related("chart_sessions").find((s) => s.id === +id);
  action("qc-paper", (id) => {
    const s = session(id);
    paper(
      "Chart group",
      `<article><h2>${esc(current().name)} · Group #${s.id}</h2><p>Observed ${esc(s.observed_date)} · ${esc(s.provider)} · Recorded by ${esc(s.recorded_by?.name)}</p>${savedTable(s)}<p>Planned fees at entry · ${money(s.total_cents)}</p></article>`,
    );
  });
  async function assign(s, a) {
    const ids = pending(s);
    if (!ids.length) throw Error("These procedures are already assigned or no longer open.");
    if (!a) day = localDate();
    await act(a ? `reschedule:${a.id}` : "appointment");
    if (!$("#dialog").open) return;
    const inputs = [...document.querySelectorAll('#fields [name="attached_procedure"]')];
    for (const el of inputs) if (ids.includes(+el.value)) el.checked = true;
    if (!a) {
      $("#fields [name=reason]").value = `Chart group #${s.id}`;
      if (s.provider) $("#fields [name=provider]").value = s.provider;
    }
    await procedureTimingSelectionChanged();
  }
  action("qc-book", (id) => assign(session(id)));
  action("qc-attach", (id) => {
    const s = session(id);
    const appointments = related("appointments")
      .filter(
        (a) =>
          !["completed", "broken", "cancelled"].includes(a.status) && !a.queue_id && !a.recall_id,
      )
      .sort((a, b) => a.start.localeCompare(b.start));
    if (!appointments.length)
      throw Error("No direct visit is open. Schedule a new visit for these procedures.");
    dialog(
      "Attach to an open visit",
      select(
        "visit",
        "Visit",
        appointments.map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.reason}`]),
      ) +
        note(
          "The visit editor will open with existing procedures and the remaining group selected. Save the visit after reviewing required time.",
        ),
      (d) => {
        const a = appointments.find((a) => a.id === +d.visit);
        const epoch = window.enamelSessionEpoch;
        $("#dialog").addEventListener(
          "close",
          () => {
            if (
              patientId === s.patient_id &&
              epoch === window.enamelSessionEpoch &&
              !$("#dialog").open
            )
              assign(s, a).catch(notify);
          },
          { once: true },
        );
        return { skipReload: true };
      },
      "Review visit",
    );
  });
})();

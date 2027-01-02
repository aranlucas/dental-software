"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    role,
    actions,
    dialog,
    remote,
    paper,
    download,
    check,
    notice,
    note,
    select,
    confirm,
    requestId,
    records: rows,
    byId: get,
  } = workspace;
  const admin = () => role("admin");
  const empty = () => ({ from: "", provider: "", room: "", site: "", span: "week" });
  let filters = empty(),
    last = null,
    seq = 0;
  window.addEventListener("enamel-logout", () => {
    filters = empty();
    last = null;
    seq++;
  });
  const office = () => window.enamelOffice;
  const allSites = () => [
    ["", "All offices"],
    ...rows("office_sites")
      .filter((s) => s.active)
      .map((s) => [s.id, s.name]),
  ];
  const tag = (r) => office().roomSite(r.operatory, r.date);
  const where = (r) => office().siteName(tag(r));
  const label = (d) =>
    new Date(d + "T12:00").toLocaleDateString([], {
      weekday: "short",
      month: "short",
      day: "numeric",
    });
  const unique = (values) =>
    [...new Set(values.filter(Boolean))].sort((a, b) => a.localeCompare(b));
  function choices() {
    const pool = [...rows("schedules"), ...rows("recurring_schedules")].filter(
      (r) => r.status === "active",
    );
    const opts = (kind, key, all) => [
      ["", all],
      ...unique([
        ...pool.map((r) => r[key]),
        ...rows(kind)
          .filter((r) => r.active)
          .map((r) => r.name),
      ]),
    ];
    return {
      p: opts("providers", "provider", "All providers"),
      r: opts("operatories", "operatory", "All rooms"),
    };
  }
  const isClosure = (x) => x.source_kind === "office_closures";
  const times = (x) =>
    `${x.start.slice(11, 16)}–${x.end.slice(0, 10) === x.start.slice(0, 10) ? x.end.slice(11, 16) : x.end.replace("T", " ")}`;
  const title = (x) => (isClosure(x) ? "Closed" : x.kind === "working" ? "Working" : "Block");
  const headers = ["Date", "Provider", "Office", "Room", "Hours", "Type", "Reason"];
  const values = (r) => [
    r.date,
    r.provider || "All",
    where(r),
    r.operatory,
    times(r),
    title(r),
    r.reason || "",
  ];
  const tabular = (data) =>
    table(
      headers,
      data.map((r) => row(values(r).map(esc))),
    );
  function schedule(d) {
    const filtered = d.entries.filter(
      (r) =>
        (!filters.room || r.operatory === filters.room) &&
        (!filters.site || String(tag(r)) === filters.site) &&
        (!filters.provider || isClosure(r) || r.provider === filters.provider),
    );
    last = { data: filtered, from: d.date_from, through: d.date_to };
    const actionsBar = actions(
      b("Print hours", "hours-print"),
      b("Export hours", "hours-download"),
    );
    const days = Array.from({ length: filters.span === "day" ? 1 : 7 }, (_, i) =>
      dayOffset(d.date_from, i),
    );
    const blocks = days
      .map((date) => {
        const list = filtered.filter((r) => r.date === date);
        const cards = list
          .map((r) => {
            const heading = isClosure(r) ? r.reason : `${r.provider} · ${title(r)}`;
            const control = isClosure(r)
              ? b("Closure details", `hours-closure:${r.source_id}:${r.occurrence}`)
              : admin() && r.source_kind === "recurring_schedules"
                ? b("Edit pattern", "hours-rule:" + r.source_id)
                : "";
            return `<div class="hours-tile ${r.kind}"><b>${esc(times(r))}</b><span>${esc(heading)}</span><small>${esc(where(r))} · ${esc(r.operatory)}</small>${r.reason && !isClosure(r) ? `<small>${esc(r.reason)}</small>` : ""}${control}</div>`;
          })
          .join("");
        return `<article><header><b>${esc(label(date))}</b><small>${esc(date)}</small></header>${cards || '<p class="muted">No hours</p>'}</article>`;
      })
      .join("");
    return panel(
      `Provider calendar · ${filtered.length} ${filtered.length === 1 ? "entry" : "entries"}`,
      `<div class="body hours-grid ${filters.span}">${blocks}</div>`,
      filtered.length ? actionsBar : "",
    );
  }
  action("hours-print", () => {
    if (last)
      paper(
        "Provider hours",
        `<article><h2>Provider hours</h2><p>${esc(last.from)} – ${esc(last.through)} · Practice clock</p>${tabular(last.data)}</article>`,
      );
  });
  action(
    "hours-download",
    () =>
      last && download("provider-hours-" + last.from, [headers, ...last.data.map(values)], "csv"),
  );
  action("hours-rule", (id) => act("recurring-edit:" + id));
  action("hours-closure", (id, n) => window.enamelClosures.review(id, n));
  function history() {
    if (!admin()) return "";
    const undone = new Map(rows("schedule_copy_reversals").map((r) => [r.copy_id, r]));
    const past = rows("schedule_copies").slice().reverse();
    if (!past.length) return "";
    const detail = past.map((r) => {
      const reversal = undone.get(r.id);
      const due = r.from >= localDate();
      return row([
        `<b>#${r.id} · ${esc(r.draft.source)}</b><small>${esc(r.draft.unit)} · ${r.draft.copies} ${r.draft.copies === 1 ? "copy" : "copies"}</small>`,
        `${esc(r.from)} – ${esc(r.through)}`,
        `${r.added} added · ${r.replaced} replaced · ${r.skipped} skipped<small>${esc(r.recorded_by.name)} · ${esc(r.reason)}</small>`,
        reversal
          ? `Undone<small>${esc(reversal.recorded_by.name)} · ${esc(reversal.reason)}</small>`
          : due
            ? b("Undo copy", "hours-undo:" + r.id)
            : "Published",
      ]);
    });
    return panel(
      "Publication history",
      table(["Source", "Target dates", "Hours and reason", ""], detail),
    );
  }
  function draw() {
    last = null;
    const from = filters.from || day || localDate();
    filters.from = from;
    const through = dayOffset(from, filters.span === "week" ? 6 : 0);
    const { p, r } = choices();
    return `<div id="hours-provider">${toolbar("Provider hours", "Review the provider calendar, working hours, blocks and office closures.", actions(admin() ? b("Add dated hours", "hours-dated") : "", admin() ? b("New weekly hours", "hours-weekly") : "", admin() ? b("Copy hours", "hours-copy", "") : ""))}
    <div class="panel body hours-filters">${field("hours_from", "Starting date", "date", from, "required min=1900-01-01 max=9998-12-24")}
    ${select(
      "hours_span",
      "Display",
      [
        ["day", "Day"],
        ["week", "Seven days"],
      ],
      filters.span,
    )}
    ${select("hours_site", "Office", allSites(), filters.site)}
    ${select("hours_provider", "Provider filter", p, filters.provider)}
    ${select("hours_room", "Room filter", r, filters.room)}
    ${actions(b("Previous", "hours-nav:prev"), b("Today", "hours-nav:today"), b("Next", "hours-nav:next"), b("Reset", "hours-nav:reset"))}</div>
    ${remote(`scheduling/calendar?date_from=${from}&date_to=${through}`, schedule)}
    ${history()}</div>`;
  }
  section("Manage", "Practice setup", "Provider hours", draw, () =>
    role("admin", "receptionist", "clinician", "read_only"),
  );
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (!el.closest("#hours-provider .hours-filters")) return;
    if (!el.reportValidity()) return;
    filters[el.name.slice("hours_".length)] = el.value;
    render();
  });
  action("hours-nav", (direction) => {
    if (direction === "reset") filters = empty();
    else {
      const n = filters.span === "week" ? 7 : 1;
      const next =
        direction === "today"
          ? localDate()
          : dayOffset(filters.from, direction === "prev" ? -n : n);
      if (next < "1900-01-01" || next > "9998-12-24")
        throw Error("Choose a supported calendar date.");
      filters.from = next;
    }
    render();
  });
  action("hours-dated", () => {
    day = filters.from;
    return act("setup-shift");
  });
  action("hours-weekly", () => {
    day = filters.from;
    return act("recurring-create");
  });
  action("hours-undo", (id) => {
    const r = get("schedule_copies", id),
      token = requestId();
    if (!r || !admin()) return;
    dialog(
      "Undo published hours",
      note(
        `Copy #${r.id} · ${r.from} – ${r.through}. Remove ${r.added} copied intervals and restore ${r.replaced} previous intervals. Later edits or visits that need these hours prevent this change.`,
      ) +
        field("reason", "Reason for undo", "textarea", "", "required maxlength=500") +
        confirm("I reviewed the dates and want to undo this entire copy."),
      async (d) => {
        const saved = await api("office/hours/undo", {
          copy_id: r.id,
          confirm: !!d.confirm,
          request_id: token,
          reason: d.reason,
        });
        filters.from = r.from;
        return saved;
      },
      "Undo published hours",
    );
  });
  const desc = (x) =>
    `${x.kind === "block" ? "Block" : "Working"} ${x.start_time}–${x.end_time}${x.reason ? " · " + x.reason : ""}`;
  const lines = (items, detail = false) =>
    items
      .map(
        (x) =>
          `<div>${esc((detail ? x.provider + " · " + x.operatory + " · " : "") + desc(x))}</div>`,
      )
      .join("");
  function breakdown(r) {
    return (
      `<div class="hours-impact"><b>${r.added} intervals to add · ${r.replaced} to replace · ${r.skipped.length} skips</b>
     <p>${esc(r.source)} – ${esc(r.source_end)} → ${esc(r.from)} – ${esc(r.through)}</p>
     <p>${r.patterns} weekly patterns · ${r.overlapping_days} assignments with overlaps</p></div>` +
      (r.skipped.length
        ? `<details class="hours-detail"><summary>Skipped dates (${r.skipped.length})</summary><div data-phone-rows>${table(
            ["Date", "Provider and room", "Why"],
            r.skipped.map((s) =>
              row([esc(s.date), `${esc(s.provider)} · ${esc(s.operatory)}`, esc(s.why)]),
            ),
          )}</div></details>`
        : "") +
      (r.dates.length
        ? `<details open class="hours-detail"><summary>Changes by date (${r.dates.length})</summary><div data-phone-rows>${table(
            ["Date", "Provider and room", "Hours to publish", "Review"],
            r.dates.map((x) =>
              row([
                `${esc(x.date)}<small>From ${esc(x.source)}</small>`,
                `${esc(x.provider)}<small>${esc(x.operatory)} · ${esc(office().siteName(x.site_id))}</small>`,
                lines(x.new),
                `${x.replaced.length ? "<b>Replaces</b>" + lines(x.replaced) : ""}${x.overlaps.length ? "<strong>Overlaps</strong>" + lines(x.overlaps, true) : ""}` ||
                  "—",
              ]),
            ),
          )}</div></details>`
        : "")
    );
  }
  function read(form) {
    const d = new FormData(form);
    return {
      source: d.get("source"),
      target: d.get("target"),
      unit: d.get("unit"),
      copies: Number(d.get("copies")),
      spacing: Number(d.get("spacing")),
      mode: d.get("mode"),
      provider: d.get("provider"),
      operatory: d.get("operatory"),
      site_id: Number(d.get("site_id")) || null,
      include_blocks: d.has("include_blocks"),
    };
  }
  action("hours-copy", () => {
    if (!admin()) return;
    const { p, r } = choices(),
      today = localDate(),
      source = filters.from || today;
    const target = dayOffset(source, filters.span === "week" ? 7 : 1);
    const first = target < today ? today : target;
    const body = `<div id="hours-pick" class="wide">
      ${note("Copy the actual hours on the source calendar, including exceptions. Closures and rooms that changed offices are skipped. Dates use the practice clock.")}
      ${select(
        "unit",
        "Copy period",
        [
          ["day", "One day"],
          ["week", "Seven days"],
        ],
        filters.span,
      )}
      ${field("source", "Copy from", "date", source, "required")}
      ${field("target", "First target date", "date", first, `required min="${today}"`)}
      ${field("copies", "Number of copies", "number", 1, "required min=1 max=52")}
      ${field("spacing", "Repeat every (days or weeks)", "number", 1, "required min=1 max=12")}
      ${select("site_id", "Source office", allSites(), filters.site)}
      ${select("provider", "Copy provider", p, filters.provider)}
      ${select("operatory", "Copy room", r, filters.room)}
      ${select("mode", "Existing hours", [
        ["fill", "Fill empty days"],
        ["replace", "Replace matching hours"],
      ])}
      ${check("include_blocks", "Include blockouts")}
      ${note("Replacement only changes the listed provider and room on days with source hours. Blockouts are preserved unless included. Visits and live holds must stay covered.")}
      <div class="wide actions"><button type="button" id="hours-check" class="secondary">Review copy</button></div>
    </div><div class="wide" id="hours-result" aria-live="polite"></div>`;
    const token = requestId(),
      epoch = window.enamelSessionEpoch;
    let stamp = "",
      bodyKey = "",
      reason = "";
    dialog(
      "Copy provider hours",
      body,
      async (d) => {
        if (!stamp || bodyKey !== JSON.stringify(read(form)))
          throw Error("Review this copy before publishing.");
        const result = await api("office/hours/apply", {
          request_id: token,
          draft: read(form),
          stamp,
          confirm: !!d.confirm,
          reason: d.reason,
          confirm_overlaps: !!d.overlaps,
          confirm_replace: !!d.replace,
        });
        filters = {
          from: result.from,
          span: result.draft.unit,
          site: result.draft.site_id ? String(result.draft.site_id) : "",
          provider: result.draft.provider,
          room: result.draft.operatory,
        };
        return result;
      },
      "Publish hours",
      true,
    );
    const submit = $("#form button[type=submit]"),
      root = $("#hours-result"),
      btn = $("#hours-check"),
      form = $("#form"),
      dialogEl = $("#dialog");
    function clear() {
      seq++;
      stamp = bodyKey = "";
      submit.disabled = true;
      btn.disabled = false;
      if (form.elements.reason) reason = form.elements.reason.value;
      $("#form-error").textContent = "";
      root.textContent = "";
    }
    clear();
    $("#hours-pick").oninput = clear;
    dialogEl.addEventListener(
      "close",
      () => {
        seq++;
        if (!dialogEl.open) submit.disabled = false;
      },
      { once: true },
    );
    btn.onclick = async () => {
      clear();
      if (!form.reportValidity()) return;
      const i = seq,
        data = read(form),
        current = () =>
          i === seq && epoch === window.enamelSessionEpoch && root.isConnected && dialogEl.open;
      btn.disabled = true;
      try {
        const v = await api("office/hours/review", data);
        if (!current()) return;
        root.innerHTML =
          breakdown(v) +
          (v.added
            ? field("reason", "Publication reason", "textarea", reason, "required maxlength=500") +
              (v.overlapping_days
                ? check(
                    "overlaps",
                    "I reviewed the overlapping provider and room assignments.",
                    "required",
                  )
                : "") +
              (v.replaced
                ? check("replace", "I reviewed the hours that will be replaced.", "required")
                : "") +
              confirm("I checked the copied dates and hours.")
            : notice("No hours can be added. Review the skipped dates or change the target."));
        if (v.added) {
          stamp = v.stamp;
          bodyKey = JSON.stringify(data);
          submit.disabled = false;
        }
        root.scrollIntoView({ block: "start" });
      } catch (e) {
        if (current()) root.innerHTML = notice(e.message);
      } finally {
        if (current()) btn.disabled = false;
      }
    };
  });
})();

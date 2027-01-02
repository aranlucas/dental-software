"use strict";
(() => {
  const {
    action,
    button: b,
    role,
    dialog,
    notice,
    note,
    facts,
    check,
    confirm,
    select,
    actions,
    go,
    remote,
    records: rows,
    byId: get,
    paper,
    requestId,
  } = workspace;
  const { hhmm, delta, days, slice, shift, lanes, move, snap } = window.enamelCalendarModel;
  const isBooker = () => role("admin", "clinician", "receptionist");
  const defaults = () => ({
    mode: "rooms",
    rooms: [],
    providers: [],
    step: 15,
    from: 8,
    through: 18,
    height: 120,
    color: "status",
    initials: false,
  });
  const layouts = () => rows("calendar_views").filter((v) => v.status === "active");
  const active = (a) => !["cancelled", "broken"].includes(a.status);
  const editable = (a) =>
    !!a &&
    isBooker() &&
    a.status === "scheduled" &&
    !a.arrived_at &&
    !a.seated_at &&
    !a.dismissed_at;
  const locationMatches = (a) => window.enamelOffice?.matches(a) ?? true;
  const title = (a) =>
    a.hold
      ? "Held"
      : a.status === "completed"
        ? "Completed"
        : a.dismissed_at
          ? "Dismissed"
          : a.seated_at
            ? "Seated"
            : a.arrived_at
              ? "Waiting"
              : a.confirmation === "confirmed"
                ? "Confirmed"
                : a.priority === "asap"
                  ? "ASAP"
                  : "Scheduled";
  const stamp = (s) => s.slice(0, 16).replace("T", " ");
  const span = (a) =>
    `${stamp(a.start)}–${a.end.slice(0, 10) === a.start.slice(0, 10) ? a.end.slice(11, 16) : stamp(a.end)}`;
  const uniq = (names) =>
    Array.from(new Set(names.filter(Boolean))).sort((a, b) =>
      a.localeCompare(b, undefined, { numeric: true }),
    );
  const reset = () => {
    layout = defaults();
    expanded = false;
    chosen = 0;
    viewId = 0;
    intent = "book";
    moving = dragging = null;
    previous = null;
  };
  let layout = defaults(),
    expanded = false,
    chosen = 0,
    viewId = 0,
    intent = "book",
    moving = null,
    dragging = null,
    previous = null,
    columns = [],
    hours = {},
    scroll = null,
    handled = 0;
  function patientLabel(a) {
    if (a.welcome) return "First visit";
    const name = patient(a.patient_id)?.name || "Unknown patient";
    return layout.initials
      ? name
          .split(/\s+/)
          .slice(0, 3)
          .map((p) => p[0])
          .join(" · ")
      : name;
  }
  const inScope = (a) =>
    locationMatches(a) &&
    (!layout.rooms.length || layout.rooms.includes(a.operatory)) &&
    (!layout.providers.length || layout.providers.some((p) => appointmentProviderMatches(a, p)));
  function recordsFor(dates, withHolds = true) {
    const visits = rows("appointments").filter(active);
    if (withHolds)
      visits.push(
        ...rows("first_visit_times")
          .filter((s) => s.expires * 1000 > Date.now())
          .map((s) => ({ ...s, hold: true, welcome: true })),
        ...rows("opening_offers")
          .filter((o) => window.enamelOpenings.live(o))
          .map((o) => ({ ...o.slot, id: o.id, hold: true })),
      );
    return visits.filter((a) => inScope(a) && dates.some((d) => slice(a, d)));
  }
  function options() {
    const available = (k) =>
      rows(k)
        .filter((x) => x.active !== false)
        .map((x) => x.name);
    const all = [
      ...rows("appointments"),
      ...rows("schedules"),
      ...rows("recurring_schedules"),
      ...rows("appointment_queue"),
    ];
    const catalog = (items, others) => uniq(items.length ? items : others);
    return {
      rooms: catalog(
        available("operatories"),
        all.map((a) => a.operatory),
      ),
      providers: catalog(
        available("providers"),
        all.flatMap((a) => [a.provider, a.secondary_provider]),
      ),
    };
  }
  function makeColumns(dates, visits, entries) {
    const { rooms, providers } = options(),
      mode = layout.mode,
      day = dates[0];
    const column = (label, resource, d, include, window) => {
      const list = visits
        .filter(include)
        .map((a) => slice(a, d))
        .filter(Boolean);
      const windows = entries
        .filter(window)
        .map((a) => slice(a, d))
        .filter(Boolean);
      return { label, resource, d, items: lanes(list), windows };
    };
    if (mode === "week")
      return dates.map((d) =>
        column(
          new Date(d + "T12:00").toLocaleDateString([], {
            weekday: "short",
            day: "numeric",
            month: "short",
          }),
          {},
          d,
          () => true,
          (a) => inScope(a),
        ),
      );
    if (mode === "providers") {
      const names = uniq([
        ...providers,
        ...visits.flatMap((a) => [a.provider, a.secondary_provider]),
      ]).filter((p) => !layout.providers.length || layout.providers.includes(p));
      return names.map((p) =>
        column(
          p,
          { provider: p },
          day,
          (a) => appointmentProviderMatches(a, p),
          (a) =>
            a.provider === p &&
            locationMatches(a) &&
            (!layout.rooms.length || layout.rooms.includes(a.operatory)),
        ),
      );
    }
    const names = uniq([...rooms, ...visits.map((a) => a.operatory)]).filter(
      (r) =>
        (!layout.rooms.length || layout.rooms.includes(r)) &&
        locationMatches({ operatory: r, start: day }),
    );
    return names.map((room) =>
      column(
        room,
        { operatory: room },
        day,
        (a) => a.operatory === room,
        (a) =>
          a.operatory === room &&
          (a.kind === "block" || !layout.providers.length || layout.providers.includes(a.provider)),
      ),
    );
  }
  const position = (from, to) =>
    `top:${(from - hours.start) * hours.scale}px;height:${Math.max(1, (to - from) * hours.scale)}px`;
  function color(a) {
    if (a.hold) return "held";
    if (
      layout.color === "type" &&
      ["teal", "blue", "gold", "rose", "violet", "slate"].includes(a.visit_type?.color)
    )
      return a.visit_type.color;
    if (layout.color === "provider")
      return ["teal", "blue", "gold", "violet", "rose", "slate"][
        Array.from(a.provider).reduce((n, c) => n + c.codePointAt(0), 0) % 6
      ];
    return (
      {
        Completed: "slate",
        Seated: "violet",
        Waiting: "gold",
        Confirmed: "teal",
        ASAP: "rose",
        Dismissed: "slate",
      }[title(a)] || "blue"
    );
  }
  function providerRails(a, column, start, end) {
    const roles = providerTimeRoles(a),
      duration = delta(a.end, a.start),
      anchor = delta(a.start, column.d + "T00:00");
    const bar = (name, pattern, secondary) => {
      if (!name || (column.resource.provider && column.resource.provider !== name)) return "";
      const spans = providerTimeSpans(pattern || "", duration);
      const marks = spans
        .map(([left, right]) => {
          const low = Math.max(start, left + anchor),
            high = Math.min(end, right + anchor);
          return high > low
            ? `<i style="top:${((low - start) / (end - start)) * 100}%;height:${((high - low) / (end - start)) * 100}%"></i>`
            : "";
        })
        .join("");
      return `<span class="cal-rail${secondary ? " secondary-rail" : ""}" title="${esc(name)}" aria-hidden="true">${marks}</span>`;
    };
    return bar(roles.treating, a.pattern, false) + bar(roles.visiting, a.pattern_secondary, true);
  }
  function card(t, column) {
    const { a } = t,
      start = Math.max(hours.start, t.start),
      end = Math.min(hours.end, t.end);
    if (start >= end) return "";
    const label = patientLabel(a),
      status = title(a),
      caption = `${hhmm(Math.floor(start))}–${hhmm(Math.ceil(end))} · ${label} · ${status}${layout.initials ? "" : " · " + a.reason} · ${a.provider} · ${a.operatory}`;
    const key = a.welcome
      ? "cal-welcome:" + a.id
      : a.hold
        ? "cal-held:" + a.id
        : "chair-open:" + a.id;
    const moveable = editable(a) && !a.hold;
    const height = (end - start) * hours.scale;
    const info = layout.initials
      ? status
      : a.hold
        ? "Reserved time"
        : a.visit_type?.name || a.reason;
    const subtitle =
      layout.mode === "rooms"
        ? a.provider
        : layout.mode === "week"
          ? `${a.provider} · ${a.operatory}`
          : a.operatory;
    return `<button type="button" class="chair-card cal-${color(a)}${height < 44 ? " cal-short" : ""}" ${moveable ? `data-card="${a.id}" draggable="true"` : ""} data-work="${key}" aria-pressed="${chosen === a.id && !a.hold}" aria-label="${esc(caption)}" title="${esc(caption)}" style="${position(start, end)};left:calc(${(100 * t.column) / t.total}% + 2px);width:calc(${100 / t.total}% - 4px)">
 ${providerRails(a, column, start, end)}
 <strong><time>${hhmm(Math.floor(start))}</time> ${esc(label)}</strong><span class="cal-info">${esc(info)}</span><small>${esc(subtitle)} · ${status}</small>
 </button>`;
  }
  function cell(c, i, m) {
    const label = layout.mode === "week" ? `${c.d}` : c.label;
    const pending = !!moving,
      write = isBooker();
    const action = pending
      ? "Move visit to"
      : intent === "book"
        ? "Start booking"
        : intent === "block"
          ? "Block time for"
          : "Find matches for";
    const blocked =
      layout.mode !== "week" &&
      c.windows.some((w) => w.a.kind === "block" && m >= w.start && m < w.end);
    const taken = layout.mode === "rooms" && c.items.some((w) => w.start <= m && w.end > m);
    const border = m % 60 === 0 ? "hour" : m % 30 === 0 ? "half" : "minor";
    const open = write && !taken && (!blocked || intent === "block");
    const content = `${pending ? "Move here" : intent === "book" ? "+ Book" : intent === "match" ? "Match" : "Block"} · ${hhmm(m)}`;
    const attrs = `class="chair-open ${border}${blocked ? " is-blocked" : ""}" data-min="${m}" data-col="${i}"`;
    return open
      ? `<button type="button" ${attrs} data-work="cal-cell:${i}:${m}" tabindex="-1" aria-label="${esc(`${action} ${label} at ${hhmm(m)}`)}"><span>${content}</span></button>`
      : `<div ${attrs} aria-hidden="true"></div>`;
  }
  function band(w, i, j) {
    const a = w.a,
      start = Math.max(hours.start, w.start),
      end = Math.min(hours.end, w.end);
    if (start >= end) return "";
    if (a.kind === "working") return `<div class="cal-work" style="${position(start, end)}"></div>`;
    return `<button type="button" class="cal-block${layout.mode === "week" ? " cal-stripe" : ""}" data-work="cal-window:${i}:${j}" style="${position(start, end)}" title="${esc(`${a.reason || "Blockout"} · ${a.provider} · ${a.operatory}`)}"><b>${hhmm(Math.floor(start))} · ${esc(a.reason || "Blocked")}</b></button>`;
  }
  function grid({ entries }, dates, visits) {
    columns = makeColumns(dates, visits, entries);
    if (!columns.length)
      return notice("No matching resources. Adjust the view or add providers and rooms in Manage.");
    const step = layout.step,
      scale = Math.max(layout.height / 60, 14 / step);
    hours = { start: layout.from * 60, end: layout.through * 60, scale };
    const times = Array.from(
      { length: (hours.end - hours.start) / step },
      (_, i) => hours.start + i * step,
    );
    const now = new Date(),
      minute = now.getHours() * 60 + now.getMinutes();
    const gridColumns = columns
      .map((c, i) => {
        const onDate = c.d === localDate(),
          inView = c.items.filter((t) => t.start < hours.end && t.end > hours.start);
        const itemCount = inView.filter((t) => !t.a.hold).length;
        const cards = inView.map((t) => card(t, c)).join("");
        return `<section class="cal-column ${layout.mode === "rooms" ? "chair-room" : ""}"><h3><span>${esc(c.label)}</span><small>${itemCount}</small></h3>
 <div class="cal-track" data-track="${i}">${c.windows.map((w, j) => band(w, i, j)).join("")}${times.map((t) => cell(c, i, t)).join("")}${cards}${onDate && minute >= hours.start && minute < hours.end ? `<div class="cal-now" style="top:${(minute - hours.start) * scale}px"></div>` : ""}</div></section>`;
      })
      .join("");
    const labels = times
      .map(
        (m) =>
          `<span class="${m % 60 ? "" : "hour"}">${m % 60 === 0 || (m % 30 === 0 && step >= 15) ? hhmm(m) : ""}</span>`,
      )
      .join("");
    const outside = visits.filter(
      (a) =>
        !dates.some((d) => {
          const t = slice(a, d);
          return t && t.start < hours.end && t.end > hours.start;
        }),
    );
    const hidden = outside.length
      ? `<div class="cal-hidden">${b(`Show all hours · ${outside.length} outside view`, "cal-extend")}</div>`
      : "";
    queueMicrotask(() => {
      const box = $("#chair-board");
      if (!box) return;
      const target = box.querySelector("button.chair-open");
      if (target) target.tabIndex = 0;
      if (scroll) {
        box.scrollLeft = scroll.x;
        box.scrollTop = scroll.y;
        scroll = null;
      }
      const current = box.querySelector('.chair-card[aria-pressed="true"]');
      if (current) {
        const top = current.offsetTop,
          bottom = top + current.offsetHeight;
        if (top < box.scrollTop || bottom > box.scrollTop + box.clientHeight - 50)
          box.scrollTop = Math.max(0, top - 32);
      }
    });
    return (
      hidden +
      `<div class="cal-legend"><span>Working hours</span><span>Blockout</span><span>Reserved</span><span>Provider time</span><small>${visits.filter((a) => !a.hold).length} visits · ${step} min steps</small></div>
 <div id="chair-board" class="chair-scroll" tabindex="0" role="region" aria-label="Appointment grid" style="--cal-cols:${columns.length};--cal-step:${step * scale}px;--cal-min:${layout.mode === "week" ? 126 : 215}px">
 <div class="cal-grid"><div class="cal-axis"><h3>Time</h3>${labels}</div>${gridColumns}</div></div>`
    );
  }
  function details(a) {
    if (!a) return "";
    return `<div class="cal-detail team-visit-detail"><div><strong>${esc(patientLabel(a))}</strong><p>${esc(span(a))} · ${esc(a.provider)} · ${esc(a.operatory)} · ${title(a)}</p>${layout.initials ? "" : `<p>${esc(a.reason)}</p>`}${providerTimeSummary(a)}</div>${actions(
      b("Open patient", `jump:Patients:${a.patient_id}:Overview`),
      window.enamelLabTracking?.appointment(a) || "",
      window.enamelInstrumentVisits?.button(a) || "",
      window.enamelCalls?.button(a) || "",
      window.enamelCallbacks?.button(a) || "",
      role("admin", "clinician", "read_only") ? b("Chart", `jump:Chart:${a.patient_id}`) : "",
      editable(a)
        ? b("Move or resize", `cal-edit:${a.id}`, "") + b("Pick up", `cal-pick:${a.id}`)
        : "",
      isBooker() && a.status !== "completed"
        ? btn("Reschedule", `reschedule:${a.id}`, "secondary")
        : "",
      role("admin", "receptionist", "billing", "clinician") && a.status !== "completed"
        ? b("Log contact", `contact:${a.patient_id}:${a.id}`)
        : "",
      b("Close", "chair-open:0"),
    )}</div>`;
  }
  function draw() {
    const dates = days(day, layout.mode === "week");
    const visits = recordsFor(dates);
    const current = visits.find((a) => !a.hold && a.id === chosen);
    const saved = layouts();
    const pending = moving
      ? `<div class="cal-detail">${notice(`Choose a cell for ${patientLabel(moving)} · ${delta(moving.end, moving.start)} min. Review before saving.`)}${b("Cancel move", "cal-drop")}</div>`
      : details(current);
    const undo = previous && !moving && isBooker() ? b("Review undo", "cal-undo") : "";
    return `<div class="calendar${expanded ? " cal-focus" : ""}">${toolbar("Chair view", layout.mode === "week" ? `${dates[0]} – ${dates[6]}` : new Date(day + "T12:00").toLocaleDateString([], { weekday: "long", month: "long", day: "numeric", year: "numeric" }), undo + b(expanded ? "Exit focus" : "Focus view", "cal-focus") + b("Print view", "cal-print") + b("View settings", "cal-settings") + (isBooker() ? btn("+ Appointment", "appointment") : ""))}
 <div class="cal-tools"><div class="actions">${b("‹", "cal-day:-1", "secondary", 'aria-label="Previous period"')}${b("Today", "cal-day:0")}${b("›", "cal-day:1", "secondary", 'aria-label="Next period"')}<input type="date" aria-label="Calendar date" id="cal-date" value="${day}"></div>
 <div class="actions">${saved.length ? select("cal-saved", "View", [["", "Custom"], ...saved.map((x) => [x.id, x.name])], viewId || "", 'id="cal-saved"') : ""}
 ${select(
   "cal-mode",
   "Columns",
   [
     ["rooms", "Rooms"],
     ["providers", "Providers"],
     ["week", "Week"],
   ],
   layout.mode,
   'id="cal-mode"',
 )}
 ${isBooker() && !moving ? select("cal-intent", "Empty cells", [["book", "Book visit"], ["match", "Fill opening"], ...(role("admin") ? [["block", "Add blockout"]] : [])], intent, 'id="cal-intent"') : ""}</div></div>
 ${pending}<div id="cal-live" role="status"></div>${remote("scheduling/calendar?" + new URLSearchParams({ date_from: dates[0], date_to: dates.at(-1) }), (response) => grid(response, dates, visits))}
 <p class="cal-help">${isBooker() ? "Drag a visit or choose Pick up, then select a time. Use arrow keys to navigate cells and Enter to select. " : ""}Availability is checked on save. Days use the practice's local clock.</p></div>`;
  }
  function remember() {
    const box = $("#chair-board");
    if (box) scroll = { x: box.scrollLeft, y: box.scrollTop };
  }
  function changeDate(value) {
    if (!value) return;
    day = value;
    chosen = 0;
    scroll = null;
    render();
  }
  function setLayout(next, id = 0) {
    layout = next;
    viewId = id;
    scroll = null;
    render();
  }

  function focusView() {
    remember();
    expanded = !expanded;
    render();
    window.scrollTo(0, 0);
    document.querySelector('[data-work="cal-focus"]')?.focus();
  }
  action("cal-focus", focusView);
  action("cal-day", (n) =>
    changeDate(+n ? dayOffset(day, +n * (layout.mode === "week" ? 7 : 1)) : localDate()),
  );
  action("cal-extend", () => setLayout({ ...layout, from: 0, through: 24 }));
  action("chair-open", (id) => {
    remember();
    chosen = Number(id);
    moving = null;
    render();
  });
  action("cal-welcome", (id) => {
    const h = get("first_visit_holds", id);
    if (h && role("admin", "receptionist")) window.enamelProspects.open(h.inquiry_id);
    else notify("This time is held for a first visit request.");
  });
  action("cal-held", () => {
    if (isBooker()) go("Schedule", "Fill openings");
    else notify("This time is reserved by a short-notice offer.");
  });
  action("cal-pick", (id) => {
    const a = get("appointments", id);
    if (!editable(a)) return;
    remember();
    moving = a;
    chosen = 0;
    render();
  });
  action("cal-drop", () => {
    remember();
    moving = dragging = null;
    render();
  });
  function openVisit(id, pid) {
    const a = get("appointments", id);
    if (a?.patient_id !== pid) throw Error("Refresh the appointment list.");
    day = a.start.slice(0, 10);
    reset();
    if (!locationMatches(a)) window.enamelOffice?.clearScope();
    chosen = a.id;
    const t = slice(a, day);
    if (t) {
      layout.from = Math.min(layout.from, Math.floor(t.start / 60));
      layout.through = Math.max(layout.through, Math.ceil(t.end / 60));
    }
    go("Schedule", active(a) ? "Chair view" : "Appointments", pid);
  }
  action("ov-day", (id) => openVisit(id, patientId));
  document.addEventListener("change", (e) => {
    const el = e.target;
    switch (el.id) {
      case "cal-date":
        if (
          el.value &&
          /^\d{4}-\d\d-\d\d$/.test(el.value) &&
          +el.value.slice(0, 4) >= 1900 &&
          +el.value.slice(0, 4) <= 9998
        )
          changeDate(el.value);
        else el.value = day;
        break;
      case "cal-mode":
        setLayout({ ...layout, mode: el.value });
        break;
      case "cal-intent":
        remember();
        intent = el.value;
        render();
        break;
      case "cal-saved": {
        const selected = get("calendar_views", el.value);
        if (selected?.status === "active") setLayout({ ...selected.layout }, selected.id);
        else setLayout(defaults());
        break;
      }
    }
  });
  action("cal-settings", () => {
    const { providers, rooms } = options();
    const picks = (kind, names) =>
      `<div class="wide cal-picks"><b>${kind === "rooms" ? "Rooms" : "Providers"}</b><div class="actions">${names.map((name, i) => check(`${kind}_${i}`, name, layout[kind].includes(name) ? "checked" : "")).join("") || "All resources"}</div></div>`;
    const numbers = Array.from({ length: 25 }, (_, i) => [i, hhmm(i * 60)]);
    const current = get("calendar_views", viewId),
      id = requestId();
    dialog(
      "Calendar view settings",
      select(
        "mode",
        "Group by",
        [
          ["rooms", "Room"],
          ["providers", "Provider"],
          ["week", "Day of week"],
        ],
        layout.mode,
      ) +
        select(
          "color",
          "Color by",
          [
            ["status", "Visit status"],
            ["type", "Visit type"],
            ["provider", "Provider"],
          ],
          layout.color,
        ) +
        select("from", "Start at", numbers.slice(0, -1), layout.from) +
        select("through", "End at", numbers.slice(1), layout.through) +
        select(
          "step",
          "Time step",
          [5, 10, 15, 30].map((n) => [n, n + " minutes"]),
          layout.step,
        ) +
        select(
          "height",
          "Row density",
          [
            [60, "Compact"],
            [90, "Standard"],
            [120, "Roomy"],
            [180, "Large"],
          ],
          layout.height,
        ) +
        `<div class="wide">${check("initials", "Use initials and hide visit reasons on cards and printouts", layout.initials ? "checked" : "")}</div>` +
        note(
          "Leave a resource group empty to include all. Selections within a group are combined.",
        ) +
        picks("rooms", rooms) +
        picks("providers", providers) +
        (role("admin")
          ? field("title", "Save as a shared view (optional)", "text", "", "maxlength=75") +
            note(
              "Use a general name without patient information. Saved views are shared with all staff.",
            ) +
            (current?.status === "active"
              ? `<div class="wide">${check("archive", `Archive shared view “${current.name}” for all staff`)}</div>`
              : "")
          : ""),
      async (d) => {
        const next = {
          mode: d.mode,
          step: +d.step,
          height: +d.height,
          from: +d.from,
          through: +d.through,
          color: d.color,
          initials: !!d.initials,
          rooms: rooms.filter((r, i) => d["rooms_" + i]),
          providers: providers.filter((r, i) => d["providers_" + i]),
        };
        if (next.through <= next.from) throw Error("End after the start hour.");
        let applied = 0;
        if (d.archive && current) {
          if (d.title?.trim()) throw Error("Choose archive or save a new view.");
          await api(`calendar/views/${current.id}/archive`, {
            revision: current.revision,
            confirm: true,
          });
        } else if (d.title?.trim())
          applied = (
            await api("calendar/views", { name: d.title.trim(), request_id: id, layout: next })
          ).id;
        viewId = applied;
        layout = next;
        scroll = null;
      },
      "Apply view",
      true,
    );
  });
  function cellSeed(col, m) {
    const op = col.resource.operatory || (layout.rooms.length === 1 ? layout.rooms[0] : "");
    const clinician =
      col.resource.provider || (layout.providers.length === 1 ? layout.providers[0] : "");
    const match = col.windows.find(
      (w) =>
        w.a.kind === "working" &&
        w.start <= m &&
        w.end > m &&
        (!clinician || w.a.provider === clinician) &&
        (!op || w.a.operatory === op),
    )?.a;
    const room =
      op ||
      match?.operatory ||
      rows("operatories").find((o) => o.active !== false && o.provider === clinician)?.name ||
      col.items[0]?.a.operatory ||
      options().rooms[0];
    const catalog = rows("operatories").find((o) => o.name === room && o.active !== false);
    const assigned =
      clinician ||
      match?.provider ||
      catalog?.provider ||
      col.items.find((x) => x.a.operatory === room)?.a.provider ||
      options().providers[0];
    const start = `${col.d}T${hhmm(m)}`;
    return {
      start,
      end: shift(start, 30),
      provider: assigned,
      operatory: room,
      secondary_provider:
        catalog?.secondary_provider === assigned ? "" : catalog?.secondary_provider,
      is_hygiene: !!catalog?.is_hygiene,
    };
  }
  async function beginVisit(seed) {
    await act("appointment");
    if (!$("#dialog").open) return;
    for (const key of [
      "start",
      "end",
      "operatory",
      "provider",
      "secondary_provider",
      "is_hygiene",
    ]) {
      const el = $("#form").elements[key];
      if (el && seed[key] !== undefined) el.value = String(seed[key]);
    }
    $("#form").elements.operatory?.dispatchEvent(new Event("change", { bubbles: true }));
    renderProviderTimeEditor();
    initializeProcedureTimingForm();
    $("#form").elements.reason?.focus();
  }
  function block(seed) {
    dialog(
      "Add blockout",
      note(
        "This blocks the provider and room for the selected time. An existing visit or hold can prevent the change.",
      ) +
        field("start", "Block start", "datetime-local", seed.start, "required") +
        field("end", "Block end", "datetime-local", seed.end, "required") +
        catalogField("providers", "provider", "Blocked provider", seed.provider) +
        catalogField("operatories", "operatory", "Blocked room", seed.operatory) +
        field("reason", "Reason for block", "textarea", "", "required maxlength=500"),
      async (d) => {
        remember();
        await api("schedules", { ...d, kind: "block" });
      },
      "Save blockout",
    );
  }
  action("cal-window", (i, j) => {
    const a = columns[i]?.windows[j]?.a;
    if (!a) return;
    if (a.source_kind === "office_closures")
      return window.enamelClosures.review(a.source_id, a.occurrence);
    if (!role("admin")) {
      notify(`${span(a)} · ${a.reason || "Blockout"} · ${a.provider} · ${a.operatory}`);
      return;
    }
    if (a.source_kind === "recurring_schedules") return act(`recurring-edit:${a.source_id}`);
    dialog(
      "Review blockout",
      note(`${span(a)} · ${a.provider} · ${a.operatory} · ${a.reason}`) +
        confirm("Reopen this time on the provider and room calendars."),
      async () => {
        remember();
        await api(`schedules/${a.source_id}`, { status: "inactive" }, "PUT");
      },
      "Remove blockout",
    );
  });
  action("cal-cell", async (i, m) => {
    if (!isBooker()) return;
    const col = columns[i];
    if (!col) return;
    if (moving) return review(moving, move(moving, col.d, +m, col.resource));
    const seed = cellSeed(col, +m);
    if (intent === "block" && role("admin")) return block(seed);
    if (intent === "match") return window.enamelOpenings.find(seed);
    remember();
    return beginVisit(seed);
  });
  const comparison = (label, v, loc) =>
    `<div class="cal-compare"><strong>${label}</strong>${facts({ When: span(v), Provider: v.provider, Room: v.operatory, Location: loc?.name, Confirmation: v.confirmation })}</div>`;
  function showReview(a, plan, report) {
    const original = { start: a.start, end: a.end, operatory: a.operatory, provider: a.provider };
    dialog(
      "Review calendar change",
      `<div class="wide">${window.enamelPeople?.schedule(a.patient_id) || ""}</div>` +
        note(`${report.patient} · ${a.reason}`) +
        comparison("Current visit", report.before, report.old_location) +
        comparison("Proposed visit", report.after, report.location) +
        (window.enamelCoverageVisits?.warning(report.coverage) || "") +
        note(
          "The visit will need a new confirmation. Treatment links stay attached. No reminder is sent.",
        ) +
        confirm("I checked the patient, time, room and provider."),
      async (d) => {
        const epoch = window.enamelSessionEpoch;
        const result = await api(`calendar/${a.id}/move`, {
          plan,
          expected: report,
          confirm: !!d.confirm,
        });
        if (epoch !== window.enamelSessionEpoch) return;
        previous = { a: result, proposal: original };
        chosen = a.id;
        day = result.start.slice(0, 10);
        moving = dragging = null;
        scroll = null;
        if (!locationMatches(result)) window.enamelOffice?.clearScope();
        if (!inScope(result)) {
          viewId = 0;
          layout = { ...layout, providers: [], rooms: [] };
        }
      },
      "Confirm move",
      true,
    );
  }
  async function review(a, proposal) {
    if (!editable(a)) return;
    const epoch = window.enamelSessionEpoch,
      seq = ++handled,
      container = $("#content .calendar");
    const plan = { expected_appointment: a, ...proposal };
    const report = await api(`calendar/${a.id}/preview`, plan);
    if (
      epoch === window.enamelSessionEpoch &&
      seq === handled &&
      container?.isConnected &&
      !$("#dialog").open
    )
      showReview(a, plan, report);
  }
  action("cal-undo", () => (previous ? review(previous.a, previous.proposal) : null));
  action("cal-edit", (id) => {
    const a = get("appointments", id);
    if (!editable(a)) return;
    const locked = a.time_locked === false || a.pattern || a.pattern_secondary;
    dialog(
      "Move or resize",
      note(`${patient(a.patient_id)?.name} · ${span(a)} · ${a.reason}`) +
        field("start", "New start", "datetime-local", a.start, "required") +
        field(
          "duration",
          "Length (minutes)",
          "number",
          delta(a.end, a.start),
          `required min="1" max="1440"${locked ? " readonly" : ""}`,
        ) +
        catalogField("providers", "provider", "New provider", a.provider) +
        catalogField("operatories", "operatory", "New room", a.operatory) +
        (locked ? note("Use Reschedule to change calculated or split provider timing.") : ""),
      async (d) => {
        const epoch = window.enamelSessionEpoch;
        const plan = {
          start: d.start,
          end: shift(d.start, +d.duration),
          provider: d.provider,
          operatory: d.operatory,
          expected_appointment: a,
        };
        const report = await api(`calendar/${a.id}/preview`, plan);
        if (epoch === window.enamelSessionEpoch && $("#dialog").open) {
          $("#dialog").addEventListener(
            "close",
            () => {
              if (epoch === window.enamelSessionEpoch && tab === "Schedule" && !$("#dialog").open)
                showReview(a, plan, report);
            },
            { once: true },
          );
        }
        return { skipReload: true };
      },
      "Preview change",
    );
  });
  action("cal-print", () => {
    const dates = days(day, layout.mode === "week"),
      visits = recordsFor(dates).sort((a, b) => a.start.localeCompare(b.start));
    paper(
      "Appointment schedule",
      dates
        .map(
          (d) =>
            `<article><h1>${esc(d)} · Appointment schedule</h1>${table(
              ["Time", "Patient", "Visit", "Provider", "Room", "Status"],
              visits
                .filter((a) => slice(a, d))
                .map((a) =>
                  row([
                    esc(span(a)),
                    esc(patientLabel(a)),
                    layout.initials || a.hold ? "" : esc(a.reason),
                    esc(a.provider),
                    esc(a.operatory),
                    title(a),
                  ]),
                ),
            )}</article>`,
        )
        .join(""),
    );
  });
  function clearDrag() {
    dragging = null;
    $("#cal-ghost")?.remove();
    $("#chair-board")?.classList.remove("dragging");
  }
  document.addEventListener("dragstart", (e) => {
    const target = e.target.closest("#chair-board [data-card]");
    if (!target) return;
    const a = get("appointments", target.dataset.card);
    if (!editable(a)) {
      e.preventDefault();
      return;
    }
    moving = null;
    dragging = a;
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", "Appointment");
    $("#chair-board").classList.add("dragging");
  });
  function destination(e) {
    const track = e.target.closest(".cal-track");
    if (!dragging || !track) return;
    const col = columns[Number(track.dataset.track)];
    if (!col) return;
    const minute = snap(
      hours.start + (e.clientY - track.getBoundingClientRect().top) / hours.scale,
      layout.step,
      hours.start,
      hours.end,
    );
    return { col, minute, track };
  }
  document.addEventListener("dragover", (e) => {
    const cell = destination(e);
    if (!cell) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    let ghost = $("#cal-ghost");
    if (!ghost) {
      ghost = document.createElement("div");
      ghost.id = "cal-ghost";
    }
    if (ghost.parentElement !== cell.track) cell.track.append(ghost);
    const span = delta(dragging.end, dragging.start);
    ghost.style.cssText = position(cell.minute, Math.min(hours.end, cell.minute + span));
    ghost.textContent = `${hhmm(cell.minute)} · ${span} min · Review`;
  });
  document.addEventListener("drop", async (e) => {
    const target = destination(e);
    if (!target) return;
    e.preventDefault();
    const a = dragging,
      epoch = window.enamelSessionEpoch;
    clearDrag();
    try {
      await review(a, move(a, target.col.d, target.minute, target.col.resource));
    } catch (err) {
      if (epoch === window.enamelSessionEpoch) notify(err);
    }
  });
  document.addEventListener("dragend", clearDrag);
  document.addEventListener("keydown", (e) => {
    if (!$("#chair-board") || $("#dialog").open || $("#work-paper").open) return;
    if (e.key === "Escape" && moving) {
      moving = null;
      remember();
      render();
      return;
    }
    if (e.key === "Escape" && expanded) {
      focusView();
      return;
    }
    const cell = e.target.closest("button.chair-open");
    if (
      !cell ||
      !["ArrowLeft", "ArrowRight", "ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)
    )
      return;
    e.preventDefault();
    let col = +cell.dataset.col,
      m = +cell.dataset.min;
    if (e.key === "ArrowLeft") col--;
    if (e.key === "ArrowRight") col++;
    let step = 0;
    if (["ArrowDown", "Home"].includes(e.key)) step = layout.step;
    if (["ArrowUp", "End"].includes(e.key)) step = -layout.step;
    if (e.key === "Home") m = hours.start;
    else if (e.key === "End") m = hours.end - layout.step;
    else m += step;
    while (m >= hours.start && m < hours.end) {
      const n = $(`button.chair-open[data-col="${col}"][data-min="${m}"]`);
      if (n) {
        cell.tabIndex = -1;
        n.tabIndex = 0;
        n.focus();
        break;
      }
      if (!step) break;
      m += step;
    }
  });
  window.addEventListener("enamel-logout", () => {
    reset();
    columns = [];
    scroll = null;
    handled++;
  });
  window.enamelCalendar = { draw, openVisit, beginVisit };
})();

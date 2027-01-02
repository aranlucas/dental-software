"use strict";
(() => {
  const {
    section,
    action,
    go,
    role,
    button: b,
    actions,
    dialog,
    paper,
    select,
    requestId,
    notice,
    note,
    check,
    confirm,
    summary,
    records: rows,
    byId: get,
  } = workspace;
  const admin = () => role("admin");
  const visible = () => role("admin", "receptionist", "clinician", "read_only");
  const now = () => localDate() + "T" + new Date().toTimeString().slice(0, 5);
  const active = (r) => !["cancelled", "broken", "completed"].includes(r.status) && r.end > now();
  const closures = () => rows("office_closures");
  const reopens = () => rows("office_reopenings");
  const site = (id) => get("office_sites", id)?.name;
  const scopename = (r) => site(r.site_id) || r.office;
  const dates = (r, d) =>
    r.whole_days
      ? d.from === d.through
        ? `${d.from} · All day`
        : `${d.from} – ${d.through} · All day`
      : d.from === d.through
        ? `${d.from} · ${d.start.slice(11)}–${d.end.slice(11)}`
        : `${d.start.replace("T", " ")} – ${d.end.replace("T", " ")}`;
  const empty = () => ({ office: "", state: "open" });
  let filters = empty(),
    page = 0;
  window.addEventListener("enamel-logout", () => {
    filters = empty();
    page = 0;
  });
  const point = (id, index) => `${id}:${index}`;
  function periods() {
    const time = now(),
      opens = new Map();
    for (const x of reopens()) for (const i of x.released) opens.set(point(x.closure_id, i), x);
    return closures()
      .flatMap((r) =>
        r.periods.map((d, i) => {
          const release = opens.get(point(r.id, i));
          return {
            r,
            d,
            i,
            release,
            status: release
              ? "Reopened"
              : d.end <= time
                ? "Past"
                : d.start <= time
                  ? "In progress"
                  : "Upcoming",
            live: !release && d.end > time,
          };
        }),
      )
      .sort((a, b) => a.d.start.localeCompare(b.d.start) || a.r.id - b.r.id);
  }
  const matches = ({ r, d }, v) =>
    v.start < d.end &&
    v.end > d.start &&
    (!r.site_id || window.enamelOffice.roomSite(v.operatory, v.start.slice(0, 10)) === r.site_id);
  function impacts(items) {
    const map = new Map();
    if (!items.some((x) => x.live)) return [];
    const time = now();
    for (const v of rows("appointments")) {
      if (v.end <= time || !active(v)) continue;
      const affected = items.filter((x) => x.live && matches(x, v));
      if (affected.length) map.set(v.id, { v, affected });
    }
    return [...map.values()].sort((a, b) => a.v.start.localeCompare(b.v.start));
  }
  const offices = () =>
    rows("office_sites")
      .filter((s) => s.active)
      .map((r) => [r.id, `${r.code} · ${r.name}`]);
  function list() {
    return periods().filter(
      (x) =>
        (!filters.office || !x.r.site_id || x.r.site_id === +filters.office) &&
        (filters.state === "all" ||
          (filters.state === "open" && x.live) ||
          (filters.state === "past" && !x.live)),
    );
  }
  const columns = ["Date and time", "Closure", "Office", "Status"];
  const cells = ({ r, d, status }) => [
    `<b>${esc(dates(r, d))}</b>`,
    esc(r.title),
    esc(scopename(r)),
    esc(status),
  ];
  function tableBody(data) {
    const n = Math.ceil(data.length / 25);
    page = Math.max(0, Math.min(n - 1, page));
    return panel(
      `${data.length} ${data.length === 1 ? "date" : "dates"}${n > 1 ? ` · Page ${page + 1} of ${n}` : ""}`,
      data.length
        ? table(
            [...columns, ""],
            data
              .slice(page * 25, page * 25 + 25)
              .map((x) =>
                row([
                  ...cells(x),
                  actions(
                    b("Details", "closure-review:" + point(x.r.id, x.i)),
                    admin() && x.live ? b("Reopen", "closure-reopen:" + point(x.r.id, x.i)) : "",
                  ),
                ]),
              ),
          )
        : `<div class="body">${notice("No closures in this view. Practice-wide dates apply to unassigned rooms too.")}</div>`,
      actions(
        page ? b("Previous", "closure-page:previous") : "",
        page < n - 1 ? b("Next", "closure-page:next") : "",
        data.length ? b("Print dates", "closure-print") : "",
      ),
    );
  }
  const time = (v) =>
    `${v.start.replace("T", " ")} – ${v.end.slice(0, 10) === v.start.slice(0, 10) ? v.end.slice(11) : v.end.replace("T", " ")}`;
  function affectedTable(items) {
    if (!items.length) return "";
    const move =
      role("admin", "clinician", "receptionist") &&
      !state.my_permissions?.blocked?.some((x) => x.key === "book");
    return panel(
      "Visits still scheduled",
      `<div class="body">${notice("These bookings remain on the schedule. Contact each patient and move or cancel the visit with the usual controls. No notification has been sent.")}</div>` +
        table(
          ["Appointment", "Time", "Room", "Closure", ""],
          items.map(({ v, affected }) =>
            row([
              `<b>${esc(patient(v.patient_id)?.name || "Visit #" + v.id)}</b><small>${esc(v.status)} · #${v.id}</small>`,
              esc(time(v)),
              `${esc(v.operatory)}<small>${esc(v.provider)}</small>`,
              esc(affected.map((x) => x.r.title).join(", ")),
              actions(
                b("Open visit", "closure-visit:" + v.id),
                move && v.status === "scheduled" ? b("Reschedule", "closure-move:" + v.id) : "",
              ),
            ]),
          ),
        ),
    );
  }
  function draw() {
    const data = list(),
      open = data.filter((x) => x.live),
      next = open.find((x) => x.status === "Upcoming"),
      affected = impacts(open).filter(
        ({ v }) =>
          !filters.office ||
          window.enamelOffice.roomSite(v.operatory, v.start.slice(0, 10)) ===
            Number(filters.office),
      );
    return `<div class="closure-board">${toolbar("Office closures", "Protect closed hours and review appointments that still need attention.", actions(b("Refresh list", "refresh"), admin() ? b("New closure", "closure-new", "") : ""))}
    ${summary([
      ["Upcoming", open.filter((x) => x.status === "Upcoming").length, "Selected offices"],
      ["Closed now", open.filter((x) => x.status === "In progress").length, "Active closures"],
      ["Visits to review", affected.length, "Still on the schedule"],
      ["Next closure", next?.d.from || "—", next?.r.title || "No upcoming dates"],
    ])}
    <div class="panel closure-filters body">${select("closure-site", "Office filter", [["", "All locations"], ...rows("office_sites").map((s) => [s.id, s.name])], filters.office)}${select(
      "closure-view",
      "Show dates",
      [
        ["open", "Active and upcoming"],
        ["past", "Past and reopened"],
        ["all", "All dates"],
      ],
      filters.state,
    )}${b("Clear filters", "closure-clear")}</div>
    ${affectedTable(affected)}${tableBody(data)}</div>`;
  }
  section("Schedule", "Appointments", "Closures", draw, visible);
  document.addEventListener("change", (e) => {
    const k = e.target.name;
    if (k !== "closure-site" && k !== "closure-view") return;
    filters[k === "closure-site" ? "office" : "state"] = e.target.value;
    page = 0;
    render();
  });
  action("closure-clear", () => {
    filters = empty();
    page = 0;
    render();
  });
  action("closure-page", (to) => {
    page += to === "next" ? 1 : -1;
    render();
  });
  action("closure-visit", (id) => {
    const v = get("appointments", id);
    window.enamelCalendar.openVisit(v.id, v.patient_id);
  });
  action("closure-move", (id) => act(`reschedule:${id}`));
  action("closure-print", () =>
    paper(
      "Office closures",
      `<article><h2>Office closures</h2><p>${esc(site(filters.office) || "All offices")} · Practice time</p>${table(
        columns,
        list().map((x) => row(cells(x))),
      )}</article>`,
    ),
  );
  function review(id, i) {
    const item = periods().find((x) => x.r.id === +id && x.i === +i);
    if (!item) throw Error("Refresh the closure calendar.");
    const { r, d, release, status } = item;
    const history = (v) =>
      `<p>${esc(v.recorded_by.name)} · ${esc(new Date(v.created_at).toLocaleString())}</p><p>${esc(v.reason)}</p>`;
    const retained = r.retained_visits.filter((v) => v.occurrence === +i);
    const visits = impacts([item]);
    paper(
      "Closure details",
      `<article><h2>${esc(r.title)}</h2><p>${esc(scopename(r))} · ${esc(status)}</p><p>${esc(dates(r, d))}</p>
       <h3>Entered</h3>${history(r)}${release ? `<h3>Reopened</h3>${history(release)}` : ""}
       <h3>Visits when entered · ${retained.length}</h3>${retained.map((v) => `<p>#${v.id} · ${esc(time(v))} · ${esc(v.operatory)}</p>`).join("")}
       <h3>Still affected · ${visits.length}</h3>${visits.map(({ v }) => `<p>#${v.id} · ${esc(time(v))} · ${esc(v.operatory)}</p>`).join("")}</article>`,
      b("Closures list", "closure-list"),
    );
  }
  window.enamelClosures = { review };
  action("closure-list", () => {
    $("#work-paper").close();
    filters = { office: "", state: "all" };
    go("Schedule", "Closures");
  });
  action("closure-review", review);
  function reviewBody(view) {
    const r = view.record,
      report = view.affected;
    const title = `<div class="closure-proof"><b>${esc(scopename(r))} · ${esc(r.title)}</b>${r.periods.map((d) => `<p>${esc(dates(r, d))}</p>`).join("")}</div>`;
    const impact = report
      ? notice(`${report.appointments} booked visits · ${report.holds} active holds`) +
        (report.entries.length
          ? `<div data-phone-rows>${table(
              ["When", "Room", "Booking"],
              report.entries.map((v) =>
                row([
                  esc(time(v)),
                  esc(v.operatory),
                  v.held ? "Held time" : `Visit #${v.id} · ${esc(v.status)}`,
                ]),
              ),
            )}</div>`
          : "")
      : note(
          "Reopening removes this closure. Working hours, travel intervals and other blocks still apply." +
            (view.overlaps ? " Another closure covers part of these dates." : ""),
        );
    if (report?.holds)
      return (
        title +
        impact +
        `<div role="alert" class="closure-alert">Resolve the affected holds first, then review again. No times have changed.</div>`
      );
    const warning = report?.appointments
      ? `<div class="closure-alert">${check("keep_bookings", "I will follow up on the listed visits. They stay scheduled until staff move or cancel them.", "required")}</div>`
      : "";
    return (
      title +
      impact +
      warning +
      field("reason", "Reason for change", "textarea", "", "required maxlength=1000") +
      confirm(
        r.operation === "close"
          ? "I reviewed the dates and offices. Block new bookings during these times."
          : "I reviewed the affected dates and offices. Remove the selected closure.",
      )
    );
  }
  function edit(item) {
    if (!admin()) return;
    const reopen = !!item;
    const change = reopen ? "Reopen dates" : "Save closure";
    const start = day && day > localDate() ? day : localDate();
    const token = requestId(),
      epoch = window.enamelSessionEpoch;
    const details = reopen
      ? note(`${scopename(item.r)} · ${item.r.title} · ${dates(item.r, item.d)}`) +
        select(
          "remaining",
          "Dates to reopen",
          [
            ["one", "Only this occurrence"],
            ["rest", "This and all later occurrences"],
          ],
          "one",
        )
      : note(
          "Choose an office or include all rooms. Times use the practice clock. Enter a calendar label without patient information.",
        ) +
        select(
          "office",
          "Close at",
          [["", "All offices and unassigned rooms"], ...offices()],
          filters.office,
        ) +
        field("title", "Calendar label", "text", "", "required maxlength=120") +
        field("from", "First day", "date", start, `required min="${localDate()}"`) +
        field("through", "Last day", "date", start, `required min="${start}"`) +
        select(
          "span",
          "Hours",
          [
            ["all", "Whole days"],
            ["part", "Specific hours"],
          ],
          "all",
        ) +
        select(
          "years",
          "Repeat each year",
          [["1", "Once"], ...[2, 3, 4, 5].map((n) => [n, n + " years including this one"])],
          "1",
        ) +
        `<div id="closure-times" class="wide" hidden>${field("start_time", "Start on first day", "time", "08:00")}${field("end_time", "End on last day", "time", "12:00")}</div>`;
    const body = `<div class="wide closure-edit">${details}<div class="wide actions"><button type="button" id="closure-check" class="secondary">Review dates</button></div></div><div class="wide" id="closure-review" aria-live="polite"></div>`;
    let stamp = "",
      pending = "",
      reason = "",
      tick = 0;
    const fields = () => {
      if (reopen)
        return {
          operation: "reopen",
          closure_id: item.r.id,
          occurrence: item.i,
          remaining: f.remaining.value === "rest",
        };
      const all = f.span.value === "all";
      return {
        operation: "close",
        site_id: +f.office.value || null,
        whole_days: all,
        title: f.title.value.trim(),
        from: f.from.value,
        through: f.through.value,
        years: +f.years.value,
        start_time: all ? "" : f.start_time.value,
        end_time: all ? "" : f.end_time.value,
      };
    };
    dialog(
      reopen ? "Reopen office hours" : "New office closure",
      body,
      async (d) => {
        if (!stamp || pending !== JSON.stringify(fields()))
          throw Error("Review the selected closure first.");
        const r = await api("office/closures/save", {
          request_id: token,
          stamp,
          draft: fields(),
          confirm: !!d.confirm,
          keep_bookings: !!d.keep_bookings,
          reason: d.reason,
        });
        filters = reopen ? { office: "", state: "all" } : empty();
        page = 0;
        return r;
      },
      change,
      true,
    );
    const f = $("#form").elements,
      root = $("#closure-review"),
      submit = $("#form button[type=submit]"),
      btn = $("#closure-check"),
      dialogEl = $("#dialog");
    function clear() {
      stamp = pending = "";
      tick++;
      if (f.reason) reason = f.reason.value;
      submit.disabled = true;
      root.textContent = "";
      btn.disabled = false;
      $("#form-error").textContent = "";
      if (!reopen) {
        f.through.min = f.from.value;
        if (f.through.value < f.from.value) f.through.value = f.from.value;
        $("#closure-times").hidden = f.span.value === "all";
        f.start_time.required = f.end_time.required = f.span.value !== "all";
      }
    }
    clear();
    $(".closure-edit").addEventListener("input", clear);
    dialogEl.addEventListener(
      "close",
      () => {
        tick++;
        if (!dialogEl.open) submit.disabled = false;
      },
      { once: true },
    );
    btn.onclick = async () => {
      clear();
      if (!$("#form").reportValidity()) return;
      const turn = tick,
        request = fields();
      const current = () =>
        turn === tick && epoch === window.enamelSessionEpoch && root.isConnected && dialogEl.open;
      btn.disabled = true;
      try {
        const view = await api("office/closures/review", request);
        if (!current()) return;
        root.innerHTML = reviewBody(view);
        if (f.reason) f.reason.value = reason;
        if (!view.affected?.holds) {
          stamp = view.stamp;
          pending = JSON.stringify(request);
          submit.disabled = false;
        }
        root.scrollIntoView({ block: "nearest" });
      } catch (e) {
        if (current()) root.innerHTML = notice(e.message);
      } finally {
        if (current()) btn.disabled = false;
      }
    };
  }
  action("closure-new", () => edit());
  action("closure-reopen", (id, i) => {
    const item = periods().find((x) => x.r.id === +id && x.i === +i && x.live);
    if (!item) throw Error("Refresh the closure calendar.");
    edit(item);
  });
  window.enamelWorkday?.source(
    "office_closures",
    "Office closures",
    "Schedule",
    () =>
      impacts(periods().filter((x) => x.live)).map(({ v, affected }) => ({
        id: v.id,
        pid: v.patient_id,
        label: `Review visit #${v.id} · ${v.operatory}`,
        detail: affected.map((x) => x.r.title).join(" · "),
        time: v.start.slice(11, 16),
        due: v.start.slice(0, 10),
        priority: "priority",
        action: `closure-visit:${v.id}`,
      })),
    visible,
  );
})();

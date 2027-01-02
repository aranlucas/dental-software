"use strict";
(() => {
  const {
    action,
    button: b,
    role,
    section,
    records: rows,
    byId: get,
    check,
    note,
    confirm,
    select,
    dialog,
    notice,
    facts,
    actions,
    go,
    paper,
    download,
  } = workspace;
  const admin = () => role("admin"),
    profile = () => rows("office_profiles").at(-1),
    sites = () => rows("office_sites"),
    site = (id) => get("office_sites", id),
    siteName = (id) => site(id)?.name || "Unassigned",
    home = (pid) => rows("patient_sites").findLast((i) => i.patient_id === pid),
    roomSite = (room, when) =>
      rows("room_placements").findLast((r) => r.room === room && r.effective <= when)?.site_id,
    // A queue entry has a preferred room but no date to look up an office assignment.
    location = (a) => (a.start ? roomSite(a.operatory, a.start.slice(0, 10)) : undefined),
    enabled = (rows) => rows.filter((r) => r.active !== false),
    roomList = () =>
      [
        ...new Set([
          ...rows("operatories").map((r) => r.name),
          ...rows("appointments").map((a) => a.operatory),
          ...rows("room_placements").map((r) => r.room),
        ]),
      ].sort(),
    siteChoices = (label = "Unassigned") => [
      ["", label],
      ...enabled(sites()).map((s) => [s.id, s.name]),
    ],
    siteInput = (id, field = "site_id", label = "Location") =>
      select(field, label, siteChoices(), id),
    tagChanges = (o) => (o?.id ? { id: o.id, revision: o.revision } : {}),
    isActive = (o) =>
      o?.id ? check("active", "Available for use", o.active ? "checked" : "") : "",
    phones = (o) =>
      facts({
        "Office phone": o.phone,
        Email: o.email,
        "Street address": o.address,
        Hours: o.hours,
        "Getting here": o.directions,
      }),
    contactInputs = (o) =>
      field("name", "Display name", "text", o.name, 'required maxlength="140"') +
      field("phone", "Office phone", "tel", o.phone) +
      field("email", "Office email", "email", o.email) +
      field("hours", "Office hours", "text", o.hours) +
      field("address", "Street address", "textarea", o.address) +
      field("directions", "Directions for patients", "textarea", o.directions);
  function header() {
    window.enamelOfficePicker?.display();
    const label = document.querySelector("aside .practice");
    if (label)
      label.firstChild.textContent = `${profile()?.name || (rows("patients").length ? "Northstar Dental" : "Your practice")} `;
  }
  function letterhead(root) {
    const p = profile();
    if (!p?.show_letterhead) return;
    const pages = root.querySelectorAll(".paper-pages > article:not([data-fixed-letterhead])");
    for (const page of pages) {
      page.insertAdjacentHTML(
        "afterbegin",
        `<div class="office-heading"><b>${esc(p.name)}</b><span>${[p.phone, p.email].filter(Boolean).map(esc).join(" · ")}</span><div>${esc(p.address)}</div></div>`,
      );
      if (p.footer)
        page.insertAdjacentHTML("beforeend", `<div class="office-footer">${esc(p.footer)}</div>`);
    }
  }
  action("office-profile", () => {
    const p = profile() || { name: "Northstar Dental" };
    dialog(
      "Practice details",
      note(
        "Patients with a portal pass can see your contact information. Print settings apply to new workspace previews.",
      ) +
        contactInputs(p) +
        siteInput(p.primary_site_id, "primary_site_id", "Primary office") +
        check("show_letterhead", "Use a print letterhead", p.show_letterhead ? "checked" : "") +
        field("footer", "Print footer", "textarea", p.footer),
      (d) =>
        api("office/profile", {
          ...d,
          primary_site_id: +d.primary_site_id || null,
          show_letterhead: !!d.show_letterhead,
          last_id: p.id ?? null,
        }),
      "Save details",
      true,
    );
  });
  action("office-site", (id) => {
    const s = site(id) || {};
    dialog(
      s.id ? "Edit location" : "New location",
      field(
        "code",
        "Location code",
        "text",
        s.code,
        'required maxlength="16" ' + (s.id ? "readonly" : ""),
      ) +
        contactInputs(s) +
        isActive(s) +
        note(
          "Keep location codes unique. Contact details appear with patient visits and booking offers.",
        ),
      (d) => api("office/sites", { ...d, ...tagChanges(s), active: !s.id || !!d.active }),
      "Save location",
      true,
    );
  });
  action("office-room", (index) => {
    const room = roomList()[+index],
      prior = rows("room_placements").findLast((p) => p.room === room);
    const initial = prior?.effective > localDate() ? prior.effective : localDate();
    dialog(
      "Place " + room,
      siteInput(prior?.site_id) +
        field(
          "effective",
          "Effective date",
          "date",
          initial,
          prior ? `required min="${esc(initial)}"` : "required",
        ) +
        field("reason", "Reason for assignment", "textarea", "", "required") +
        note(
          prior
            ? "Move booked visits to another room first, or choose a date after the last appointment."
            : "Check the address. Visits in this room from this date forward will show this location.",
        ),
      (d) =>
        api("office/rooms", {
          ...d,
          site_id: +d.site_id || null,
          room,
          last_id: prior?.id ?? null,
        }),
      "Assign room",
    );
  });
  const missingCatalog = () => {
    const missing = (kind, fields) =>
      [
        ...new Set(
          [
            "appointments",
            "appointment_queue",
            "procedures",
            "ledger",
            "schedules",
            "recurring_schedules",
            "visit_types",
          ]
            .flatMap(rows)
            .flatMap((a) => fields.map((key) => a[key]))
            .filter((name) => name && !rows(kind).some((k) => k.name === name)),
        ),
      ].sort();
    return {
      providers: missing("providers", ["provider", "secondary_provider"]),
      rooms: missing("operatories", ["operatory", "room"]),
    };
  };
  action("office-catalog", () => {
    const missing = missingCatalog();
    dialog(
      "Review schedule names",
      `<div class="wide">${facts({ Providers: missing.providers.join(", ") || "None to add", Rooms: missing.rooms.join(", ") || "None to add" })}</div>` +
        note(
          "Saving these names restricts future visits to active provider and room lists. Add additional names in Practice setup before scheduling them.",
        ) +
        confirm("I reviewed all names and want to add them to Practice setup."),
      () => api("office/catalog", { ...missing, confirm: true }),
      "Add to setup",
    );
  });
  function roomTable() {
    const today = localDate(),
      names = roomList(),
      m = missingCatalog();
    const body = names.map((room, i) => {
      const here = roomSite(room, today),
        future = rows("room_placements")
          .filter((l) => l.room === room && l.effective > today)
          .at(-1);
      return row([
        `<b>${esc(room)}</b>`,
        esc(siteName(here)),
        future ? `${esc(future.effective)} · ${esc(future.site_name || "Unassigned")}` : "—",
        admin() ? b("Assign location", "office-room:" + i) : "",
      ]);
    });
    const controls =
      admin() && (m.providers.length || m.rooms.length)
        ? b("Review schedule names", "office-catalog")
        : "";
    return panel(
      "Room assignments",
      (names.length
        ? table(["Room", "Today", "Latest future assignment", ""], body)
        : notice("Add rooms in Practice setup or book a visit to get started.")) +
        `<details class="work-details"><summary>Assignment history</summary>${table(
          ["Room", "Location", "From", "Reason", "Changed by"],
          rows("room_placements")
            .toReversed()
            .map((p) =>
              row([
                esc(p.room),
                esc(p.site_name || "Unassigned"),
                esc(p.effective),
                esc(p.reason),
                esc(p.recorded_by?.name),
              ]),
            ),
        )}</details>`,
      controls,
    );
  }
  function counted(num, label) {
    return `${num} ${label}${num === 1 ? "" : "s"}`;
  }
  function officeCards() {
    const homes = new Map(rows("patient_sites").map((h) => [h.patient_id, h.site_id]));
    return sites().length
      ? `<div class="office-list">${sites()
          .map(
            (s) =>
              `<article class="office-profile"><div class="office-meta"><span>${esc(s.code)}</span>${profile()?.primary_site_id === s.id ? badge("Primary") : ""}${!s.active ? badge("Archived") : ""}</div><h3>${esc(s.name)}</h3>${phones(s)}<p>${counted([...homes.values()].filter((id) => id === s.id).length, "home patient")} · ${counted(roomList().filter((r) => roomSite(r, localDate()) === s.id).length, "room")} today</p>${actions(b("Directory", `office-directory:${s.id}`), admin() ? b("Edit location", `office-site:${s.id}`) : "")}</article>`,
          )
          .join("")}</div>`
      : notice(
          "Add your first location to assign rooms, set home offices and sort visits by location.",
        );
  }
  action("office-directory", (id) => {
    const s = site(id);
    const matches = rows("patients").filter((p) => home(p.id)?.site_id === +id);
    const data = [
      ["Patient ID", "Name", "Phone", "Since"],
      ...matches.map((p) => [p.id, p.name, p.phone, home(p.id).effective]),
    ];
    paper(
      s.name,
      `<article><h2>${esc(s.name)}</h2>${phones(s)}<h3>Home patients</h3>${table(
        data[0],
        data.slice(1).map((cells) => row(cells.map(esc))),
      )}</article>`,
      b("Download directory", `office-export:${id}`),
    );
  });
  action("office-export", (id) =>
    download(
      "home-patients-" + id,
      [
        ["Patient ID", "Name", "Phone", "Since"],
        ...rows("patients")
          .filter((p) => home(p.id)?.site_id === +id)
          .map((p) => [p.id, p.name, p.phone, home(p.id).effective]),
      ],
      "csv",
    ),
  );
  function directory() {
    const moving = window.enamelHomes?.page();
    if (moving) return moving;
    const p = profile();
    return (
      toolbar(
        "Practice locations",
        "Locations share patient records and local time. Fee schedules use separate pricing clinics.",
        actions(
          admin() ? b("Practice details", "office-profile") : "",
          window.enamelHomes?.start() || "",
          window.enamelOfficePicker?.shortcut() || "",
          admin() ? b("New location", "office-site", "") : "",
        ),
      ) +
      (p
        ? panel(
            esc(p.name),
            `<div class="body">${phones(p)}<p class="muted">${p.show_letterhead ? "Print letterhead on" : "Print letterhead off"} · ${esc(p.primary_site_id ? siteName(p.primary_site_id) : "No primary location")}</p></div>`,
          )
        : "") +
      officeCards() +
      roomTable() +
      window.enamelTravel.panel()
    );
  }
  function homePage() {
    const p = current();
    if (!p) return notice("Choose a patient first.");
    const assignment = home(p.id),
      s = site(assignment?.site_id);
    const future = rows("appointments")
      .filter(
        (a) =>
          a.patient_id === p.id &&
          a.start.slice(0, 10) >= localDate() &&
          !["cancelled", "broken", "completed"].includes(a.status),
      )
      .sort((a, b) => a.start.localeCompare(b.start));
    return (
      toolbar(
        "Home office",
        esc(p.name) +
          " · New charges use the visit location when available. Changing a home office preserves earlier entries.",
        actions(!role("read_only") ? b("Set home office", "office-home", "") : ""),
      ) +
      (s
        ? panel(
            esc(s.name),
            `<div class="body">${phones(s)}${actions(b("Open schedule", `office-calendar:${s.id}`))}</div>`,
          )
        : notice("This patient has no preferred location.")) +
      panel(
        "Upcoming visits",
        table(
          ["Time", "Location", "Room", "Provider"],
          future.map((a) =>
            row([
              esc(a.start.replace("T", " ")),
              esc(siteName(location(a))),
              esc(a.operatory),
              esc(a.provider),
            ]),
          ),
        ),
      ) +
      panel(
        "Office history",
        table(
          ["Effective", "Location", "Note", "Staff"],
          rows("patient_sites")
            .filter((h) => h.patient_id === p.id)
            .toReversed()
            .map((h) =>
              row([
                esc(h.effective),
                esc(h.site_name || "Unassigned"),
                esc(h.note),
                esc(h.recorded_by?.name),
              ]),
            ),
        ),
      )
    );
  }
  action("office-home", () => {
    const prior = home(patientId);
    dialog(
      "Set home office",
      note(current().name) + siteInput(prior?.site_id) + field("note", "Staff note", "textarea"),
      (d) =>
        api("office/home", {
          patient_id: patientId,
          site_id: +d.site_id || null,
          note: d.note,
          last_id: prior?.id ?? null,
        }),
      "Save home office",
    );
  });
  section("Manage", "Practice setup", "Offices", directory);
  section("Patients", "Directory", "Home office", homePage, () => sites().length > 0);
  const colors = ["teal", "blue", "gold", "rose", "violet", "slate"];
  const visitTag = (v) =>
    v
      ? `<span class="office-type office-${colors.includes(v.color) ? v.color : "teal"}">${esc(v.name)}</span>`
      : "";
  const visitBadge = (a) =>
    (a.visit_type ? `<small>${visitTag(a.visit_type)}</small>` : "") +
    (location(a) ? `<small>${esc(siteName(location(a)))}</small>` : "");
  function typesPage() {
    const items = rows("visit_types");
    return (
      toolbar(
        "Visit types",
        "Choose a type when booking to fill the reason, length and optional provider and room. Staff can adjust the draft.",
        admin() ? b("New visit type", "office-type", "") : "",
      ) +
      (items.length
        ? panel(
            "Booking presets",
            table(
              ["Visit type", "Reason", "Length", "Defaults", "Upcoming", ""],
              items.map((t) =>
                row([
                  visitTag(t) + (t.active ? "" : "<small>Archived</small>"),
                  esc(t.reason),
                  `${t.minutes} min`,
                  esc(
                    [t.provider, t.room, t.priority === "asap" ? "ASAP" : ""]
                      .filter(Boolean)
                      .join(" · ") || "Any",
                  ),
                  rows("appointments").filter(
                    (a) =>
                      a.visit_type_id === t.id &&
                      a.start.slice(0, 10) >= localDate() &&
                      !["completed", "broken", "cancelled"].includes(a.status),
                  ).length,
                  admin() ? b("Edit type", `office-type:${t.id}`) : "",
                ]),
              ),
            ),
          )
        : notice(
            "Create a type for a common appointment such as a routine exam, an urgent visit or a follow-up.",
          ))
    );
  }
  section(
    "Manage",
    "Practice setup",
    "Visit types",
    typesPage,
    () => admin() || rows("visit_types").length > 0,
  );
  action("office-type", (id) => {
    const t = get("visit_types", id) || {};
    const choice = (kind, key, label) =>
      rows(kind).length
        ? select(
            key,
            label,
            [["", "No preference"], ...enabled(rows(kind)).map((r) => r.name)],
            t[key],
          )
        : field(key, label, "text", t[key]);
    dialog(
      id ? "Edit visit type" : "New visit type",
      field("name", "Visit type name", "text", t.name, 'required maxlength="140"') +
        field("reason", "Booking reason", "text", t.reason, 'required maxlength="140"') +
        field(
          "minutes",
          "Length in minutes",
          "number",
          t.minutes || 30,
          'required min="5" max="720" step="5"',
        ) +
        select("color", "Schedule color", colors, t.color) +
        choice("providers", "provider", "Preferred provider") +
        choice("operatories", "room", "Preferred room") +
        select(
          "priority",
          "Priority",
          [
            ["normal", "Normal"],
            ["asap", "ASAP"],
          ],
          t.priority,
        ) +
        isActive(t) +
        note(
          "Changing a visit type only affects new selections. Previously scheduled visits retain the original name and color.",
        ),
      (d) =>
        api("office/types", {
          ...d,
          ...tagChanges(t),
          active: !id || !!d.active,
          minutes: +d.minutes,
        }),
      "Save visit type",
      true,
    );
  });
  let scope = "";
  const matches = (a) => !scope || String(location(a) || "none") === scope;
  const locationSelect = () =>
    sites().length
      ? select(
          "schedule_office",
          "Schedule location",
          [
            ["", "All locations"],
            ["none", "Unassigned"],
            ...sites().map((s) => [s.id, s.name + (s.active ? "" : " (Archived)")]),
          ],
          scope,
          'id="office-filter"',
        )
      : "";
  const scheduleBar = () => {
    if (!sites().length) return "";
    const count = rows("appointments").filter(
      (a) =>
        a.start.slice(0, 10) === day && matches(a) && !["broken", "cancelled"].includes(a.status),
    ).length;
    return `<div class="office-filter">${locationSelect()}<span><b>${count} active ${count === 1 ? "visit" : "visits"}</b> on ${esc(day)} before other filters. Tasks and unscheduled work cover the practice.</span>${scope ? b("Clear location", "office-clear") : ""}</div>`;
  };
  const setScope = (choice) => {
    scope = choice;
    scheduleRoom = "";
  };
  action("office-calendar", (id) => {
    setScope(id);
    go("Schedule");
  });
  action("office-clear", () => {
    setScope("");
    render();
  });
  function defaults() {
    const wanted = scope || home(patientId)?.site_id || profile()?.primary_site_id;
    if (!wanted) return {};
    const rooms = rows("operatories").length
      ? enabled(rows("operatories")).map((r) => r.name)
      : roomList();
    const chosen = rooms.find((n) => String(roomSite(n, day) || "none") === String(wanted));
    return chosen ? { operatory: chosen } : {};
  }
  function visitFields(a = {}) {
    const options = rows("visit_types")
      .filter((t) => t.active || t.id === a.visit_type_id)
      .map((t) => [
        t.id,
        `${a.visit_type_id === t.id ? a.visit_type.name : t.name} · ${t.minutes} min${t.active ? "" : " (archived)"}`,
      ]);
    if (!options.length && !sites().length) return "";
    queueMicrotask(displayLocation);
    return (
      (options.length
        ? select(
            "visit_type_id",
            "Visit type",
            [["", "Custom visit"], ...options],
            a.visit_type_id,
          ) +
          select(
            "priority",
            "Booking priority",
            [
              ["normal", "Normal"],
              ["asap", "ASAP"],
            ],
            a.priority,
          ) +
          `<div class="wide actions">${b("Apply type defaults", "office-preset")}<span class="muted">Selecting a type fills this draft. Reapply after changing the start time.</span></div>`
        : "") +
      (sites().length ? `<div id="office-location" class="wide" role="status"></div>` : "")
    );
  }
  const fieldEl = (name) => document.querySelector(`#fields [name="${name}"]`);
  function displayLocation() {
    const box = $("#office-location"),
      room = fieldEl("operatory")?.value,
      start = fieldEl("start")?.value;
    if (!box) return;
    const loc = site(roomSite(room, (start || day).slice(0, 10))),
      pid = +(fieldEl("patient_id")?.value || patientId),
      wanted = home(pid)?.site_id;
    box.textContent = [
      loc ? [loc.name, loc.address].filter(Boolean).join(" · ") : "Room location unassigned",
      wanted && wanted !== loc?.id ? `Patient prefers ${siteName(wanted)}` : "",
      scope && String(loc?.id || "none") !== scope ? "Outside selected location" : "",
    ]
      .filter(Boolean)
      .join("  /  ");
  }
  function applyType() {
    const type = get("visit_types", fieldEl("visit_type_id")?.value);
    if (!type?.active) return;
    const start = fieldEl("start")?.value,
      from = Date.parse(`${start}Z`);
    const fill = (name, value) => {
      const target = fieldEl(name);
      if (!target || value === undefined) return;
      target.value = value;
      target.dispatchEvent(new Event("change", { bubbles: true }));
    };
    if (Number.isFinite(from))
      fill("end", new Date(from + type.minutes * 60000).toISOString().slice(0, 16));
    if (type.provider) fill("provider", type.provider);
    if (type.room) fill("operatory", type.room);
    fill("priority", type.priority);
    fill("reason", type.reason);
    displayLocation();
  }
  action("office-preset", applyType);
  document.addEventListener("change", ({ target }) => {
    if (target.id === "office-filter") {
      setScope(target.value);
      render();
      return;
    }
    if (!target.closest("#fields")) return;
    if (target.name === "visit_type_id") applyType();
    if (["start", "operatory", "patient_id"].includes(target.name)) displayLocation();
  });
  window.addEventListener("enamel-logout", () => {
    scope = "";
    const label = document.querySelector("aside .practice");
    if (label) label.firstChild.textContent = "Northstar Dental ";
  });
  window.enamelOffice = {
    setScope,
    clearScope: () => setScope(""),
    updateHeader: header,
    letterhead,
    siteName,
    home,
    roomSite,
    location,
    scheduleBar,
    locationSelect,
    matches,
    visitFields,
    visitBadge,
    defaults,
  };
})();

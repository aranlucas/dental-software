"use strict";
(() => {
  const {
    action,
    actions,
    button: b,
    check,
    confirm,
    dialog,
    go,
    role,
    section,
    remote,
    notice,
    requestId,
    records: rows,
    select,
    facts,
  } = workspace;
  const dates = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
  const palette = ["teal", "blue", "gold", "rose", "violet", "slate"];
  const phase = ["Practice", "People & rooms", "Weekly hours", "Visit types", "Review"];
  const blankProvider = () => ({ name: "", abbreviation: "" });
  const blankRoom = () => ({ name: "", provider: "", is_hygiene: false });
  const blankVisit = () => ({
    name: "",
    reason: "",
    minutes: 30,
    priority: "normal",
    color: "teal",
  });
  const starterVisits = () => [
    { name: "New patient", reason: "First visit", minutes: 60, priority: "normal", color: "blue" },
    { name: "Hygiene", reason: "Hygiene visit", minutes: 45, priority: "normal", color: "teal" },
    {
      name: "Follow-up",
      reason: "Follow-up visit",
      minutes: 30,
      priority: "normal",
      color: "violet",
    },
    {
      name: "Urgent visit",
      reason: "Urgent appointment",
      minutes: 30,
      priority: "asap",
      color: "rose",
    },
  ];
  let info = null,
    session = null,
    completed = false;
  const icon = `<svg viewBox="0 0 40 40" width="42" height="42" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 35V7q0-2 2-2h19q2 0 2 2v28M4 35h32M16 35V25h8v10M15 14h9m-4.5-4.5v9"/></svg>`;
  function invitation() {
    if (!role("admin") || rows("office_profiles").length || rows("patients").length) return "";
    return `<div class="sg-banner">${icon}<div><strong>Open your practice</strong><p>Set up locations, providers and chairs before booking your first visit.</p></div>${actions(b("Import patient records", "sg-link:import"), b("Set up practice", "sg-open", ""))}</div>`;
  }
  window.enamelSetup = { invitation };
  const links = {
    office: ["Manage", "Offices"],
    team: ["Manage", "Practice setup", "Scheduling setup"],
    hours: ["Manage", "Practice setup", "Recurring working hours and blockouts"],
    types: ["Manage", "Visit types"],
    staff: ["Manage", "Practice setup", "Staff access"],
    access: ["Manage", "Sign-in & sessions"],
    groups: ["Manage", "Permission groups"],
    notes: ["Manage", "Note templates"],
    fees: ["Manage", "Practice setup", "Fee schedules"],
    codes: ["Manage", "Practice setup", "Procedure code catalog"],
    recall: ["Schedule", "Recall center"],
    reminders: ["Inbox", "Reminders"],
    patients: ["Patients", "Directory"],
    import: ["Manage", "Patient import"],
    schedule: ["Schedule", "Appointments"],
    backup: ["Manage", "Backup & recovery"],
    forms: ["Forms", "Patient forms"],
  };
  action("sg-link", (key) => {
    const [name, section, anchor] = links[key];
    go(name, section);
    if (!anchor) return;
    const heading = [...document.querySelectorAll("#content .panel h3")].find(
      (h) => h.textContent.trim() === anchor,
    );
    if (heading) {
      heading.closest(".panel").scrollIntoView({ block: "start" });
      heading.tabIndex = -1;
      heading.focus({ preventScroll: true });
    }
  });
  action("sg-open", () => go("Manage", "Setup guide"));
  function guide(data) {
    info = data;
    const c = data.counts;
    const tasks = [
      [
        "Office details",
        "Name the practice, choose a primary office and set the print heading.",
        c.office_profiles && c.office_sites,
        "office",
      ],
      [
        "Providers & chairs",
        "Choose who works in each operatory and set hygiene defaults.",
        c.providers && c.operatories,
        "team",
      ],
      [
        "Working hours",
        "Set regular hours, breaks and exceptions for your teams.",
        c.hours,
        "hours",
      ],
      ["Visit types", "Choose durations, priority and calendar colors.", c.visit_types, "types"],
      ["Staff access", "Add individual logins for team members.", c.staff > 1, "staff"],
      [
        "Account protection",
        `${c.authenticators} of ${c.staff} active staff use an authenticator. Manage your own sign-in here.`,
        c.authenticators === c.staff,
        "access",
      ],
      [
        "Procedure catalog",
        "Enter the practice’s procedure descriptions and timing.",
        c.procedure_catalog_versions,
        "codes",
      ],
      ["Fees", "Maintain dated fee schedules for charges and estimates.", c.fee_schedules, "fees"],
      [
        "Clinical notes",
        "Create reusable note templates and prompts.",
        c.progress_templates,
        "notes",
      ],
      ["Patient forms", "Prepare forms for intake and consent.", c.form_templates, "forms"],
      [
        "Recall intervals",
        "Choose which services open the next recall cycle.",
        c.recare_types,
        "recall",
      ],
      [
        "Reminders",
        "Choose when to review upcoming visits and recalls.",
        c.reminder_rules,
        "reminders",
      ],
      [
        "Patient directory",
        "Register fictional patients or review a patient import.",
        c.patients,
        "patients",
      ],
      [
        "First appointment",
        "Book a visit on the schedule and review the time and room.",
        c.appointments,
        "schedule",
      ],
      [
        "Backup rehearsal",
        "Check a copy and review its totals before downloading.",
        c.trials,
        "backup",
      ],
    ];
    const done = tasks.filter((r) => r[2]).length;
    const items = (first, end) =>
      tasks
        .slice(first, end)
        .map(
          ([title, description, ok, link]) =>
            `<div class="sg-item"><span class="sg-progress ${ok ? "ready" : ""}" aria-label="${ok ? "Configured" : "Optional setup"}">${ok ? "✓" : "○"}</span><div><strong>${esc(title)}</strong><p>${esc(description)}</p></div>${b(`Open ${title.toLowerCase()}`, `sg-link:${link}`)}</div>`,
        )
        .join("");
    const last = data.last,
      available = data.available;
    const message = available
      ? "Start with a practice name, location, providers and rooms. Review all changes before saving."
      : last
        ? `Initial setup saved by ${last.by} on ${date(last.created_at)}. Use the checklist below to keep settings current.`
        : "Review your existing setup below. Each section opens its current settings.";
    return `<div id="setup-guide">${toolbar("Setup guide", "Fictional practice · Optional steps adjust as you configure the workspace.", actions(b("Refresh checklist", "refresh"), b("Import patient records", "sg-link:import")))}
    <div class="sg-hero"><div><span class="sg-caption">${done} of ${tasks.length} configured</span><h2>${esc(available ? "Get ready for your first visit" : completed ? "Your practice is set up" : rows("office_profiles").at(-1)?.name || "Practice checklist")}</h2><p>${esc(message)}</p>
    <div class="sg-track"><div style="width:${Math.round((100 * done) / tasks.length)}%"></div></div></div>
    <div>${available ? b("Start guided setup", "sg-start", "") : actions(b("Go to schedule", "sg-link:schedule", ""), b("Review staff permissions", "sg-link:groups"))}</div></div>
    <div class="sg-guide">${panel("Office & schedule", items(0, 4))}${panel("Staff & pricing", items(4, 8))}${panel("Clinical records & follow-up", items(8, 12))}${panel("First visits & backup", items(12))}</div>
    ${notice("This checklist reflects entries in the current database. Review provider coverage, role assignments and fees individually. Use fictional information throughout.")}</div>`;
  }
  section(
    "Manage",
    "Practice setup",
    "Setup guide",
    () => (session ? screen() : remote("office/setup", guide)),
    () => role("admin"),
  );
  function start() {
    const existing = info.existing;
    const providers = existing.providers.length
      ? existing.providers.map((name) => ({
          name,
          abbreviation: name
            .split(/\s+/)
            .map((p) => p[0])
            .join("")
            .slice(0, 6)
            .toUpperCase(),
        }))
      : [blankProvider()];
    const rooms = existing.rooms.length
      ? existing.rooms.map((name) => ({ ...blankRoom(), name, provider: providers[0].name }))
      : [{ ...blankRoom(), name: "Room 1" }];
    session = {
      step: 0,
      id: requestId(),
      hoursEnabled: !existing.visits,
      edited: 0,
      office: {
        name: "",
        phone: "",
        email: "",
        address: "",
        hours: "",
        directions: "",
        show_letterhead: true,
        footer: "",
      },
      site: "Main office",
      code: "MAIN",
      providers,
      rooms,
      hours: {
        date_from: existing.today,
        date_to: existing.through,
        start_time: "08:00",
        end_time: "17:00",
        weekdays: [1, 2, 3, 4, 5],
        pause_start: "",
        pause_end: "",
      },
      visits: starterVisits(),
    };
    go("Manage", "Setup guide");
  }
  action("sg-start", start);
  function brand() {
    const p = session.office;
    return `<h3>Practice identity</h3><p>Use fictional details. Office contact information appears on the patient portal.</p><div class="sg-fields">
      ${field("name", "Practice name", "text", p.name, 'required maxlength=140 placeholder="Example Family Dental"')}
      ${field("site", "First office name", "text", session.site, "required maxlength=140")}
      ${field("code", "Office code", "text", session.code, 'required maxlength=16 pattern="[A-Za-z0-9\\-]+"')}
      ${field("phone", "Office phone", "tel", p.phone, "maxlength=100")}
      ${field("email", "Office email", "email", p.email, "maxlength=200")}
      ${field("hours", "Hours shown to patients", "text", p.hours, 'maxlength=150 placeholder="Mon–Fri, 8 am to 5 pm"')}
      ${field("address", "Street address", "textarea", p.address, "maxlength=450")}
      ${field("directions", "Directions", "textarea", p.directions, "maxlength=450")}
      ${check("show_letterhead", "Show practice letterhead in print previews", p.show_letterhead ? "checked" : "")}
      ${field("footer", "Print footer", "text", p.footer, "maxlength=250")}
    </div><p>Office codes are permanent. Weekly booking hours are configured separately.</p>`;
  }
  const drop = (kind, i, label) =>
    b("Remove", `sg-drop:${kind}:${i}`, "secondary", `aria-label="Remove ${label} ${i + 1}"`);
  const fixed = (kind, i) => i < info.existing[kind].length;
  const retain = (kind, i) => (fixed(kind, i) ? `<span class="sg-retain">In use</span>` : "");
  function roster() {
    const providerLines = session.providers
      .map(
        (p, i) => `<div class="sg-provider sg-line">
   ${field("provider_" + i, `Provider ${i + 1}`, "text", p.name, `required maxlength=140 ${fixed("providers", i) ? "readonly" : ""}`)}
   ${field("initials_" + i, `Abbreviation ${i + 1}`, "text", p.abbreviation, "required maxlength=10")}
   ${retain("providers", i) || (session.providers.length > 1 ? drop("providers", i, "provider") : "")}</div>`,
      )
      .join("");
    const roomLines = session.rooms
      .map(
        (r, i) => `<div class="sg-line sg-room">
    ${field("room_" + i, `Room ${i + 1} name`, "text", r.name, `required maxlength=140 ${fixed("rooms", i) ? "readonly" : ""}`)}
    ${select("default_" + i, `Default provider ${i + 1}`, providerOptions(), r.provider)}
    ${check("hygiene_" + i, `Hygiene room ${i + 1}`, r.is_hygiene ? "checked" : "")}
    ${retain("rooms", i) || (session.rooms.length > 1 ? drop("rooms", i, "room") : "")}</div>`,
      )
      .join("");
    return `<h3>Providers</h3><p>These are schedule names. Staff sign-ins are managed separately. Names already in use must be kept.</p>
    ${providerLines}${session.providers.length < 12 ? b("Add another provider", "sg-add:providers") : ""}
    <h3>Rooms</h3><p>All rooms will belong to ${esc(session.site)} starting ${esc(info.existing.today)}. A default provider fills the booking form.</p>
    ${roomLines}${session.rooms.length < 16 ? b("Add another room", "sg-add:rooms") : ""}`;
  }
  function providerOptions() {
    return [
      ["", "No default"],
      ...session.providers.filter((p) => p.name).map((p) => [p.name, p.name]),
    ];
  }
  function weekly() {
    const h = session.hours;
    return `<h3>Weekly booking hours</h3><p>Apply the same windows to each provider in every room. To configure different schedules individually later, leave this off.</p>
    ${check("enable", "Set regular hours now", session.hoursEnabled ? "checked" : "")}
    <fieldset class="sg-schedule"${session.hoursEnabled ? "" : " hidden disabled"}>
     <legend>Working days</legend><div class="sg-days">${dates.map((n, i) => check(`day${i + 1}`, n, h.weekdays.includes(i + 1) ? "checked" : "")).join("")}</div>
     <div class="sg-fields">
      ${field("date_from", "Start date", "date", h.date_from, "required")}${field("date_to", "Last day", "date", h.date_to, "required")}
      ${field("start_time", "Open at", "time", h.start_time, "required")}${field("end_time", "Close at", "time", h.end_time, "required")}
      ${field("pause_start", "Break starts (optional)", "time", h.pause_start)}${field("pause_end", "Break ends (optional)", "time", h.pause_end)}
     </div>
     ${notice("The schedule will accept new visits only in matching working windows. Extend hours before the last day to keep future dates bookable. Existing appointments and reserved openings are checked in the review.")}
    </fieldset><p class="sg-skip"${session.hoursEnabled ? " hidden" : ""}>Booking will remain unrestricted by regular hours until you add them. You can set up each provider and chair from Practice setup.</p>`;
  }
  function types() {
    return `<h3>Visit types</h3><p>Customize or remove these optional scheduling presets. They do not post charges or add services to a chart.</p>
   ${session.visits
     .map(
       (v, i) => `<section class="sg-type">
    <div class="sg-type-head"><strong>Type ${i + 1}</strong>${drop("visits", i, "type")}</div>
    <div class="sg-fields">
    ${field("type_" + i, `Type name ${i + 1}`, "text", v.name, "required maxlength=140")}
    ${field("reason_" + i, `Visit reason ${i + 1}`, "text", v.reason, "required maxlength=140")}
    </div>
    <div class="sg-triplet">
    ${field("minutes_" + i, `Minutes ${i + 1}`, "number", v.minutes, "required min=5 max=720 step=5")}
    ${select(
      "priority_" + i,
      `Priority ${i + 1}`,
      [
        ["normal", "Normal"],
        ["asap", "ASAP"],
      ],
      v.priority,
    )}
    ${select(
      "color_" + i,
      `Color ${i + 1}`,
      palette.map((c) => [c, c[0].toUpperCase() + c.slice(1)]),
      v.color,
    )}
    </div></section>`,
     )
     .join("")}
    ${actions(session.visits.length < 16 ? b("Add visit type", "sg-add:visits") : "", session.visits.length ? b("Clear all types", "sg-clear-types") : b("Use example types", "sg-restore-types"))}`;
  }
  function review() {
    const r = session.review,
      p = session.office,
      h = session.hours;
    const groups = [
      [
        "Practice",
        facts({
          "Practice name": r.name,
          "Primary office": `${r.site} (${r.code})`,
          Effective: r.effective,
          Address: p.address,
          Phone: p.phone,
          Email: p.email,
          "Shown hours": p.hours,
          Directions: p.directions,
          Letterhead: p.show_letterhead ? "Enabled" : "Off",
          Footer: p.footer,
        }),
      ],
      [
        "People & rooms",
        `<div class="sg-review-cols"><div><strong>${r.providers} provider${r.providers === 1 ? "" : "s"}</strong>${session.providers.map((v) => `<p>${esc(v.name)} · ${esc(v.abbreviation)}</p>`).join("")}</div>
     <div><strong>${r.rooms} room${r.rooms === 1 ? "" : "s"}</strong>${session.rooms.map((v) => `<p>${esc(v.name)} · ${esc(v.provider || "No default")}${v.is_hygiene ? " · Hygiene" : ""}</p>`).join("")}</div></div>`,
      ],
      [
        "Weekly hours",
        r.hours
          ? `${facts({ Days: h.weekdays.map((n) => dates[n - 1].slice(0, 3)).join(", "), "Booking hours": `${h.start_time} – ${h.end_time}`, Break: h.pause_start ? `${h.pause_start} – ${h.pause_end}` : "None", Dates: `${h.date_from} – ${h.date_to}` })}<p>${r.hours} weekly schedule rule${r.hours === 1 ? "" : "s"} covering every provider and room combination.</p>`
          : notice("No regular working hours will be set."),
      ],
      [
        "Visit types",
        r.visits
          ? session.visits
              .map(
                (v) =>
                  `<p><strong>${esc(v.name)}</strong> · ${v.minutes} min · ${esc(v.priority)} · ${esc(v.color)} · ${esc(v.reason)}</p>`,
              )
              .join("")
          : notice("No visit presets selected."),
      ],
    ];
    return `<h3>Review practice setup</h3><p>The rehearsal passed. ${r.existing_visits ? `${r.existing_visits} scheduled or in-progress visit${r.existing_visits === 1 ? "" : "s"} will stay in place.` : "No existing appointments will be affected."}</p>
   ${groups.map(([title, content], i) => `<div class="sg-type"><div class="sg-type-head"><strong>${title}</strong>${b("Edit " + title.toLowerCase(), `sg-edit:${i}`)}</div>${content}</div>`).join("")}
   ${confirm("I reviewed the practice, schedule, and location assignments. Apply these settings together.")}`;
  }
  function screen() {
    const i = session.step;
    return `<div id="setup-guide">
   ${toolbar("Practice setup", "Nothing is saved until you confirm the final review.", b("Discard setup", "sg-discard"))}
   <div class="sg-steps">${phase.map((title, j) => `<div class="${j === i ? "sg-current" : j < i ? "sg-done" : ""}" ${j === i ? 'aria-current="step"' : ""}><span>${j < i ? "✓" : j + 1}</span>${esc(title)}</div>`).join("")}</div>
   <form id="sg-form" class="panel"><div class="sg-body">${[brand, roster, weekly, types, review][i]()}</div>
   <div class="sg-footer"><p id="sg-error" role="alert"></p><div class="actions">${i ? b("Back", "sg-back") : ""}<button type="submit">${["Continue to rooms", "Continue to hours", "Continue to visit types", "Review settings", "Apply practice setup"][i]}</button></div></div></form>
   </div>`;
  }
  function capture(form) {
    if (!form || !session || session.step === 4) return;
    const d = Object.fromEntries(new FormData(form));
    const s = session;
    if (s.step === 0) {
      for (const key of Object.keys(s.office))
        s.office[key] = key === "show_letterhead" ? !!d[key] : (d[key] ?? "");
      s.site = d.site;
      s.code = d.code;
    } else if (s.step === 1) {
      s.providers = s.providers.map((p, i) => ({
        name: d["provider_" + i].trim(),
        abbreviation: d["initials_" + i].trim(),
      }));
      s.rooms = s.rooms.map((r, i) => ({
        name: d["room_" + i].trim(),
        provider: d["default_" + i] || "",
        is_hygiene: !!d["hygiene_" + i],
      }));
    } else if (s.step === 2) {
      s.hoursEnabled = !!d.enable;
      if (!form.querySelector("fieldset").disabled) {
        for (const k of [
          "date_from",
          "date_to",
          "start_time",
          "end_time",
          "pause_start",
          "pause_end",
        ])
          s.hours[k] = d[k] || "";
        s.hours.weekdays = dates.map((_, i) => i + 1).filter((n) => d["day" + n]);
      }
    } else {
      s.visits = s.visits.map((v, i) => ({
        name: d["type_" + i],
        reason: d["reason_" + i],
        color: d["color_" + i],
        priority: d["priority_" + i],
        minutes: +d["minutes_" + i],
      }));
    }
    s.edited++;
  }
  document.addEventListener("input", (e) => {
    const form = e.target.closest("#sg-form");
    if (!form || !session) return;
    capture(form);
    if (e.target.name === "enable") {
      const box = form.querySelector("fieldset");
      box.hidden = box.disabled = !session.hoursEnabled;
      form.querySelector(".sg-skip").hidden = session.hoursEnabled;
    }
    if (e.target.name?.startsWith("provider_")) {
      for (const [i, node] of [...form.querySelectorAll('select[name^="default_"]')].entries()) {
        const old = node.value;
        node.replaceChildren(
          ...providerOptions().map(([value, label]) => new Option(label, value)),
        );
        node.value = session.providers.some((p) => p.name === old) ? old : "";
        session.rooms[i].provider = node.value;
      }
    }
  });
  function move(index) {
    session.step = index;
    session.edited++;
    render();
    window.scrollTo(0, 0);
    const heading = $("#sg-form h3");
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
  }
  action("sg-add", (kind) => {
    capture($("#sg-form"));
    session[kind].push({ providers: blankProvider, rooms: blankRoom, visits: blankVisit }[kind]());
    if (kind === "rooms" && session.providers.length === 1)
      session.rooms.at(-1).provider = session.providers[0].name;
    render();
    const field =
      { providers: "provider_", rooms: "room_", visits: "type_" }[kind] +
      (session[kind].length - 1);
    $("#sg-form").elements.namedItem(field)?.focus();
  });
  action("sg-drop", (kind, i) => {
    capture($("#sg-form"));
    if (kind !== "visits" && fixed(kind, +i)) return;
    session[kind].splice(+i, 1);
    render();
  });
  action("sg-clear-types", () => {
    session.visits = [];
    session.edited++;
    render();
  });
  action("sg-restore-types", () => {
    session.visits = starterVisits();
    session.edited++;
    render();
  });
  action("sg-edit", (i) => move(+i));
  action("sg-back", () => {
    capture($("#sg-form"));
    move(session.step - 1);
  });
  action("sg-discard", () =>
    dialog(
      "Discard setup",
      confirm("Clear my unsaved setup. Existing records will stay unchanged."),
      () => {
        session = null;
      },
      "Discard changes",
    ),
  );
  document.addEventListener("submit", async (e) => {
    const form = e.target;
    if (form.id !== "sg-form") return;
    e.preventDefault();
    if (!session || form.dataset.saving) return;
    capture(form);
    const s = session;
    const version = s.edited;
    const epoch = window.enamelSessionEpoch;
    const same = () =>
      s === session &&
      epoch === window.enamelSessionEpoch &&
      version === s.edited &&
      form.isConnected;
    const displayError = form.querySelector("#sg-error");
    displayError.textContent = "";
    form.dataset.saving = "1";
    const draft = {
      office: s.office,
      site: s.site,
      code: s.code,
      providers: s.providers,
      rooms: s.rooms,
      hours: s.hoursEnabled ? s.hours : null,
      visits: s.visits,
    };
    try {
      if (s.step < 3) {
        if (s.step === 2 && s.hoursEnabled && !s.hours.weekdays.length)
          throw Error("Select a working day or leave regular hours off.");
        move(s.step + 1);
        return;
      }
      form.inert = true;
      if (s.step === 3) {
        const result = await api("office/setup-preview", { draft });
        if (same()) {
          s.review = result;
          move(4);
        }
      } else {
        await api("office/setup-apply", {
          draft,
          expected: s.review,
          request_id: s.id,
          confirm: true,
        });
        if (s === session && epoch === window.enamelSessionEpoch) {
          session = null;
          completed = true;
          await load();
          if ($("#setup-guide")) window.scrollTo(0, 0);
        }
      }
    } catch (error) {
      if (same()) displayError.textContent = error.message;
    } finally {
      form.inert = false;
      delete form.dataset.saving;
    }
  });
  window.addEventListener("enamel-logout", () => {
    session = null;
    info = null;
    completed = false;
  });
})();

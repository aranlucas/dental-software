"use strict";
(() => {
  const {
    records: rows,
    byId: get,
    role,
    section,
    action,
    button: b,
    dialog,
    select,
    actions,
    note,
    notice,
    confirm,
    check,
    requestId,
    paper,
    events,
    download,
  } = workspace;
  const languages = window.enamelReminderLanguages;
  const households = window.enamelReminderHouseholds;
  const channels = {
    portal: "Patient portal",
    phone: "Phone",
    text: "Text",
    email: "Email",
    letter: "Letter",
  };
  const types = {
    confirmation: "Confirmation request",
    appointment: "Appointment reminder",
    recall: "Recall due",
    followup: "After visit",
    missed: "Missed visit",
  };
  const presets = {
    confirmation: [
      "Confirm your visit",
      "Hi {first}, please confirm your visit at {practice} on {date} at {time}. Contact us if you need to reschedule.",
      -72,
      72,
    ],
    appointment: [
      "Upcoming appointment",
      "Hi {first}, we look forward to your appointment with {provider} on {date} at {time}. Thank you, {practice}.",
      -24,
      24,
    ],
    recall: [
      "Time to schedule",
      "Hi {first}, your next visit is due on {date}. Contact {practice} to arrange a time.",
      -168,
      336,
    ],
    followup: [
      "After your visit",
      "Hi {first}, thank you for visiting {practice} on {date}. Please contact our office if you have any questions.",
      0,
      72,
    ],
    missed: [
      "Find another time",
      "Hi {first}, we missed you on {date}. Please contact {practice} to find a new appointment time.",
      0,
      168,
    ],
  };
  const rules = () => rows("reminder_rules").filter((r) => r.status === "active");
  const prefs = (pid) =>
    rows("reminder_settings")
      .filter((r) => r.patient_id === pid)
      .at(-1);
  const permitted = () => role("admin", "clinician", "receptionist");
  const label = (id) => get("reminder_rules", id)?.name || `Rule #${id}`;
  const preferenceSummary = (r) =>
    r
      ? [
          r.household
            ? `Household · ${r.household.channels.map((k) => channels[k]).join(", ")} through ${r.household.through}`
            : "",
          r.pause_through >= localDate() ? `Paused through ${r.pause_through}` : "",
          r.blocked_channels.length
            ? `Off · ${r.blocked_channels.map((n) => channels[n]).join(", ")}`
            : "",
          r.blocked_events.length
            ? `Excluded · ${r.blocked_events.map((n) => types[n]).join(", ")}`
            : "",
        ]
          .filter(Boolean)
          .join(" / ") || "No reminder restrictions"
      : "No reminder restrictions";
  const when = (v) => v?.replace("T", " ") || "—";
  const dueTime = (r) =>
    `${Math.abs(r.offset_hours)} hours ${r.offset_hours < 0 ? "before" : "after"} · ${r.window_hours} hour window`;
  const stages = { due: "Due now", pending: "Prepared", rules: "Rules", history: "History" };
  let stage = "due",
    ruleId = "",
    channel = "",
    onlyPatient = false,
    reviewed = [],
    generation = 0;
  window.addEventListener("enamel-logout", () => {
    stage = "due";
    ruleId = channel = "";
    onlyPatient = false;
    reviewed = [];
    generation++;
  });
  function rulesPage() {
    const active = rules(),
      old = rows("reminder_rules").filter((r) => r.status !== "active");
    const list = (rules) =>
      table(
        ["Name", "Channel", "Timing", "Message", "Actions"],
        rules.map((r) =>
          row([
            `<strong>${esc(r.name)}</strong><p>${esc(types[r.event])}</p>${badge(r.status)}`,
            channels[r.channel],
            esc(dueTime(r)),
            `<b>${esc(r.subject)}</b><p>${esc(r.body)}</p>${languages.review(r)}`,
            r.status === "active"
              ? actions(
                  b("Check due", `rem-due:${r.id}`),
                  role("admin")
                    ? b("Revise", `rem-rule:${r.id}`) + b("Archive", `rem-archive:${r.id}`)
                    : "",
                )
              : esc(r.recorded_by?.name),
          ]),
        ),
      );
    return (
      panel(
        "Active rules",
        active.length
          ? list(active)
          : `<div class="body">${notice("An administrator can start with a confirmation, appointment, recall, after-visit or missed-visit template.")}</div>`,
        role("admin") ? b("New rule", "rem-rule", "") : "",
      ) +
      (old.length
        ? `<details class="body"><summary>Past rules (${old.length})</summary>${list(old)}</details>`
        : "")
    );
  }
  function filters() {
    return `<div class="rem-filters">${select(
      "rem_rule",
      "Rule",
      [
        ["", "All rules"],
        ...rows("reminder_rules")
          .filter((r) => r.status === "active" || stage !== "due")
          .map((r) => [r.id, r.name + (r.status === "active" ? "" : ` · #${r.id} ${r.status}`)]),
      ],
      ruleId,
    )}
 ${select("rem_channel", "Channel", [["", "All channels"], ...Object.entries(channels)], channel)}
 ${current() ? check("rem_patient", `Only ${current().name}`, onlyPatient ? "checked" : "") : ""}
 </div>`;
  }
  function message(d) {
    return `<div class="rem-message">${languages.label(d.language)}<b lang="${esc(d.language?.code || "en")}" dir="auto">${esc(d.subject)}</b><p lang="${esc(d.language?.code || "en")}" dir="auto">${esc(d.body)}</p></div>`;
  }
  function historyPage() {
    const items = rows("reminder_items")
      .filter((i) => i.status !== "pending" && filter(i.draft))
      .reverse();
    return (
      filters() +
      panel(
        `Reminder history · ${items.length}`,
        items.length
          ? table(
              ["Patient", "Rule", "Visit or due date", "Outcome", "Details"],
              items.map((i) =>
                row([
                  esc(i.draft.name),
                  `${esc(label(i.draft.rule_id))}<p>Batch #${i.run_id} · ${channels[i.draft.channel]}</p>`,
                  esc(when(i.draft.source_date)),
                  badge(i.status.replaceAll("_", " ")),
                  `<details><summary>View message</summary>${message(i.draft)}${events(i)}</details>${households.history(i, onlyPatient)}`,
                ]),
              ),
            )
          : `<div class="body">${notice("No processed reminders match these filters.")}</div>`,
      )
    );
  }
  const filter = (d) =>
    (!channel || d.channel === channel) &&
    (!ruleId || d.rule_id === Number(ruleId)) &&
    (!onlyPatient || !current() || d.patient_id === patientId);
  function worklist(result) {
    const preparing = stage === "due";
    reviewed = (preparing ? result.matched.map((draft) => ({ draft })) : result.items).filter((i) =>
      filter(i.draft),
    );
    const ready = reviewed.filter((i) => !i.blocked);
    const skipped = (result.excluded || []).filter(
      (x) => !channel || get("reminder_rules", x.rule_id)?.channel === channel,
    );
    const options = actions(
      ready.length ? b("Select ready", "rem-select") : "",
      !preparing && reviewed.some((i) => i.blocked) ? b("Select blocked", "rem-blocked") : "",
      ready.length ? b("Preview print", "rem-print") : "",
      !preparing && ready.length ? b("Export CSV", "rem-export") : "",
      !preparing ? households.button(ready) : "",
      preparing ? b("Prepare selected", "rem-prepare", "") : b("Review outcome", "rem-process", ""),
    );
    const list = table(
      ["Select", "Patient", "When", "Channel", "Draft"],
      reviewed.map((i, n) => {
        const d = i.draft;
        return row([
          check(
            "rem_" + n,
            `Select ${d.name}`,
            `aria-label="Select ${esc(d.name)}" data-rem-index="${n}"`,
          ),
          `${esc(d.name)}<p>${esc(label(d.rule_id))}</p>${i.run_id ? `<small>Batch #${i.run_id}</small>` : ""}`,
          `<span class="rem-date">${esc(when(d.source_date))}</span><p>Due <span class="rem-date">${esc(when(d.due_at))}</span></p>`,
          `${esc(channels[d.channel])}${d.channel === "portal" ? "" : `<p>${esc(d.destination)}</p>`}${d.preferred ? `<small>Preference · ${esc(d.preferred)}</small>` : ""}`,
          (i.blocked ? `<p class="rem-excluded">${esc(i.blocked)}</p>` : "") + message(d),
        ]);
      }),
    );
    return (
      panel(
        `${preparing ? "Due now" : "Prepared"} · ${ready.length} ready${reviewed.length > ready.length ? ` · ${reviewed.length - ready.length} blocked` : ""}`,
        reviewed.length
          ? `<div class="rem-list">${list}</div><div class="body rem-footer"><span id="rem-count" role="status">0 selected</span>${options}</div>`
          : `<div class="body">${notice(preparing ? "No eligible reminders in this window. Check rule timing and the exclusions below." : "No reminders awaiting action.")}</div>`,
      ) +
      (skipped.length
        ? panel(
            `Excluded · ${skipped.length}`,
            table(
              ["Patient", "Rule", "Reason"],
              skipped.map((i) =>
                row([esc(patient(i.patient_id)?.name), esc(label(i.rule_id)), esc(i.reason)]),
              ),
            ),
          )
        : "")
    );
  }
  function draw() {
    reviewed = [];
    const pending = rows("reminder_items").filter((i) => i.status === "pending");
    const id = ++generation,
      epoch = window.enamelSessionEpoch;
    const tabBar = Object.entries(stages)
      .map(([key, name]) =>
        b(
          key === "pending" ? `${name} (${pending.length})` : name,
          `rem-stage:${key}`,
          key === stage ? "" : "secondary",
          `aria-pressed="${key === stage}"`,
        ),
      )
      .join("");
    const p = current();
    let content;
    if (stage === "rules" || (stage === "due" && !rules().length)) content = rulesPage();
    else if (stage === "history") content = historyPage();
    else {
      const req =
        stage === "due"
          ? { rule_id: ruleId ? Number(ruleId) : null, patient_id: onlyPatient && p ? p.id : null }
          : {};
      content =
        filters() +
        `<div id="rem-check-${id}" aria-live="polite">${notice("Checking current times, patient choices and prior reminders…")}</div>`;
      queueMicrotask(async () => {
        const box = $(`#rem-check-${id}`);
        if (!box) return;
        try {
          const result = await api("reminders/" + (stage === "due" ? "preview" : "review"), req);
          if (id === generation && epoch === window.enamelSessionEpoch && box.isConnected)
            box.innerHTML = worklist(result);
        } catch (err) {
          if (box.isConnected && epoch === window.enamelSessionEpoch)
            box.innerHTML = notice(err.message);
        }
      });
    }
    return `<div class="reminders">${toolbar("Reminders", "Rules are checked when this page opens or refreshes. No external messages are sent.", b("Refresh", "refresh"))}
 <div class="rem-top">${actions(tabBar)}${p ? `<div><b>${esc(p.name)}</b><p>${esc(preferenceSummary(prefs(p.id)))}</p>${b("Reminder preferences", "rem-settings")}</div>` : ""}</div>${content}</div>`;
  }
  section("Inbox", "Team tasks", "Reminders", draw, permitted);
  action("rem-stage", (key) => {
    stage = key;
    ruleId = channel = "";
    render();
  });
  action("rem-due", (id) => {
    stage = "due";
    ruleId = id;
    channel = "";
    render();
  });
  document.addEventListener("change", (e) => {
    const el = e.target;
    if (!el.closest(".reminders")) return;
    if (el.name === "rem_rule") ruleId = el.value;
    else if (el.name === "rem_channel") channel = el.value;
    else if (el.name === "rem_patient") onlyPatient = el.checked;
    else {
      if (el.hasAttribute("data-rem-index")) updateCount();
      return;
    }
    render();
  });
  function selection() {
    const selected = Array.from(
      document.querySelectorAll(".reminders [data-rem-index]:checked"),
      (el) => reviewed[Number(el.dataset.remIndex)],
    );
    if (!selected.length || selected.length > 100) throw Error("Select 1–100 reminders.");
    return selected;
  }
  function updateCount() {
    const n = document.querySelectorAll(".reminders [data-rem-index]:checked").length;
    if ($("#rem-count")) $("#rem-count").textContent = `${n} selected`;
  }
  function mark(blocked) {
    const boxes = [...document.querySelectorAll(".reminders [data-rem-index]")];
    const select = boxes
      .filter((el) => !!reviewed[+el.dataset.remIndex].blocked === blocked)
      .slice(0, 100);
    const checked = !select.every((el) => el.checked);
    for (const el of boxes) el.checked = select.includes(el) && checked;
    updateCount();
  }
  action("rem-select", () => mark(false));
  action("rem-blocked", () => mark(true));
  function reviewList(items) {
    return `<div class="wide rem-review">${items.map((i) => `<div><b>${esc(i.draft.name)} · ${esc(channels[i.draft.channel])}</b><small>${esc(i.draft.destination)}</small>${i.blocked ? `<p class="rem-excluded">${esc(i.blocked)}</p>` : ""}${message(i.draft)}</div>`).join("")}</div>`;
  }
  action("rem-prepare", () => {
    const list = selection(),
      id = requestId();
    dialog(
      "Prepare reminders",
      note(
        "Check each recipient and message. These will be drafts until you record an outcome or publish to the local portal.",
      ) +
        reviewList(list) +
        confirm("I checked these reminder drafts."),
      async (d) => {
        await api("reminders/prepare", {
          drafts: list.map((i) => i.draft),
          request_id: id,
          confirm: !!d.confirm,
        });
        stage = "pending";
      },
      "Prepare batch",
      true,
    );
  });

  action("rem-combine", () => {
    const epoch = window.enamelSessionEpoch,
      ticket = generation,
      items = selection();
    const live = () =>
      epoch === window.enamelSessionEpoch &&
      generation === ticket &&
      stage === "pending" &&
      !!$(".reminders") &&
      Array.from(
        document.querySelectorAll(".reminders [data-rem-index]:checked"),
        (x) => reviewed[+x.dataset.remIndex].id,
      ).join(",") === items.map((i) => i.id).join(",");
    return households.preview(items, live);
  });
  action("rem-process", () => {
    const items = selection(),
      portal = items.every((i) => i.draft.channel === "portal"),
      manual = items.every((i) => i.draft.channel !== "portal"),
      ready = items.every((i) => !i.blocked),
      phone = items.every((i) => i.draft.channel === "phone");
    const choices = [
      ["", "Choose outcome"],
      ...(ready && portal ? [["portal", "Post in local patient portals"]] : []),
      ...(ready && manual ? [["recorded", "Record contact made outside Enamel"]] : []),
      ...(ready && phone
        ? [
            ["no_answer", "No answer"],
            ["left_message", "Message left"],
          ]
        : []),
      ["discarded", "Discard drafts"],
    ];
    dialog(
      "Review outcome",
      note(
        !ready
          ? "Blocked reminders must be discarded. Clear them separately to retain other drafts."
          : !portal && !manual
            ? "Separate portal messages and manual outreach before recording an outcome."
            : "Only portal messages appear in the patient's local portal. Other outcomes record outreach already attempted by staff.",
      ) +
        reviewList(items) +
        select("outcome", "Outcome", choices, "", "required") +
        field("note", "Internal outcome note", "textarea", "", "maxlength=500 required") +
        confirm("I verified this outcome for each selected patient."),
      async (d) => {
        await api("reminders/process", {
          items: items.map((i) => ({ id: i.id, revision: i.revision, patient_id: i.patient_id })),
          outcome: d.outcome,
          note: d.note,
          confirm: !!d.confirm,
        });
      },
      "Apply outcome",
      true,
    );
  });
  async function verified() {
    const list = selection(),
      preparing = stage === "due",
      epoch = window.enamelSessionEpoch,
      id = generation;
    if (list.some((x) => x.blocked)) throw Error("Remove blocked reminders first.");
    const data = await api("reminders/" + (preparing ? "preview" : "review"), {});
    if (epoch !== window.enamelSessionEpoch || id !== generation || !$(".reminders")) return null;
    const current = preparing
      ? data.matched
      : data.items.filter((i) => !i.blocked).map((i) => i.draft);
    if (
      !list.every((i) =>
        current.some((a) => a.key === i.draft.key && JSON.stringify(a) === JSON.stringify(i.draft)),
      )
    )
      throw Error("These reminders changed. Refresh to check their eligibility.");
    return list.map((i) => i.draft);
  }
  action("rem-print", async () => {
    const drafts = await verified();
    if (!drafts) return;
    paper(
      "Reminder letters",
      drafts
        .map(
          (d) =>
            `<article lang="${esc(d.language?.code || "en")}"><p>${esc(d.name)}</p><p>${esc(d.destination)}</p><h2 dir="auto">${esc(d.subject)}</h2><p class="rem-letter" dir="auto">${esc(d.body)}</p></article>`,
        )
        .join(""),
      "",
      async () => {
        const current = await verified();
        if (!current || JSON.stringify(current) !== JSON.stringify(drafts))
          throw Error("The reminder selection changed. Review the messages again.");
      },
    );
  });
  action("rem-export", async () => {
    const drafts = await verified();
    if (!drafts) return;
    await download(
      "reminder-drafts",
      [
        [
          "Name",
          "Channel",
          "Destination",
          "Subject",
          "Message",
          "Event",
          "Date",
          "Language",
          "Language match",
        ],
        ...drafts.map((d) => [
          d.name,
          d.channel,
          d.destination,
          d.subject,
          d.body,
          d.event,
          d.source_date,
          d.language?.code || "",
          d.language?.mode || "",
        ]),
      ],
      "csv",
    );
  });
  action("rem-rule", (id) => {
    const rule = get("reminder_rules", id),
      key = requestId();
    const event = rule?.event || "confirmation";
    let readLanguages;
    const [subject, body, offset, length] = presets[event];
    dialog(
      rule ? "Revise reminder rule" : "New reminder rule",
      note(
        "Rules produce drafts for staff review. Changing a rule retires its old version and blocks any outstanding drafts from that version.",
      ) +
        field("name", "Rule name", "text", rule?.name || "", "required maxlength=90") +
        select("event", "Reminder type", Object.entries(types), event) +
        select("channel", "Delivery channel", Object.entries(channels), rule?.channel) +
        `<div>${b("Use suggested wording", "rem-preset")}</div>` +
        field(
          "offset_hours",
          "Hours relative to event",
          "number",
          rule?.offset_hours ?? offset,
          'min="-2160" max="2160" required',
        ) +
        field(
          "window_hours",
          "Eligible for (hours)",
          "number",
          rule?.window_hours ?? length,
          'min="1" max="720" required',
        ) +
        note(
          "Negative hours mean before the visit or due date. Follow-up and missed visits use the visit end. Recalls use 9 am on their due date.",
        ) +
        `<div class="wide">${check("skip_confirmed", "Skip confirmed appointments (always for confirmation requests)", rule?.skip_confirmed !== false ? "checked" : "")}</div>` +
        field("subject", "Subject", "text", rule?.subject || subject, "required maxlength=160") +
        field(
          "body",
          "Reminder text",
          "textarea",
          rule?.body || body,
          "required rows=4 maxlength=2400",
        ) +
        note(
          "Use {first}, {name}, {date}, {practice}, {location}, {phone}, {address} and for appointments {provider} and {time}. Missing values exclude the draft. Text messages are limited to 480 characters.",
        ) +
        '<div class="wide" id="rem-languages"></div>',
      async (d) => {
        const result = await api("reminders/rules", {
          name: d.name,
          event: d.event,
          channel: d.channel,
          subject: d.subject,
          body: d.body,
          language_profile: readLanguages(),
          offset_hours: +d.offset_hours,
          window_hours: +d.window_hours,
          skip_confirmed: !!d.skip_confirmed,
          request_id: key,
          previous_id: rule?.id ?? null,
          revision: rule?.revision ?? null,
        });
        stage = "due";
        ruleId = String(result.id);
        channel = "";
      },
      "Save rule",
      true,
    );
    readLanguages = languages.attach(rule?.language_profile);
  });
  action("rem-preset", () => {
    const form = $("#form").elements;
    const [subject, body, offset, length] = presets[form.event.value];
    form.subject.value = subject;
    form.body.value = body;
    form.offset_hours.value = offset;
    form.window_hours.value = length;
    form.subject.dispatchEvent(new Event("input"));
  });
  action("rem-archive", (id) => {
    const rule = get("reminder_rules", id);
    dialog(
      "Archive reminder rule",
      note(`${rule.name} will stop producing reminders. Existing pending drafts will be blocked.`) +
        field("reason", "Reason", "textarea", "", "required maxlength=500"),
      async (d) =>
        api(`reminders/rules/${id}/archive`, { revision: rule.revision, reason: d.reason }),
      "Archive rule",
    );
  });
  action("rem-settings", () => {
    const p = current(),
      r = prefs(patientId);
    const family = households.form(p, r);
    const options = (values, set) =>
      `<div class="rem-choices">${Object.entries(values)
        .map(([key, name]) => check(`deny_${key}`, name, set?.includes(key) ? "checked" : ""))
        .join("")}</div>`;
    dialog(
      `Reminder preferences · ${p.name}`,
      note(
        "Select the channels and reminders to block. This applies to reminder batches and the return list. Text consent must still be on file for text reminders.",
      ) +
        `<div class="wide"><b>Block channels</b>${options(channels, r?.blocked_channels)}</div><div class="wide"><b>Block reminder types</b>${options(types, r?.blocked_events)}</div>` +
        field("pause_through", "Pause through (optional)", "date", r?.pause_through || "") +
        family.html +
        field("note", "Source of these choices", "textarea", "", "required maxlength=500") +
        confirm(
          "I verified this patient's current reminder choices, including any changes to previous opt-outs.",
        ),
      async (d) =>
        api("reminders/settings", {
          patient_id: p.id,
          prior_id: r?.id ?? null,
          blocked_channels: Object.keys(channels).filter((k) => d["deny_" + k]),
          blocked_events: Object.keys(types).filter((k) => d["deny_" + k]),
          pause_through: d.pause_through,
          household: family.read(d),
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Save preferences",
      true,
    );
  });
})();

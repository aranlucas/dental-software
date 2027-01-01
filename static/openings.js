"use strict";
(() => {
  const {
    section,
    action,
    role,
    notice,
    button: b,
    dialog,
    records: rows,
    byId: get,
    go,
    note,
    select,
    check,
    confirm,
    requestId,
    actions,
    events,
    summary,
    facts,
  } = workspace;
  const allowed = () => role("admin", "clinician", "receptionist");
  const prefs = (pid) =>
    rows("opening_preferences")
      .filter((p) => p.patient_id === pid)
      .at(-1);
  const names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const heading = { earlier: "Earlier time", missed: "Missed visit", queue: "Waiting list" };
  const live = (o) =>
    o.status === "held" && o.expires * 1000 > Date.now() && new Date(o.slot.start) > new Date();
  const dateTime = (s) => s?.slice(0, 16).replace("T", " ") || "—";
  const range = (a) => `${dateTime(a.start)}–${a.end.slice(11, 16)}`;
  const details = (p) =>
    p
      ? `${p.status === "pause" ? "Pause" : p.days.map((i) => names[i - 1]).join(" ") + " · " + p.earliest + "–" + p.latest + " · " + p.notice_minutes + " min notice"} · ${p.from} to ${p.through}`
      : "No extra time limits";
  const duration = (a) => Math.round((Date.parse(a.end + "Z") - Date.parse(a.start + "Z")) / 60000);
  const primary = (kind, fallback) => rows(kind).find((r) => r.active !== false)?.name || fallback;
  let search = null;
  window.addEventListener("enamel-logout", () => (search = null));
  function results() {
    if (!search) return "";
    const q = search.opening;
    const strip = table(
      ["Patient", "Request", "Proposed visit", "Preferences", "Next step"],
      search.matches.map((m, i) => {
        const p = patient(m.patient_id);
        return row([
          person(p),
          `${badge(m.priority === "asap" ? "ASAP" : heading[m.category])}<p>${esc(m.slot.reason)}</p>${m.source_start ? `<small>${esc(m.source_status)} · ${dateTime(m.source_start)}</small>` : `Queue #${m.source_id}`}`,
          `${range(m.slot)}<p>${m.duration} min · ${esc(m.slot.provider)} · ${esc(m.slot.operatory)}</p>`,
          `${esc(details(prefs(m.patient_id)))}<p>${esc(p.contact_preference || "")}</p>`,
          b("Offer time", `opening-propose:${i}`, ""),
        ]);
      }),
    );
    return panel(
      `${search.matches.length} ${search.matches.length === 1 ? "match" : "matches"} · ${esc(dateTime(q.start))} · ${q.minutes} min · ${esc(q.provider)} / ${esc(q.operatory)}`,
      search.matches.length
        ? `<div class="opening-results">${strip}</div>`
        : `<div class="body">${notice("No eligible visits fit this opening. Check the room, provider, duration and patient preferences.")}</div>`,
      actions(b("Edit search", "opening-search:again"), b("Clear", "opening-clear")),
    );
  }
  function draw() {
    const now = new Date(),
      all = rows("opening_offers").slice().reverse(),
      pending = all.filter(live),
      queue = rows("appointment_queue").filter((a) =>
        ["planned", "unscheduled"].includes(a.status),
      ),
      asap = rows("appointments").filter(
        (a) => a.priority === "asap" && a.status === "scheduled" && new Date(a.start) > now,
      ),
      recent = rows("appointments")
        .filter(
          (a) =>
            ["cancelled", "broken"].includes(a.status) &&
            new Date(a.start) > now &&
            (window.enamelOffice?.matches(a) ?? true),
        )
        .sort((a, b) => a.start.localeCompare(b.start)),
      p = current(),
      pref = prefs(patientId);
    const prior = all.filter((o) => !live(o));
    const lists = pending.length
      ? panel(
          "Reserved openings",
          table(
            ["Patient", "Time", "Provider / room", "Held until", "Action"],
            pending.map((o) =>
              row([
                person(patient(o.patient_id)),
                esc(range(o.slot)),
                esc(`${o.slot.provider} · ${o.slot.operatory}`),
                `${esc(new Date(o.expires * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }))}<p>${esc(o.channel.replace("_", " "))}</p>`,
                actions(
                  b("Record response", `opening-reply:${o.id}`, ""),
                  o.channel === "portal"
                    ? b("Patient access", `jump:Patients:${o.patient_id}:Patient portal`)
                    : "",
                ),
              ]),
            ),
          ),
        )
      : "";
    return (
      toolbar(
        "Fill openings",
        "Match an available time to a patient who can use it.",
        b("Refresh", "opening-refresh") + b("Match a time", "opening-search", ""),
      ) +
      summary([
        ["Waiting list", queue.length, "Planned or unscheduled"],
        ["ASAP", asap.length, "Wants an earlier visit"],
        ["Cancelled times", recent.length, "Check for availability"],
        ["On hold", pending.length, "Across locations"],
      ]) +
      results() +
      lists +
      (p
        ? panel(
            `Short notice · ${esc(p.name)}`,
            `<div class="body"><strong>${esc(details(pref))}</strong><p>${esc(pref?.note || "Use this patient's availability for short-notice offers. Original provider by default.")}</p></div>`,
            b("Edit availability", "opening-preference"),
          )
        : "") +
      panel(
        "Future cancellations",
        recent.length
          ? table(
              ["Previous time", "Provider / room", "Duration", "Check"],
              recent.map((a) =>
                row([
                  esc(range(a)),
                  esc(`${a.provider} · ${a.operatory}`),
                  `${duration(a)} min`,
                  b("Find matches", `opening-search:${a.id}`),
                ]),
              ),
            )
          : `<div class="body">${notice("No future cancellations in view. Use Match a time for any gap in the schedule.")}</div>`,
      ) +
      panel(
        "Requests for earlier visits",
        asap.length
          ? table(
              ["Patient", "Current time", "Visit", "Availability"],
              asap.map((a) =>
                row([
                  person(patient(a.patient_id)),
                  esc(range(a)),
                  `${esc(a.reason)} · ${duration(a)} min`,
                  esc(details(prefs(a.patient_id))),
                ]),
              ),
            )
          : `<div class="body">${notice("Mark a scheduled appointment ASAP or plan a visit in the appointment queue. Recent missed visits can also appear in a match.")}</div>`,
      ) +
      (prior.length
        ? panel(
            "Offer history",
            table(
              ["Patient", "Opening", "Outcome", "History"],
              prior.map((o) =>
                row([
                  esc(patient(o.patient_id)?.name),
                  esc(range(o.slot)),
                  badge(o.status === "held" ? "expired" : o.status),
                  `<details><summary>${esc(o.channel.replace("_", " "))} · ${esc(o.recorded_by?.name)}</summary><p>${esc(o.request.note)}</p>${events(o)}</details>`,
                ]),
              ),
            ),
          )
        : "")
    );
  }
  section("Schedule", "Appointments", "Fill openings", draw, allowed);
  action("opening-refresh", async () => {
    search = null;
    await load();
  });
  action("opening-clear", () => {
    search = null;
    render();
  });
  function searchDialog(seed = {}) {
    const start =
      seed.start?.slice(0, 16) || `${day > localDate() ? day : dayOffset(localDate(), 1)}T09:00`;
    const epoch = window.enamelSessionEpoch;
    dialog(
      "Match an opening",
      note(
        "ASAP first, then queued and recent missed visits. Each match includes required provider time and room availability. A search places no holds.",
      ) +
        field("start", "Opening starts", "datetime-local", start, "required") +
        field(
          "minutes",
          "Available minutes",
          "number",
          Math.min(720, seed.minutes || (seed.end ? duration(seed) : 60)),
          'min="5" max="720" required',
        ) +
        catalogField(
          "providers",
          "provider",
          "Opening provider",
          seed.provider || primary("providers", "Dr. Morgan"),
        ) +
        catalogField(
          "operatories",
          "operatory",
          "Opening room",
          seed.operatory || primary("operatories", "Room 1"),
        ),
      async (d) => {
        const response = await api("openings/matches", { ...d, minutes: +d.minutes });
        if (epoch === window.enamelSessionEpoch && tab === "Schedule" && $("#dialog").open) {
          search = response;
          go("Schedule", "Fill openings");
        }
        return { skipReload: true };
      },
      "Find matches",
    );
  }
  action("opening-search", (key) =>
    searchDialog(key === "again" ? search?.opening : get("appointments", key)),
  );
  window.enamelOpenings = { find: searchDialog, live };
  action("opening-preference", () => {
    const p = current(),
      prior = prefs(p.id),
      now = localDate();
    const valid = prior && prior.through >= now;
    dialog(
      `Short notice · ${p.name}`,
      note(
        "Use the selected days and times as limits for short-notice matching. A pause excludes all offers during its date range.",
      ) +
        select(
          "status",
          "Matching",
          [
            ["available", "Match within these limits"],
            ["pause", "Pause offers for these dates"],
          ],
          prior?.status,
        ) +
        field(
          "notice_minutes",
          "Minimum notice (minutes)",
          "number",
          prior?.notice_minutes ?? 60,
          'min="0" max="10080" required',
        ) +
        field("from", "Starting on", "date", valid ? prior.from : now, "required") +
        field(
          "through",
          "Through",
          "date",
          valid ? prior.through : dayOffset(now, 180),
          "required",
        ) +
        field("earliest", "Earliest start", "time", prior?.earliest || "08:00", "required") +
        field("latest", "Latest finish", "time", prior?.latest || "18:00", "required") +
        `<div class="wide actions">${names.map((name, i) => check("day" + i, name, !prior || prior.days.includes(i + 1) ? "checked" : "")).join("")}</div><div class="wide">${check("flexible", "Another available primary provider is acceptable", prior?.flexible_provider ? "checked" : "")}</div>` +
        field("note", "Scheduling note", "textarea", prior?.note || "", "maxlength=500 required"),
      async (d) => {
        await api("openings/preferences", {
          patient_id: p.id,
          prior_id: prior?.id ?? null,
          days: names.flatMap((name, i) => (d["day" + i] ? [i + 1] : [])),
          from: d.from,
          through: d.through,
          earliest: d.earliest,
          latest: d.latest,
          notice_minutes: +d.notice_minutes,
          status: d.status,
          flexible_provider: !!d.flexible,
          note: d.note,
        });
        search = null;
      },
      "Save availability",
    );
  });
  action("opening-propose", (index) => {
    const result = search,
      selected = result.matches[Number(index)],
      p = patient(selected.patient_id),
      id = requestId();
    const pref = prefs(p.id);
    const channels = [
      ["portal", "Hold in local patient portal"],
      ["in_person", "In person"],
      ["phone", "Phone"],
      ["email", "Email"],
      ...(p.consent_text === "yes" ? [["text", "Text"]] : []),
    ];
    dialog(
      `Offer time · ${p.name}`,
      `<div class="wide">${window.enamelPeople?.schedule(p.id) || ""}${facts({ Patient: p.name, "Proposed time": range(selected.slot), Provider: selected.slot.provider, Room: selected.slot.operatory, "Original time": selected.source_start ? dateTime(selected.source_start) : "Waiting list", Visit: selected.slot.reason, "Scheduling note": pref?.note, Preference: p.contact_preference, Phone: p.mobile_phone || p.phone || p.home_phone, Email: p.email })}</div>` +
        note(
          "Portal holds are visible with a patient pass. Other methods record contact already made by staff. No email or text is sent. Existing visits stay in place until acceptance.",
        ) +
        select("channel", "Offer method", channels) +
        field("minutes", "Hold for (minutes)", "number", 30, 'min="5" max="1440" required') +
        field("note", "Internal offer note", "textarea", "", "required maxlength=1000") +
        confirm("I verified the patient, time and method for this offer."),
      async (d) => {
        await api("openings/hold", {
          match: selected,
          opening: result.opening,
          request_id: id,
          channel: d.channel,
          minutes: +d.minutes,
          note: d.note,
          confirm: !!d.confirm,
        });
        search = null;
      },
      "Reserve time",
      true,
    );
  });
  action("opening-reply", (id) => {
    const offer = get("opening_offers", id),
      p = patient(offer.patient_id);
    dialog(
      `Offer response · ${p.name}`,
      note(`${range(offer.slot)} · ${offer.slot.provider} · ${offer.slot.operatory}`) +
        note(
          offer.match.category === "earlier"
            ? `Acceptance moves the appointment from ${dateTime(offer.match.source_start)} and confirms the new time.`
            : "Acceptance books and confirms this visit.",
        ) +
        select(
          "decision",
          "Response",
          [
            ["", "Choose outcome"],
            ["accepted", "Patient accepted"],
            ["declined", "Patient declined"],
            ["released", "Release without booking"],
          ],
          "",
          "required",
        ) +
        field("note", "Response note", "textarea", "", "required maxlength=1000") +
        confirm("I verified the response and the patient."),
      async (d) => {
        await api(`openings/${id}/reply`, {
          patient_id: p.id,
          revision: offer.revision,
          decision: d.decision,
          note: d.note,
          confirm: !!d.confirm,
        });
        search = null;
      },
      "Record outcome",
    );
  });
})();

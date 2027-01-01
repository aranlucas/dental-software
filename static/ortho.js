"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    notice,
    facts,
    requestId,
    download,
    paper,
    records: all,
    byId: get,
    confirm,
    note,
    actions,
  } = workspace;
  const cases = "ortho_cases",
    plans = "ortho_plans",
    visits = "ortho_visits";
  const stages = {
    consultation: "Consultation",
    active: "Active",
    paused: "Paused",
    retention: "Retention",
    completed: "Completed",
    transferred: "Transferred",
    discontinued: "Discontinued",
  };
  const transitions = {
    initial: ["consultation", "active"],
    consultation: ["consultation", "active", "transferred", "discontinued"],
    active: ["active", "paused", "retention", "completed", "transferred", "discontinued"],
    paused: ["paused", "active", "retention", "transferred", "discontinued"],
    retention: ["retention", "active", "completed", "transferred", "discontinued"],
  };
  const types = {
    consultation: "Consultation",
    records: "Records or scans",
    placement: "Placement",
    adjustment: "Adjustment",
    aligners: "Aligner check",
    repair: "Repair",
    removal: "Removal",
    retention: "Retention",
    other: "Other visit",
  };
  const enabled = () => role("clinician", "admin"),
    open = (c) => Boolean(transitions[c.status]),
    dayLabel = (d) => (d ? date(d) : "—"),
    soonest = (a, b) => (a.next || "z").localeCompare(b.next || "z") || a.item.id - b.item.id;
  const latest = (a, b) => b.service_date.localeCompare(a.service_date) || b.id - a.id;
  let chosen = 0,
    filters = { q: "", stage: "open", when: "", provider: "" },
    mode = "record";
  window.addEventListener("enamel-logout", () => {
    chosen = 0;
    mode = "record";
    filters = { q: "", stage: "open", when: "", provider: "" };
  });
  function index() {
    const events = new Map(),
      outdated = new Set();
    for (const entry of [...all(plans), ...all(visits)]) {
      if (entry.supersedes_id) outdated.add(entry.supersedes_id);
      if (!events.has(entry.case_id)) events.set(entry.case_id, []);
      events.get(entry.case_id).push(entry);
    }
    return (item) => {
      const lines = (events.get(item.id) || []).sort(latest);
      const cards = lines.filter(
          (v) => v.visit_type && v.status === "signed" && !outdated.has(v.id),
        ),
        changes = lines.filter((v) => v.plan_number);
      const currentEvent = [cards[0], changes[0]].filter(Boolean).sort(latest)[0];
      return {
        item,
        lines,
        changes,
        cards,
        outdated,
        next: open(item) ? currentEvent?.next_date || "" : "",
        nextSteps: currentEvent?.next_steps || "",
      };
    };
  }
  function selected(id = chosen) {
    const list = related(cases).sort((a, b) => b.id - a.id),
      item = list.find((c) => c.id === Number(id)) || list[0];
    return item && index()(item);
  }
  function requireCurrent(id) {
    const current = get(cases, id);
    if (!current || current.patient_id !== patientId) throw Error("Select a case on this chart.");
    return index()(current);
  }
  function delay(d) {
    if (!d) return "Date needed";
    const days = Math.round((Date.parse(d) - Date.parse(localDate())) / 86400000);
    return days === 0
      ? "Due today"
      : days < 0
        ? `${-days} day${days === -1 ? "" : "s"} overdue`
        : `In ${days} day${days === 1 ? "" : "s"}`;
  }
  function signed(line) {
    return `<small class="ortho-credit">#${line.id} · ${esc(line.recorded_by?.name || "Staff")} · ${esc(date(line.created_at))}</small>`;
  }
  function details(line) {
    if (line.plan_number)
      return facts({
        Provider: line.provider,
        Appliance: line.appliance,
        From: line.transfer_from,
        "Care started": line.start_date,
        "Expected end": line.expected_end,
        "Visit target": line.target_visits || "",
        "Linked procedure": line.procedure_id ? `#${line.procedure_id}` : "",
        Goals: line.goals,
        Reason: line.reason,
        "Next review": line.next_date,
      });
    if (line.status === "void")
      return facts({ Voids: `#${line.supersedes_id}`, Reason: line.reason });
    return facts({
      Provider: line.provider,
      Assistant: line.assistant,
      Appliance: line.appliance,
      Upper: line.upper,
      Lower: line.lower,
      Elastics: line.elastics,
      Hygiene: line.hygiene,
      Cooperation: line.cooperation,
      Tray: line.tray_number ? `${line.tray_number} of ${line.tray_total}` : "",
      Aligners: line.aligners,
      "Visit notes": line.notes,
      "Next steps": line.next_steps,
      "Follow-up": line.next_date,
      Appointment: line.appointment_id
        ? `#${line.appointment_id} · ${date(line.appointment_start)} · ${line.room}`
        : "",
      Procedure: line.procedure_id
        ? `#${line.procedure_id} · ${line.code} · ${line.description}`
        : "",
      "Image series": line.series_id ? `#${line.series_id}` : "",
      "Progress note": line.signed_note_id ? `#${line.signed_note_id}` : "",
      Plan: `#${line.plan_id}`,
      Corrects: line.supersedes_id ? `#${line.supersedes_id}` : "",
      "Correction reason": line.reason,
    });
  }
  function caption(line, source) {
    return line.plan_number
      ? `Plan ${line.plan_number} · ${stages[line.status]} · ${line.title}`
      : `${types[line.visit_type]}${line.status === "void" ? " · Voided" : source.outdated.has(line.id) ? " · Replaced" : line.supersedes_id ? " · Correction" : ""}`;
  }
  function eventLog(s, print = false) {
    return s.lines
      .map((x) => {
        const title = `${dayLabel(x.service_date)} · ${caption(x, s)}`;
        if (print)
          return `<section class="ortho-event"><h3>${esc(title)}</h3>${signed(x)}${details(x)}</section>`;
        return `<details class="ortho-event"><summary>${esc(title)}${signed(x)}</summary>${details(x)}</details>`;
      })
      .join("");
  }
  function meter(title, value, total, extra) {
    return `<div class="ortho-meter"><span>${esc(title)}</span><strong>${esc(extra)}</strong><progress aria-label="${esc(title)}" value="${Math.max(0, Math.min(value, total || 1))}" max="${total || 1}"></progress></div>`;
  }
  function panelOfCase(s) {
    const { item: c, cards, next, nextSteps } = s;
    const start = c.start_date || c.opened_on;
    const elapsed = Math.max(
      0,
      Math.round(
        (Date.parse(open(c) ? localDate() : c.service_date) - Date.parse(start)) / 86400000,
      ),
    );
    const total = c.expected_end
      ? Math.max(0, Math.round((Date.parse(c.expected_end) - Date.parse(start)) / 86400000))
      : 0;
    const time = meter(
      c.start_date ? "Time in care" : "Since opening",
      total ? elapsed : 0,
      total,
      `${elapsed} days${total ? ` of ${total}` : ""}`,
    );
    const follow = next
      ? `${dayLabel(next)} · ${delay(next)}`
      : open(c)
        ? "No date recorded"
        : `Closed ${dayLabel(c.service_date)}`;
    return (
      `<section class="ortho-top">
      <div><div class="ortho-heading">${badge(stages[c.status])}<span>Case #${c.id} · Plan ${c.plan_number}</span></div><h3>${esc(c.title)}</h3>
      <p>${esc(c.appliance)} · ${esc(c.provider)}</p><p class="ortho-goals">${esc(c.goals)}</p></div>
      <div class="ortho-measures">${meter("Visit cards", c.target_visits ? cards.length : 0, c.target_visits, `${cards.length}${c.target_visits ? ` of ${c.target_visits}` : " recorded"}`)}${time}</div>
      <div class="ortho-next"><span>${open(c) ? "Follow-up" : "Final status"}</span><strong>${esc(follow)}</strong><p>${esc(open(c) ? nextSteps : "")}</p>${enabled() && open(c) ? b("Schedule follow-up", `ortho-book:${c.id}`) : ""}</div>
      </section>` +
      `<div class="ortho-line">${facts({ Opened: dayLabel(c.opened_on), "Treatment start": c.start_date && dayLabel(c.start_date), "Expected end": c.expected_end && dayLabel(c.expected_end), "Transfer from": c.transfer_from, Procedure: c.procedure_id ? `#${c.procedure_id} · ${get("procedures", c.procedure_id)?.code || ""}` : "" })}</div>`
    );
  }
  function cardRow(card, c) {
    return `<div class="ortho-card"><div class="ortho-date"><strong>${esc(dayLabel(card.service_date))}</strong><span>${esc(types[card.visit_type])}</span>${card.supersedes_id ? badge("Corrected") : ""}</div><div class="ortho-notes"><b>${esc(card.provider)} · ${esc(card.appliance)}</b><p>${esc(card.notes)}</p>
      <div class="ortho-tags">${[
        ["Upper", card.upper],
        ["Lower", card.lower],
        ["Tray", card.tray_number ? `${card.tray_number} / ${card.tray_total}` : ""],
        ["Elastics", card.elastics],
      ]
        .filter((x) => x[1])
        .map(([label, fact]) => `<span>${label} · ${esc(fact)}</span>`)
        .join("")}</div>
      <details class="ortho-event"><summary>Card details and links</summary>${signed(card)}${details(card)}</details></div>
      <div class="ortho-review"><small>Next visit</small><strong>${esc(dayLabel(card.next_date))}</strong><p>${esc(card.next_steps)}</p>${enabled() ? actions(b("Correct", `ortho-card:${c.id}:${card.id}`), b("Void", `ortho-void:${c.id}:${card.id}`)) : ""}</div></div>`;
  }
  function draw() {
    if (mode === "practice") return directory();
    const s = selected(),
      items = related(cases).sort((a, b) => b.id - a.id),
      other = related("specialty_records").filter((r) => r.record_type === "Orthodontic visit");
    const top = toolbar(
      "Orthodontics",
      current()
        ? `${esc(current().name)} · Cases and signed visits`
        : "Select a patient to review their treatment.",
      b("Practice cases", "ortho-list") +
        (s && role("admin", "read_only") ? b("Billing", "ob-open:" + s.item.id) : "") +
        (s ? b("Print case", `ortho-print:${s.item.id}`) : "") +
        (current() && enabled() && !items.some(open) ? b("Start case", "ortho-case", "") : "") +
        (enabled() && s && open(s.item)
          ? b("Update plan", `ortho-case:${s.item.id}`) +
            b("Add visit", `ortho-card:${s.item.id}`, "")
          : ""),
    );
    const legacy = other.length
      ? `<div class="ortho-legacy">${esc(other.length)} earlier specialty record${other.length === 1 ? "" : "s"} for orthodontics ${b("Review earlier entries", `jump:Chart:${patientId}:Specialty records`)}</div>`
      : "";
    if (!s)
      return (
        top +
        legacy +
        notice(
          "No orthodontic case on this chart. Capture a consultation or transfer, then sign visit cards as treatment progresses.",
        )
      );
    const c = s.item;
    return (
      top +
      legacy +
      (items.length > 1
        ? `<div class="ortho-switch">${select(
            "ortho_select",
            "Patient cases",
            items.map((x) => [x.id, `#${x.id} · ${x.title} · ${stages[x.status]}`]),
            c.id,
            'id="ortho-select"',
          )}</div>`
        : "") +
      panelOfCase(s) +
      panel(
        `Visit cards · ${s.cards.length}`,
        s.cards.map((x) => cardRow(x, c)).join("") ||
          notice(
            "No current signed visits. Review the complete history below for earlier versions.",
          ),
        s.cards.length ? b("Export visits", `ortho-csv:${c.id}`) : "",
      ) +
      panel("Plans and complete history", `<div class="body ortho-history">${eventLog(s)}</div>`)
    );
  }
  section("Chart", "Chart & history", "Orthodontics", draw, () =>
    role("admin", "clinician", "read_only"),
  );
  action("ortho-list", () => {
    mode = "practice";
    render();
  });
  action("ortho-back", (id) => {
    const c = get(cases, id);
    mode = "record";
    chosen = c?.id || 0;
    go("Chart", "Orthodontics", c?.patient_id || patientId);
  });
  action("ortho-book", async (id) => {
    const { item, next } = requireCurrent(id);
    if (!enabled() || !open(item)) return;
    day = next && next > localDate() ? next : localDate();
    go("Schedule", "Appointments", item.patient_id);
    await act("appointment");
    const reason = $("#fields [name=reason]");
    if (reason && $("#dialog").open) reason.value = "Orthodontic follow-up";
  });
  action("ortho-print", (id) => {
    const s = requireCurrent(id);
    paper(
      "Orthodontic case",
      `<article class="ortho-print"><h2>${esc(s.item.title)} · #${s.item.id}</h2><p>${esc(current().name)} · Born ${esc(current().dob || "—")} · Printed ${esc(localDate())}</p><p>${esc(stages[s.item.status])} · ${s.cards.length} current visits · Full history with corrections</p>${eventLog(s, true)}</article>`,
    );
  });
  action("ortho-csv", (id) => {
    const { cards } = requireCurrent(id);
    const keys = [
      "patient_id",
      "case_id",
      "id",
      "plan_id",
      "service_date",
      "provider",
      "assistant",
      "visit_type",
      "appliance",
      "upper",
      "lower",
      "elastics",
      "hygiene",
      "cooperation",
      "tray_number",
      "tray_total",
      "aligners",
      "notes",
      "next_steps",
      "next_date",
      "appointment_id",
      "procedure_id",
      "signed_note_id",
      "series_id",
      "supersedes_id",
      "reason",
    ];
    return download(`ortho-case-${id}`, [keys, ...cards.map((v) => keys.map((k) => v[k]))], "csv");
  });
  function matches() {
    const today = localDate(),
      week = dayOffset(today, 7),
      needle = filters.q.trim().toLowerCase();
    return all(cases)
      .map(index())
      .filter(({ item, next }) => {
        if (filters.stage === "open" ? !open(item) : filters.stage && filters.stage !== item.status)
          return false;
        if (filters.provider && item.provider !== filters.provider) return false;
        if (filters.when === "due" && (!next || next > today)) return false;
        if (filters.when === "week" && (!next || next < today || next > week)) return false;
        if (filters.when === "missing" && (!open(item) || next)) return false;
        return (
          !needle ||
          [patient(item.patient_id)?.name, item.title, item.appliance, item.provider]
            .join(" ")
            .toLowerCase()
            .includes(needle)
        );
      })
      .sort(soonest);
  }
  function results() {
    const list = matches();
    return panel(
      `Matching cases · ${list.length}`,
      !list.length
        ? notice("No cases match these filters.")
        : table(
            ["Patient", "Case", "Stage", "Current visits", "Follow-up target", ""],
            list.map(({ item: c, cards, next }) =>
              row([
                person(patient(c.patient_id)),
                `<strong>${esc(c.title)}</strong><small>${esc(c.provider)} · ${esc(c.appliance)}</small>`,
                badge(stages[c.status]),
                `${cards.length}${c.target_visits ? ` / ${c.target_visits}` : ""}`,
                open(c)
                  ? `<strong>${esc(dayLabel(next))}</strong><small>${esc(delay(next))}</small>`
                  : "Closed",
                b("Open case", `ortho-back:${c.id}`),
              ]),
            ),
          ),
      list.length ? b("Export list", "ortho-list-csv") : "",
    );
  }
  function directory() {
    const providers = [...new Set(all(cases).map((c) => c.provider))].sort();
    if (!providers.includes(filters.provider)) filters.provider = "";
    return (
      toolbar(
        "Orthodontic cases",
        "All patients · Follow-up dates come from the latest signed plan or current card.",
        b("Patient record", "ortho-back"),
      ) +
      `<div class="rcm-filters ortho-filters" id="ortho-list">${field("q", "Patient, case or appliance", "search", filters.q)}
       ${select("stage", "Stage", [["open", "Open cases"], ["", "All stages"], ...Object.entries(stages)], filters.stage)}
       ${select("provider", "Provider", [["", "All providers"], ...providers], filters.provider)}
       ${select(
         "when",
         "Follow-up",
         [
           ["", "All dates"],
           ["due", "Due or overdue"],
           ["week", "Today through 7 days"],
           ["missing", "Needs a date"],
         ],
         filters.when,
       )}</div>
       <div id="ortho-results" aria-live="polite">${results()}</div>`
    );
  }
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#ortho-list")) return;
    filters[e.target.name] = e.target.value;
    $("#ortho-results").innerHTML = results();
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "ortho-select") {
      chosen = Number(e.target.value);
      render();
    }
    if (e.target.id === "patient-select") {
      chosen = 0;
      if (mode === "practice" && $("#ortho-list")) {
        mode = "record";
        render();
      }
    }
  });
  action("ortho-list-csv", () =>
    download(
      `ortho-${localDate()}`,
      [
        [
          "Patient ID",
          "Patient",
          "Case ID",
          "Title",
          "Provider",
          "Stage",
          "Opened",
          "Started",
          "Expected end",
          "Current visits",
          "Planned visits",
          "Follow-up",
        ],
        ...matches().map(({ item: c, cards, next }) => [
          c.patient_id,
          patient(c.patient_id)?.name,
          c.id,
          c.title,
          c.provider,
          stages[c.status],
          c.opened_on,
          c.start_date,
          c.expected_end,
          cards.length,
          c.target_visits,
          next,
        ]),
      ],
      "csv",
    ),
  );
  const idOrNull = (x) => (x ? Number(x) : null);
  function procedures(value) {
    return select(
      "procedure_id",
      "Linked procedure",
      [
        ["", "No procedure"],
        ...related("procedures")
          .filter((x) => ["planned", "accepted", "completed"].includes(x.status))
          .map((x) => [x.id, `#${x.id} · ${x.code} · ${x.description} · ${x.status}`]),
      ],
      value,
    );
  }
  action("ortho-case", (id) => {
    if (!current() || !enabled()) return;
    const src = id ? requireCurrent(id) : null,
      c = src?.item || {},
      request_id = requestId();
    const available = transitions[c.status || "initial"];
    if (!available) return;
    const sign = id ? "Sign plan update" : "Sign initial plan";
    dialog(
      id ? "Update orthodontic plan" : "Start orthodontic case",
      note(
        `${current().name} · ${id ? `Preserves plan ${c.plan_number} and all visit cards. Closing a case is permanent.` : "Use the first case date for a transfer. You can record one open case per patient."}`,
      ) +
        field("title", "Case title", "text", c.title || "", "required maxlength=200") +
        select(
          "status",
          "Stage",
          available.map((key) => [key, stages[key]]),
          c.status,
          'id="ortho-stage"',
        ) +
        field(
          "service_date",
          "Plan date",
          "date",
          localDate(),
          `required max="${localDate()}" ${src ? `min="${src.lines[0].service_date}"` : ""}`,
        ) +
        field("provider", "Treating provider", "text", c.provider || "", "required maxlength=200") +
        field(
          "appliance",
          "Appliance or system",
          "text",
          c.appliance || "",
          "required maxlength=200",
        ) +
        field(
          "transfer_from",
          "Transfer from",
          "text",
          c.transfer_from || "",
          id ? "readonly" : "maxlength=300",
        ) +
        field(
          "target_visits",
          "Planned visits",
          "number",
          c.target_visits || 0,
          "required min=0 max=1000 step=1",
        ) +
        field("expected_end", "Expected end", "date", c.expected_end || "") +
        procedures(c.procedure_id) +
        field("next_date", "Follow-up date", "date", src?.next || "") +
        field("goals", "Goals and plan", "textarea", c.goals || "", "required") +
        field("reason", "Reason for this plan", "textarea", "", "required") +
        `<div id="ortho-close" class="wide" hidden>${notice("Closing ends follow-up and locks this plan. Signed cards can still be corrected.")}</div>` +
        confirm("I reviewed the patient, stage and dates and am signing this plan."),
      async (d) => {
        const out = await api("ortho/case", {
          ...d,
          confirm: Boolean(d.confirm),
          procedure_id: idOrNull(d.procedure_id),
          target_visits: Number(d.target_visits),
          patient_id: patientId,
          case_id: c.id || null,
          revision: c.revision || 0,
          next_date: d.next_date || "",
          request_id,
        });
        chosen = out.case_id;
      },
      sign,
      true,
    );
    $("#ortho-stage").addEventListener("change", (e) => {
      const closing = !transitions[e.target.value];
      $("#ortho-close").hidden = !closing;
      $("#fields [name=next_date]").disabled = closing;
    });
  });
  function links(card, d) {
    const appointments = related("appointments").filter(
      (a) => a.start?.startsWith(d) && !["cancelled", "broken"].includes(a.status),
    );
    const notes = related("signed_notes").filter((n) => n.service_date === d);
    return (
      select(
        "appointment_id",
        "Appointment on visit date",
        [
          ["", "No appointment"],
          ...appointments.map((a) => [
            a.id,
            `#${a.id} · ${a.start.slice(11, 16)} · ${a.provider} · ${a.operatory}`,
          ]),
        ],
        card.appointment_id,
      ) +
      select(
        "signed_note_id",
        "Signed note on visit date",
        [["", "No note"], ...notes.map((x) => [x.id, `#${x.id} · ${x.title} · ${x.provider}`])],
        card.signed_note_id,
      )
    );
  }
  action("ortho-card", (id, cardId) => {
    if (!enabled()) return;
    const { item: c, cards } = requireCurrent(id),
      v = cards.find((x) => x.id === Number(cardId)) || {},
      request_id = requestId();
    if ((cardId && !v.id) || (!open(c) && !cardId))
      throw Error("Choose a current signed visit card.");
    const service = v.service_date || localDate();
    const start = cardId
      ? `Correcting card #${cardId}. The original will remain in the full history.`
      : "Signing the card leaves charges and treatment status unchanged.";
    const textInput = (key, label, attr = "") => field(key, label, "text", v[key] || "", attr);
    dialog(
      cardId ? "Correct visit card" : "Sign orthodontic visit",
      note(`${current().name} · ${c.title}. ${start}`) +
        field(
          "service_date",
          "Visit date",
          "date",
          service,
          `id="ortho-day" required min="${c.opened_on}" max="${open(c) ? localDate() : c.service_date}"`,
        ) +
        select(
          "visit_type",
          "Visit type",
          Object.entries(types),
          v.visit_type ||
            (c.status === "consultation"
              ? "consultation"
              : c.status === "retention"
                ? "retention"
                : "adjustment"),
        ) +
        field(
          "provider",
          "Treating provider",
          "text",
          v.provider || c.provider,
          "required maxlength=200",
        ) +
        textInput("assistant", "Assistant") +
        field(
          "appliance",
          "Appliance or system",
          "text",
          v.appliance || c.appliance,
          "required maxlength=200",
        ) +
        textInput("elastics", "Elastics") +
        textInput("upper", "Upper arch or wire") +
        textInput("lower", "Lower arch or wire") +
        textInput("hygiene", "Hygiene observations") +
        textInput("cooperation", "Cooperation") +
        `<details class="wide ortho-options" ${v.tray_number || v.aligners || v.visit_type === "aligners" ? "open" : ""}><summary>Aligner details</summary><div>` +
        field(
          "tray_number",
          "Current tray",
          "number",
          v.tray_number || "",
          "min=1 max=1000 step=1",
        ) +
        field("tray_total", "Total trays", "number", v.tray_total || "", "min=1 max=1000 step=1") +
        field("aligners", "Aligner notes", "textarea", v.aligners || "") +
        `</div></details>` +
        field("notes", "Visit notes", "textarea", v.notes || "", "required") +
        textInput("next_steps", "Next steps") +
        field("next_date", "Follow-up date", "date", v.next_date || "") +
        `<div class="wide ortho-links" id="ortho-links">${links(v, service)}</div>` +
        procedures(v.procedure_id) +
        select(
          "series_id",
          "Signed image series",
          [
            ["", "No images linked"],
            ...related("image_series")
              .filter((x) => x.status === "final")
              .map((x) => [
                x.id,
                `#${x.id} · ${x.service_date} · ${x.title || x.name || "Report"}`,
              ]),
          ],
          v.series_id,
        ) +
        (cardId ? field("reason", "Reason for correction", "textarea", "", "required") : "") +
        confirm("I reviewed this visit card and its links and am signing the record."),
      (d) => {
        for (const k of [
          "procedure_id",
          "appointment_id",
          "series_id",
          "signed_note_id",
          "tray_number",
          "tray_total",
        ])
          d[k] = idOrNull(d[k]);
        return api("ortho/visit", {
          ...d,
          confirm: Boolean(d.confirm),
          patient_id: patientId,
          case_id: c.id,
          revision: c.revision,
          supersedes_id: v.id || null,
          request_id,
        });
      },
      cardId ? "Sign correction" : "Sign card",
      true,
    );
    $("#ortho-day").addEventListener("change", (e) => {
      $("#ortho-links").innerHTML = links(v, e.target.value);
    });
    $("#fields [name=visit_type]").addEventListener("change", (e) => {
      if (e.target.value === "aligners") $("#fields .ortho-options").open = true;
    });
  });
  action("ortho-void", (id, cardId) => {
    if (!enabled()) return;
    const { item: c, cards } = requireCurrent(id),
      card = cards.find((x) => x.id === Number(cardId)),
      request_id = requestId();
    if (!card) throw Error("Choose a current visit card.");
    dialog(
      "Void visit card",
      note(
        `${current().name} · ${c.title} · ${card.service_date} · #${card.id}. The original stays in history. This does not change any charges or completed services.`,
      ) +
        field("reason", "Reason for voiding", "textarea", "", "required") +
        confirm("This card was entered in error."),
      (d) =>
        api("ortho/visit", {
          ...d,
          confirm: Boolean(d.confirm),
          patient_id: patientId,
          case_id: c.id,
          revision: c.revision,
          supersedes_id: card.id,
          void: true,
          request_id,
        }),
      "Void card",
    );
  });
})();

"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    records,
    remote,
    select,
    dialog,
    notice,
    note,
    confirm,
    requestId,
    summary,
    actions,
    paper,
    facts,
    go,
    download,
  } = workspace;
  const phases = {
    ready: "Ready",
    waiting: "Waiting",
    limit: "At limit",
    stopped: "Stopped",
    booked: "Booked",
    blocked: "Preferences",
    inactive: "Inactive",
  };
  const channels = {
    phone: "Phone",
    text: "Text",
    email: "Email",
    portal: "Patient portal",
    letter: "Letter",
  };
  const outcomes = {
    no_answer: "No answer",
    message_left: "Message left",
    contacted: "Reached patient",
    callback: "Callback requested",
    declined: "Declined",
    portal: "Portal message",
    letter: "Letter",
    pause: "Pause",
    stop: "Stop outreach",
    reset: "Restart outreach",
  };
  const canAct = () => role("admin", "receptionist", "clinician");
  const fresh = () => ({
    stage: "ready",
    reason: "",
    channel: "",
    name: "",
    kind: "",
    provider: "",
    site: "",
    from: "",
    to: "",
    recent: "",
  });
  let q = null,
    filters = fresh(),
    detail = 0,
    page = 0,
    chosen = new Set();
  function reset() {
    q = null;
    filters = fresh();
    detail = 0;
    page = 0;
    chosen.clear();
  }
  window.addEventListener("enamel-logout", reset);
  const textOf = (r) =>
    r.reason === "lapsed"
      ? `Last visit ${r.last_visit}`
      : r.due.map((d) => d.kind + " · " + d.due).join(" / ");
  const available = (r, key) => Boolean(r.routes[key]);
  const ready = (r) => r.status === "ready";
  const identity = (r) => ({ patient_id: r.patient_id, digest: r.digest });
  const match = () =>
    q.rows.filter((r) => {
      const { stage, reason, channel, name, kind, provider, site, from, to, recent } = filters;
      if (
        (stage && r.status !== stage) ||
        (reason && r.reason !== reason) ||
        (channel && !available(r, channel)) ||
        (provider && r.primary_provider !== provider) ||
        (site && r.site !== site)
      )
        return false;
      if (name && !`${r.name} #${r.patient_id}`.toLowerCase().includes(name.toLowerCase().trim()))
        return false;
      if (
        (recent === "never" && r.attempts) ||
        (recent &&
          recent !== "never" &&
          r.last_attempt &&
          r.last_attempt > dayOffset(q.day, -Number(recent)))
      )
        return false;
      return (
        !(kind || from || to) ||
        r.due.some(
          (d) => (!kind || d.kind === kind) && (!from || d.due >= from) && (!to || d.due <= to),
        )
      );
    });
  const selected = () => match().filter((r) => chosen.has(r.patient_id) && ready(r));
  function choices(name, title, items, all = "Any") {
    return select("rt_" + name, title, [["", all], ...items], filters[name]);
  }
  function filtersView() {
    const unique = (items) =>
      [...new Set(items.filter(Boolean))].sort((a, b) => a.localeCompare(b));
    const items = q.rows;
    return `<div class="rt-filters">
 ${choices("stage", "Review status", Object.entries(phases), "All statuses")}
 ${choices(
   "reason",
   "Visit history",
   [
     ["recall", "Recall due"],
     ["lapsed", "Lapsed patient"],
   ],
   "All patients",
 )}
 ${field("rt_name", "Find patient", "search", filters.name, 'placeholder="Name or #number"')}
 ${choices("channel", "Available channel", Object.entries(channels))}
 </div>
 <details class="rt-more" ${["from", "to", "kind", "provider", "site", "recent"].some((k) => filters[k]) ? "open" : ""}><summary>Due dates, location &amp; contact history</summary>
 <div class="rt-filters">
 ${field("rt_from", "Due from", "date", filters.from)}
 ${field("rt_to", "Due through", "date", filters.to)}
 ${choices("kind", "Recall type", unique(items.flatMap((r) => r.due.map((x) => x.kind))))}
 ${choices("provider", "Primary provider", unique(items.map((r) => r.primary_provider)))}
 ${choices("site", "Home location", unique(items.map((r) => r.site)))}
 ${choices("recent", "Last attempt", [["never", "None yet"], ...[7, 14, 30, 60, 90].map((n) => [n, `None in ${n} days`])])}
 </div></details>`;
  }
  function statusText(r) {
    return r.status === "booked"
      ? date(r.next_visit)
      : r.status === "waiting"
        ? `Returns ${r.next_day}`
        : r.status === "limit"
          ? "Needs review"
          : r.status === "stopped"
            ? "By staff"
            : r.status === "inactive"
              ? "Review chart"
              : r.status === "blocked"
                ? "Check preferences"
                : r.last_outcome === "callback"
                  ? "Call due"
                  : r.attempts
                    ? "Retry"
                    : "First contact";
  }
  function patientLine(r) {
    const id = r.patient_id,
      open = detail === id;
    return `<li class="rt-line ${open ? "rt-open" : ""}">
 <div class="rt-row">
 <div class="rt-patient">
 ${canAct() && ready(r) ? `<input class="rt-pick" type="checkbox" aria-label="Select ${esc(r.name)}" value="${id}" ${chosen.has(id) ? "checked" : ""}>` : ""}
 <div><strong>${esc(r.name)}</strong><small>#${id}${r.primary_provider ? " · " + esc(r.primary_provider) : ""}${r.site ? " · " + esc(r.site) : ""}</small></div>
 </div>
 <div><strong>${esc(r.reason === "lapsed" ? "Lapsed" : r.due.map((d) => d.kind).join(", "))}</strong><small>${r.reason === "lapsed" ? "Last seen " + esc(r.last_visit) : "Due " + esc(r.due[0].due)}</small></div>
 <div><strong>${r.attempts} of ${q.policy.limit}</strong><small>${r.last_attempt ? `Last ${esc(r.last_attempt)}` : "No attempts"}</small></div>
 <div><span class="rt-tag rt-${esc(r.status)}">${esc(phases[r.status])}</span><small>${esc(statusText(r))}</small></div>
 ${b(open ? "Close" : "Review", `rt-open:${id}`, open ? "" : "secondary", `aria-expanded="${open}" aria-controls="rt-details-${id}" aria-label="${open ? "Close" : "Review"} ${esc(r.name)}"`)}
 </div>
 <div id="rt-details-${id}" ${open ? "" : "hidden"}>${open ? review(r) : ""}</div></li>`;
  }
  function review(r) {
    const id = r.patient_id;
    const missing = Object.entries(r.unavailable).map(([k, v]) => `${channels[k]} · ${v}`);
    const buttons =
      canAct() && ready(r)
        ? Object.keys(channels)
            .filter((k) => available(r, k))
            .map((k) =>
              b(
                {
                  phone: "Log call",
                  email: "Log email",
                  text: "Log text",
                  letter: "Prepare letter",
                  portal: "Write in portal",
                }[k],
                `rt-contact:${id}:${k}`,
                k === "phone" ? "" : "secondary",
              ),
            )
        : [];
    const special =
      canAct() && ready(r)
        ? b("Pause", `rt-change:${id}:pause`) + b("Stop outreach", `rt-change:${id}:stop`)
        : canAct() && ["limit", "stopped", "waiting"].includes(r.status)
          ? b("Review restart", `rt-change:${id}:reset`)
          : "";
    return `<div class="rt-details"><div>
 <h3>${esc(textOf(r))}</h3>
 ${facts({ "Birth date": r.dob, "Last visit": r.last_visit, Preferred: r.preferred, Upcoming: r.next_visit && date(r.next_visit) })}
 ${
   ready(r)
     ? `<div class="rt-contacts">${Object.entries(r.routes)
         .map(([k, v]) => `<div><small>${esc(channels[k])}</small>${esc(v)}</div>`)
         .join("")}</div>`
     : ""
 }
 ${missing.length ? `<details><summary>Unavailable channels</summary>${missing.map((s) => `<p>${esc(s)}</p>`).join("")}</details>` : ""}
 ${actions(...buttons, special)}
 ${actions(b("Patient overview", `jump:Patients:${id}:Overview`), b("Contact log", `jump:Chart:${id}:Contacts`), canAct() ? b("Preferences", `rt-prefs:${id}`) : "", canAct() && r.status !== "inactive" ? r.due.map((d) => btn(`Book ${esc(d.kind)}`, `recall-schedule:${d.id}`, "secondary")).join("") : "")}
 </div>
 <div class="rt-history"><h3>Cycle history</h3>${r.history.length ? r.history.map((e) => `<div><strong>${esc(outcomes[e.action] || e.action)}${e.channel ? " · " + esc(channels[e.channel] || e.channel) : ""}</strong><small>${esc(date(e.date))} · ${esc(e.staff)}</small><p>${esc(e.note)}</p></div>`).join("") : notice("No recorded attempts for this cycle.")}</div></div>`;
  }
  const perPage = 25;
  function rowsView() {
    const items = match();
    const canSelect = canAct() && items.some(ready);
    const count = selected().length;
    if (page * perPage >= items.length) page = 0;
    const slice = items.slice(page * perPage, (page + 1) * perPage);
    return `<div class="rt-bar"><strong>${items.length} patient${items.length === 1 ? "" : "s"}${count ? " · " + count + " selected" : ""}</strong>
 ${actions(canSelect ? b("Select ready on page", "rt-page-pick") : "", count ? b("Clear selection", "rt-clear") : "", count ? b("Pause selected", "rt-batch-pause") : "", count ? b("Prepare letters", "rt-letters", "") : "", items.length ? b("Save CSV", "rt-export") : "")}
 </div>${items.length ? `<ul class="rt-list">${slice.map(patientLine).join("")}</ul>` : notice(filters.from && filters.to && filters.from > filters.to ? "The start must come before the end." : "No patients match. Check other statuses or adjust the date range.")}
 ${items.length > perPage ? `<div class="rt-bar">${b("Previous", "rt-page:-1", "secondary", page ? "" : "disabled")}<span>Page ${page + 1} of ${Math.ceil(items.length / perPage)}</span>${b("Next", "rt-page:1", "secondary", (page + 1) * perPage < items.length ? "" : "disabled")}</div>` : ""}`;
  }
  function redraw() {
    if (q && $("#rt-items")) $("#rt-items").innerHTML = rowsView();
  }
  function view(data) {
    q = data;
    chosen.clear();
    const n = (fn) => q.rows.filter(fn).length;
    return `<div id="rt-page">
 ${toolbar("Return list", `Recalls due through ${q.through} and patients last seen on or before ${q.threshold}.`, actions(b("Refresh list", "refresh"), b("Reset filters", "rt-reset"), role("admin") ? b("Outreach settings", "rt-policy") : ""))}
 ${summary([
   ["Ready to contact", n(ready), `Up to ${q.policy.limit} attempts`],
   ["Lapsed", n((r) => ready(r) && r.reason === "lapsed"), "No upcoming visit"],
   ["Waiting", n((r) => r.status === "waiting"), `${q.policy.retry} days between tries`],
   [
     "On hold",
     n((r) => ["stopped", "limit", "blocked"].includes(r.status)),
     "Review before resuming",
   ],
 ])}
 ${panel("Recall & return follow-up", `<div class="body">${filtersView()}<div id="rt-items">${rowsView()}</div></div>`)}
 </div>`;
  }
  section(
    "Inbox",
    "Team tasks",
    "Return list",
    () => remote("retention/queue", view),
    () => canAct() || role("read_only"),
  );
  action("rt-open", (id) => {
    detail = detail === +id ? 0 : +id;
    redraw();
    document.querySelector(`[data-work="rt-open:${id}"]`)?.focus({ preventScroll: true });
  });
  action("rt-page", (n) => {
    page += Number(n);
    detail = 0;
    redraw();
    $("#rt-items")?.scrollIntoView({ block: "start" });
  });
  action("rt-page-pick", () => {
    for (const r of match().slice(page * perPage, (page + 1) * perPage))
      if (chosen.size < 100 && ready(r)) chosen.add(r.patient_id);
    redraw();
  });
  action("rt-clear", () => {
    chosen.clear();
    redraw();
  });
  action("rt-reset", () => {
    reset();
    render();
  });
  action("rt-locate", (id) => {
    reset();
    filters.stage = "";
    filters.name = "#" + id;
    detail = +id;
    go("Inbox", "Return list");
  });
  action("rt-export", () =>
    download(
      "returns-" + q.day,
      [
        [
          "Patient #",
          "Patient",
          "Status",
          "Reason",
          "Provider",
          "Location",
          "Attempts",
          "Last attempt",
          "Next attempt",
          "Next visit",
        ],
        ...(chosen.size ? selected() : match()).map((r) => [
          r.patient_id,
          r.name,
          phases[r.status],
          textOf(r),
          r.primary_provider,
          r.site,
          r.attempts,
          r.last_attempt,
          r.status === "waiting" ? r.next_day : "",
          r.next_visit,
        ]),
      ],
      "csv",
    ),
  );
  document.addEventListener("input", (e) => {
    const f = e.target;
    if (!q || !f.closest("#rt-page")) return;
    if (f.classList.contains("rt-pick")) {
      if (f.checked && chosen.size >= 100) {
        f.checked = false;
        notify("Choose up to 100 patients.");
        return;
      }
      if (f.checked) chosen.add(+f.value);
      else chosen.delete(+f.value);
      redraw();
      $(`#rt-items .rt-pick[value="${f.value}"]`)?.focus({ preventScroll: true });
    } else if (f.name?.startsWith("rt_")) {
      filters[f.name.slice(3)] = f.value;
      chosen.clear();
      detail = page = 0;
      redraw();
    }
  });
  function find(id) {
    const r = q?.rows.find((item) => item.patient_id === +id);
    if (!r) throw Error("Refresh the return list first.");
    return r;
  }
  action("rt-prefs", (id) => {
    go("Inbox", "Reminders", Number(id));
    document.querySelector('[data-work="rem-settings"]')?.click();
  });
  action("rt-policy", () => {
    const r = q.policy;
    dialog(
      "Outreach settings",
      note(
        "These intervals apply to the whole practice. A lapsed patient has a completed visit, no open or disabled recall and no upcoming visit. Inactive charts are for review only.",
      ) +
        field(
          "ahead",
          "Include recalls due within days",
          "number",
          r.ahead,
          "required min=0 max=180",
        ) +
        field("lapsed", "Months since last visit", "number", r.lapsed, "required min=3 max=120") +
        field("retry", "Days between attempts", "number", r.retry, "required min=1 max=365") +
        field("limit", "Attempts before review", "number", r.limit, "required min=1 max=20") +
        note(
          "A callback uses the agreed date. A stop or an attempt limit stays in effect until a staff member reviews it. Changes do not clear existing holds.",
        ),
      (d) =>
        api("retention/policy", {
          prior_id: r.id,
          ahead: +d.ahead,
          lapsed: +d.lapsed,
          retry: +d.retry,
          limit: +d.limit,
        }),
      "Save settings",
    );
  });
  function payload(items) {
    const request_id = requestId(),
      rows = items.map(identity);
    return (data) => api("retention/record", { request_id, rows, ...data, confirm: true });
  }
  const requiredNote = () =>
    field(
      "note",
      "Internal note",
      "textarea",
      "",
      'required maxlength="1000" placeholder="Visible only to staff"',
    );
  const nextDay = () =>
    field(
      "next_day",
      "Return date",
      "date",
      dayOffset(q.day, 1),
      `required min="${dayOffset(q.day, 1)}"`,
    );
  const who = (items) =>
    `<div class="wide rt-who">${items.map((r) => `<div><strong>${esc(r.name)}</strong> · #${r.patient_id}<small>${esc(textOf(r))}</small></div>`).join("")}</div>`;
  function change(items, outcome) {
    if (!items.length) throw Error("Choose at least one patient.");
    const send = payload(items);
    dialog(
      `${outcomes[outcome]} · ${items.length === 1 ? items[0].name : items.length + " patients"}`,
      who(items) +
        note(
          outcome === "reset"
            ? "Keep the full history and reset the attempt count. Review the reason for the hold before resuming. Patient preferences remain in effect."
            : outcome === "pause"
              ? "Hold attempts and reminder drafts for the listed recalls until this date. No contact is recorded."
              : "Pause these cycles indefinitely. To honor a request covering all future recalls, also update the patient's reminder preferences.",
        ) +
        (outcome === "pause" ? nextDay() : "") +
        requiredNote() +
        confirm("I verified the reason and affected cycles."),
      (d) =>
        send({ outcome, note: d.note, ...(outcome === "pause" ? { next_day: d.next_day } : {}) }),
      outcomes[outcome],
    );
  }
  action("rt-change", (id, key) => change([find(id)], key));
  action("rt-batch-pause", () => change(selected(), "pause"));
  function returnMessage() {
    return `Please contact ${q.office?.name || "our office"}${q.office?.phone ? " at " + q.office.phone : ""} to arrange your next visit. If you have already booked, please let us know.`;
  }
  action("rt-contact", (id, channel) => {
    const r = find(id);
    if (channel === "letter") return letters([r]);
    const portal = channel === "portal",
      phone = channel === "phone",
      send = payload([r]);
    const choices = (
      phone
        ? ["contacted", "no_answer", "message_left", "callback", "declined"]
        : ["contacted", "callback", "declined"]
    ).map((key) => [key, outcomes[key]]);
    const staff = records("team")
      .filter((s) => ["admin", "receptionist", "clinician"].includes(s.role))
      .map((s) => [s.id, `${s.name} · ${s.role}`]);
    dialog(
      `${channels[channel]} · ${r.name}`,
      who([r]) +
        note(
          portal
            ? "This message appears only in the local patient portal. The internal note stays in the staff history."
            : `Record an outside contact at ${r.routes[channel]}. This form does not place a call or send a message.`,
        ) +
        (portal
          ? ""
          : select("outcome", "Contact outcome", choices) +
            `<div id="rt-call" class="wide" hidden>${nextDay()}${select("assignee_id", "Assigned to", staff, window.enamelStaff.id, "required")}</div>`) +
        field(
          "body",
          portal ? "Message for patient" : "Contact summary",
          "textarea",
          portal ? returnMessage() : "",
          'required maxlength="4000"',
        ) +
        requiredNote() +
        confirm(
          portal
            ? "I checked the patient and the portal message."
            : "I verified the contact details and outcome.",
        ),
      (d) =>
        send({
          channel,
          outcome: portal ? "portal" : d.outcome,
          body: d.body,
          note: d.note,
          ...(d.outcome === "callback"
            ? { next_day: d.next_day, assignee_id: Number(d.assignee_id) }
            : {}),
        }),
      portal ? "Post in portal" : "Record attempt",
      true,
    );
    if (!portal) {
      const pick = $("#fields select[name=outcome]"),
        extra = $("#rt-call");
      const update = () => {
        extra.hidden = pick.value !== "callback";
        for (const el of extra.querySelectorAll("input,select")) el.disabled = extra.hidden;
      };
      pick.addEventListener("change", update);
      update();
    }
  });
  let prepared = null;
  window.addEventListener("enamel-logout", () => {
    prepared = null;
  });
  $("#work-paper").addEventListener("close", () => {
    prepared = null;
  });
  function letters(items) {
    if (!items.length) throw Error("Choose at least one patient.");
    const skipped = items.filter((r) => !available(r, "letter"));
    if (skipped.length)
      throw Error(
        "Mail unavailable for " +
          skipped.map((r) => r.name).join(", ") +
          ". Check preferences or choose the Letter filter.",
      );
    const epoch = window.enamelSessionEpoch;
    const clinic = q.office?.name || "Dental office";
    dialog(
      "Prepare letters",
      who(items) +
        note(
          "Use the same message for everyone in this batch. Each printed letter will have its own name and address. Previewing or printing creates no contact entry.",
        ) +
        field("body", "Letter text", "textarea", returnMessage(), 'required maxlength="4000"') +
        confirm("I verified the selection and the shared letter text."),
      async (data) => {
        const body = data.body.trim();
        if (!body) throw Error("Enter the text of the letter.");
        const updated = await api("retention/queue", undefined, "GET");
        if (epoch !== window.enamelSessionEpoch || !$("#dialog").open)
          throw Error("The letter preview expired.");
        if (
          items.some(
            (r) =>
              !updated.rows.some(
                (other) => r.patient_id === other.patient_id && r.digest === other.digest,
              ),
          )
        )
          throw Error("The return list changed. Refresh before printing.");
        const html = items
          .map(
            (r) =>
              `<article class="rt-letter"><p>${esc(q.day)}</p><p><strong>${esc(r.name)}</strong><br>${esc(r.routes.letter)}</p><p>Dear ${esc(r.name)},</p><p>${esc(body)}</p><p>${esc(clinic)}</p></article>`,
          )
          .join("");
        prepared = { body, items, send: payload(items) };
        paper(`Letters · ${items.length}`, html, b("Record mailing", "rt-mailed"));
        return { skipReload: true };
      },
      "Preview letters",
      true,
    );
  }
  action("rt-letters", () => letters(selected()));
  action("rt-mailed", () => {
    if (!prepared) throw Error("Prepare the letters again.");
    const { items, body, send } = prepared;
    dialog(
      "Record mailing",
      who(items) +
        note(
          "Log an outside mailing after it has taken place. Each patient's eligibility will be checked again.",
        ) +
        requiredNote() +
        confirm("I verified each recipient and recorded the outside mailing."),
      async (d) => {
        await send({ body, channel: "letter", outcome: "letter", note: d.note });
        $("#work-paper").close();
      },
      "Record letters",
    );
  });
})();

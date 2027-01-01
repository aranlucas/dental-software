"use strict";
(() => {
  const {
    action,
    go,
    button: b,
    section,
    remote,
    actions,
    records,
    role,
    dialog,
    note,
    select,
    confirm,
    summary,
    notice,
    requestId,
    facts,
  } = workspace;
  const name = "Treatment outreach",
    base = "unbooked/",
    editable = () => role("receptionist", "billing", "admin", "clinician");
  const stage = {
    due: "Due now",
    finish: "Review for closure",
    ready: "Ready",
    upcoming: "Assigned later",
    waiting: "Waiting",
    hold: "Check contact",
    stopped: "Stopped",
    closed: "Closed",
    resolved: "Booked or completed",
    inactive: "Inactive",
  };
  const outcomes = {
    no_answer: "No answer",
    left_message: "Left a message",
    callback: "Requested callback",
    considering: "Considering options",
    connected: "Reached, review complete",
    declined: "Declined further contact",
    snooze: "Defer review",
    stop: "Stop outreach",
    reset: "Release hold or reopen",
    finish: "Close review",
  };
  const follow = ["no_answer", "left_message", "callback", "considering", "snooze"],
    admin = ["finish", "stop", "reset", "snooze"];
  const channels = { phone: "Phone", email: "Email", letter: "Letter", text: "Text" };
  let data,
    filters = {},
    page = 0;
  const size = 30;
  window.addEventListener("enamel-logout", () => {
    filters = {};
    data = null;
    page = 0;
  });
  function targets(r) {
    return [{ name: r.name, routes: r.contact, contact_id: null }, ...r.named].flatMap((n) =>
      Object.entries(n.routes).map(([channel, to]) => ({
        channel,
        to,
        name: n.name,
        contact_id: n.contact_id,
        relationship: n.relationship,
      })),
    );
  }
  function visible() {
    return data.rows
      .filter((r) => {
        const text = (filters.search || "").trim().toLowerCase();
        if (text && !r.name.toLowerCase().includes(text) && "#" + r.patient_id !== text)
          return false;
        if (filters.user === "mine" && r.task?.owner?.id !== window.enamelStaff.id) return false;
        if (filters.user === "none" && r.task?.owner?.id) return false;
        if (filters.method && !targets(r).some((x) => x.channel === filters.method)) return false;
        if (
          (filters.visit === "none" && r.next_visit) ||
          (filters.visit === "booked" && !r.next_visit)
        )
          return false;
        if (filters.before && (!r.oldest || r.oldest > filters.before)) return false;
        if (filters.stage === "open") return ["due", "finish", "ready"].includes(r.status);
        if (filters.stage && filters.stage !== r.status) return false;
        return true;
      })
      .sort(
        (a, b) =>
          Object.keys(stage).indexOf(a.status) - Object.keys(stage).indexOf(b.status) ||
          (a.task?.due || a.oldest || "").localeCompare(b.task?.due || b.oldest || "") ||
          a.name.localeCompare(b.name),
      );
  }
  function card(r) {
    const key = r.status,
      pid = r.patient_id,
      route = targets(r),
      next = r.task?.due || r.next;
    const can = (list) => editable() && list.includes(key);
    return `<article class="tc-entry" data-tc-id="${pid}"><div class="tc-top"><div><strong>${esc(r.name)}</strong><small>#${pid} · ${r.open} open ${r.open === 1 ? "service" : "services"}${r.oldest ? " · since " + r.oldest : ""}</small></div>
 <div><span class="tc-status tc-${key}">${esc(stage[key])}</span><small>${r.next_visit ? "Visit " + r.next_visit : "No upcoming visit"}</small></div>
 <div><b>${r.task ? esc(r.task.owner?.name || "Unassigned") : "No open task"}</b><small>${next ? `Review ${next} · ` : ""}${r.attempts} ${r.attempts === 1 ? "attempt" : "attempts"}</small></div>
 ${actions(b("Patient", "tc-patient:" + pid), editable() && r.available ? b("Record outcome", "tc-review:" + pid, "") : "")}</div>
 ${
   r.available
     ? `<details class="tc-method"><summary>Contact methods · ${route.length}${r.preference ? " · prefers " + esc(r.preference) : ""}</summary>
 ${route.map((x) => `<div><span>${esc(x.name)} ${x.relationship ? "· " + esc(x.relationship) + " · scheduling only" : ""}</span><b>${channels[x.channel]} · ${esc(x.to)}</b></div>`).join("")}
 <small>Verify the intended recipient and method before contact. Log only a fictional conversation or attempt.</small></details>`
     : ""
 }
 ${r.history.length ? `<details><summary>Review history · ${r.history.length}</summary>${r.history.map((x) => `<div class="tc-event"><b>${esc(outcomes[x.action])} · ${esc(x.day)}</b><small>${esc([x.user, channels[x.channel], x.recipient, x.next ? "Review " + x.next : ""].filter(Boolean).join(" · "))}</small><p>${esc(x.note)}</p></div>`).join("")}</details>` : ""}
 ${actions(can(["ready", "due", "waiting", "upcoming"]) ? b("Defer", "tc-review:" + pid + ":snooze") : "", can(["ready", "due", "upcoming", "waiting", "finish"]) || (key === "hold" && r.task && editable()) ? b("Close review", "tc-review:" + pid + ":finish") : "", can(["closed", "waiting", "stopped"]) ? b("Reopen", "tc-review:" + pid + ":reset") : "", can(["ready", "due", "waiting", "upcoming", "hold", "closed"]) ? b("Stop outreach", "tc-review:" + pid + ":stop", "secondary tc-stop") : "")}
 </article>`;
  }
  function results() {
    const rows = visible(),
      start = page * size;
    const count = (...keys) => rows.filter((x) => keys.includes(x.status)).length;
    return (
      summary([
        ["Patients", rows.length, `${count("finish")} ready for closure`],
        ["Due now", count("due"), `${count("ready")} unassigned & ready`],
        ["Later", count("waiting", "upcoming"), "Callbacks and deferred reviews"],
        ["Contact on hold", count("hold", "stopped"), "Check permissions before contact"],
      ]) +
      panel(
        "Treatment reviews",
        `<div class="body">${
          rows.length
            ? rows
                .slice(start, start + size)
                .map(card)
                .join("")
            : notice("No treatment reviews match. Try a different stage or clear the filters.")
        }
 ${rows.length > size ? actions(page ? b("Previous", "tc-page:-1") : "", start + size < rows.length ? b("Next", "tc-page:1") : "") : ""}</div>`,
      )
    );
  }
  function draw(d) {
    data = d;
    page = 0;
    const menu = (k, label, options, any) =>
      select(k, label, [["", any], ...Object.entries(options)], filters[k]);
    return `<div id="tc-board">${toolbar(name, `Unscheduled care · ${d.day}`, actions(b("Refresh reviews", "tc-refresh"), role("admin", "billing", "read_only") ? b("Treatment finder", "tc-finder") : ""))}
 <form id="tc-filter" class="rcm-filters">${field("search", "Patient or chart #", "search", filters.search || "")}
 ${menu("stage", "Review stage", { open: "Needs attention", ...stage }, "All stages")}${menu("user", "Assignment", { mine: "My tasks", none: "No owner" }, "All staff")}
 ${menu("method", "Available method", channels, "All methods")}${menu("visit", "Upcoming visit", { none: "No visit", booked: "Visit on file" }, "Any")}
 ${field("before", "Open service by", "date", filters.before || "")}<div class="actions">${b("Clear", "tc-clear")}<button type="submit">Apply filters</button></div></form>
 <div id="tc-results">${results()}</div></div>`;
  }
  section("Inbox", "Team tasks", name, () => {
    data = null;
    return remote(base + "queue", draw);
  });
  function update() {
    if (data && $("#tc-results")) $("#tc-results").innerHTML = results();
  }
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "tc-filter") return;
    e.preventDefault();
    filters = Object.fromEntries(new FormData(e.target));
    page = 0;
    update();
  });
  action("tc-refresh", () => go("Inbox", name));
  action("tc-finder", () => go("Reports", "Treatment finder"));
  action("tc-open", (id) => {
    filters = { search: "#" + id };
    go("Inbox", name);
  });
  action("tc-clear", () => {
    filters = {};
    go("Inbox", name);
  });
  action("tc-page", (step) => {
    page += +step;
    update();
    $("#tc-results").scrollIntoView({ block: "start" });
  });
  action("tc-patient", (id) => go("Patients", "Overview", +id));
  action("tc-review", (id, mode) => {
    const row = data.rows.find((r) => r.patient_id === +id);
    if (!row || !editable()) throw Error("Refresh the treatment reviews first.");
    const people = targets(row),
      key = requestId();
    const messages = {
      finish:
        "Close the current review and complete its task. This leaves the chart and calendar unchanged.",
      snooze:
        "Set a date for the next review. This also hides contact methods until the chosen day.",
      reset:
        "Release the earlier treatment decision and close any outstanding callback. This does not override reminder preferences or other pauses.",
      stop: "Hide contact methods in Treatment outreach and the Treatment finder until a staff member reopens this review.",
    };
    const title = mode ? outcomes[mode] : "Record treatment contact";
    const contact = !mode;
    const hint = () => `<div class="wide" id="tc-hint" role="status"></div>`;
    dialog(
      title,
      note(
        `${row.name} · #${row.patient_id}. ${messages[mode] || "Record a completed outside contact or attempt. This app sends no messages."}`,
      ) +
        (contact
          ? select(
              "target",
              "Contact used",
              [
                ["", "Select a person and method"],
                ...people.map((x, i) => [i, `${x.name} · ${channels[x.channel]} · ${x.to}`]),
              ],
              "",
              "required",
            ) +
            select(
              "action",
              "Outcome",
              [
                ["", "Select outcome"],
                ...Object.entries(outcomes).filter(([k]) => !admin.includes(k)),
              ],
              "",
              "required",
            ) +
            hint()
          : "") +
        (contact || mode === "snooze"
          ? `<div id="tc-later" class="wide">${field("next_day", "Review again on", "date", dayOffset(data.day, 1), `min="${dayOffset(data.day, 1)}" max="${dayOffset(data.day, 730)}" required`)}
 ${select(
   "assignee_id",
   "Task owner",
   records("team")
     .filter((s) => s.role !== "read_only")
     .map((s) => [s.id, s.name]),
   row.task?.owner?.id || window.enamelStaff.id,
   "required",
 )}</div>`
          : "") +
        field(
          "note",
          "Administrative note for staff",
          "textarea",
          "",
          'required maxlength="750" placeholder="Keep clinical and financial details out of the contact log."',
        ) +
        confirm(
          mode === "reset"
            ? "I verified permission to resume this review."
            : contact
              ? "I reviewed the recipient, permission and outcome."
              : "I reviewed this change to follow-up.",
        ),
      (d) => {
        const outcome = mode || d.action,
          needsDate = follow.includes(outcome),
          p = contact ? people[Number(d.target)] : null;
        if (contact && !p) throw Error("Review the method and intended recipient.");
        return api(base + "record", {
          patient_id: row.patient_id,
          digest: row.digest,
          request_id: key,
          confirm: !!d.confirm,
          note: d.note,
          action: outcome,
          ...(contact ? { channel: p.channel, contact_id: p.contact_id } : {}),
          ...(needsDate ? { next_day: d.next_day, assignee_id: +d.assignee_id } : {}),
        });
      },
      contact ? "Save outcome" : mode === "snooze" ? "Set next review" : "Confirm change",
    );
    const a = $("#form [name=action]"),
      dest = $("#form [name=target]");
    if (!contact) return;
    const toggles = () => {
      const phone = dest.value === "" || people[+dest.value]?.channel === "phone";
      for (const option of a.options) {
        if (["left_message", "no_answer"].includes(option.value)) option.disabled = !phone;
      }
      if (a.selectedOptions[0]?.disabled) a.value = "";
      const show = follow.includes(a.value),
        next = $("#tc-later");
      next.hidden = !show;
      next.querySelectorAll("select,input").forEach((el) => (el.disabled = !show));
      $("#tc-hint").textContent = !a.value
        ? ""
        : a.value === "declined"
          ? "This stops further treatment outreach until reopened. The treatment itself stays unchanged."
          : show
            ? "A dated task will be created or updated. Other contact attempts are held until review."
            : "This closes the current follow-up task.";
    };
    a.addEventListener("change", toggles);
    dest.addEventListener("change", toggles);
    toggles();
  });
})();

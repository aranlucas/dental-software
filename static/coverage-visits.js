"use strict";
(() => {
  const {
    section,
    action,
    dialog,
    role,
    note,
    button: b,
    actions,
    confirm,
    requestId,
    select,
    go,
    summary,
    remote,
    notice,
  } = workspace;
  const status = {
    open: "Needs review",
    discuss: "Follow up",
    verified: "Checked with payer",
    informed: "Patient informed",
  };
  const kinds = {
    age: "Age restriction",
    wait: "Waiting period",
    frequency: "Service frequency",
    missing: "Incomplete service history",
    scheduled: "Earlier planned care may use this allowance",
  };
  function warning(a) {
    if (a?.status !== "flagged") return "";
    const content = a.messages
      .map((k) => kinds[k])
      .filter(Boolean)
      .join(" · ");
    return `<div role="note" class="by-warning wide"><b>Coverage check · ${a.flagged} ${a.flagged === 1 ? "service" : "services"}</b>
   <div>${esc(content)}</div>${a.dates.length ? `<small>Review dates · ${esc(a.dates.join(", "))}</small><br>` : ""}
   <small>Confirm limitations with the payer. Booking can continue.</small></div>`;
  }
  let seq = 0,
    wait;
  function reset() {
    clearTimeout(wait);
    seq += 1;
  }
  function query() {
    const ctx = procedureTimingContext();
    if (!ctx || !ctx.values.start || !ctx.values.patient_id || !ctx.values.procedure_ids.length)
      return;
    const { patient_id, procedure_ids, start } = ctx.values;
    const existing = $('#fields [data-action^="reschedule-reload:"]')?.dataset.action;
    return {
      patient_id,
      procedure_ids,
      start,
      appointment_id: existing ? +existing.split(":")[1] : null,
    };
  }
  function schedule() {
    reset();
    const el = $("#cv-alert");
    if (!el) return;
    el.replaceChildren();
    const rev = seq,
      epoch = window.enamelSessionEpoch;
    wait = setTimeout(async () => {
      if (
        !el.isConnected ||
        rev !== seq ||
        epoch !== window.enamelSessionEpoch ||
        !$("#dialog").open
      )
        return;
      const data = query();
      if (!data) return;
      const current = () =>
        el.isConnected &&
        rev === seq &&
        epoch === window.enamelSessionEpoch &&
        $("#dialog").open &&
        JSON.stringify(query()) === JSON.stringify(data);
      try {
        const result = await api("benefits/visit", data);
        if (current()) el.innerHTML = warning(result);
      } catch {
        if (current())
          el.innerHTML = notice(
            "Coverage rules could not be checked. Review with the billing team.",
          );
      }
    }, 180);
  }
  function start() {
    reset();
    const el = $("#fields [data-procedure-timing-preview]");
    if (!el || !$("#fields [name=start]")) return;
    if (!$("#cv-alert"))
      el.insertAdjacentHTML("beforebegin", '<div id="cv-alert" class="wide" role="status"></div>');
    schedule();
  }
  function fieldChanged(event) {
    if (
      $("#cv-alert") &&
      event.target.matches(
        "#fields [name=start],#fields [name=patient_id],#fields [name=attached_procedure],#fields [name=queue_procedure]",
      )
    )
      schedule();
  }
  document.addEventListener("input", fieldChanged);
  document.addEventListener("change", fieldChanged);
  $("#dialog").addEventListener("close", reset);
  window.enamelCoverageVisits = { start, warning };
  const title = "Coverage review";
  let from = "",
    through = "",
    filter = "attention",
    report = null;
  const hasIssue = (r) => r.assessment.status === "flagged";
  const needs = (r) => hasIssue(r) && ["open", "discuss"].includes(r.status);
  const history = (r) =>
    r.history.length
      ? `<details class="work-details"><summary>History (${r.history.length})</summary>${r.history.map((x) => `<div class="work-event"><b>${esc(status[x.status])}${x.current ? "" : " · Earlier check"}</b> · ${esc(x.actor)} · ${esc(new Date(x.date).toLocaleString())}</div>`).join("")}</details>`
      : "";
  const label = (r) =>
    `${r.name} · ${r.start.replace("T", " ")} · ${r.provider || "Unassigned"} · ${r.operatory || "No room"}`;
  function card(r) {
    const id = r.appointment_id,
      a = r.assessment;
    return `<article class="cv-card"><div><h3>${esc(r.name)}</h3><div>${esc(r.start.replace("T", " "))}</div><small>${esc([r.provider, r.operatory].filter(Boolean).join(" · "))}</small>
 ${history(r)}</div>
 <div>${warning(a) || notice(a.status === "checked" ? "No service limits flagged. Confirm coverage separately." : "No matching rules remain for this visit.")}</div>
 <div class="cv-state">${hasIssue(r) ? `<b>${esc(status[r.status])}</b>` : ""}
 ${actions(
   hasIssue(r) && !role("read_only")
     ? b("Record review", `cv-review:${id}`, needs(r) ? "" : "secondary")
     : "",
   role("admin", "clinician", "receptionist") ? b("Open visit", `cv-visit:${id}`) : "",
   role("admin", "billing", "read_only") ? b("Benefits", `cv-benefit:${id}`) : "",
 )}</div></article>`;
  }
  function view(data) {
    report = data;
    const rows = data.rows;
    const selected = rows.filter(
      (r) =>
        filter === "all" ||
        (filter === "attention" && needs(r)) ||
        (filter === "flagged" && hasIssue(r)) ||
        (filter === "reviewed" && hasIssue(r) && !needs(r)),
    );
    return (
      summary([
        ["Scheduled", data.visits, "In date range"],
        ["Services attached", data.attached, "Scheduled visits"],
        ["Limit warnings", rows.filter(hasIssue).length, "Visits to check"],
        ["Still open", rows.filter(needs).length, "Including follow-ups"],
      ]) +
      panel(
        `Service checks · ${selected.length}`,
        selected.length
          ? selected.map(card).join("")
          : `<div class="body">${notice(!data.configured ? "No coverage rules have been configured. Review plan terms in Benefit years." : filter === "attention" ? "No outstanding checks for this period." : "No visits match these filters.")}</div>`,
      ) +
      notice(
        "Checks use open services linked to scheduled visits and dated rules for active coverage. Earlier booked services and pending claims can consume an allowance. This review does not confirm eligibility or send a message.",
      )
    );
  }
  function draw() {
    report = null;
    if (!from) {
      from = day || localDate();
      through = dayOffset(from, 6);
    }
    return (
      toolbar(
        title,
        "Review service limits before a visit. A changed visit or supporting record can reopen a check.",
        actions(
          b("Today", "cv-today"),
          role("admin", "billing", "receptionist", "read_only")
            ? b("Check eligibility", "cv-eligibility")
            : "",
        ),
      ) +
      `<div id="cv-controls" class="rcm-filters">${field("from", "Visits from", "date", from, "required")}${field("through", "Visits through", "date", through, "required")}${select(
        "filter",
        "Review status",
        [
          ["attention", "Needs review or follow-up"],
          ["flagged", "All warnings"],
          ["reviewed", "Reviewed"],
          ["all", "All checked visits"],
        ],
        filter,
      )}${b("Check visits", "cv-refresh", "")}</div>
   <div id="cv-result">${remote("benefits/schedule", view, { from, through })}</div>`
    );
  }
  section("Schedule", "Appointments", title, draw);
  action("cv-refresh", () => {
    const begin = $("#cv-controls [name=from]"),
      end = $("#cv-controls [name=through]");
    if (!begin.reportValidity() || !end.reportValidity()) return;
    if (end.value < begin.value || dayOffset(begin.value, 30) < end.value)
      throw Error("Choose up to 31 days.");
    from = begin.value;
    through = end.value;
    filter = $("#cv-controls [name=filter]").value;
    go("Schedule", title);
  });
  action("cv-today", () => {
    from = through = localDate();
    go("Schedule", title);
  });
  action("cv-eligibility", () => go("Schedule", "Eligibility"));
  document.addEventListener("input", (event) => {
    if (!event.target.closest("#cv-controls")) return;
    report = null;
    $("#cv-result").innerHTML = notice("Select Check visits to refresh the list.");
  });
  function visit(id) {
    const v = report?.rows.find((x) => x.appointment_id === +id);
    if (!v || !$("#cv-result")) throw Error("Refresh these visits first.");
    return v;
  }
  action("cv-visit", (id) => {
    const v = visit(id);
    window.enamelCalendar.openVisit(v.appointment_id, v.patient_id);
  });
  action("cv-benefit", (id) => {
    const v = visit(id);
    window.enamelBalances.open(v.patient_id, v.start.slice(0, 10));
  });
  action("cv-review", (id) => {
    const v = visit(id),
      req = requestId();
    const choices = Object.entries(status).filter(([key]) => key !== v.status);
    dialog(
      "Record coverage review",
      note(label(v)) +
        warning(v.assessment) +
        select(
          "status",
          "Follow-up status",
          [["", "Choose a status"], ...choices],
          "",
          "required",
        ) +
        confirm(
          "I reviewed this visit and recorded only completed contact or the need for follow-up. No message will be sent.",
        ),
      (data) =>
        api("benefits/action", {
          patient_id: v.patient_id,
          appointment_id: v.appointment_id,
          previous_id: v.history[0]?.id ?? null,
          digest: v.digest,
          status: data.status,
          request_id: req,
          confirm: true,
        }),
      "Record review",
    );
  });
  window.addEventListener("enamel-logout", () => {
    reset();
    report = null;
    from = through = "";
    filter = "attention";
  });
})();

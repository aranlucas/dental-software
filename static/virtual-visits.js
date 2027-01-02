"use strict";
(() => {
  const { section, role, go, action, button: b, dialog, confirm, notice, actions } = workspace;
  const allowed = () => role("admin", "clinician");
  const known = () => allowed() || role("read_only");
  const title = "Virtual visits";
  const visits = () => state.appointments || [];
  const find = (id) => visits().find((a) => a.id === Number(id));
  const ready = (a) => a && a.status === "scheduled" && !a.dismissed_at;
  const startButton = (a) => (allowed() && ready(a) ? b("Start room", "vv-start:" + a.id) : "");
  const events = () => state.virtual_visit_events || [];
  const phases = {
    invited: "Pass created",
    waiting: "Consent recorded",
    admitted: "Visitor admitted",
    ended: "Visit ended",
    displayed: "Material shared",
    opened: "Shared item opened",
    hidden: "Sharing stopped",
    withdrawn: "Changed estimate withdrawn",
  };
  function choices(pid) {
    const all = (k) => (state[k] || []).filter((r) => r.patient_id === pid).toReversed();
    const permits = (key) => !state.my_permissions?.blocked?.some((x) => x.key === key);
    const items = [];
    if (permits("documents")) {
      for (const r of all("arch_presentations"))
        items.push({
          ref: { kind: "chart", id: r.id },
          label: `Illustration · ${r.created_at?.slice(0, 10)} · Tooth ${r.frame.selected} · ${r.frame.mode === "single" ? "Chart" : "Comparison"} · #${r.id}`,
        });
      for (const r of all("camera_acquisitions"))
        for (const view of r.views)
          items.push({
            ref: { kind: "photo", id: r.id, slot: view.slot },
            label: `Photo · ${r.service_date} · ${view.label} · #${view.document_id}`,
          });
      for (const [kind, key] of [
        ["radiograph", "dicom_instances"],
        ["window", "dicom_views"],
      ])
        for (const r of all(key))
          items.push({
            ref: { kind, id: r.id },
            label: `X-ray display · ${r.service_date} · ${r.label || "Initial view"} · #${r.display_id}`,
          });
    }
    if (permits("treatment"))
      for (const r of all("treatment_cases").filter((c) =>
        ["presented", "deferred"].includes(c.status),
      ))
        items.push({
          ref: { kind: "plan", id: r.id },
          label: `Treatment estimate · ${r.name} · #${r.id}`,
        });
    return items;
  }
  window.enamelConsultChart = ({ area, send, current, pid }) => {
    const box = document.createElement("section");
    box.className = "vc-chart";
    box.innerHTML = `<div class="vc-tools"><button type="button" class="vc-open" aria-expanded="false">Review chart</button><button type="button" class="vc-refresh" hidden>Refresh chart</button><small>Private to the practice · Only selected items can be shared below</small></div><div class="vc-body" hidden></div>`;
    area.querySelector(".vv-body").after(box);
    const toggle = box.querySelector(".vc-open"),
      refresh = box.querySelector(".vc-refresh"),
      body = box.querySelector(".vc-body");
    let mark = 0;
    function hide() {
      mark++;
      toggle.textContent = "Review chart";
      toggle.setAttribute("aria-expanded", "false");
      body.hidden = refresh.hidden = true;
      body.replaceChildren();
    }
    function show(data) {
      const group = (label, list) =>
        `<section><h4>${esc(label)}</h4>${list.length ? list.join("") : "<p>No entries shown</p>"}</section>`;
      const block = (value, info) =>
        `<p><strong>${esc(value)}</strong>${info ? `<span>${esc(info)}</span>` : ""}</p>`;
      const latest = data.history;
      const medical = data.entries.map((e) =>
        block(
          `${e.flag ? "Alert · " : ""}${e.category} · ${e.title}`,
          [e.severity, e.reaction, e.body].filter(Boolean).join(" · "),
        ),
      );
      const services = data.procedures.map((r) =>
        block(
          [
            r.assigned ? "This visit" : "",
            r.date,
            r.status,
            r.tooth ? `#${r.tooth} ${r.surfaces || ""}` : "",
          ]
            .filter(Boolean)
            .join(" · "),
          r.description,
        ),
      );
      body.innerHTML = `<div class="vc-summary"><b>${esc(data.name)} · #${data.patient_id} · ${esc(data.dob)}</b><span>Retrieved ${esc(new Date(data.checked_at * 1000).toLocaleTimeString())}</span></div>
    ${data.alerts ? `<p class="vc-alert">${esc(data.alerts)}</p>` : ""}
    <div class="vc-details">
    ${group("Visit & history", [block("Visit reason", data.reason || "No reason recorded"), ...(latest ? [block(`Health review · ${latest.reviewed_on}`), block("Allergies", latest.allergies), block("Medications", latest.medications), block("Conditions", latest.conditions)] : [block("No health review shown")])])}
    ${group("Active medical list", medical)}
    ${group("Treatment history", services)}
    </div><small>Selected chart entries as of retrieval. Refresh for changes. Use the full chart to review details and document care.</small>`;
    }
    async function read() {
      const dataId = ++mark;
      body.textContent = "Opening the visit chart…";
      body.hidden = false;
      toggle.textContent = "Hide chart";
      toggle.setAttribute("aria-expanded", "true");
      refresh.hidden = true;
      const response = await send({ action: "chart" });
      if (!current() || dataId !== mark) return;
      if (!response?.chart || response.chart.patient_id !== pid) {
        hide();
        return;
      }
      show(response.chart);
      box.scrollIntoView({ block: "nearest" });
      refresh.hidden = false;
    }
    toggle.onclick = () => (body.hidden ? read() : hide());
    refresh.onclick = read;
    return {
      stop() {
        hide();
        box.remove();
      },
    };
  };

  function dayList() {
    const rows = visits()
      .filter((a) => a.start.slice(0, 10) === day && ready(a))
      .sort((a, b) => a.start.localeCompare(b.start));
    const detail = events()
      .filter((e) => e.scheduled_for.slice(0, 10) === day)
      .reverse();
    return `<div class="vv-list">${toolbar(title, "Use fictional patients and a separate window on this device. The one-time invitation lasts up to ten minutes.", actions(b("Appointments", "vv-back"), b("Reload visits", "refresh")))}
      <div class="vv-picker"><label>Visit date<input type="date" value="${esc(day)}" id="vv-day"></label><p>Keep this tab open while waiting. Your staff sign-in and the appointment must stay active. Closing the room leaves the scheduled visit and clinical record ready for follow-up.</p></div>
      ${panel(
        "Scheduled visits",
        rows.length
          ? table(
              ["Patient", "Time", "Provider", "Room", "Actions"],
              rows.map((a) =>
                row([
                  person(patient(a.patient_id)),
                  esc(a.start.slice(11, 16)),
                  esc(a.provider),
                  esc(a.operatory),
                  actions(startButton(a), b("Chart", "vv-chart:" + a.id)),
                ]),
              ),
            )
          : notice("No open appointments on this day."),
      )}
      ${window.enamelVirtualReviews?.day(day) || ""}
      ${panel(
        "Visit history",
        detail.length
          ? table(
              ["Patient", "Visit", "Event", "When", "Recorded by"],
              detail.map((e) =>
                row([
                  person(patient(e.patient_id)),
                  esc((e.visit_id || e.id) + " · " + e.scheduled_for.slice(11, 16)),
                  esc(phases[e.event] || e.event),
                  esc(date(e.created_at)),
                  esc(e.recorded_by?.name),
                ]),
              ),
            )
          : notice("No virtual visits for this date."),
      )}
      </div>`;
  }
  let active = null;
  const windowBox = document.createElement("dialog");
  windowBox.id = "vv-room";
  windowBox.setAttribute("aria-label", "Virtual visit");
  windowBox.addEventListener("cancel", (e) => e.preventDefault());
  document.body.append(windowBox);
  window.addEventListener("enamel-logout", () => {
    active?.finish("");
  });
  windowBox.addEventListener("close", () => {
    if (!windowBox.open) active?.leave();
  });
  function open(data, pid, epoch) {
    if (epoch !== window.enamelSessionEpoch || !allowed() || active) return;
    windowBox.showModal();
    active = window.enamelVirtual.open({
      container: windowBox,
      staff: {
        patient: patient(pid).name,
        choices: choices(pid),
      },
      room: data.room,
      pass: data.pass,
      valid: () => epoch === window.enamelSessionEpoch && allowed() && windowBox.open,
      request: (input, keepalive) =>
        window.enamelVirtual.post(
          input.action === "poll" ? "/api/virtual/poll" : "/api/virtual/host",
          { ...input, visit_id: data.room.visit_id, patient_id: pid },
          "",
          keepalive,
        ),
      closed: (reason) => {
        active = null;
        windowBox.replaceChildren();
        if (windowBox.open) windowBox.close();
        if (epoch === window.enamelSessionEpoch && allowed() && reason)
          void load().then(() => {
            if (epoch === window.enamelSessionEpoch) notify(reason);
          });
      },
    });
  }
  action("vv-start", (id) => {
    const a = find(id);
    if (!allowed() || !ready(a) || active) return;
    const epoch = window.enamelSessionEpoch,
      pid = a.patient_id;
    dialog(
      "Start a virtual visit",
      `<div class="wide">${notice(`${patient(pid).name} · #${pid} · ${a.provider} · ${a.start.slice(0, 16).replace("T", " ")}`)}
      <p>Open a private room for this appointment. Give the one-time pass directly to the invited visitor on this device. The room closes when either person leaves, the staff session ends or the appointment changes.</p></div>` +
        confirm("I checked this patient and appointment. Open a fictional visit room."),
      async (d) => {
        const data = await api("virtual/invite", {
          patient_id: pid,
          appointment_id: a.id,
          start: a.start,
          provider: a.provider,
          confirm: !!d.confirm,
        });
        setTimeout(() => open(data, pid, epoch), 0);
        return { skipReload: true };
      },
      "Create visit pass",
    );
  });
  section("Schedule", "Appointments", title, dayList, known);
  action("vv-back", () => go("Schedule", "Appointments"));
  action("vv-chart", (id) => {
    const a = find(id);
    if (a && known()) go("Chart", "Chart & history", a.patient_id);
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "vv-day" && e.target.value) {
      day = e.target.value;
      render();
    }
  });
  window.enamelVirtualVisits = { button: startButton };
})();

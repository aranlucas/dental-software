"use strict";
(() => {
  const {
    action,
    actions,
    button: b,
    select,
    note,
    notice,
    confirm,
    check,
    records: rows,
    byId: get,
    paper,
    facts,
  } = workspace;
  const { enrollmentLabel, groupFor, enrollmentPlans, write, editor } = window.enamelPayers;
  const people = () =>
    rows("patients").filter((p) => p.status === "active" && !state.duplicate_charts?.[p.id]);
  const chart = (p) => `#${p.id} · ${p.name}${p.dob ? " · " + p.dob : ""}`;
  const plan = (id) => get("insurance_plans", id);
  const enrollment = (id) => get("enrollments", id);
  const policy = (e) => [
    e.plan_id,
    ...[e.subscriber_id, e.subscriber_name].map((s) => s.trim().replace(/\s+/g, " ").toUpperCase()),
  ];
  const siblings = (e) =>
    rows("enrollments").filter((x) => JSON.stringify(policy(x)) === JSON.stringify(policy(e)));
  const timeframe = (e) => `${e.effective_date} to ${e.end_date || "open end"}`;
  const relationship = [
    ["self", "Self"],
    ["spouse", "Spouse"],
    ["child", "Child"],
    ["other", "Other"],
  ];
  const primary = (p) => p.guarantor_id || p.id;
  const nextPriority = (pid) =>
    Math.max(
      0,
      ...rows("enrollments")
        .filter((e) => e.patient_id === pid && (!e.end_date || e.end_date >= localDate()))
        .map((e) => e.priority),
    ) + 1;
  const options = () => enrollmentPlans().map((p) => [p.id, `#${p.id} · ${enrollmentLabel(p)}`]);
  const planChoice = (id) =>
    select(
      "plan_id",
      "New insurance plan",
      [["", "Select an open plan"], ...options()],
      id,
      "required",
    );
  const texts = { attach: "Enroll members", switch: "Change plan", end: "End coverage" };
  const config = {
    preview: "payers/subscribers/preview",
    label: "Save coverage",
    report: (r) => {
      const selected = r.destination?.plan;
      const head = selected
        ? facts({
            "New plan": enrollmentLabel(selected),
            Subscriber: r.destination.terms.subscriber_name,
            "Subscriber ID": r.destination.terms.subscriber_id,
            Period: timeframe(r.destination.terms),
          })
        : "";
      const detail = table(
        ["Chart", "Current coverage", "Last day", "New terms"],
        r.members.map((m) =>
          row([
            esc(chart(m.person)),
            m.before
              ? `#${esc(m.before.id)} · ${esc(m.before.relationship)}<p>${esc(timeframe(m.before))}</p>`
              : "—",
            esc(m.through || "—"),
            m.after ? `${esc(m.after.relationship)} · Priority ${m.after.priority}` : "Ends",
          ]),
        ),
      );
      const claims = r.members.flatMap((m) =>
        m.claims.map(
          (c) =>
            `<div class="sc-claim">${check("claim_" + c.id, `I reviewed claim #${c.id} · ${m.person.name} · ${c.service_date} · ${money(c.total_cents)} · ${c.status}. Keep the submitted claim as recorded.`, "required")}</div>`,
        ),
      );
      return `<div data-phone-rows><h3>Review ${r.members.length === 1 ? "one member" : r.members.length + " members"}</h3>${head}${detail}</div>
       ${r.warnings.map(notice).join("")}${r.warnings.length ? check("accept_warnings", "I verified the coverage warnings.", "required") : ""}
       ${claims.length ? notice("These claims fall outside the revised dates. Review each one.") + claims.join("") : ""}
       ${confirm("I confirmed the patients, subscriber, priorities and dates.")}`;
    },
    save: ({ changes, report, stamp, request_id }, d) =>
      api("payers/subscribers/save", {
        draft: changes,
        stamp,
        confirm: !!d.confirm,
        request_id,
        claim_ids: report.claim_ids.filter((id) => d["claim_" + id]),
        accept_warnings: !!d.accept_warnings,
      }),
  };
  function addButton() {
    return write() && options().length ? b("Enroll members", "sc-new") : "";
  }
  function links(e) {
    return b("Policy members", `sc-detail:${e.id}`);
  }
  function subscriberFields(e) {
    return (
      field(
        "subscriber_name",
        "Subscriber name",
        "text",
        e?.subscriber_name || current()?.name || "",
        "required maxlength=500",
      ) +
      field(
        "subscriber_id",
        "Subscriber ID",
        "text",
        e?.subscriber_id || "",
        "required maxlength=500",
      )
    );
  }
  function dates(e) {
    const from = e && e.effective_date > localDate() ? e.effective_date : localDate();
    return (
      field("effective_date", "Coverage begins", "date", from, "required") +
      field("end_date", "Coverage through (optional)", "date", e?.end_date || "")
    );
  }
  function line(p, e, selected, fixed, mode = "attach") {
    const key = e ? e.id : p.id;
    const period = e
      ? `<small>${esc(timeframe(e))} · ${esc(e.relationship)} · Priority ${e.priority}</small>`
      : "";
    const question = chart(p);
    return `<div class="sc-row" data-id="${key}">
     <div>${fixed ? `<strong>${esc(question)}</strong><input type="hidden" name="include_${key}" value="on">` : check("include_" + key, question, selected ? "checked" : "")}${period}</div>
     ${mode !== "end" ? select("relation_" + key, "Relationship", relationship, e?.relationship || (selected ? "self" : "child")) + field("priority_" + key, "Priority", "number", e?.priority || nextPriority(p.id), "min=1 max=999 step=1 required") : ""}
     </div>`;
  }

  const selected = (d, mode) =>
    Object.entries(d)
      .filter(([k, v]) => k.startsWith("include_") && v === "on")
      .map(([k]) => {
        const id = Number(k.slice(8));
        const item = mode === "attach" ? { patient_id: id } : { enrollment_id: id };
        return mode === "end"
          ? item
          : { ...item, relationship: d["relation_" + id], priority: Number(d["priority_" + id]) };
      });
  function payload(d, mode, source = null) {
    const parts = selected(d, mode);
    if (!parts.length || parts.length > 20) throw Error("Select 1–20 people.");
    const common = { mode, reason: d.reason, members: parts };
    if (mode === "end") return { ...common, source_id: source.id, through: d.through };
    return {
      ...common,
      plan_id: Number(d.plan_id),
      effective_date: d.effective_date,
      end_date: d.end_date,
      ...(mode === "switch" ? { source_id: source.id } : {}),
      subscriber:
        mode === "attach" && source
          ? { enrollment_id: source.id }
          : { subscriber_name: d.subscriber_name, subscriber_id: d.subscriber_id },
    };
  }
  function enabledRows() {
    const box = $("#sc-people");
    const refresh = () => {
      for (const row of box.querySelectorAll(".sc-row")) {
        const who = row.querySelector('[name^="include_"]');
        const enabled = who.type === "hidden" || who.checked;
        for (const el of row.querySelectorAll("select,input[type=number]")) el.disabled = !enabled;
      }
    };
    box.addEventListener("change", refresh);
    refresh();
    return refresh;
  }
  function closePreview() {
    const open = $("#work-paper");
    if (open?.open) open.querySelector('[data-work="close-paper"]').click();
  }
  function attach(planId, source) {
    if (!write()) return;
    closePreview();
    const cohort = people();
    const anchor = source ? patient(source.patient_id) : current();
    const starters = cohort
      .filter((p) => anchor && primary(p) === primary(anchor) && p.id !== source?.patient_id)
      .sort((a, b) => Number(b.id === anchor.id) - Number(a.id === anchor.id))
      .slice(0, 20);
    const subscriber = source
      ? note(
          `${enrollmentLabel(plan(source.plan_id))}. Use ${source.subscriber_name} · ${source.subscriber_id} · ${timeframe(source)}.`,
        ) + `<input type="hidden" name="plan_id" value="${source.plan_id}">`
      : planChoice(planId) + subscriberFields();
    const added = new Set(starters.map((p) => p.id));
    if (source) added.add(source.patient_id);
    const choices = `<div class="wide sc-entry">${field("member_find", "Find a chart", "search", "", 'placeholder="Name or chart number"')}<div id="sc-options"></div><button type="button" class="secondary" id="sc-add">Add to review</button></div>`;
    editor(
      source ? "Add dependents" : "Enroll members",
      subscriber +
        dates(source) +
        note(
          "Check the indicated relationships and priorities. Select up to 20 active charts. Household billing and pass access will stay separate.",
        ) +
        `<div class="wide" id="sc-people">${starters.map((p) => line(p, null, !source && p.id === anchor?.id, false)).join("")}</div>` +
        choices,
      (d) => payload(d, "attach", source),
      () => {},
      config,
    );
    const box = $("#sc-people"),
      filter = $('[name="member_find"]'),
      target = $("#sc-options");
    const refresh = enabledRows();
    const choicesFor = () => {
      const q = filter.value.trim().toLowerCase();
      const matches = cohort
        .filter((p) => !added.has(p.id) && chart(p).toLowerCase().includes(q))
        .slice(0, 50);
      target.innerHTML = select("extra", "Matching patient", [
        ["", matches.length ? "Select a chart" : "No other matches"],
        ...matches.map((p) => [p.id, chart(p)]),
      ]);
    };
    choicesFor();
    filter.addEventListener("input", choicesFor);
    $("#sc-add").onclick = () => {
      const id = +target.querySelector("select").value;
      if (!id || added.has(id)) {
        $("#form-error").textContent = "Choose a patient to add.";
        return;
      }
      const p = cohort.find((x) => x.id === id);
      box.insertAdjacentHTML("beforeend", line(p, null, false, false));
      const input = box.querySelector(`[name="include_${id}"]`);
      input.checked = true;
      input.dispatchEvent(new Event("input", { bubbles: true }));
      added.add(id);
      filter.value = "";
      choicesFor();
      refresh();
      input.focus();
    };
  }
  action("sc-new", (id) => attach(id || "", null));
  action("sc-more", (id) => attach(null, enrollment(id)));
  function revise(source, mode) {
    if (!write()) return;
    closePreview();
    const selected = mode === "switch";
    const pool = siblings(source).sort(
      (a, b) => Number(b.id === source.id) - Number(a.id === source.id),
    );
    const fields = selected
      ? planChoice("") + subscriberFields(source) + dates()
      : field("through", "Last covered day", "date", localDate(), "required");
    const summary = note(
      `${source.subscriber_name} · ${source.subscriber_id} · ${enrollmentLabel(plan(source.plan_id))}. ${selected ? "New coverage begins the day after each old period ends. Check the subscriber name and ID on the new plan." : "Only the selected members will be affected."}`,
    );
    const list = pool
      .map((e) => line(patient(e.patient_id), e, e.id === source.id, e.id === source.id, mode))
      .join("");
    editor(
      texts[mode],
      summary + fields + `<div class="wide" id="sc-people">${list}</div>`,
      (d) => payload(d, mode, source),
      () => {},
      config,
    );
    enabledRows();
  }
  action("sc-end", (id) => revise(enrollment(id), "end"));
  action("sc-switch", (id) => revise(enrollment(id), "switch"));
  action("sc-detail", (id) => {
    const e = enrollment(id),
      list = siblings(e),
      dates = localDate();
    const rowsHtml = list.map((m) =>
      row([
        esc(chart(patient(m.patient_id))),
        esc(m.relationship),
        esc(timeframe(m)),
        m.priority,
        badge(
          m.effective_date > dates
            ? "Upcoming"
            : m.end_date && m.end_date < dates
              ? "Ended"
              : "Current",
        ),
      ]),
    );
    const group = enrollmentLabel(plan(e.plan_id));
    const relatedChanges = rows("subscriber_enrollments")
      .filter((run) =>
        run.members.some((item) => list.some((m) => [item.from_id, item.to_id].includes(m.id))),
      )
      .reverse();
    const events = relatedChanges
      .map(
        (run) =>
          `<div class="work-event"><b>${esc(texts[run.mode])} · #${run.id}</b><p>${esc(new Date(run.created_at).toLocaleString())} · ${esc(run.recorded_by?.name)}</p><p>${esc(run.reason)}</p></div>`,
      )
      .join("");
    const allow = write();
    paper(
      "Policy members",
      `<article><h2>${esc(group)}</h2>${facts({ Subscriber: e.subscriber_name, ID: e.subscriber_id, "Selected enrollment": "#" + e.id + " · " + patient(e.patient_id).name })}${table(["Patient", "Relationship", "Period", "Priority", "Status"], rowsHtml)}${events ? `<h3>Group changes</h3>${events}` : ""}</article>`,
      allow
        ? [
            groupFor(e.plan_id)?.status !== "retired" && (!e.end_date || e.end_date >= dates)
              ? b("Add dependents", `sc-more:${e.id}`, "")
              : "",
            options().length ? b("Change plan", `sc-switch:${e.id}`) : "",
            b("End coverage", `sc-end:${e.id}`),
          ].join("")
        : "",
    );
  });
  function controls(p, group, matching, on) {
    const families = new Map();
    for (const e of matching) {
      const key = JSON.stringify(policy(e));
      if (!families.has(key)) families.set(key, []);
      families.get(key).push(e);
    }
    const eligible = write() && group?.status !== "retired";
    const today = localDate();
    function rank(e) {
      const current = e.effective_date <= on && (!e.end_date || e.end_date >= on);
      return (current ? 4 : e.effective_date > on ? 2 : 0) + (e.relationship === "self" ? 1 : 0);
    }
    const body = [...families.values()].map((list) => {
      list.sort((a, b) => rank(b) - rank(a) || b.id - a.id);
      const e = list[0];
      return row([
        esc(e.subscriber_name),
        esc(e.subscriber_id),
        new Set(list.map((x) => x.patient_id)).size,
        esc(timeframe(e)),
        actions(
          links(e),
          eligible && (!e.end_date || e.end_date >= today)
            ? b("Add dependents", `sc-more:${e.id}`)
            : "",
        ),
      ]);
    });
    return panel(
      "Subscriber policies",
      body.length
        ? table(["Subscriber", "ID", "People", "Selected period", ""], body)
        : `<div class="body">${notice("No policies match the roster filters.")}</div>`,
      eligible ? b("Enroll members", `sc-new:${p.id}`, "") : "",
    );
  }
  window.enamelSubscribers = { links, controls, addButton };
})();

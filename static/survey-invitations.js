"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    summary,
    go,
    actions,
    notice,
    dialog,
    select,
    confirm,
    records,
    byId,
    requestId,
    note,
    remote,
    download,
  } = workspace;
  const title = "Survey invitations",
    admin = () => role("admin");
  const key = (f) => f.survey_id || f.id;
  const statuses = {
    allowed: "Portal invitations and manual passes",
    manual: "Manual survey passes only",
    stopped: "Stop linked surveys",
  };
  const stages = {
    scheduled: "Scheduled",
    available: "In personal portal",
    declined: "Declined",
    completed: "Answered in portal",
    expired: "Expired",
    answered_elsewhere: "Answered by pass",
    withdrawn: "Preference changed",
    superseded: "Survey or rule changed",
    reopened: "Checkout reopened",
    blocked: "Blocked by preference",
    changed: "Visit changed",
  };
  const unique = (items, root) => [...new Map(items.map((x) => [root(x), x])).values()];
  const forms = () =>
    unique(records("survey_versions"), key).filter(
      (x) => x.mode === "visit" && x.status === "published",
    );
  const rules = () => unique(records("survey_invitation_rules"), (r) => r.survey_id);
  const preference = (pid) => records("survey_preferences").findLast((x) => x.patient_id === pid);
  const format = (s) => new Date(s * 1000).toLocaleString();
  const opts = (kind) =>
    records(kind)
      .filter((x) => x.active)
      .map((x) => [x.id, x.name]);
  const ver = (f) => window.enamelFeedback.version(f);
  const policy = (f) => rules().find((r) => r.survey_id === key(f));
  const prefButton = () => (current() ? b("Survey preference", "si-pref:" + current().id) : "");
  function consent() {
    const p = current();
    if (!p) return "";
    const history = records("survey_preferences")
      .filter((x) => x.patient_id === p.id)
      .reverse();
    return panel(
      "Survey preference",
      `<div class="body"><b>${esc(p.name)}</b><p>${esc(statuses[history[0]?.status || "manual"])}${history.length ? "" : " · No opt-in recorded"}</p>
   ${history.length ? `<details><summary>Choice history · ${history.length}</summary>${history.map((x) => `<div class="work-event">${esc(statuses[x.status])} · ${esc(x.recorded_by.name)} · ${esc(new Date(x.created_at).toLocaleString())}<p>${esc(x.note)}</p></div>`).join("")}</details>` : ""}</div>`,
      prefButton(),
    );
  }
  action("si-pref", (id) => {
    const p = patient(+id),
      old = preference(p.id);
    if (p.id !== patientId) throw Error("Check the current patient.");
    dialog(
      "Survey preference",
      note(
        `${p.name} · ${p.dob || "Date of birth unavailable"}. This is a separate choice for visit-linked surveys. Changing the preference ends existing invitations.`,
      ) +
        select("status", "Survey requests", Object.entries(statuses), old?.status || "manual") +
        field("note", "How the patient communicated this choice", "textarea", "", "required") +
        confirm(
          "I confirmed this patient's current choice. Portal invitations require explicit opt-in.",
        ),
      (d) =>
        api("feedback/preference", {
          patient_id: p.id,
          name: p.name,
          status: d.status,
          note: d.note,
          prior_id: old?.id || null,
          confirm: !!d.confirm,
        }),
      "Record preference",
    );
  });
  function description(s) {
    if (!s) return "Not configured";
    const type = s.visit_type_id ? byId("visit_types", s.visit_type_id)?.name : "All visit types";
    const office = s.site_id ? byId("office_sites", s.site_id)?.name : "All offices";
    return `${esc([type, office, s.provider || "All providers"].join(" · "))}<small>${s.delay_minutes} min after checkout · Open ${s.days_open} days · Minimum interval ${s.interval_days} days</small>`;
  }
  function controls() {
    const list = forms().map((f) => {
      const r = policy(f),
        on = r?.enabled && r.edition_id === f.id;
      return row([
        esc(ver(f)),
        badge(on ? "Enabled" : r?.enabled ? "New version · review" : "Off"),
        description(r?.settings),
        actions(
          b(r ? "Review rule" : "Set up rule", "si-rule:" + f.id),
          on ? b("Disable", "si-off:" + r.id) : "",
        ),
      ]);
    });
    const revisions = records("survey_invitation_rules").slice().reverse();
    return (
      panel(
        "After checkout",
        list.length
          ? table(["Survey", "Status", "Audience & timing", "Actions"], list)
          : notice("Publish a visit-linked survey in Patient surveys to enable invitations."),
        b("Patient surveys", "sv-manage"),
      ) +
      (revisions.length
        ? `<details class="sv-prior"><summary>Rule history · ${revisions.length}</summary>${table(
            ["Survey", "Settings", "Recorded by", "Reason"],
            revisions.map((x) =>
              row([
                esc(ver(byId("survey_versions", x.edition_id))),
                x.enabled ? description(x.settings) : "Disabled",
                `${esc(x.recorded_by.name)}<small>${esc(new Date(x.created_at).toLocaleString())}</small>`,
                esc(x.reason),
              ]),
            ),
          )}</details>`
        : "")
    );
  }
  action("si-rule", (id) => {
    const f = byId("survey_versions", id),
      r = policy(f),
      s = r?.settings || {},
      req = requestId();
    const providers = [
      ...new Set(
        [
          ...records("providers")
            .filter((p) => p.active !== false)
            .map((p) => p.name),
          ...records("appointments").map((a) => a.provider),
        ].filter(Boolean),
      ),
    ].sort();
    const options = (kind, label, selected) => {
      const values = opts(kind);
      return [
        ["", label],
        ...values,
        ...(selected && !values.some((x) => x[0] === selected)
          ? [[selected, "Inactive · select again"]]
          : []),
      ];
    };
    if (s.provider && !providers.includes(s.provider)) providers.push(s.provider);
    dialog(
      "Survey invitation rule",
      note(
        `${ver(f)} · Only patients who opted in before checkout are eligible. No email or text is sent. A new rule ends prior invitations for this survey.`,
      ) +
        select(
          "site_id",
          "Office",
          options("office_sites", "All offices", s.site_id),
          s.site_id || "",
        ) +
        select(
          "visit_type_id",
          "Visit type",
          options("visit_types", "All visit types", s.visit_type_id),
          s.visit_type_id || "",
        ) +
        select(
          "provider",
          "Visit provider",
          [["", "All providers"], ...providers],
          s.provider || "",
        ) +
        field(
          "delay_minutes",
          "Minutes after checkout",
          "number",
          s.delay_minutes ?? 15,
          "min=0 max=10080 step=1 required",
        ) +
        field(
          "days_open",
          "Days open",
          "number",
          s.days_open || 7,
          "min=1 max=30 step=1 required",
        ) +
        field(
          "interval_days",
          "Minimum days between invitations",
          "number",
          s.interval_days || 90,
          "min=1 max=365 step=1 required",
        ) +
        field("reason", "Reason for rule", "textarea", "", "required") +
        confirm("I checked the audience and timing. Enable this version for future checkouts."),
      (d) =>
        api("feedback/rule", {
          last_id: r?.id || null,
          edition_id: f.id,
          enabled: true,
          site_id: +d.site_id || null,
          visit_type_id: +d.visit_type_id || null,
          provider: d.provider,
          delay_minutes: +d.delay_minutes,
          days_open: +d.days_open,
          interval_days: +d.interval_days,
          reason: d.reason,
          request_id: req,
          confirm: !!d.confirm,
        }),
      "Enable invitations",
      true,
    );
  });
  action("si-off", (id) => {
    const r = byId("survey_invitation_rules", id),
      req = requestId();
    dialog(
      "Disable invitations",
      note("This also ends scheduled and open invitations. Existing responses stay on file.") +
        field("reason", "Reason", "textarea", "", "required") +
        confirm("Disable these invitations."),
      (d) =>
        api("feedback/rule", {
          last_id: r.id,
          edition_id: r.edition_id,
          enabled: false,
          reason: d.reason,
          request_id: req,
          confirm: !!d.confirm,
        }),
      "Disable invitations",
    );
  });
  const blank = () => ({ form: "", stage: "", from: "", through: "" });
  let filters = blank(),
    counts = [];
  function register(data) {
    const list = data.entries
      .map((item) => ({ ...byId("survey_invitations", item.id), stage: item.stage }))
      .filter((r) => r.visit);
    const filtered = list.filter(
      (r) =>
        (!filters.form || r.edition_id === +filters.form) &&
        (!filters.stage || r.stage === filters.stage) &&
        (!filters.from || r.visit.date >= filters.from) &&
        (!filters.through || r.visit.date <= filters.through),
    );
    const n = (k) => filtered.filter((r) => r.stage === k).length;
    counts = Object.entries(stages).map(([k, label]) => [label, n(k)]);
    const versions = unique(list, (x) => x.edition_id).map((r) => [
      r.edition_id,
      ver(byId("survey_versions", r.edition_id)),
    ]);
    const bar = summary([
      ["Invitations", filtered.length, "Filtered visits"],
      ["Pending", n("scheduled") + n("available"), "Scheduled or available"],
      ["Answered", n("completed"), "Through the personal portal"],
      [
        "Answer rate",
        filtered.length ? ((n("completed") * 100) / filtered.length).toFixed(1) + "%" : "—",
        "Portal answers / filtered invitations",
      ],
    ]);
    const controls =
      select("form", "Survey", [["", "All versions"], ...versions], filters.form) +
      select(
        "stage",
        "Invitation status",
        [["", "All statuses"], ...Object.entries(stages)],
        filters.stage,
      ) +
      field("from", "Visit from", "date", filters.from) +
      field("through", "Through", "date", filters.through) +
      actions(b("Apply", "si-applied", ""), b("Clear", "si-clear"));
    const rows = filtered.map((x) =>
      row([
        person(patient(x.patient_id)),
        `${esc(x.visit.date)}<small>${esc(x.visit.provider)}</small>`,
        esc(ver(byId("survey_versions", x.edition_id))),
        `${esc(format(x.opens))}<small>Until ${esc(format(x.expires))}</small>`,
        badge(stages[x.stage]),
      ]),
    );
    return panel(
      "Invitation history",
      `<div class="rcm-filters" id="si-filters">${controls}</div>${bar}` +
        (rows.length
          ? table(["Patient", "Visit", "Survey", "Local invitation window", "Status"], rows)
          : notice("No invitations for this selection.")),
      actions(b("Export status counts", "si-counts"), b("Reload invitations", "si-open")),
    );
  }
  section(
    "Manage",
    "Practice setup",
    title,
    () => `<div class="sv">${toolbar(title, "Offer a voluntary survey in the personal portal after checkout. Each patient must opt in.", actions(b("Survey passes", "sv-release"), b("Feedback review", "fr-open")))}
 ${consent()}${controls()}${remote("feedback/invitations", register)}</div>`,
    admin,
  );
  action("si-open", () => go("Manage", title));
  action("si-applied", () => {
    const query = Object.fromEntries(
      Object.keys(filters).map((k) => [
        k,
        document.querySelector(`#si-filters [name="${k}"]`).value,
      ]),
    );
    if (query.from && query.through && query.from > query.through)
      throw Error("Use an ordered visit date range.");
    filters = query;
    render();
  });
  action("si-clear", () => {
    filters = blank();
    render();
  });
  action("si-counts", () =>
    download(
      "survey-invitations",
      [
        ["Survey version", "Visit from", "Through", "Status", "Invitations"],
        ...counts.map((row) => [
          filters.form ? ver(byId("survey_versions", filters.form)) : "All",
          filters.from,
          filters.through,
          ...row,
        ]),
      ],
      "csv",
    ),
  );
  window.addEventListener("enamel-logout", () => {
    counts = [];
    filters = blank();
  });
})();

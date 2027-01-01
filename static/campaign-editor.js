"use strict";
(() => {
  const {
    section,
    role,
    records,
    byId: get,
    button: b,
    action,
    actions,
    confirm,
    check,
    dialog,
    summary,
    notice,
    note,
    select,
    requestId,
    go,
    remote,
  } = workspace;
  const title = "Patient campaigns",
    DRAFT = "campaign_drafts",
    RUN = "campaign_runs",
    EVENT = "campaign_deliveries";
  const names = window.enamelCampaigns.names;
  const purposes = {
    announcement: "Office news",
    event: "Practice event",
    education: "Patient education",
    schedule: "Schedule change",
  };
  const stages = {
    draft: "Draft",
    scheduled: "Scheduled",
    ready: "Ready for review",
    waiting: "Outside results due",
    finished: "Complete",
    expired: "Expired",
    closed: "Cancelled",
    archived: "Archived",
  };
  const blank = () => ({ text: "", stage: "", channel: "", from: "", through: "" });
  let focus = null,
    reviewed = null,
    filters = blank();
  const all = () => ({ filters: {}, columns: ["name"], sort: "name", descending: false });
  const format = (s) => new Date(1000 * s).toLocaleString();
  const latest = () =>
    [...new Map(records(DRAFT).map((d) => [d.campaign_id || d.id, d])).values()].reverse();
  const history = (run) => records(EVENT).filter((e) => e.run_id === run.id);
  const view = (x) => {
    focus = x;
    reviewed = null;
    go("Inbox", title);
  };
  const showRun = (id) => view({ run: +id });
  const campaignName = (d) => `${d.message.title} · v${d.number}`;
  function status(d) {
    const run = records(RUN).find((x) => x.draft_id === d.id);
    if (!run) return { d, stage: d.archived ? "archived" : "draft", count: 0 };
    const current = [...new Map(history(run).map((e) => [e.patient_id, e])).values()];
    const n = run.approved.length - current.length,
      waiting = current.filter((e) => e.stage === "exported").length;
    const stage =
      run.opens * 1000 > Date.now() && n
        ? "scheduled"
        : run.expires * 1000 > Date.now() && n
          ? "ready"
          : waiting
            ? "waiting"
            : n
              ? "expired"
              : current.every((x) => x.stage === "cancelled")
                ? "closed"
                : "finished";
    return {
      d,
      stage,
      run,
      waiting,
      count: run.approved.length,
      sent: current.filter((e) => ["posted", "delivered"].includes(e.stage)).length,
    };
  }
  function match({ d, stage, run }) {
    const date = run
      ? new Date(run.opens * 1000).toLocaleDateString("sv-SE")
      : d.message.starts_at?.slice(0, 10) || "";
    return (
      (!filters.text || d.message.title.toLowerCase().includes(filters.text.toLowerCase())) &&
      (!filters.stage || stage === filters.stage) &&
      (!filters.channel || d.message.channels.includes(filters.channel)) &&
      (!filters.from || (date && date >= filters.from)) &&
      (!filters.through || (date && date <= filters.through))
    );
  }
  function list() {
    const rows = latest().map(status).filter(match);
    const header = toolbar(
      title,
      "Create a draft, review the audience and approve delivery. Each patient receives one channel.",
      actions(
        b("Results", "eng-open"),
        b("Patient lists", "camp-lists"),
        b("New campaign", "camp-new", ""),
      ),
    );
    const box = `<div id="camp-filters" class="rcm-filters">${field("text", "Campaign", "search", filters.text)}${select("stage", "Campaign status", [["", "All statuses"], ...Object.entries(stages)], filters.stage)}${select("channel", "Channel offered", [["", "Any channel"], ...Object.entries(names)], filters.channel)}
   ${field("from", "Starts from", "date", filters.from)}${field("through", "Through", "date", filters.through)}${actions(b("Filter campaigns", "camp-filter"), b("Clear", "camp-clear"))}</div>`;
    const counts = summary([
      ["Campaigns", rows.length, "Filtered versions"],
      ["Scheduled", rows.filter((r) => r.stage === "scheduled").length, "Starts later"],
      ["Recipients", rows.reduce((t, r) => t + r.count, 0), "Across approved lists"],
      [
        "Posted or delivered",
        rows.reduce((t, r) => t + (r.sent || 0), 0),
        "Portal posts + reported deliveries",
      ],
    ]);
    const result = rows.map(({ d, stage, run, count, waiting, sent }) =>
      row([
        `<b>${esc(d.message.title)}</b><small>${esc(purposes[d.message.purpose])} · v${d.number}</small><small>${esc(d.message.channels.map((k) => names[k]).join(" · "))}</small>`,
        run
          ? `${esc(format(run.opens))}<small>Until ${esc(format(run.expires))}</small>`
          : esc(d.message.starts_at?.replace("T", " ") || "On approval"),
        badge(stages[stage]) +
          (run
            ? `<small>${sent} of ${count} posted or delivered${waiting ? ` · ${waiting} outside pending` : ""}</small>`
            : ""),
        actions(
          run
            ? b("Manage delivery", "camp-delivery:" + run.id, "")
            : d.archived
              ? ""
              : b("Review audience", "camp-audience:" + d.id, ""),
          !run && !d.archived ? b("Edit", "camp-edit:" + d.id) : "",
          run ? b("See results", "eng-open:" + run.id) : "",
          b("Duplicate", "camp-copy:" + d.id),
          b("History", "camp-history:" + d.id),
          !run && !d.archived ? b("Archive", "camp-retire:" + d.id) : "",
        ),
      ]),
    );
    return (
      header +
      box +
      counts +
      panel(
        "Campaigns",
        result.length
          ? table(["Name", "Delivery window", "Status", "Actions"], result)
          : notice("Create a campaign here or start with a selection in Patients → Patient lists."),
      )
    );
  }
  function draw() {
    return `<div class="camp-campaigns">${focus?.draft ? preview(get(DRAFT, focus.draft)) : focus?.run ? window.enamelCampaignDelivery.draw(get(RUN, focus.run)) : list()}</div>`;
  }
  section("Inbox", "Team tasks", title, draw, () => role("admin"));
  action("camp-lists", () => go("Patients", "Patient lists"));
  action("camp-delivery", showRun);
  action("camp-back", () => view(null));
  action("camp-filter", () => {
    const next = Object.fromEntries(
      Object.keys(filters).map((k) => [
        k,
        document.querySelector(`#camp-filters [name="${k}"]`).value.trim(),
      ]),
    );
    if (next.from && next.through && next.from > next.through)
      throw Error("Enter an ordered start date range.");
    filters = next;
    render();
  });
  action("camp-clear", () => {
    filters = blank();
    render();
  });
  const audienceLabel = (m) =>
    m.selected?.length ? `${m.selected.length} selected charts` : "All matching patients";
  const summaryOf = (m) =>
    `${audienceLabel(m)} · ${
      Object.entries(m.scope.filters)
        .map(([k, v]) => k.replaceAll("_", " ") + " " + String(v))
        .join(" · ") || "No additional filters"
    }`;
  function editor(d = null, copy = false, seed = null) {
    const old = copy ? null : d,
      m = d?.message || {
        scope: seed?.scope || all(),
        selected: seed?.ids || [],
        channels: ["portal"],
        prefer: true,
      };
    const saved = records("patient_list_views"),
      defaults = m.channels;
    const sourceChoices = window.enamelSources
      .latest()
      .filter((x) => x.active && x.kind === "campaign")
      .map((x) => [x.id, x.name]);
    if (m.source_version_id && !sourceChoices.some(([id]) => id === m.source_version_id))
      sourceChoices.push([m.source_version_id, "Source changed · select again"]);
    const req = requestId();
    const criteria = [
      ["current", summaryOf(m)],
      ["all", "All patient charts"],
      ...saved.map((x) => ["saved:" + x.id, "Saved · " + x.name]),
    ];
    const methodChoices = [["", "None"], ...Object.entries(names)];
    const labels = ["Primary channel", "Second choice", "Third choice"];
    dialog(
      old ? "Revise campaign" : copy ? "Duplicate campaign" : "New campaign",
      field("title", "Campaign name", "text", copy ? "" : m.title || "", "required maxlength=100") +
        select("purpose", "Purpose", Object.entries(purposes), m.purpose || "announcement") +
        `<div class="wide">${select("audience", "Patient list criteria", criteria, "current")}</div>` +
        note(
          "Up to 500 charts. Filters run again at review and release. Only individually approved channels are available. No new matches can join after approval.",
        ) +
        select(
          "source_version_id",
          "Marketing source",
          [["", "No source"], ...sourceChoices],
          m.source_version_id || "",
        ) +
        field(
          "starts_at",
          "Earliest release · local time",
          "datetime-local",
          copy ? "" : m.starts_at || "",
        ) +
        field(
          "open_days",
          "Days open for release",
          "number",
          m.open_days || 7,
          "min=1 max=30 step=1 required",
        ) +
        field(
          "cooldown_days",
          "Minimum days since any campaign",
          "number",
          m.cooldown_days || 14,
          "min=1 max=365 step=1 required",
        ) +
        `<div class="wide camp-options">${labels.map((label, i) => select("channel_" + i, label, i ? methodChoices : Object.entries(names), defaults[i] || "")).join("")}</div>` +
        `<div class="wide">${check("prefer", "Try the patient's preferred channel first when included", m.prefer ? "checked" : "")}</div>` +
        `<div class="wide camp-tokens"><b>Personalize with</b> ${["greeting", "name", "first_name", "last_name", "practice", "phone", "office_email"].map((k) => `<code>{${k}}</code>`).join(" ")}</div>` +
        `<div class="wide">${field("subject", "Subject", "text", m.subject || "", "maxlength=160 required")}</div>` +
        field(
          "body",
          "Portal or email message",
          "textarea",
          m.body || "",
          "required maxlength=2800",
        ) +
        field(
          "sms",
          "Short message · required for text",
          "textarea",
          m.sms || "",
          "maxlength=420",
        ) +
        note(
          "Use general office information only. No chart, diagnosis or payment details. Each message includes instructions to stop future announcements. A practice email or text worksheet is a local file and sends nothing.",
        ) +
        field("reason", "Private draft note", "textarea", "", "required") +
        confirm("I checked the list criteria and message content. Save for review."),
      async (v) => {
        const list = v.audience.startsWith("saved:")
          ? saved.find((x) => x.id === Number(v.audience.split(":")[1]))
          : null;
        const message = {
          title: v.title,
          purpose: v.purpose,
          scope: v.audience === "current" ? m.scope : list?.scope || all(),
          selected: v.audience === "current" ? m.selected : [],
          channels: labels.map((_, i) => v["channel_" + i]).filter(Boolean),
          prefer: !!v.prefer,
          starts_at: v.starts_at,
          open_days: +v.open_days,
          cooldown_days: +v.cooldown_days,
          source_version_id: +v.source_version_id || null,
          subject: v.subject,
          body: v.body,
          sms: v.sms,
        };
        const result = await api("campaigns/draft", {
          message,
          archive: false,
          prior_id: old?.id || null,
          reason: v.reason,
          confirm: !!v.confirm,
          request_id: req,
        });
        focus = null;
        filters = blank();
        return result;
      },
      "Save draft",
      true,
    );
  }
  action("camp-new", () => editor());
  action("camp-copy", (id) => editor(get(DRAFT, id), true));
  action("camp-edit", (id) => editor(get(DRAFT, id)));
  action("camp-retire", (id) => {
    const d = get(DRAFT, id),
      req = requestId();
    dialog(
      "Archive draft",
      note(campaignName(d)) +
        field("reason", "Reason", "textarea", "", "required") +
        confirm("Archive this draft without delivery."),
      (v) =>
        api("campaigns/draft", {
          prior_id: d.id,
          archive: true,
          reason: v.reason,
          confirm: !!v.confirm,
          request_id: req,
        }),
      "Archive draft",
    );
  });
  action("camp-history", (id) => {
    const d = get(DRAFT, id),
      all = records(DRAFT)
        .filter((r) => (r.campaign_id || r.id) === (d.campaign_id || d.id))
        .reverse();
    dialog(
      "Campaign history",
      `<div class="wide">${all
        .map(
          (
            x,
          ) => `<div class="work-event"><b>${esc(campaignName(x))}</b> · ${esc(x.recorded_by.name)} · ${esc(new Date(x.created_at).toLocaleString())}
     <p>${esc(x.reason)}</p><p>${esc(summaryOf(x.message))}</p><strong>${esc(x.message.subject)}</strong><p>${esc(x.message.body)}</p><p>${esc(x.message.sms)}</p></div>`,
        )
        .join("")}</div>`,
      () => ({ skipReload: true }),
      "Done",
      true,
    );
  });
  const message = (
    r,
  ) => `<details class="camp-message"><summary>Review wording</summary><small>${esc(r.destination)}</small>
 ${r.channel === "text" ? "" : `<b>${esc(r.subject)}</b>`}<p>${esc(r.body)}</p></details>`;
  function audienceRows(data) {
    reviewed = data;
    const available = data.rows.filter((r) => !r.hold);
    const counts = summary([
      ["Matches", data.rows.length, "Reviewed charts"],
      ["Eligible", available.length, "Select before approval"],
      ["Held", data.rows.length - available.length, "No delivery"],
      ["Selected", 0, "Fixed at approval"],
    ]);
    const entries = data.rows.map((r) =>
      row([
        r.hold
          ? "—"
          : `<input type="checkbox" class="camp-box" data-recipient="${r.patient_id}" aria-label="Include ${esc(r.name)} chart ${r.patient_id}">`,
        `${person(patient(r.patient_id))}<small>#${r.patient_id}</small>`,
        r.hold ? badge("Held") : esc(names[r.channel]),
        r.hold ? esc(r.hold) : message(r),
        b("Preferences", "camp-pref:" + r.patient_id),
      ]),
    );
    return `<div id="camp-audience">${counts}${panel("Recipients", entries.length ? table(["Include", "Patient", "Channel", "Message or hold", "Choice"], entries) : notice("No current matches."), available.length ? actions(b("Select eligible", "camp-mark"), b("Clear selection", "camp-none"), b("Approve selected", "camp-approve", "")) : "")}</div>`;
  }
  function preview(d) {
    return `${toolbar(esc(campaignName(d)), esc(summaryOf(d.message)), actions(b("Campaign list", "camp-back"), b("Edit draft", "camp-edit:" + d.id), b("Refresh audience", "camp-audience:" + d.id)))}
   ${notice("Approving a list fixes recipients, channels and wording. Portal posts and outside worksheets require a separate release action.")}
   ${remote("campaigns/preview", audienceRows, { draft_id: d.id })}`;
  }
  action("camp-pref", (id) => go("Patients", window.enamelCampaigns.title, +id));
  action("camp-audience", (id) => view({ draft: +id }));
  const picked = () =>
    Array.from(
      document.querySelectorAll("#camp-audience [data-recipient]:checked"),
      (n) => +n.dataset.recipient,
    );
  function tally() {
    const count = document.querySelector("#camp-audience .rcm-summary > div:last-child b");
    if (count) count.textContent = String(picked().length);
  }
  document.addEventListener("change", (e) => {
    if (e.target.matches("#camp-audience [data-recipient]")) tally();
  });
  function mark(value) {
    for (const el of document.querySelectorAll("#camp-audience [data-recipient]"))
      el.checked = value;
    tally();
  }
  action("camp-mark", () => mark(true));
  action("camp-none", () => mark(false));
  action("camp-approve", () => {
    const ids = picked(),
      ref = reviewed,
      d = get(DRAFT, ref.draft_id),
      req = requestId(),
      epoch = window.enamelSessionEpoch;
    if (!ids.length || d.id !== focus?.draft)
      throw Error("Review and select at least one eligible recipient.");
    const rows = ref.rows.filter((x) => ids.includes(x.patient_id));
    dialog(
      "Approve campaign audience",
      note(
        `${campaignName(d)} · ${ids.length} recipients · Eligible from ${d.message.starts_at?.replace("T", " ") || "approval"} for ${d.message.open_days} days. This does not send a message.`,
      ) +
        `<div class="wide">${table(
          ["Patient", "Channel", "Personalized text"],
          rows.map((r) => row([esc(r.name), esc(names[r.channel]), message(r)])),
        )}</div>` +
        confirm(
          "I reviewed these recipients, destinations and messages. Require a fresh check at release.",
        ),
      async (data) => {
        const run = await api("campaigns/prepare", {
          draft_id: d.id,
          digest: ref.digest,
          selected: ids,
          request_id: req,
          confirm: !!data.confirm,
        });
        if (epoch === window.enamelSessionEpoch && focus?.draft === d.id) {
          focus = { run: run.id };
          reviewed = null;
        }
      },
      "Approve audience",
      true,
    );
  });
  window.addEventListener("enamel-logout", () => {
    filters = blank();
    focus = null;
    reviewed = null;
  });
  window.enamelCampaignEditor = {
    title,
    format,
    purposes,
    list: () => view(null),
    history,
    campaignName,
    message,
    showRun,
    fromList: (scope, ids) => {
      if (!ids.length || ids.length > 500) throw Error("Select 1–500 charts first.");
      view(null);
      editor(null, false, { scope, ids });
    },
  };
})();

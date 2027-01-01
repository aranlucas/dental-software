"use strict";
(() => {
  const {
    role,
    button: b,
    action,
    section,
    records: rows,
    dialog,
    go,
    actions,
    notice,
    note,
    requestId,
    check,
    confirm,
    select,
    facts,
  } = workspace;
  const inq = window.enamelProspects,
    collection = "inquiry_routing_versions",
    title = "Inquiry routing";
  const current = () => rows(collection).at(-1);
  let draft = null,
    example = null;
  window.addEventListener("enamel-logout", () => {
    draft = null;
    example = null;
  });
  const label = (v, key) => v[key]?.name || "Any";
  const staffName = (s) =>
    rows("team").some((u) => u.id === s.id && ["admin", "receptionist"].includes(u.role))
      ? s.name
      : s.name + " (inactive)";
  function grid(rules, edit = false) {
    if (!rules.length)
      return `<div class="body">${notice("No rules. Assign an owner and review date when recording an inquiry.")}</div>`;
    return table(
      [
        "Order",
        "Rule",
        "Matches",
        "Owners",
        "First review",
        "Response target",
        ...(edit ? ["Actions"] : []),
      ],
      rules.map((r, i) =>
        row([
          i + 1,
          `<b>${esc(r.name)}</b>`,
          `${esc(inq.channels[r.channel] || "All channels")}<small class="inq-extra">Office · ${esc(label(r, "site"))}<br>Source · ${esc(label(r, "source"))}</small>`,
          r.staff.map((s) => esc(staffName(s))).join("<br>"),
          `${r.days} ${r.weekdays ? "weekdays" : "calendar days"}`,
          `${r.target_minutes} min`,
          ...(edit
            ? [
                actions(
                  b("Edit", `route-rule:${i}`),
                  i ? b("Up", `route-swap:${i}:-1`) : "",
                  i < rules.length - 1 ? b("Down", `route-swap:${i}:1`) : "",
                  b("Remove", `route-remove:${i}`),
                ),
              ]
            : []),
        ]),
      ),
    );
  }
  const result = (e) =>
    facts({
      Rule: e.rule || "No rule matched",
      "First owner": e.assignee?.name || "Unassigned",
      "Open inquiries": e.previous_load,
      "Review date": e.next_on,
      "First response target": e.target_minutes ? `${e.target_minutes} minutes` : "No target",
      "Matching pool": e.reason === "unavailable" ? "No eligible staff" : null,
    });
  function draw() {
    const version = current();
    const paused = draft && draft.last_id !== (version?.id ?? null);
    return `<div class="inq-host">${toolbar(title, "Send each new inquiry to the first matching rule.", actions(b("Open inquiries", "route-inbox"), b("Refresh", "refresh"), b("Test current rules", "route-test"), !draft ? b("Edit rules", "route-edit", "") : ""))}
       ${notice("Put specific rules first. Enamel chooses the eligible person with the fewest open inquiries. Ties use the staff order shown. Unmatched inquiries stay unassigned and due today.")}
       ${example ? panel("Test result", `<div class="body">${result(example)}</div>`, b("Dismiss", "route-clear")) : ""}
       ${draft ? panel("Unpublished rules", (paused ? notice("Someone changed routing. Discard this draft and start again.") : notice("No existing inquiry changes. New versions end welcome passes that depend on earlier rules.")) + grid(draft.rules, true), actions(b("Discard draft", "route-cancel"), paused ? "" : b("Add rule", "route-rule"), paused ? "" : b("Review changes", "route-review", ""))) : ""}
       ${panel(version ? `Current rules · Version ${version.version}` : "Current rules", grid(version?.rules || []))}
       ${
         version
           ? panel(
               "Revision history",
               `<div class="body">${rows(collection)
                 .slice()
                 .reverse()
                 .map(
                   (r) =>
                     `<details class="work-details"><summary>Version ${r.version} · ${esc(r.recorded_by.name)} · ${esc(r.created_at.slice(0, 10))}</summary><p>${esc(r.reason)}</p>${grid(r.rules)}</details>`,
                 )
                 .join("")}</div>`,
             )
           : ""
       }</div>`;
  }
  section("Manage", "Practice setup", title, draw, () => role("admin"));
  action("route-inbox", () => inq.open(0));
  action("inq-rules", () => go("Manage", title));
  action("route-edit", () => {
    const r = current();
    draft = { last_id: r?.id ?? null, rules: structuredClone(r?.rules || []) };
    render();
  });
  action("route-swap", (i, diff) => {
    const j = +i + +diff;
    [draft.rules[i], draft.rules[j]] = [draft.rules[j], draft.rules[i]];
    render();
  });
  action("route-remove", (i) => {
    draft.rules.splice(+i, 1);
    render();
  });
  action("route-clear", () => {
    example = null;
    render();
  });
  action("route-cancel", () => {
    draft = null;
    render();
  });
  function inputs(rule, any) {
    const channels = Object.entries(inq.channels);
    if (any) channels.unshift(["", "Any channel"]);
    const opts = inq.sourceOptions().slice(1);
    const offices = inq.offices().slice(1);
    if (rule?.source && !opts.some((x) => x[0] === rule.source.version_id))
      opts.unshift([rule.source.version_id, "Review · " + rule.source.name]);
    if (rule?.site && !offices.some((x) => x[0] === rule.site.id))
      offices.unshift([rule.site.id, "Review · " + rule.site.name]);
    return (
      select("channel", "Channel", channels, rule?.channel ?? (any ? "" : "phone")) +
      select(
        "site_id",
        "Office",
        [["", any ? "Any office" : "No preference"], ...offices],
        rule?.site?.id || "",
      ) +
      select(
        "source_version_id",
        "Referral source",
        [["", any ? "Any source" : "Unknown"], ...opts],
        rule?.source?.version_id || "",
      )
    );
  }
  const selector = (d) => ({
    channel: d.channel,
    site_id: +d.site_id || null,
    source_version_id: +d.source_version_id || null,
  });
  action("route-test", () => {
    const epoch = window.enamelSessionEpoch;
    dialog(
      "Test current routing",
      note(
        "This test uses published rules and current open inquiry counts. The test does not create an inquiry.",
      ) +
        inputs(null, false) +
        check("held", "A welcome pass is holding a time."),
      async (d) => {
        const result = await api("prospects/simulate", { ...selector(d), held: !!d.held });
        if (epoch === window.enamelSessionEpoch) {
          example = result;
          render();
        }
        return { skipReload: true };
      },
      "Run test",
      true,
    );
  });
  action("route-rule", (index) => {
    const r = draft.rules[index],
      staff = inq.owners().slice(1);
    dialog(
      r ? "Edit routing rule" : "Add routing rule",
      field("name", "Rule name", "text", r?.name || "", "required maxlength=80") +
        inputs(r, true) +
        field("days", "Days until first review", "number", r?.days ?? 0, "min=0 max=30 required") +
        field(
          "target",
          "Response target in minutes",
          "number",
          r?.target_minutes ?? 60,
          "min=1 max=43200 required",
        ) +
        `<div class="wide">${check("weekdays", "Count weekdays only, moving weekend dates to Monday.", r?.weekdays ? "checked" : "")}</div>` +
        note(
          "The first review date starts today. Live holds are due today. The response target always uses elapsed clock minutes, including weekends.",
        ) +
        `<div class="wide"><strong>Eligible owners</strong><p class="muted">Choose up to 12 people. Receptionists need outreach permission. Staff no longer eligible at the time of routing are skipped.</p>
        <div class="actions">${staff.map(([id, name]) => check("person_" + id, name, r?.staff.some((s) => s.id === id) ? "checked" : "")).join("")}</div></div>`,
      (d) => {
        const s = selector(d);
        const members = staff
          .filter(([id]) => d["person_" + id])
          .map(([id, name]) => ({ id, name }));
        if (!members.length || members.length > 12) throw Error("Choose 1–12 owners.");
        const site = s.site_id ? rows("office_sites").find((p) => p.id === s.site_id) : null;
        const entry = s.source_version_id
          ? rows("referral_source_versions").find((p) => p.id === s.source_version_id)
          : null;
        if (
          (site && site.active !== true) ||
          (entry && !inq.sourceOptions().some(([id]) => id === entry.id))
        )
          throw Error("Choose a current office and referral source.");
        const source = entry
          ? { id: window.enamelSources.root(entry), version_id: entry.id, name: entry.name }
          : null;
        const rule = {
          name: d.name.trim(),
          channel: s.channel,
          site,
          source,
          staff: members,
          days: +d.days,
          weekdays: !!d.weekdays,
          target_minutes: +d.target,
        };
        if (r) draft.rules[index] = rule;
        else draft.rules.push(rule);
        render();
        return { skipReload: true };
      },
      r ? "Update rule" : "Add to draft",
      true,
    );
  });
  action("route-review", () => {
    const { last_id, rules } = draft,
      request_id = requestId();
    const raw = rules.map((r) => ({
      name: r.name,
      channel: r.channel,
      site_id: r.site?.id || null,
      source_version_id: r.source?.version_id || null,
      staff_ids: r.staff.map((u) => u.id),
      days: r.days,
      weekdays: r.weekdays,
      target_minutes: r.target_minutes,
    }));
    dialog(
      "Review routing changes",
      note(
        rules.length
          ? "Only the first matching rule applies. Existing inquiries keep their dates and owners."
          : "Publishing an empty list turns office routing off.",
      ) +
        `<div class="wide">${grid(rules)}</div>` +
        field("reason", "Reason for changes", "text", "", "required maxlength=500") +
        confirm(
          "I reviewed the order and owners. This ends any welcome pass using the previous routing rules.",
        ),
      async (d) => {
        await api("prospects/policy", {
          last_id,
          rules: raw,
          request_id,
          reason: d.reason,
          confirm: !!d.confirm,
        });
        draft = null;
        example = null;
      },
      "Publish routing",
      true,
    );
  });
})();

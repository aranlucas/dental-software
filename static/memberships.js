"use strict";
(() => {
  const {
    section,
    action,
    button: b,
    notice,
    note,
    role,
    confirm,
    check,
    select,
    dialog,
    paper,
    actions,
    cents,
    facts,
    records,
    byId,
    requestId,
  } = workspace;
  const K = "membership_plans",
    path = "memberships/",
    admin = () => role("admin"),
    visible = () => role("admin", "billing", "read_only");
  const versions = () => records(K).slice().reverse();
  const latest = () =>
    [...new Map(records(K).map((p) => [p.definition.code, p])).values()].sort((a, b) =>
      a.definition.name.localeCompare(b.definition.name),
    );
  const find = (id) => byId(K, id);
  const number = (n) => (n == null ? "" : (n / 100).toFixed(2)),
    rate = (n) => (n / 100).toFixed(2).replace(/\.?0+$/, "") + "%";
  const definitionLabel = (p) => `${p.definition.name} · ${p.definition.code} · v${p.edition}`;
  const locations = (d) => (d.sites.length ? d.sites.map((s) => s.name).join(", ") : "All offices");
  const benefit = (g) => (g.discount_bps ? `${rate(g.discount_bps)} off` : "Excluded");
  const terms = (d) =>
    facts({
      Term: `${d.months} month${d.months === 1 ? "" : "s"}`,
      "Standard price": money(d.price_cents),
      "Additional member": d.family_cents ? money(d.family_cents) : "Standard price",
      "Savings cap": d.cap_cents ? money(d.cap_cents) : "Unlimited",
      "Default discount": rate(d.default_bps),
      Locations: locations(d),
      "Fee schedule": d.schedule ? `${d.schedule.name} · v${d.schedule.revision}` : "None",
    });
  const rules = (d) =>
    d.groups.length
      ? table(
          ["Service group", "Procedure codes", "Discount", "Uses per term"],
          d.groups.map((g) =>
            row([
              esc(g.label),
              esc(g.codes.join(", ")),
              esc(benefit(g)),
              g.discount_bps ? g.limit || "Unlimited" : "—",
            ]),
          ),
        )
      : "";
  const guidance =
    "The service group takes priority, including any excluded codes. Other procedures use the dated member price when listed, then the default discount. Each discounted procedure uses one shared allowance. Savings stop at the term cap.";
  function card(p) {
    const d = p.definition,
      prior = versions().filter((x) => x.definition.code === d.code),
      open = p.status === "published";
    return `<section class="member-offer"><div class="member-heading"><div><small>${esc(d.code)} · Version ${p.edition}</small><h3>${esc(d.name)}</h3></div>${badge(open ? "Published" : "Archived")}</div>
     ${terms(d)}
     ${actions(b("Test prices", `mcp-sample:${p.id}`, open ? "" : "secondary"), b("Print terms", `mcp-print:${p.id}`), admin() ? b(open ? "Revise" : "Republish", `mcp-edit:${p.id}`) : "", admin() ? b("Copy plan", `mcp-copy:${p.id}`) : "", admin() && open ? b("Archive", `mcp-archive:${p.id}`) : "")}
     <details><summary>Benefits & terms · ${d.groups.length} ${d.groups.length === 1 ? "group" : "groups"}</summary>${rules(d)}
       <p>${esc(guidance)}</p><p class="member-contract">${esc(d.terms)}</p></details>
     <details><summary>Version history · ${prior.length}</summary>
       ${prior.map((x) => `<div class="work-event"><b>Version ${x.edition} · ${esc(x.status)}</b><span>${esc(date(x.created_at))} · ${esc(x.recorded_by.name)}</span><p>${esc(x.reason)}</p>${actions(b("View terms", `mcp-print:${x.id}`), b("Test this version", `mcp-sample:${x.id}`))}</div>`).join("")}</details></section>`;
  }
  function draw() {
    const list = latest(),
      live = list.filter((x) => x.status === "published"),
      retired = list.filter((x) => x.status === "archived");
    return `<div id="member-plans">${toolbar("Membership plans", "In-house discounts for self-pay care", actions(list.length ? b("Compare plans", "mcp-sample") : "", admin() ? b("New membership plan", "mcp-edit", "") : ""))}
     ${notice("Test a set of procedures before offering a plan. Each version preserves the prices, locations and limits in effect when it was published.")}
     <div class="member-catalog">${live.map(card).join("") || notice("No published membership plans yet.")}</div>
     ${retired.length ? `<details class="work-details"><summary>Archived plans · ${retired.length}</summary><div class="member-catalog">${retired.map(card).join("")}</div></details>` : ""}</div>`;
  }
  section("Manage", "Practice setup", "Membership plans", draw, visible);
  action("mcp-print", (id) => {
    const p = find(id),
      d = p.definition;
    paper(
      "Membership terms",
      `<article class="member-print"><small>Enamel · Fictional membership terms · ${esc(d.code)} · v${p.edition}</small>
   <h2>${esc(d.name)}</h2><p>${p.status === "archived" ? "Archived version" : "Plan description"} · Published ${esc(date(p.created_at))}</p>
   ${terms(d)}${rules(d)}<p>${esc(guidance)}</p><h3>Terms</h3><p class="member-contract">${esc(d.terms)}</p>
   <p>This illustration does not enroll a patient or post a fee. Use fictional data only.</p></article>`,
    );
  });
  function group(g = {}, idx = 0) {
    const prefix = "membership_" + idx + "_";
    return `<fieldset class="member-group" data-prefix="${prefix}"><legend>Service group</legend>
     ${field(prefix + "label", "Group name", "text", g.label || "", "required maxlength=100")}
     ${field(prefix + "rate", "Discount (%)", "number", g.discount_bps != null ? number(g.discount_bps) : "100", "min=0 max=100 step=0.01 required")}
     ${field(prefix + "limit", "Uses per term · 0 for unlimited", "number", g.limit ?? 0, "min=0 max=500 required")}
     ${field(prefix + "codes", "Codes, separated by commas", "text", g.codes?.join(", ") || "", "required")}
     <button type="button" class="secondary" data-remove-group>Remove group</button></fieldset>`;
  }
  const amt = (key, label, x, required = false) =>
    field(
      key,
      label,
      "number",
      number(x),
      `min=0.01 max=1000000 step=0.01 ${required ? "required" : ""}`,
    );
  function editor(id, copy) {
    const p = id ? find(id) : null,
      prior = copy ? null : p,
      d = p?.definition || {},
      key = requestId(),
      sites = records("office_sites").filter((x) => x.active);
    const schedules = records("fee_schedule_versions")
      .filter((x) => (x.purpose || "allowed") === "allowed")
      .reverse();
    let n = d.groups?.length || 0;
    dialog(
      copy ? "Copy membership plan" : p ? "New plan version" : "New membership plan",
      note(
        "Set a price for the entire term. A blank additional member price uses the standard price. A blank savings cap is unlimited.",
      ) +
        field(
          "code",
          "Plan code",
          "text",
          copy ? "" : d.code || "",
          `maxlength=24 required ${prior ? "readonly" : ""}`,
        ) +
        field("name", "Plan name", "text", copy ? "" : d.name || "", "maxlength=140 required") +
        select(
          "months",
          "Term",
          [
            [1, "1 month"],
            [3, "3 months"],
            [6, "6 months"],
            [12, "12 months"],
          ],
          d.months || 12,
        ) +
        amt("price", "Standard price ($)", d.price_cents, true) +
        amt("family", "Additional member ($)", d.family_cents) +
        amt("cap", "Savings cap per term ($)", d.cap_cents) +
        field(
          "rate",
          "Default discount (%)",
          "number",
          number(d.default_bps || 0),
          "required min=0 max=100 step=0.01",
        ) +
        select(
          "fees",
          "Member prices",
          [
            ["", "Use default discount"],
            ...schedules.map((x) => [x.id, `${x.name} · v${x.revision}`]),
          ],
          d.fee_schedule_version_id || "",
        ) +
        (sites.length
          ? `<fieldset class="wide member-locations"><legend>Eligible offices · leave clear for all locations</legend>${sites.map((s) => check(`site_${s.id}`, s.name, d.sites?.some((x) => x.id === s.id) ? "checked" : "")).join("")}</fieldset>`
          : "") +
        note(guidance + " Use 100% for included care or 0% to exclude a code.") +
        `<div class="wide" id="member-groups">${d.groups?.map(group).join("") || ""}</div><div class="wide">${b("Add service group", "mcp-add")}</div>` +
        field(
          "terms",
          "Terms shown to members",
          "textarea",
          d.terms || "",
          "maxlength=5000 required",
        ) +
        field(
          "reason",
          "Internal reason for publishing",
          "textarea",
          "",
          "maxlength=500 required",
        ) +
        confirm(
          "I reviewed the term, prices, benefits and limits. Publish this version for new enrollments.",
        ),
      (data) => {
        const groups = [...document.querySelectorAll(".member-group")].map((node) => {
          const pre = node.dataset.prefix;
          return {
            label: data[pre + "label"].trim(),
            discount_bps: cents(data[pre + "rate"], 10000),
            codes: data[pre + "codes"].split(/[\s,]+/).filter(Boolean),
            limit: Number(data[pre + "limit"]),
          };
        });
        return api(path + "publish", {
          prior_id: prior?.id || null,
          action: "publish",
          request_id: key,
          confirm: !!data.confirm,
          reason: data.reason,
          definition: {
            code: data.code,
            name: data.name,
            months: Number(data.months),
            price_cents: cents(data.price),
            family_cents: data.family ? cents(data.family) : null,
            cap_cents: data.cap ? cents(data.cap) : null,
            default_bps: cents(data.rate, 10000),
            groups,
            site_ids: sites.filter((x) => data[`site_${x.id}`]).map((x) => x.id),
            fee_schedule_version_id: Number(data.fees) || null,
            terms: data.terms,
          },
        });
      },
      "Publish version",
      true,
    );
    const box = $("#member-groups");
    box.addEventListener("click", (e) => {
      if (e.target.matches("[data-remove-group]")) e.target.closest("fieldset").remove();
    });
    box.appendGroup = () => {
      if (box.childElementCount >= 50) throw Error("Use up to 50 service groups.");
      box.insertAdjacentHTML("beforeend", group({}, n++));
      box.lastElementChild.querySelector("input").focus();
    };
  }
  action("mcp-add", () => $("#member-groups").appendGroup());
  action("mcp-edit", (id) => editor(id, false));
  action("mcp-copy", (id) => editor(id, true));
  action("mcp-archive", (id) => {
    const p = find(id),
      key = requestId();
    dialog(
      "Archive membership plan",
      note(
        `${definitionLabel(p)}. Existing terms stay available. This prevents new enrollment on the current version.`,
      ) +
        field("reason", "Reason for archiving", "textarea", "", "required maxlength=500") +
        confirm("I reviewed which plan is being removed from new offers."),
      (d) =>
        api(path + "publish", {
          prior_id: p.id,
          action: "archive",
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Archive plan",
    );
  });
  const sources = {
    standard: "Default discount",
    group: "Service group",
    schedule: "Member price",
    excluded: "Excluded",
    location: "Outside eligible offices",
    frequency: "Group limit reached",
    cap: "Savings cap reached",
    no_term: "No active term for this phase",
    nonstandard: "Code outside membership pricing",
    insurance: "Insurance on service date",
    no_benefit: "No discount",
  };
  const explain = (l) =>
    [
      l.label,
      sources[l.source],
      l.capped ? "Limited by term cap" : "",
      l.uses_left != null && l.discount_cents > 0
        ? `${l.uses_left} use${l.uses_left === 1 ? "" : "s"} left`
        : "",
    ]
      .filter(Boolean)
      .join(" · ");
  function comparison(v, list) {
    const site = byId("office_sites", v.site_id);
    const header = list.map((x) => esc(definitionLabel(find(x.plan_id))));
    const metric = (name, field) => row([esc(name), ...list.map((x) => money(x[field]))]);
    const totals = table(
      ["Example", ...header],
      [
        metric("Original fees", "fees_cents"),
        metric("Savings", "savings_cents"),
        metric("Services after savings", "net_cents"),
        metric(v.price === "additional" ? "Additional member" : "Standard price", "price_cents"),
        row([
          "Fees plus membership",
          ...list.map((x) => `<b>${money(x.net_cents + x.price_cents)}</b>`),
        ]),
        metric("Savings less plan price", "difference_cents"),
      ],
    );
    const detail = table(
      ["Procedure", "Original", ...header],
      list[0].lines.map((line, i) =>
        row([
          esc(line.code),
          money(line.fee_cents),
          ...list.map(
            (x) =>
              `<b>${money(x.lines[i].net_cents)}</b><small>${money(x.lines[i].discount_cents)} saved</small><small>${esc(explain(x.lines[i]))}</small>`,
          ),
        ]),
      ),
    );
    return `<article class="member-print"><small>Enamel · Fictional illustration</small><h2>Membership comparison</h2>
      <p>${esc(v.service_date)} · ${esc(site?.name || "Unassigned location")} · ${v.lines.length} services</p>${totals}<h3>Member prices</h3>
      ${detail}<p>Each plan starts with a full allowance. This example uses the same service date and order for all plans. It creates no treatment, enrollment or charge.</p></article>`;
  }
  function lineInput(n) {
    return `<div class="member-line" data-line="${n}">${field(`code${n}`, "Procedure code", "text", "", "required maxlength=24 list=member-codes")}${amt(`fee${n}`, "Original fee ($)", null, true)}<button class="secondary" type="button" data-remove-line>Remove</button></div>`;
  }
  action("mcp-add-line", () => {
    const lines = $("#member-lines"),
      i = Number(lines.dataset.next);
    if (lines.childElementCount >= 100) throw Error("Use at most 100 service lines.");
    lines.insertAdjacentHTML("beforeend", lineInput(i));
    lines.dataset.next = String(i + 1);
    lines.lastElementChild.querySelector("input").focus();
  });
  action("mcp-sample", (id) => {
    const picks = versions().map((x) => [
      x.id,
      `${definitionLabel(x)}${x.status === "archived" ? " · archived" : ""}`,
    ]);
    const items = latest().filter((x) => x.status === "published");
    const offices = records("office_sites").filter((x) => x.active);
    const codes = [
      ...new Set([
        ...records("procedure_catalog_versions").map((x) => x.code),
        ...versions().flatMap((p) => p.definition.groups.flatMap((g) => g.codes)),
      ]),
    ];
    const epoch = window.enamelSessionEpoch;
    dialog(
      "Try membership prices",
      note(
        "Compare up to three plan versions using sample services. Enter original charges in the order they would be completed. No allowances are used.",
      ) +
        [0, 1, 2]
          .map((i) =>
            select(
              `plan${i}`,
              `Plan ${i + 1}`,
              [["", "Choose a version"], ...picks],
              i === 0 ? id || items[0]?.id || picks[0][0] : id ? "" : items[i]?.id || "",
              i ? "" : "required",
            ),
          )
          .join("") +
        select("price", "Price to compare", [
          ["standard", "Standard price"],
          ["additional", "Additional member rate"],
        ]) +
        field("day", "Service date", "date", localDate(), "required") +
        select("site", "Location", [["", "Unassigned"], ...offices.map((s) => [s.id, s.name])]) +
        `<datalist id="member-codes">${codes.map((code) => `<option value="${esc(code)}"></option>`).join("")}</datalist><div id="member-lines" class="wide" data-next="1">${lineInput(0)}</div><div class="wide">${b("Add procedure", "mcp-add-line")}</div>`,
      async (d) => {
        const node = $("#member-lines");
        const ids = [d.plan0, d.plan1, d.plan2].map(Number).filter(Boolean);
        if (new Set(ids).size !== ids.length) throw Error("Choose each version once.");
        if (d.price === "additional" && ids.some((id) => !find(id).definition.family_cents))
          throw Error(
            "Select versions with an additional member rate or compare the standard price.",
          );
        const lines = [...node.children].map((x) => ({
          code: d[`code${x.dataset.line}`].trim(),
          fee_cents: cents(d[`fee${x.dataset.line}`]),
        }));
        if (!lines.length) throw Error("Enter at least one example procedure.");
        const v = { service_date: d.day, site_id: Number(d.site) || null, price: d.price, lines };
        const compared = await Promise.all(
          ids.map((plan_id) => api(path + "simulate", { ...v, plan_id })),
        );
        if (node.isConnected && epoch === window.enamelSessionEpoch && $("#dialog").open)
          paper("Membership comparison", comparison(v, compared));
        return { skipReload: true };
      },
      "Compare prices",
      true,
    );
    $("#member-lines").addEventListener("click", (e) => {
      if (e.target.matches("[data-remove-line]")) e.target.closest(".member-line").remove();
    });
  });
  window.enamelMemberships = Object.freeze({
    latest,
    terms,
    rules,
    guidance,
    definitionLabel,
    locations,
    benefit,
    rate,
    explain,
  });
})();

"use strict";
(() => {
  const {
    action,
    actions,
    button: b,
    confirm,
    check,
    dialog,
    records: rows,
    byId: get,
    notice,
    note,
    summary,
    facts,
    section,
    role,
    go,
    select,
    paper,
    cents,
    requestId,
    download,
  } = workspace;
  const visible = () => role("admin", "billing", "read_only");
  const write = () =>
    role("admin", "billing") && !state.my_permissions?.blocked?.some((r) => r.key === "insurance");
  const entities = "payer_organizations",
    groups = "payer_groups",
    plans = "insurance_plans";
  const organization = (id) => get(entities, id);
  const groupFor = (id) => rows(groups).find((x) => x.plan_id === Number(id));
  const display = (o) => o?.values.name || "—";
  const label = (p) => `#${p.id} · ${p.carrier} · ${p.plan_name}`;
  const orgs = (kind) =>
    rows(entities)
      .filter((o) => o.values.kind === kind)
      .sort((a, b) => display(a).localeCompare(display(b)));
  const options = (kind) =>
    orgs(kind)
      .filter((o) => o.status === "active")
      .map((o) => [
        o.id,
        `${o.values.name}${o.values.payer_id ? " · " + o.values.payer_id : ""} · #${o.id}`,
      ]);
  const choiceLabel = {
    ppo: "PPO",
    hmo: "HMO",
    epo: "EPO",
    indemnity: "Indemnity",
    public: "Public",
    other: "Other",
    unspecified: "Unspecified",
  };
  const heading = { payer: "Payers", employer: "Employers", plans: "Plans & groups" };
  const amount = (n) => money(n ?? 0);
  const blank = () => ({
    view: "plans",
    filter: "",
    status: "current",
    page: 0,
    org: 0,
    detail: 0,
    date: localDate(),
    member: "current",
    term: "",
  });
  let ui;
  const reset = () => {
    ui = blank();
  };
  reset();
  window.addEventListener("enamel-logout", reset);
  const trim = (...a) => a.filter(Boolean).join(" · ");
  const onday = (e) =>
    e.effective_date > ui.date
      ? "future"
      : e.end_date && e.end_date < ui.date
        ? "ended"
        : "current";
  function index() {
    const orgMap = new Map(rows(entities).map((o) => [o.id, o])),
      byPlan = new Map(rows(groups).map((g) => [g.plan_id, g]));
    const profiles = new Map(rows("exchange_profiles").map((r) => [r.plan_id, r]));
    const perPlan = new Map(),
      ofOrg = new Map();
    for (const p of rows(plans)) {
      const group = byPlan.get(p.id),
        v = group?.values || {},
        payer = orgMap.get(v.payer_ref),
        employer = orgMap.get(v.employer_ref);
      const item = {
        p,
        group,
        v,
        payer,
        employer,
        profile: profiles.get(p.id),
        members: [],
        claims: [],
        current: 0,
      };
      perPlan.set(p.id, item);
      for (const o of [payer, employer]) {
        if (!o) continue;
        if (!ofOrg.has(o.id)) ofOrg.set(o.id, []);
        ofOrg.get(o.id).push(item);
      }
    }
    for (const e of rows("enrollments")) {
      const item = perPlan.get(e.plan_id);
      if (item) {
        item.members.push(e);
        if (onday(e) === "current") item.current++;
      }
    }
    for (const c of rows("claims")) perPlan.get(c.plan_id)?.claims.push(c);
    return { perPlan, ofOrg };
  }
  function matching({ perPlan, ofOrg }) {
    const term = ui.filter.trim().toLowerCase();
    const includes = (words) =>
      words
        .map((w) => w ?? "")
        .join(" ")
        .toLowerCase()
        .includes(term);
    const applies = (status) =>
      ui.status === "all" ||
      (ui.status === "current"
        ? status !== "retired" && status !== "combined"
        : ui.status === "closed"
          ? ["retired", "combined"].includes(status)
          : !status);
    if (ui.view !== "plans") {
      return orgs(ui.view).filter(
        (o) =>
          applies(o.status) &&
          includes([
            "#" + o.id,
            ...Object.values(o.values),
            ...(ofOrg.get(o.id) || []).flatMap((x) => [x.p.plan_name, x.v.number]),
          ]),
      );
    }
    const relevant = ui.org ? ofOrg.get(ui.org) || [] : [...perPlan.values()];
    return relevant
      .filter(
        ({ p, v, payer, employer, group, profile }) =>
          applies(group?.status) &&
          includes([
            label(p),
            p.is_medical ? "Medical" : "Dental",
            ...Object.values(v),
            payer?.values.name,
            payer?.values.payer_id,
            employer?.values.name,
            profile?.values.payer_id,
          ]),
      )
      .sort(
        (a, b) =>
          a.p.carrier.localeCompare(b.p.carrier) ||
          a.p.plan_name.localeCompare(b.p.plan_name) ||
          a.p.id - b.p.id,
      );
  }
  function shortInfo(o) {
    return `<b>${esc(o.values.name)}</b><p>${esc(trim("#" + o.id, o.values.payer_id && `ID ${o.values.payer_id}`))}</p>${o.status === "active" ? "" : badge(o.status)}${o.combined_into ? `<p>Combined into #${o.combined_into}</p>` : ""}`;
  }
  function companies(items, { ofOrg }) {
    const kind = ui.view;
    return table(
      [kind === "payer" ? "Payer" : "Employer", "Contact", "Linked plans", "Members", "Actions"],
      items.map((o) => {
        const linked = ofOrg.get(o.id) || [],
          people = new Set(
            linked.flatMap((x) =>
              x.members.filter((e) => onday(e) === "current").map((e) => e.patient_id),
            ),
          );
        const v = o.values,
          others = options(kind).some(([id]) => id !== o.id);
        return row([
          shortInfo(o),
          `${esc(trim(v.contact, v.phone) || "—")}<p>${esc(v.email)}</p>`,
          linked.length
            ? b(`${linked.length} ${linked.length === 1 ? "plan" : "plans"}`, `pyd-for:${o.id}`)
            : "—",
          `${people.size} current`,
          actions(
            b("Details", `pyd-info:${o.id}`),
            write() && o.status !== "combined" ? b("Edit", `pyd-org:${v.kind}:${o.id}`) : "",
            write() && o.status === "active" && others ? b("Combine", `pyd-combine:${o.id}`) : "",
          ),
        ]);
      }),
    );
  }
  function profileID(x) {
    const entry = x.payer?.values.payer_id,
      saved = x.profile?.values.payer_id;
    return entry && saved && entry !== saved
      ? `<p class="pyd-attention">Check payer ID · files ${esc(saved)}</p>`
      : "";
  }
  function catalog(items) {
    return table(
      ["Plan", "Payer & group", "Employer", "Members", "Actions"],
      items.map((x) => {
        const { p, v, payer, employer, group, members, current } = x;
        return row([
          `<b>${esc(p.plan_name)}</b><p>${esc(trim("#" + p.id, p.carrier, p.is_medical ? "Medical" : "Dental"))}</p>${group?.status === "retired" ? badge("Closed") : ""}`,
          group
            ? `<b>${esc(display(payer))}</b>${profileID(x)}<p>${esc(trim(v.number, v.name, choiceLabel[v.class]))}</p>`
            : badge("Unlinked"),
          esc(display(employer)),
          `${current} current<p>${members.length} total</p>`,
          actions(
            b("Open plan", `pyd-detail:${p.id}`),
            write() ? b(group ? "Edit group" : "Link plan", `pyd-plan:${p.id}`) : "",
          ),
        ]);
      }),
    );
  }
  function directory() {
    const db = index();
    if (ui.detail && db.perPlan.has(ui.detail)) return planDetail(db.perPlan.get(ui.detail));
    const org = organization(ui.org);
    const subset = matching(db),
      limit = 25;
    ui.page = Math.min(ui.page, Math.max(0, Math.ceil(subset.length / limit) - 1));
    const offset = ui.page * limit,
      short = subset.slice(offset, offset + limit);
    const payerCount = options("payer").length,
      employerCount = options("employer").length;
    const inPlans = ui.view === "plans";
    const add = write()
      ? [
          b("Add payer", "pyd-org:payer", payerCount ? "secondary" : ""),
          b("Add employer", "pyd-org:employer"),
          payerCount ? b("New group plan", "pyd-plan:new", "") : "",
        ].join("")
      : "";
    const states = [
      ["current", "Active"],
      ["all", "All entries"],
      ["closed", "Closed"],
      ...(inPlans ? [["unlinked", "Unlinked"]] : []),
    ];
    const filters = `<div class="body pyd-bar">${field("pyd-find", "Search directory", "search", ui.filter, 'placeholder="Name, group or number" maxlength="160"')}${select("pyd-status", "Show", states, ui.status)}${field("pyd-date", "Coverage on", "date", ui.date, "required")}<div class="actions">${b("Apply", "pyd-search", "")}${b("Reset", "pyd-clear")}</div></div>`;
    const tabs = Object.entries(heading)
      .map(([code, name]) =>
        b(
          name,
          `pyd-tab:${code}`,
          ui.view === code ? "" : "secondary",
          `aria-pressed="${ui.view === code}"`,
        ),
      )
      .join("");
    const related = org
      ? `<div class="body pyd-scope"><strong>${esc(display(org))}</strong>${b("Clear organization", "pyd-clear")}</div>`
      : "";
    const none =
      !subset.length && ui.status === "current" && !ui.filter && !org
        ? !payerCount && write()
          ? "Add the payer first, then create a group plan or link a plan already on file."
          : "No active entries in this list."
        : "No matches. Adjust the search or status.";
    const footer = actions(
      offset ? b("Previous 25", "pyd-page:-1") : "",
      offset + limit < subset.length ? b("Next 25", "pyd-page:1") : "",
      subset.length ? b("Export list", "pyd-export") : "",
    );
    return `<div class="pyd-directory">${toolbar("Payer directory", "Insurance contacts, employer groups and covered members.", add + (window.enamelPlanTerms?.compareButton() || ""))}${summary(
      [
        ["Payers", payerCount, "Active"],
        ["Employers", employerCount, "Active"],
        [
          "Plans",
          db.perPlan.size,
          `${[...db.perPlan.values()].filter((x) => !x.group).length} unlinked`,
        ],
        [
          "Covered patients",
          new Set(
            rows("enrollments")
              .filter((e) => onday(e) === "current")
              .map((e) => e.patient_id),
          ).size,
          ui.date,
        ],
      ],
    )}
   ${panel("Directory", filters + related + (short.length ? (inPlans ? catalog(short) : companies(short, db)) : `<div class="body">${notice(none)}</div>`) + `<div class="body pyd-footer"><small>${subset.length ? `${offset + 1}–${offset + short.length} of ${subset.length}` : "0 entries"}</small>${footer}</div>`, actions(tabs))}
   </div>`;
  }
  section("Manage", "Practice setup", "Payer directory", directory, visible);
  action("pyd-tab", (kind) => {
    ui = { ...blank(), date: ui.date, view: kind };
    render();
  });
  action("pyd-clear", () => {
    ui = { ...blank(), view: ui.view };
    render();
  });
  action("pyd-for", (id) => {
    ui = { ...blank(), date: ui.date, status: "all", org: Number(id) };
    render();
  });
  action("pyd-page", (step) => {
    ui.page = Math.max(0, ui.page + Number(step));
    render();
  });
  action("pyd-search", () => {
    const field = $('[name="pyd-date"]');
    if (!field.reportValidity()) return;
    ui.date = field.value;
    ui.filter = $('[name="pyd-find"]').value;
    ui.status = $('[name="pyd-status"]').value;
    ui.page = 0;
    render();
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && e.target.name === "pyd-find") {
      e.preventDefault();
      $('[data-work="pyd-search"]').click();
    }
  });
  action("pyd-export", () => {
    const db = index(),
      list = matching(db);
    const file =
      ui.view === "plans"
        ? [
            [
              "Plan ID",
              "Plan",
              "Carrier",
              "Classification",
              "Payer",
              "Directory ID",
              "File ID",
              "Group",
              "Number",
              "Employer",
              "Class",
              "Network",
              "Status",
              "Coverage day",
              "Current enrollments",
              "All enrollments",
            ],
            ...list.map((x) => [
              x.p.id,
              x.p.plan_name,
              x.p.carrier,
              x.p.is_medical ? "Medical" : "Dental",
              display(x.payer),
              x.payer?.values.payer_id,
              x.profile?.values.payer_id,
              x.v.name,
              x.v.number,
              display(x.employer),
              choiceLabel[x.v.class],
              x.v.network,
              x.group?.status || "unlinked",
              ui.date,
              x.current,
              x.members.length,
            ]),
          ]
        : [
            [
              "Entry",
              "Type",
              "Name",
              "ID",
              "Phone",
              "Fax",
              "Contact",
              "Email",
              "Address",
              "Status",
              "Plan count",
            ],
            ...list.map((o) => [
              o.id,
              o.values.kind,
              o.values.name,
              o.values.payer_id,
              o.values.phone,
              o.values.fax,
              o.values.contact,
              o.values.email,
              o.values.address,
              o.status,
              db.ofOrg.get(o.id)?.length || 0,
            ]),
          ];
    return download("insurance-" + ui.view, file, "csv");
  });
  const orgFacts = (v) => ({
    Name: v.name,
    Type: v.kind === "payer" ? "Payer" : "Employer",
    "Electronic ID": v.payer_id,
    Contact: v.contact,
    Phone: v.phone,
    Fax: v.fax,
    Email: v.email,
    "Mailing address": v.address,
    Notes: v.notes,
  });
  const groupFacts = (v, review = null) => ({
    Payer: display(review?.payer || organization(v.payer_ref)) + " · #" + v.payer_ref,
    Employer: v.employer_ref
      ? display(review?.employer || organization(v.employer_ref)) + " · #" + v.employer_ref
      : "None",
    "Group name": v.name,
    "Group number": v.number,
    Type: choiceLabel[v.class],
    Network: v.network,
    Notes: v.notes,
  });
  function history(record) {
    return record.events
      .map(
        (e, i) =>
          `<article><h3>Revision ${i + 1} · ${esc(e.status)}</h3><p>${esc(new Date(e.recorded_at).toLocaleString())} · ${esc(e.recorded_by?.name)}</p>${facts(e.values.kind ? orgFacts(e.values) : groupFacts(e.values))}<p>${esc(e.reason)}</p>${e.combined_into ? `<p>Combined into #${e.combined_into}</p>` : ""}</article>`,
      )
      .reverse()
      .join("");
  }
  action("pyd-info", (id) => {
    const o = organization(id);
    paper(`${display(o)} · #${o.id}`, history(o));
  });
  action("pyd-history", (id) =>
    paper("Plan group history · " + label(get(plans, id)), history(groupFor(id))),
  );
  action("pyd-detail", (id) => {
    ui.detail = Number(id);
    ui.member = "current";
    ui.term = "";
    render();
    window.scrollTo(0, 0);
  });
  action("pyd-back", () => {
    ui.detail = 0;
    render();
  });
  action("pyd-open", (id) => go("Account", "", Number(id)));
  action("pyd-benefits", () => go("Manage", "Benefit years"));
  action("pyd-claims", () => go("Claims", "Claim files"));
  function members(x) {
    const filter = ui.term.trim().toLowerCase();
    return x.members
      .filter(
        (e) =>
          (ui.member === "all" || onday(e) === ui.member) &&
          (!filter ||
            [
              e.subscriber_name,
              e.subscriber_id,
              e.relationship,
              patient(e.patient_id)?.name,
              `#${e.patient_id}`,
            ]
              .join(" ")
              .toLowerCase()
              .includes(filter)),
      )
      .sort(
        (a, b) => a.subscriber_name.localeCompare(b.subscriber_name) || a.patient_id - b.patient_id,
      );
  }
  function memberRow(e) {
    const p = patient(e.patient_id);
    return row([
      `${esc(p?.name)}<p>#${e.patient_id} · ${esc(e.relationship)}</p>`,
      `<b>${esc(e.subscriber_name)}</b><p>${esc(e.subscriber_id)}</p>`,
      `${esc(e.effective_date)}<p>${e.end_date ? "to " + esc(e.end_date) : "Open end"}</p>`,
      `${badge(onday(e))}<p>Priority ${esc(e.priority)}</p>`,
      !state.duplicate_charts?.[e.patient_id]
        ? b("Account", `pyd-open:${e.patient_id}`)
        : "Archived link",
    ]);
  }
  function planDetail(x) {
    const { p, group, v, payer, employer, profile, claims } = x;
    const list = members(x);
    const fees = get("fee_schedule_versions", p.fee_schedule_version_id);
    const cal = rows("benefit_calendars").findLast((r) => r.plan_id === p.id);
    const header = toolbar(
      esc(p.plan_name),
      esc(
        trim(
          `#${p.id}`,
          p.carrier,
          p.is_medical ? "Medical" : "Dental",
          group?.status === "retired" ? "Closed to new enrollments" : group ? "Active" : "Unlinked",
        ),
      ),
      b("Back to directory", "pyd-back") +
        (write() ? b(group ? "Edit group" : "Link plan", `pyd-plan:${p.id}`, "") : ""),
    );
    const planTerms = panel(
      "Coverage",
      `<div class="body">${facts({ "Annual maximum": amount(p.annual_max_cents), Deductible: amount(p.deductible_cents), "Default coverage": p.coverage_percent + "%", "Benefit year starts": new Date(2024, (cal?.terms.renewal_month || 1) - 1, 1).toLocaleString("en", { month: "long" }), "Fee version": fees ? `#${fees.id}` : "Unassigned", "Test file payer ID": profile?.values.payer_id || "None" })}${profileID(x)}</div>`,
      actions(
        b("Benefit years", "pyd-benefits"),
        window.enamelPlanTerms?.controls(p) || "",
        !p.is_medical ? b("Claim files", "pyd-claims") : "",
      ),
    );
    const links = panel(
      "Plan group",
      `<div class="body">${group ? facts(groupFacts(v)) : notice("Link this plan to an active payer to manage its directory details.")}</div>`,
      group ? b("Group history", `pyd-history:${p.id}`) : "",
    );
    const contacts = [payer, employer]
      .filter(Boolean)
      .map((o) =>
        panel(
          o.values.kind === "payer" ? "Payer contact" : "Employer contact",
          `<div class="body">${facts(orgFacts(o.values))}</div>`,
          b("History", `pyd-info:${o.id}`),
        ),
      )
      .join("");
    const status = [
      ["current", "Current"],
      ["future", "Upcoming"],
      ["ended", "Past"],
      ["all", "All dates"],
    ];
    const filters = `<div class="body pyd-bar">${field("pyd-name", "Patient or subscriber", "search", ui.term, 'maxlength="160"')}${select("pyd-member", "Membership", status, ui.member)}${field("pyd-date", "Coverage on", "date", ui.date, "required")}${b("Show members", "pyd-members", "")}</div>`;
    const roster = panel(
      "Covered members",
      filters +
        (list.length
          ? table(["Patient", "Subscriber", "Period", "Coverage", ""], list.map(memberRow))
          : `<div class="body">${notice("No members match these filters.")}</div>`),
      actions(
        list.length ? b("Print roster", "pyd-print") : "",
        list.length ? b("Export roster", "pyd-roster") : "",
      ),
    );
    return `<div class="pyd-directory">${header}${summary([
      ["Enrollments", x.members.length, "All dates"],
      ["Current", x.current, ui.date],
      ["Claims", claims.length, "All statuses"],
      ["Roster matches", list.length, ui.member],
    ])}<div class="pyd-pair">${links + planTerms + contacts}</div>${roster}${window.enamelSubscribers?.controls(p, group, list, ui.date) || ""}</div>`;
  }
  action("pyd-members", () => {
    const el = $('[name="pyd-date"]');
    if (!el.reportValidity()) return;
    ui.date = el.value;
    ui.member = $('[name="pyd-member"]').value;
    ui.term = $('[name="pyd-name"]').value;
    render();
  });
  action("pyd-print", () => {
    const x = index().perPlan.get(ui.detail);
    paper(
      "Plan roster",
      `<article><h2>${esc(label(x.p))}</h2><p>${esc(trim(x.v.number, x.v.name, x.employer?.values.name))}</p><p>${esc(ui.member)} · ${esc(ui.date)}</p>${table(
        ["Patient", "Subscriber", "Member ID", "Relationship", "Coverage"],
        members(x).map((e) =>
          row([
            esc(patient(e.patient_id)?.name),
            esc(e.subscriber_name),
            esc(e.subscriber_id),
            esc(e.relationship),
            esc(trim(e.effective_date, e.end_date || "Open end")),
          ]),
        ),
      )}</article>`,
    );
  });
  action("pyd-roster", () => {
    const x = index().perPlan.get(ui.detail);
    return download(
      `plan-${x.p.id}-members`,
      [
        [
          "Plan ID",
          "Carrier",
          "Plan name",
          "Group",
          "Coverage day",
          "Status",
          "Patient ID",
          "Patient",
          "Subscriber",
          "Member ID",
          "Relationship",
          "Priority",
          "From",
          "Through",
        ],
        ...members(x).map((e) => [
          x.p.id,
          x.p.carrier,
          x.p.plan_name,
          x.v.number,
          ui.date,
          onday(e),
          e.patient_id,
          patient(e.patient_id)?.name,
          e.subscriber_name,
          e.subscriber_id,
          e.relationship,
          e.priority,
          e.effective_date,
          e.end_date,
        ]),
      ],
      "csv",
    );
  });
  const totalLabel = (n, s) => `${n} ${s}${n === 1 ? "" : "s"}`;
  function report(r) {
    const value = (entry) =>
      entry.values.kind
        ? orgFacts(entry.values)
        : groupFacts(entry.values, entry === r.after ? r : null);
    const destination = r.keep || r.after;
    const factsBefore = r.before ? { Status: r.before.status, ...value(r.before) } : {};
    const factsAfter = { Status: destination.status, ...value(destination) };
    const changed = Object.keys(factsAfter).filter(
      (k) => factsBefore[k] !== factsAfter[k] && !!(factsBefore[k] || factsAfter[k]),
    );
    const delta = table(
      ["Detail", r.keep ? "Close" : "Before", r.keep ? "Keep" : "After"],
      changed.map((k) => row([esc(k), esc(factsBefore[k] || "—"), esc(factsAfter[k] || "—")])),
    );
    const def = r.definition;
    const description = def
      ? `<p><b>${esc(trim(def.carrier, def.plan_name, def.is_medical ? "Medical" : "Dental"))}</b> · ${esc(def.coverage_percent)}% · ${money(def.deductible_cents)} deductible · ${money(def.annual_max_cents)} maximum</p>`
      : "";
    const links = r.plans.length
      ? table(
          ["Plan", "Group", "Enrollments", "Claims"],
          r.plans.map((p) =>
            row([
              esc(trim("#" + p.id, p.carrier, p.name)),
              esc(p.number || "—"),
              p.enrollments,
              p.claims,
            ]),
          ),
        )
      : "";
    return `<div data-phone-rows><h3>${r.keep ? "Review consolidation" : "Review change"}</h3>${description}${delta}<p>${totalLabel(r.plans.length, "linked plan")} · ${totalLabel(r.patients, "patient")} · ${totalLabel(r.enrollments, "enrollment")} · ${totalLabel(r.claims, "claim")}</p>${links}</div>
   ${r.warnings.map(notice).join("")}${r.warnings.length ? check("accept_warnings", "I reviewed all warnings and want to continue.", "required") : ""}
   ${confirm("I verified these contacts and the affected plans.")}`;
  }
  function editor(title, content, compose, then, flow = {}) {
    let approval = null,
      serial = 0;
    const epoch = window.enamelSessionEpoch;
    dialog(
      title,
      content +
        field("reason", "Reason for change", "text", "", "required maxlength=500") +
        `<div class="wide pyd-review"><button type="button" class="secondary">Review change</button><div class="pyd-review-result" aria-live="polite"></div></div>`,
      async (d) => {
        const changes = compose(d);
        if (!approval || JSON.stringify(approval.changes) !== JSON.stringify(changes) || !d.confirm)
          throw Error("Review and confirm this change before saving.");
        const out = flow.save
          ? await flow.save(approval, d)
          : await api("payers/save", {
              change: approval.changes,
              expected: approval.stamp,
              request_id: approval.request_id,
              confirm: !!d.confirm,
              accept_warnings: !!d.accept_warnings,
            });
        if (epoch === window.enamelSessionEpoch) then(out);
      },
      flow.label || "Save directory change",
      true,
    );
    const form = $("#form"),
      wrap = $(".pyd-review"),
      trigger = wrap.querySelector("button"),
      result = wrap.querySelector(".pyd-review-result");
    const clear = () => {
      serial++;
      approval = null;
      result.replaceChildren();
      $("#form-error").textContent = "";
    };
    $("#fields").addEventListener("input", onchange);
    $("#fields").addEventListener("change", onchange);
    function onchange(e) {
      if (wrap.isConnected && !wrap.contains(e.target)) clear();
    }
    function dispose() {
      $("#fields").removeEventListener("input", onchange);
      $("#fields").removeEventListener("change", onchange);
    }
    $("#dialog").addEventListener("close", dispose, { once: true });
    trigger.onclick = async () => {
      clear();
      if (!form.reportValidity()) return;
      const s = serial;
      const valid = () =>
        s === serial &&
        wrap.isConnected &&
        $("#dialog").open &&
        epoch === window.enamelSessionEpoch;
      try {
        trigger.disabled = true;
        const changes = compose(Object.fromEntries(new FormData(form)));
        const r = await api(flow.preview || "payers/preview", changes);
        if (!valid()) return;
        approval = { changes, report: r, stamp: r.stamp, request_id: requestId() };
        result.innerHTML = (flow.report || report)(r);
        result.scrollIntoView({ block: "nearest" });
      } catch (e) {
        if (valid()) $("#form-error").textContent = e.message;
      } finally {
        trigger.disabled = false;
      }
    };
  }
  const statusField = (o) =>
    o
      ? select(
          "status",
          "Availability",
          [
            ["active", "Active"],
            ["retired", "Closed"],
          ],
          o.status,
        )
      : "";
  action("pyd-org", (kind, id) => {
    if (!write()) return;
    const o = organization(id),
      v = o?.values || {},
      payer = kind === "payer";
    const company = payer ? "payer" : "employer";
    editor(
      `${o ? "Edit" : "Add"} ${company}`,
      note("Use fictional business contacts only. Test routing settings are reviewed separately.") +
        field(
          "name",
          payer ? "Payer name" : "Employer name",
          "text",
          v.name,
          "required maxlength=140",
        ) +
        (payer
          ? field("payer_id", "Electronic payer ID", "text", v.payer_id, "maxlength=15")
          : "") +
        field("contact", "Contact person", "text", v.contact, "maxlength=100") +
        field("phone", "Telephone", "tel", v.phone, "maxlength=40") +
        field("fax", "Fax", "tel", v.fax, "maxlength=40") +
        field("email", "Contact email", "email", v.email, "maxlength=254") +
        field("address", "Mailing address", "textarea", v.address, "maxlength=500") +
        field("notes", "Directory notes", "textarea", v.notes, "maxlength=2000") +
        statusField(o),
      (d) => ({
        operation: "organization",
        id: o?.id || null,
        revision: o?.revision || 0,
        status: d.status || "active",
        reason: d.reason,
        values: {
          kind,
          name: d.name,
          contact: d.contact,
          phone: d.phone,
          fax: d.fax,
          email: d.email,
          address: d.address,
          notes: d.notes,
          payer_id: d.payer_id || "",
        },
      }),
      () => {
        ui = { ...blank(), view: kind, date: ui.date, status: "all" };
      },
    );
  });
  action("pyd-combine", (id) => {
    if (!write()) return;
    const o = organization(id),
      kind = o.values.kind;
    const list = options(kind).filter(([key]) => key !== o.id);
    editor(
      "Combine directory entries",
      note(
        `Close #${o.id} · ${o.values.name}. Its plan links will transfer to the entry you keep. The existing history remains available.`,
      ) +
        select(
          "keep",
          "Entry to keep",
          [["", "Choose a different entry"], ...list],
          "",
          "required",
        ),
      (d) => ({
        operation: "combine",
        id: o.id,
        revision: o.revision,
        keep_id: Number(d.keep),
        keep_revision: organization(d.keep).revision,
        reason: d.reason,
      }),
      () => {
        ui = { ...blank(), view: kind, status: "all", date: ui.date };
      },
    );
  });
  action("pyd-plan", (id, source) => {
    if (!write()) return;
    const payers = options("payer");
    if (!payers.length) throw Error("Add an active payer first.");
    const p = get(plans, id),
      g = groupFor(id),
      v = g?.values || {},
      template = get(plans, source),
      base = template || {};
    const match =
      payers.find(
        ([key]) => display(organization(key)).toLowerCase() === p?.carrier?.toLowerCase(),
      )?.[0] || "";
    const type = select(
      "class",
      "Type of plan",
      Object.entries(choiceLabel),
      v.class || "unspecified",
    );
    const header =
      select(
        "payer_ref",
        "Payer",
        [["", "Select a payer"], ...payers],
        v.payer_ref || match,
        "required",
      ) +
      select(
        "employer_ref",
        "Employer",
        [["", "No employer"], ...options("employer")],
        v.employer_ref || "",
      );
    const definition = p
      ? note(`${label(p)}. Existing member coverage and paid claims stay on this plan.`)
      : field("plan_name", "Plan name", "text", "", "maxlength=140 required") +
        select(
          "is_medical",
          "Plan classification",
          [
            ["false", "Dental"],
            ["true", "Medical"],
          ],
          String(!!base.is_medical),
        ) +
        field(
          "annual",
          "Annual maximum ($)",
          "number",
          base.annual_max_cents != null ? (base.annual_max_cents / 100).toFixed(2) : "",
          "min=0 max=1000000 step=0.01 required",
        ) +
        field(
          "deductible",
          "Deductible ($)",
          "number",
          ((base.deductible_cents || 0) / 100).toFixed(2),
          "min=0 max=1000000 step=0.01 required",
        ) +
        field(
          "coverage_percent",
          "Default coverage (%)",
          "number",
          base.coverage_percent ?? 80,
          "min=0 max=100 step=1 required",
        );
    editor(
      p ? (g ? "Edit plan group" : "Link existing plan") : "New group plan",
      header +
        definition +
        field("number", "Group number", "text", v.number, "maxlength=60") +
        field("name", "Group name", "text", v.name, "maxlength=140") +
        type +
        field("network", "Network", "text", v.network, "maxlength=100") +
        field("notes", "Group notes", "textarea", v.notes, "maxlength=2000") +
        statusField(g),
      (d) => ({
        operation: "group",
        plan_id: p?.id || null,
        definition: p
          ? null
          : {
              plan_name: d.plan_name,
              carrier: organization(d.payer_ref).values.name,
              is_medical: d.is_medical === "true",
              annual_max_cents: cents(d.annual),
              deductible_cents: cents(d.deductible),
              coverage_percent: Number(d.coverage_percent),
            },
        status: d.status || "active",
        revision: g?.revision || 0,
        reason: d.reason,
        values: {
          payer_ref: Number(d.payer_ref),
          employer_ref: d.employer_ref ? Number(d.employer_ref) : null,
          name: d.name,
          number: d.number,
          class: d.class,
          network: d.network,
          notes: d.notes,
        },
      }),
      (out) => {
        ui = { ...blank(), detail: out.plan_ids[0], date: ui.date };
      },
    );
  });
  function payerFor(id) {
    return organization(groupFor(id)?.values?.payer_ref)?.values;
  }
  function enrollmentPlans() {
    return rows(plans).filter((p) => groupFor(p.id)?.status !== "retired");
  }
  function enrollmentLabel(p) {
    const v = groupFor(p.id)?.values;
    return trim(p.carrier, p.plan_name, v?.number, organization(v?.employer_ref)?.values.name);
  }
  function open(id) {
    ui = { ...blank(), detail: Number(id) || 0 };
    go("Manage", "Payer directory");
  }
  action("pyd-directory", open);
  window.enamelPayers = {
    editor,
    write,
    enrollmentPlans,
    enrollmentLabel,
    payerFor,
    groupFor,
    open,
  };
})();

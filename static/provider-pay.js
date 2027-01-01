"use strict";
(() => {
  const {
    section,
    role,
    records,
    byId,
    select,
    button: b,
    action,
    actions,
    dialog,
    confirm,
    paper,
    requestId,
    notice,
    note,
    download,
    events,
    cents,
    summary,
  } = workspace;
  const base = "income/compensation/",
    profiles = "provider_pay_profiles",
    reviews = "provider_pay_reviews";
  const admin = () => role("admin");
  const methods = {
    gross: "Gross production",
    net: "Net production",
    applied: "Applied collections",
  };
  const kinds = {
    production: "Completed procedure",
    adjustment: "Production adjustment",
    lab: "Lab charge",
    patient: "Patient payment",
    insurance: "Insurance payment",
  };
  const stages = { review: "Awaiting approval", approved: "Approved", void: "Voided" };
  const percent = (bps) => `${Number((bps / 100).toFixed(2))}%`;
  const amount = (n) => (n / 100).toFixed(2);
  const names = () =>
    [
      ...new Set([
        ...records("providers").map((p) => p.name),
        ...records("procedures")
          .filter((p) => p.status === "completed")
          .map((p) => p.provider),
        ...records("lab_slips").map((p) => p.provider),
      ]),
    ]
      .filter(Boolean)
      .sort((a, b) => a.localeCompare(b));
  const latest = () =>
    [...new Map(records(profiles).map((p) => [p.provider, p])).values()].sort((a, b) =>
      a.provider.localeCompare(b.provider),
    );
  const enabled = () => latest().filter((p) => p.status === "active");
  const unassigned = () => {
    const known = new Set(latest().map((p) => p.provider));
    return names().filter((n) => !known.has(n));
  };
  const count = (n, word) => [n, word + (n === 1 ? "" : "s")].join(" ");
  const key = (p) => `#${p.id} · v${p.version}`;
  const rate = (t) =>
    t.tiers.length === 1
      ? `${percent(t.tiers[0].rate_bps)} fixed`
      : `${t.tiers.length} marginal tiers`;
  const title = "Provider pay";
  const settings = "Pay profiles";
  const hint = "Fictional compensation estimates only. No payroll, tax or ledger posting.";
  const muted = (s) => `<small class="pp-detail">${esc(s)}</small>`;
  const rates = (t) =>
    t.tiers.map((l) => `${percent(l.rate_bps)} from ${money(l.from_cents)}`).join(" · ");
  const terms = (t) =>
    `<div class="pp-terms"><strong>${methods[t.basis]} · ${rate(t)}</strong>${muted(rates(t))}${muted(`${money(t.daily_cents)} per working day minimum · ${percent(t.lab_bps)} of billed lab costs`)}${t.exclude_codes.length ? muted(`Exclude codes ${t.exclude_codes.join(", ")}`) : ""}</div>`;
  const openReport = () => b("Provider pay report", `jump:Reports:0:${title}`);
  const goSettings = () => b("Manage pay profiles", `jump:Manage:0:${settings}`);
  let query = {},
    draft = null;
  const reset = () => {
    query = { provider: "", stage: "", from: "", through: "" };
    draft = null;
  };
  reset();
  window.addEventListener("enamel-logout", reset);
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) draft = null;
  });
  function profileList() {
    const rows = latest();
    return `<div class="pp-host">${toolbar(settings, "Set pay terms by the exact provider name recorded on completed care and lab orders.", actions(openReport(), unassigned().length ? b("New pay profile", "pp-profile", "") : ""))}
      ${notice("Use one version for each reviewed period across all offices. Rate changes leave previously approved estimates intact. " + hint)}
      ${
        rows.length
          ? panel(
              "Provider rates",
              table(
                ["Provider", "Method", "Minimum / day", "Lab share", "Manage"],
                rows.map((p) =>
                  row([
                    `<strong>${esc(p.provider)}</strong>${muted(`${key(p)} · ${p.status}`)}`,
                    `${methods[p.terms.basis]}${muted(rate(p.terms))}`,
                    money(p.terms.daily_cents),
                    percent(p.terms.lab_bps),
                    actions(
                      b(p.status === "active" ? "Revise" : "Restore", `pp-profile:${p.id}`),
                      b("History", `pp-profile-history:${p.id}`),
                      p.status === "active" ? b("Retire", `pp-retire:${p.id}`) : "",
                    ),
                  ]),
                ),
              ),
            )
          : notice(
              names().length
                ? "Choose New pay profile to define the first provider’s rates."
                : "Add a provider in Practice setup or record a treating provider on completed work or a lab order.",
            )
      }
    ${
      unassigned().length
        ? panel(
            "Providers without a profile",
            `<div class="body">${unassigned()
              .map((n) => `<span class="pp-tag">${esc(n)}</span>`)
              .join("")}</div>`,
          )
        : ""
    }
    ${actions(b("Practice setup", "jump:Manage:0:Practice setup"), b("Review time cards", "jump:Manage:0:Time cards"))}</div>`;
  }
  section("Manage", "Practice setup", settings, profileList, admin);
  const moneyField = (name, label, value = 0, extra = "") =>
    field(
      name,
      label,
      "text",
      value === null ? "" : amount(value),
      `inputmode="decimal" required ${extra}`,
    );
  function tier(t, i) {
    return `<div class="pp-tier">${moneyField("floor" + i, `From ($) · ${i + 1}`, t?.from_cents ?? (i ? null : 0), i ? "" : "readonly")}${moneyField("rate" + i, `Share (%) · ${i + 1}`, t?.rate_bps ?? null)}${i ? b("Remove", `pp-remove:${i}`) : ""}</div>`;
  }
  action("pp-add", () => {
    const el = $("#pp-rates"),
      count = el.children.length;
    if (count >= 10) throw Error("Use at most ten tiers.");
    el.insertAdjacentHTML("beforeend", tier(null, count));
    el.lastElementChild.querySelector("input").focus();
  });
  action("pp-remove", (i) => {
    const el = $("#pp-rates");
    el.children[+i]?.remove();
    const remaining = [...el.children].map((r) =>
      [...r.querySelectorAll("input")].map((n) => n.value),
    );
    el.innerHTML = remaining.map((_, i) => tier(null, i)).join("");
    [...el.children].forEach((r, i) =>
      r.querySelectorAll("input").forEach((item, j) => (item.value = remaining[i][j])),
    );
  });
  action("pp-profile", (id) => {
    const old = byId(profiles, id),
      t = old?.terms || {
        basis: "net",
        tiers: [{ from_cents: 0, rate_bps: null }],
        daily_cents: 0,
        lab_bps: 0,
        exclude_codes: [],
      };
    const request = requestId();
    dialog(
      old ? `Revise pay profile · ${old.provider}` : "New pay profile",
      (old
        ? note(`Version ${old.version + 1} · ${old.provider}`)
        : select("provider", "Treating provider", unassigned())) +
        select("basis", "Calculate share on", Object.entries(methods), t.basis) +
        note(
          "Gross uses completed procedures. Net includes applied noncash adjustments. Collections use payment allocations. Each reversal counts on the release date.",
        ) +
        `<div class="wide"><div class="pp-heading"><strong>Share of the period total</strong>${b("Add tier", "pp-add")}</div><div id="pp-rates">${t.tiers.map(tier).join("")}</div>${muted("For a fixed share, enter one rate. Each additional rate applies to the portion above its threshold.")}</div>` +
        moneyField("daily", "Daily minimum ($)", t.daily_cents) +
        moneyField("lab", "Lab cost deduction (%)", t.lab_bps) +
        note(
          "Use the higher of the earned share or the daily minimum multiplied by working days. Lab costs are deducted afterward. Enter zero to omit either rule.",
        ) +
        field("exclude", "Excluded codes (comma separated)", "text", t.exclude_codes.join(", ")) +
        field("reason", "Version note", "text", "", "maxlength=500 required") +
        confirm("I checked the provider name and these compensation terms."),
      (d) => {
        const tiers = Array.from($("#pp-rates").children, (_, i) => ({
          from_cents: cents(d["floor" + i], 1e12),
          rate_bps: cents(d["rate" + i], 10000),
        }));
        return api(base + "profile", {
          provider: old?.provider || d.provider,
          status: "active",
          previous_id: old?.id || 0,
          request_id: request,
          note: d.reason,
          confirm: true,
          terms: {
            basis: d.basis,
            tiers,
            daily_cents: cents(d.daily),
            lab_bps: cents(d.lab, 10000),
            exclude_codes: d.exclude
              .split(",")
              .map((x) => x.trim())
              .filter(Boolean),
          },
        });
      },
      old ? "Save new version" : "Save profile",
      true,
    );
  });
  action("pp-retire", (id) => {
    const p = byId(profiles, id),
      request = requestId();
    dialog(
      "Retire pay profile",
      note(
        `Retire ${p.provider} ${key(p)}. A pending estimate for these rates will need to be voided.`,
      ) +
        field("reason", "Reason", "text", "", "maxlength=500 required") +
        confirm("Retire these terms."),
      (d) =>
        api(base + "profile", {
          provider: p.provider,
          previous_id: p.id,
          status: "retired",
          note: d.reason,
          request_id: request,
          confirm: true,
        }),
      "Retire profile",
    );
  });
  action("pp-profile-history", (id) => {
    const p = byId(profiles, id);
    paper(
      "Pay profile history",
      `<article><h2>${esc(p.provider)} · Pay profiles</h2>${records(profiles)
        .filter((v) => v.provider === p.provider)
        .reverse()
        .map(
          (v) =>
            `<section><h3>${key(v)} · ${esc(v.status)}</h3>${terms(v.terms)}<p>${esc(v.note)}</p>${muted(`${v.recorded_by.name} · ${new Date(v.created_at).toLocaleString()}`)}</section>`,
        )
        .join("")}</article>`,
    );
  });
  const runs = () =>
    records(reviews)
      .filter(
        (r) =>
          (!query.provider || r.provider === query.provider) &&
          (!query.stage || r.status === query.stage) &&
          (!query.from || r.through >= query.from) &&
          (!query.through || r.from <= query.through),
      )
      .sort((a, b) => b.through.localeCompare(a.through) || b.id - a.id);
  function board() {
    const rows = runs(),
      ok = rows.filter((r) => r.status === "approved"),
      pending = rows.filter((r) => r.status === "review");
    const total = (a) => money(a.reduce((n, r) => n + r.sheet.estimate_cents, 0));
    return `${summary([
      ["Providers", new Set(rows.map((r) => r.provider)).size, "In filtered estimates"],
      ["Pending", total(pending), `${pending.length} to review`],
      ["Approved", total(ok), `${ok.length} signed off`],
      ["Voided", rows.length - ok.length - pending.length, "Excluded from totals"],
    ])}
    ${
      rows.length
        ? panel(
            "Pay period estimates",
            table(
              ["Provider", "Period", "Method", "Estimate", "Review"],
              rows.map((r) =>
                row([
                  `<strong>${esc(r.provider)}</strong>${muted(`#${r.id} · Profile v${r.sheet.version}`)}`,
                  `${r.from} – ${r.through}${muted(count(r.sheet.days.length, "working day"))}`,
                  `${methods[r.sheet.terms.basis]}${muted(`Base ${money(r.sheet.base_cents)}`)}`,
                  `<strong>${money(r.sheet.estimate_cents)}</strong>${muted(stages[r.status])}`,
                  actions(
                    b(`View #${r.id}`, `pp-view:${r.id}`, r.status === "review" ? "" : "secondary"),
                    r.status !== "void" ? b("Check changes", `pp-check:${r.id}`) : "",
                  ),
                ]),
              ),
            ),
            b("Export list", "pp-list-export"),
          )
        : notice(
            "No estimates in this view. Start with an active pay profile or change the filters.",
          )
    }`;
  }
  function report() {
    return `<div class="pp-host">${toolbar(title, "Review compensation for completed care across all offices.", actions(goSettings(), enabled().length ? b("New estimate", "pp-new", "") : ""))}
    ${notice(hint + " Filter by overlapping periods. Each total includes the full amount of each matching estimate.")}
    <div class="pp-filters">
    ${select("provider", "Provider", [["", "All providers"], ...latest().map((p) => p.provider)], query.provider)}
    ${select("stage", "Decision", [["", "All decisions"], ...Object.entries(stages)], query.stage)}
    ${field("from", "From", "date", query.from)}${field("through", "Through", "date", query.through)}${b("Clear", "pp-clear")}</div><div id="pp-board">${board()}</div>
    ${actions(b("Income allocation", "jump:Reports:0:Income allocation"), b("Credit manager", "jump:Finance:0:Credit manager"))}</div>`;
  }
  section("Reports", "Practice reports", title, report, admin);
  document.addEventListener("change", (e) => {
    if (!e.target.closest(".pp-filters")) return;
    query[e.target.name] = e.target.value;
    $("#pp-board").innerHTML =
      query.through && query.from > query.through ? notice("Select dates in order.") : board();
  });
  action("pp-clear", () => {
    reset();
    render();
  });
  action("pp-list-export", () =>
    download(
      "provider-pay-estimates",
      [
        [
          "ID",
          "Provider",
          "From",
          "Through",
          "Status",
          "Profile",
          "Method",
          "Days",
          "Base cents",
          "Share cents",
          "Guarantee cents",
          "Lab deduction cents",
          "Pay adjustment cents",
          "Estimate cents",
        ],
        ...runs().map((r) => [
          r.id,
          r.provider,
          r.from,
          r.through,
          r.status,
          r.profile_id,
          r.sheet.terms.basis,
          r.sheet.days.length,
          r.sheet.base_cents,
          r.sheet.share_cents,
          r.sheet.guarantee_cents,
          r.sheet.lab_deduction_cents,
          r.sheet.adjustment_cents,
          r.sheet.estimate_cents,
        ]),
      ],
      "csv",
    ),
  );
  const description = (l) => `${kinds[l.kind]}${l.reversal ? " · Reversed" : ""}`;
  const reference = (l) =>
    l.kind === "lab"
      ? `Invoice #${l.invoice_id} · Slip #${l.slip_id}`
      : `${l.code} #${l.procedure_id}${l.receipt_id ? ` · Payment #${l.receipt_id}` : ""}${l.allocation_id ? ` · Allocation #${l.allocation_id}` : ""}`;
  const lineTable = (items) =>
    table(
      ["Date", "Entry", "Source", "Amount"],
      items.map((l) =>
        row([
          esc(l.day),
          esc(description(l)),
          esc(reference(l)) + muted(l.site || ""),
          money(l.amount_cents) + (l.excluded ? muted("Excluded") : ""),
        ]),
      ),
    );
  function breakdown(s, showSources = false) {
    const n = s.items.length;
    const data = [
      ["Completed fees", s.gross_cents],
      ["Applied adjustments", s.offsets_cents],
      ["Net production", s.net_cents],
      ["Patient payments applied", s.patient_cents],
      ["Insurance payments applied", s.insurance_cents],
      ["Applied collections", s.applied_cents],
    ];
    const payments = [
      ["Earned share", s.share_cents],
      [`Minimum · ${count(s.days.length, "day")}`, s.guarantee_cents],
      ["Share after guarantee", s.protected_cents],
      [
        `Less ${percent(s.terms.lab_bps)} of ${money(s.lab_cents)} lab costs`,
        -s.lab_deduction_cents,
      ],
      ["Pay adjustment", s.adjustment_cents],
      ["Compensation estimate", s.estimate_cents],
    ];
    const amounts = (lines) =>
      `<dl class="pp-totals">${lines.map(([label, n]) => `<div><dt>${esc(label)}</dt><dd>${money(n)}</dd></div>`).join("")}</dl>`;
    return `<section class="pp-proof"><div class="pp-heading"><div><strong>${esc(s.provider)}</strong>${muted(`${s.from} – ${s.through} · Profile v${s.version}`)}</div><strong class="pp-total">${money(s.estimate_cents)}</strong></div>
      ${terms(s.terms)}
      <div class="pp-columns">${amounts(data)}${amounts(payments)}</div>
      <h3>${methods[s.terms.basis]} · ${money(s.base_cents)}</h3>
      <div class="pp-bands">${s.bands.map((band) => `<div><strong>${money(band.earned_cents)}</strong>${muted(`${percent(band.rate_bps)} of ${money(band.base_cents)}`)}</div>`).join("")}</div>
      <p>Working dates · ${esc(s.days.join(", ") || "None")}</p>
      ${s.day_reason ? `<p>Suggested · ${esc(s.suggested_days.join(", ") || "None")}</p><p>Reviewed dates · ${esc(s.day_reason)}</p>` : ""}
      ${s.adjustment_note ? `<p>Pay adjustment · ${esc(s.adjustment_note)}</p>` : ""}
      ${s.estimate_cents < 0 ? notice("This calculation is negative. Review reversals and deductions before approval.") : ""}
      ${showSources ? `<details class="pp-lines"><summary>${count(n, "source event")} · ${s.excluded_count} excluded</summary>${n ? lineTable(s.items) : notice("No source activity in this period.")}</details>` : muted(`${count(n, "source event")} · ${s.excluded_count} excluded`)}
      </section>`;
  }
  function draftRequest() {
    const f = new FormData($("#form"));
    const q = {
      profile_id: +f.get("profile"),
      from: f.get("from"),
      through: f.get("through"),
      adjustment_cents: cents(f.get("value")) * (f.get("direction") === "deduct" ? -1 : 1),
      adjustment_note: f.get("explain"),
    };
    if (f.get("choice") === "custom") {
      q.days = f
        .get("days")
        .split(/[,\s]+/)
        .filter(Boolean);
      q.day_reason = f.get("reason");
    }
    return q;
  }
  function update() {
    if (!draft || !$("#pp-preview")) return;
    draft.serial++;
    draft.checked = null;
    $("#pp-preview").innerHTML = "";
    const ok = $("#pp-ok input");
    ok.checked = false;
    ok.disabled = true;
    $("#pp-custom").hidden = $("#pp-choice").value !== "custom";
    $("#pp-settings").innerHTML = terms(byId(profiles, $("#pp-profile").value).terms);
  }
  function changed(e) {
    if (e.target.closest("#pp-entry")) update();
  }
  document.addEventListener("input", changed);
  document.addEventListener("change", changed);
  action("pp-new", () => {
    const today = localDate(),
      active = enabled(),
      ctx = { serial: 0, id: requestId() };
    draft = ctx;
    dialog(
      "New pay estimate",
      `<div class="wide" id="pp-entry">
     <div class="pp-pair">${select(
       "profile",
       "Pay profile",
       active.map((p) => [p.id, `${p.provider} · v${p.version}`]),
       active.find((p) => p.provider === query.provider)?.id,
       'id="pp-profile"',
     )}
     ${select(
       "choice",
       "Working days",
       [
         ["auto", "Days with completed care"],
         ["custom", "Use reviewed dates"],
       ],
       "auto",
       'id="pp-choice"',
     )}
     ${field("from", "Period start", "date", query.from || today.slice(0, 8) + "01", `required max="${today}"`)}
     ${field("through", "Period end", "date", query.through || today, `required max="${today}"`)}</div>
     <div id="pp-settings"></div>
     <div id="pp-custom" hidden>${field("days", "Working dates · YYYY-MM-DD, separated by commas", "textarea")}${field("reason", "Reason for overriding days", "text", "", 'maxlength="500"')}</div>
     <details><summary>One-time pay adjustment</summary><div class="pp-pair">${select("direction", "Change", ["add", "deduct"])}${moneyField("value", "Amount ($)")}</div>
     ${field("explain", "Adjustment reason", "text", "", 'maxlength="500"')}</details></div>
     <div class="wide pp-heading">${b("Calculate estimate", "pp-preview", "")}</div><div id="pp-preview" class="wide" aria-live="polite"></div><div class="wide" id="pp-ok">${confirm("I reviewed the sources, working days, deductions and estimate.")}</div>`,
      (d) => {
        const checked = ctx.checked;
        if (
          draft !== ctx ||
          !d.confirm ||
          !checked ||
          JSON.stringify(checked.request) !== JSON.stringify(draftRequest())
        )
          throw Error("Calculate and review the current period before saving.");
        return api(base + "record", { ...checked, confirm: true, request_id: ctx.id });
      },
      "Save for approval",
      true,
    );
    update();
  });
  action("pp-preview", async () => {
    update();
    const view = $("#pp-preview"),
      ctx = draft,
      serial = ctx.serial;
    const valid = () => draft === ctx && ctx.serial === serial && view.isConnected;
    try {
      const request = draftRequest();
      view.innerHTML = notice("Calculating from completed services and posted allocations…");
      const sheet = await api(base + "preview", request);
      if (!valid()) return;
      view.innerHTML = breakdown(sheet, true);
      ctx.checked = { request, digest: sheet.digest, expected_cents: sheet.estimate_cents };
      $("#pp-ok input").disabled = false;
    } catch (err) {
      if (!valid()) return;
      view.innerHTML = notice(err.message);
    }
    view.scrollIntoView({ block: "start" });
  });
  function receipt(r) {
    const tools = actions(
      b("Source details", `pp-lines:${r.id}`),
      b("Source CSV", `pp-export:${r.id}`),
      r.status === "review" ? b("Approve estimate", `pp-decide:${r.id}:approved`, "") : "",
      r.status !== "void" ? b("Void estimate", `pp-decide:${r.id}:void`) : "",
    );
    paper(
      `Estimate #${r.id}`,
      `<article><h2>Provider pay · ${stages[r.status]}</h2>${breakdown(r.sheet)}
        <p>${esc(hint)}</p>${muted(`Review #${r.id} · Saved by ${r.recorded_by.name} · ${new Date(r.created_at).toLocaleString()}`)}
        ${events(r)}</article>`,
      tools,
    );
  }
  action("pp-view", (id) => receipt(byId(reviews, id)));
  action("pp-lines", (id) => {
    const run = byId(reviews, id);
    paper(
      "Compensation sources",
      `<article><h2>${esc(run.provider)} · #${run.id}</h2>
          <p>${run.from} – ${run.through} · ${stages[run.status]}</p>${lineTable(run.sheet.items)}</article>`,
      b("Estimate", `pp-view:${run.id}`),
    );
  });
  action("pp-export", (id) => {
    const run = byId(reviews, id);
    return download(
      `provider-pay-sources-${run.id}`,
      [
        [
          "Estimate",
          "Status",
          "Provider",
          "Date",
          "Event",
          "Reference",
          "Procedure ID",
          "Office",
          "Excluded",
          "Amount cents",
        ],
        ...run.sheet.items.map((l) => [
          run.id,
          run.status,
          run.provider,
          l.day,
          description(l),
          reference(l),
          l.procedure_id || "",
          l.site || "",
          l.excluded ? "yes" : "no",
          l.amount_cents,
        ]),
      ],
      "csv",
    );
  });
  action("pp-decide", (id, status) => {
    const run = byId(reviews, id);
    const verb = status === "approved" ? "Approve" : "Void";
    $("#work-paper").close();
    dialog(
      `${verb} estimate #${run.id}`,
      note(`${run.provider} · ${run.from} – ${run.through} · ${money(run.sheet.estimate_cents)}`) +
        note(
          status === "approved"
            ? "Approval checks the current source entries and rates again. " + hint
            : "Voiding retains the original and its history. A new estimate can use these dates.",
        ) +
        field("note", "Decision note", "text", "", "required maxlength=500") +
        confirm(`${verb} this compensation estimate.`),
      (d) =>
        api(base + "decision", {
          review_id: run.id,
          revision: run.revision,
          digest: run.sheet.digest,
          status,
          note: d.note,
          confirm: true,
        }),
      `${verb} estimate`,
    );
  });
  action("pp-check", async (id) => {
    const run = byId(reviews, id),
      node = $("#pp-board"),
      epoch = window.enamelSessionEpoch;
    const result = await api(base + "check", { review_id: run.id });
    if (!node?.isConnected || window.enamelSessionEpoch !== epoch) return;
    const updated = result.updated;
    paper(
      "Check changes",
      `<article><h2>${esc(run.provider)} · Estimate #${run.id}</h2>
       ${notice(result.source_matches ? "Source events match the saved estimate." : "Source events changed. Review the difference before relying on this estimate.")}
       ${!result.current_profile ? notice("These rates have been replaced or retired. The comparison uses the original terms.") : ""}
       <p>Original ${money(run.sheet.estimate_cents)} · Recalculated ${money(updated.estimate_cents)} · Difference ${money(updated.estimate_cents - run.sheet.estimate_cents)}</p>
       <h3>Recalculated using the original terms</h3>${breakdown(updated, true)}</article>`,
      b("Original estimate", `pp-view:${run.id}`),
    );
  });
})();

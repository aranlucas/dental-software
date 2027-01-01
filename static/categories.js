"use strict";
(() => {
  const {
    action,
    actions,
    button: b,
    cents,
    role,
    notice,
    records,
    byId,
    note,
    dialog,
    confirm,
    check,
    requestId,
    select,
  } = workspace;
  const writable = () => role("admin", "billing");
  const versions = (id) =>
    records("benefit_categories")
      .filter((v) => v.plan_id === +id)
      .reverse();
  const codeLabel = (m) => (m.kind === "range" ? `${m.from} – ${m.to}` : m.codes.join(", "));
  const title = (g) =>
    `${g.name} · ${g.period === "annual" ? "Benefit year" : "Lifetime"} · ${g.separate ? "Separate maximum" : "Within general maximum"}`;
  const moneyInput = (key, label, v, required = true) =>
    field(
      key,
      label,
      "number",
      Number.isSafeInteger(v) ? (v / 100).toFixed(2) : "",
      `step="0.01" min="0" max="1000000" ${required ? "required" : ""}`,
    );
  const source = () =>
    field("source", "Source or correction reason", "textarea", "", "required maxlength=500");
  const stamp = (v) => `${v.recorded_by.name} · ${new Date(v.created_at).toLocaleString()}`;
  const description = (g) =>
    `<div><b>${esc(title(g))}</b><p>Individual ${money(g.individual_cents)} · Family ${g.family_cents == null ? "No limit" : money(g.family_cents)}</p><small>${esc(codeLabel(g.matcher))}</small></div>`;
  function rules(p) {
    const history = versions(p.id);
    const list = history[0]?.groups || [];
    const entry = (g, i) =>
      `<div class="by-rule">${description(g)}${writable() ? actions(b("Edit maximum", `cat-edit:${p.id}:${i}`), b("Remove maximum", `cat-remove:${p.id}:${i}`)) : ""}</div>`;
    const log = history
      .map(
        (v) =>
          `<div class="work-event"><b>Edition ${v.edition}</b> · ${esc(stamp(v))}<p>${esc(v.source)}</p>${v.groups.length ? v.groups.map(description).join("") : "No category maximums"}</div>`,
      )
      .join("");
    return panel(
      "Service category maximums",
      `<div class="body">${notice("Set annual or lifetime allowances for specific codes. A category can share the general maximum or have a separate allowance. Categories apply to every enrollment.")}${list.map(entry).join("")}
 ${log ? `<details class="work-details"><summary>Category history (${history.length})</summary>${log}</details>` : ""}</div>`,
      writable() ? b("Add maximum", `cat-edit:${p.id}`) : "",
    );
  }
  function prepare(id) {
    const p = byId("insurance_plans", id),
      v = versions(id)[0],
      req = requestId();
    const submit = (reason, groups) =>
      api("benefits/categories", {
        plan_id: p.id,
        expected_plan: p,
        previous_id: v?.id ?? null,
        groups,
        request_id: req,
        source: reason,
        confirm: true,
      });
    return { label: p.carrier + " · " + p.plan_name, groups: (v?.groups || []).slice(), submit };
  }
  const attestation = () =>
    confirm(
      "I reviewed the effect on all enrollments. Recheck any affected outside amounts and estimates.",
    );
  action("cat-remove", (id, i) => {
    const { label, groups, submit } = prepare(id);
    dialog(
      "Remove category maximum",
      note(label) +
        `<div class="wide">${description(groups[i])}</div>` +
        note(
          "The previous policy stays in history. This change reclassifies claims using current terms.",
        ) +
        source() +
        attestation(),
      (d) =>
        submit(
          d.source,
          groups.filter((g, j) => j !== +i),
        ),
      "Remove maximum",
    );
  });
  action("cat-edit", (id, i) => {
    const { label, groups, submit } = prepare(id),
      g = groups[i] || {},
      m = g.matcher || { kind: "codes" };
    dialog(
      i == null ? "Add category maximum" : "Edit category maximum",
      note(
        label +
          " · Assign each service code to one category. Changing the codes, period or separate allowance setting starts a new outside usage history. Review prior amounts and claims.",
      ) +
        field("name", "Category name", "text", g.name || "", "required maxlength=80") +
        select(
          "kind",
          "Codes to include",
          [
            ["codes", "Code list"],
            ["range", "Alphabetical range"],
          ],
          m.kind,
        ) +
        `<div class="wide" id="cat-list">${field("codes", "Procedure codes, separated by commas", "text", m.codes?.join(", ") || "", "required maxlength=2600")}</div>
 <div class="wide bl-pair" id="cat-range">${field("from", "First code", "text", m.from || "", "required maxlength=24")}${field("to", "Last code", "text", m.to || "", "required maxlength=24")}</div>` +
        select(
          "period",
          "Limit period",
          [
            ["annual", "Benefit year"],
            ["lifetime", "Lifetime"],
          ],
          g.period || "annual",
        ) +
        check("separate", "Keep outside the general annual maximum", g.separate ? "checked" : "") +
        moneyInput("individual", "Individual maximum ($)", g.individual_cents) +
        moneyInput("family", "Family maximum ($), optional", g.family_cents, false) +
        source() +
        attestation(),
      (d) => {
        const matcher =
          d.kind === "codes"
            ? { kind: d.kind, codes: d.codes.split(",").map((x) => x.trim()) }
            : { kind: d.kind, from: d.from, to: d.to };
        groups[i == null ? groups.length : +i] = {
          name: d.name,
          matcher,
          period: d.period,
          separate: !!d.separate,
          individual_cents: cents(d.individual),
          family_cents: d.family ? cents(d.family) : null,
        };
        return submit(d.source, groups);
      },
      "Save maximum",
      true,
    );
    const input = $("#fields [name=kind]");
    input.onchange = () => {
      for (const [name, kind] of [
        ["cat-list", "codes"],
        ["cat-range", "range"],
      ]) {
        const box = document.getElementById(name);
        box.hidden = kind !== input.value;
        box.querySelectorAll("input").forEach((el) => (el.disabled = box.hidden));
      }
    };
    input.onchange();
  });
  let review = null;
  function checkNow() {
    const s = review?.();
    if (!s) throw Error("Review the enrollment and date first.");
    return s;
  }
  function flags(s) {
    const list = [];
    if (s.review_external)
      list.push(
        "The separate maximums changed. Review and record the general outside amount again for the affected enrollment or family member.",
      );
    for (const g of s.categories || []) {
      if (g.unknown) list.push(`${g.name} · Check paid line amounts and subscription details.`);
      if (g.unpriced)
        list.push(
          `${g.name} · Assign pending claim estimates to services or exclude pending claims.`,
        );
    }
    return list;
  }
  const events = (s, g) =>
    related("category_usage")
      .filter(
        (v) =>
          v.enrollment_id === s.enrollment_id &&
          v.category_key === g.key &&
          v.from === g.from &&
          v.through === g.through &&
          v.coverage_key === s.member_key,
      )
      .reverse();
  function detail(g, s) {
    const series = events(s, g);
    const amounts = (v) =>
      `<td>${money(v.max_cents)}</td><td>${money(v.outside_cents)}</td><td>${money(v.paid_cents)}</td><td>${money(v.pending_cents)}</td><td>${money(v.available_cents)}</td>`;
    const history = series
      .map(
        (x) =>
          `<div class="work-event"><b>${money(x.amount_cents)}</b> · ${esc(stamp(x))}<p>${esc(x.source)}</p></div>`,
      )
      .join("");
    return `<section class="cat-pool"><div class="by-rule"><div><b>${esc(title(g))}</b><p>${esc(codeLabel(g.matcher))}</p></div>
 <span><small>Remaining ${money(g.remaining_cents)}</small><b>${money(g.available_cents)} after pending</b></span>
 ${writable() ? b("Record category usage", "cat-usage:" + g.key) : ""}</div><div class="prj-scroll"><table class="by-table">
 <thead><tr><th>Scope</th><th>Maximum</th><th>Outside</th><th>Paid</th><th>Pending</th><th>After pending</th></tr></thead>
 <tbody><tr><td>Individual</td>${amounts(g.individual)}</tr>${g.family ? `<tr><td>Family</td>${amounts(g.family)}</tr>` : ""}</tbody></table></div>
 ${history ? `<details class="work-details"><summary>Outside history (${series.length})</summary>${history}</details>` : ""}</section>`;
  }
  function display(s, currentReview) {
    review = currentReview;
    if (!s.categories?.length) return "";
    const past = related("category_usage").filter(
      (x) =>
        x.enrollment_id === s.enrollment_id &&
        !s.categories.some(
          (g) =>
            x.category_key === g.key &&
            x.from === g.from &&
            x.through === g.through &&
            x.coverage_key === s.member_key,
        ),
    );
    const excluded = past.length
      ? `<details class="work-details"><summary>Earlier categories or periods excluded (${past.length})</summary>${past.map((x) => `<div class="work-event"><b>${esc(x.name)} · ${money(x.amount_cents)}</b> · ${esc(x.from ? x.from + " – " + x.through : "Lifetime")} · ${esc(stamp(x))}<p>${esc(x.source)}</p></div>`).join("")}</details>`
      : "";
    return panel(
      "Service category balances",
      `<div class="body">${notice("For a shared maximum, the smaller remaining amount applies. Categories within the general maximum are also limited by the overall annual balance.")}${s.categories.map((g) => detail(g, s)).join("")}${excluded}</div>`,
    );
  }
  const body = (s) => ({
    enrollment_id: s.enrollment_id,
    patient_id: s.patient_id,
    service_date: s.service_date,
    digest: s.digest,
    confirm: true,
    request_id: requestId(),
  });
  action("cat-usage", (key) => {
    const s = checkNow(),
      g = s.categories.find((x) => x.key === key);
    if (!g) throw Error("Choose a current category.");
    const context = body(s);
    dialog(
      "Record category usage",
      note(
        `${s.patient_name} · ${title(g)} · ${g.from ? g.from + " – " + g.through : "All known years"}`,
      ) +
        note(
          `Enter the total from other practices for this enrollment. Exclude claims already here. This replaces the previous amount for this category. ${g.separate ? "Keep these dollars out of general annual usage." : "Include the current year's portion in general annual usage as well."}`,
        ) +
        moneyInput("used", "Outside category payments ($)", g.entry?.amount_cents) +
        source() +
        confirm("I checked this enrollment, category and period."),
      (d) =>
        api("benefits/usage", {
          ...context,
          category_key: key,
          amount_cents: cents(d.used),
          source: d.source,
        }),
      "Save usage",
    );
  });
  function claim(x, s) {
    const entries = related("category_allocations")
      .filter((r) => r.claim_id === x.id)
      .reverse();
    const history = entries
      .map(
        (v) =>
          `<div class="work-event"><b>Reserve #${v.reserve_id}</b> · ${esc(stamp(v))}<p>${v.lines.map((l) => `Service #${l.procedure_id} · ${money(l.amount_cents)}`).join(" / ")}</p><small>${esc(v.source)}</small></div>`,
      )
      .join("");
    return `<div class="cat-claim">${x.uncertain_categories ? notice(x.pending ? "Estimate needs an allocation across services." : "Check the payment breakdown and subscription.") : x.separate_cents > 0 ? `<p>General ${money(x.general_cents)} · Separate ${money(x.separate_cents)}</p>` : ""}${x.pending && x.reserve_id && x.mixed && x.enrollment_id === s.enrollment_id && writable() ? b(x.allocation_id ? "Revise allocation" : "Assign estimate", "cat-assign:" + x.id) : ""}${history ? `<details class="work-details"><summary>Allocation history (${entries.length})</summary>${history}</details>` : ""}</div>`;
  }
  action("cat-assign", (id) => {
    const s = checkNow(),
      x = s.claims.find((v) => v.id === +id),
      claim = byId("claims", id),
      v = byId("category_allocations", x?.allocation_id);
    if (
      !claim ||
      claim.patient_id !== s.patient_id ||
      claim.enrollment_id !== s.enrollment_id ||
      !x?.reserve_id ||
      !x.mixed
    )
      throw Error("Review this claim’s pending amount.");
    const ctx = body(s),
      rows = claim.lines;
    dialog(
      "Assign estimated payment",
      note(
        `${s.patient_name} · Claim #${id}. Allocate ${money(x.used_cents)} exactly across these services. Assign zero to a service without an anticipated payment. This records planning amounts only.`,
      ) +
        rows
          .map((l, i) =>
            moneyInput(
              "line" + i,
              esc(`${l.code} · Service #${l.procedure_id} · ${money(l.fee_cents)} fee ($)`),
              v?.lines?.find((r) => r.procedure_id === l.procedure_id)?.amount_cents,
            ),
          )
          .join("") +
        `<div id="cat-remainder" class="wide work-note" role="status"></div>` +
        source() +
        confirm("I checked the split and the total against this pending estimate."),
      (d) =>
        api("benefits/split", {
          ...ctx,
          claim_id: +id,
          source: d.source,
          lines: rows.map((l, i) => ({
            procedure_id: l.procedure_id,
            amount_cents: cents(d["line" + i]),
          })),
        }),
      "Save allocation",
      true,
    );
    const total = $("#cat-remainder");
    function refresh() {
      const error = $("#form-error");
      if (
        error.textContent.includes("must add up") ||
        error.textContent.includes("exceeding a fee")
      )
        error.textContent = "";
      try {
        const left =
          x.used_cents -
          rows.reduce((n, l, i) => n + cents($(`#fields [name=line${i}]`).value || "0"), 0);
        total.textContent =
          left === 0
            ? "Full estimate assigned"
            : left > 0
              ? money(left) + " to assign"
              : money(-left) + " over estimate";
      } catch {
        total.textContent = "Check amounts.";
      }
    }
    $("#fields")
      .querySelectorAll("input[type=number]")
      .forEach((input) => (input.oninput = refresh));
    refresh();
  });
  function print(s) {
    if (!s.categories?.length) return "";
    return `<h3>Category limits</h3>${s.categories.map((g) => `<p><b>${esc(title(g))}</b><br>Available before pending ${money(g.remaining_cents)} · After pending ${money(g.available_cents)}</p>`).join("")}<p>General limits may further reduce the amount available. Lifetime amounts use known records. Verify prior usage.</p>`;
  }
  function explanation(l) {
    const g = l.category;
    return g
      ? `<small>${esc(g.name)} · ${g.separate ? "Separate" : "Within annual"} · ${money(g.remaining_cents)} left</small>`
      : "";
  }
  window.enamelCategories = { rules, flags, display, claim, print, explanation };
  window.addEventListener("enamel-logout", () => {
    review = null;
  });
})();

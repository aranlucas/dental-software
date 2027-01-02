"use strict";
(() => {
  const {
    button: b,
    byId: get,
    records: rows,
    role,
    action,
    actions,
    note,
    notice,
    select,
    dialog,
    requestId,
    check,
    confirm,
    facts,
    paper,
    download,
  } = workspace;
  const allowed = () =>
    role("admin", "billing") &&
    !state.my_permissions?.blocked?.some((x) => ["insurance", "eligibility"].includes(x.key));
  const key = "payer_benefit_reviews";
  const show = (n) => (Number.isInteger(n) ? money(n) : "No limit recorded");
  function receipt(q) {
    return rows(key).find((r) => r.inquiry_id === q.id);
  }
  function button(q) {
    if (!allowed() || q?.status !== "reviewed") return "";
    const r = receipt(q);
    if (r) return b("Benefit receipt", `pb-receipt:${r.id}`);
    const response = get("eligibility_replies", q.response_id);
    if (
      response?.selection_version !== 1 ||
      q.events?.at(-1)?.note !== "verified" ||
      !response.benefits.some((x) => ["C", "F"].includes(x.code))
    )
      return "";
    return b("Compare benefits", `pb-open:${q.id}`);
  }
  function queue(x) {
    const q = rows("eligibility_inquiries").findLast(
      (r) =>
        r.status === "reviewed" &&
        r.enrollment_id === x.enrollment_id &&
        r.service_date === x.service_date &&
        (r.verification_id === x.last_review_id || receipt(r)),
    );
    return q && (x.status === "verified" || receipt(q)) ? button(q) : "";
  }
  window.enamelPayerBenefits = { button, queue };
  const network = (r) =>
    [
      r.network === "Y" ? "In network" : "Out of network",
      r.insurance_type,
      r.network_plan || r.plan || "Unlabeled option",
    ]
      .filter(Boolean)
      .join(" · ");
  function amounts(xs, selectable = false) {
    return `<div class="pb-fields">${xs
      .map((x) => {
        const change = x.changed;
        const explanation =
          x.issue ||
          (!change
            ? "Already matches the office record"
            : x.shared
              ? "Shared plan term"
              : `Payer total ${show(x.annual_cents)} less ${show(x.remaining_cents)} remaining and ${show(x.accounted_cents)} already accounted for`);
        const source = [x.annual_line, x.remaining_line].filter(Boolean).join(" and ");
        const label =
          selectable && change ? check("pb_" + x.key, x.label) : `<strong>${esc(x.label)}</strong>`;
        return `<div class="pb-field ${change ? "" : "pb-fixed"}">${label}<div class="pb-amount">${esc(show(x.before_cents))}${x.issue ? "" : ` <span aria-label="to">→</span> <b>${esc(show(x.after_cents))}</b>`}</div><small>${esc(explanation)}${source ? " · EB " + esc(source) : ""}${x.requires ? " · Select the matching annual amount above." : ""}</small></div>`;
      })
      .join("")}</div>`;
  }
  const details = (group) =>
    `<details class="pb-evidence"><summary>Source benefit lines · ${group.lines.length}</summary>${table(
      ["Line", "Benefit", "Period", "Amount", "Details"],
      group.lines.map(({ index, eb }) =>
        row([
          String(index),
          esc(`${eb.level} · ${eb.code === "F" ? "Limit" : "Deductible"}`),
          esc({ 23: "Calendar year", 29: "Remaining" }[eb.period] || eb.period || "—"),
          eb.amount_cents == null ? "—" : esc(money(eb.amount_cents)),
          esc(
            [
              ...eb.notes,
              ...eb.dates.map((d) => `${d.from || "—"} to ${d.to || "—"}`),
              eb.qualified ? "Additional qualifier" : "",
              eb.quantity ? `${eb.quantity} ${eb.quantity_kind}` : "",
            ]
              .filter(Boolean)
              .join(" · ") || "—",
          ),
        ]),
      ),
    )}</details>`;
  function changes(r) {
    const shared = `This changes a shared plan with ${r.impact.patients} patient(s), ${r.impact.enrollments} enrollment(s) and ${r.impact.claims} claim(s) on file. Review eligibility and estimates again. Existing claims stay unchanged.`;
    return `${amounts(r.changes)}${r.shared ? notice(shared) : ""}${r.usage ? notice("This replaces the selected outside figures for this member and benefit year. Recorded payments and the ledger stay unchanged.") : ""}${r.usage && r.category_review ? notice("Review the new usage by category after saving.") : ""}`;
  }
  function confirmations(view) {
    return `<h3>Review selected benefits</h3>${changes(view)}
      ${check("network_checked", "I checked the payer, network, option, benefit year and source lines.", "required")}
      ${view.shared ? check("shared_checked", "I approve these changes for all patients on this shared plan.", "required") : ""}
      ${view.usage ? check("usage_checked", "I checked existing claims and confirmed usage outside this enrollment.", "required") : ""}
      ${view.decrease ? check("decrease_checked", "I reviewed the decrease from the current record.", "required") : ""}
      ${confirm("Sign and publish only the selected amounts.")}`;
  }
  let serial = 0;
  window.addEventListener("enamel-logout", () => serial++);
  action("pb-open", async (id) => {
    const q = get("eligibility_inquiries", id);
    if (!q || !allowed()) return;
    const epoch = window.enamelSessionEpoch,
      host = $(".elig-page"),
      version = ++serial,
      context = patientId;
    const v = await api("benefits/271/check", { patient_id: q.patient_id, inquiry_id: q.id });
    if (
      !host?.isConnected ||
      epoch !== window.enamelSessionEpoch ||
      version !== serial ||
      $("#dialog").open ||
      patientId !== context
    )
      return;
    const choices = [["", "Choose network and option"], ...v.groups.map((g) => [g.id, network(g)])];
    const info = `<div class="wide">${facts({ Patient: `${v.patient} · #${v.patient_id}`, Plan: `${v.carrier} · ${v.plan}`, Service: v.service_date, "Payer date": v.received_on, "Benefit year": `${v.from} to ${v.through}`, Source: `Test 271 #${v.response_id}` })}</div>`;
    const help = v.manual.length
      ? note(
          `Review EB ${v.manual.join(", ")} manually. These lines do not specify a single dental service, level and supported network.`,
        )
      : "";
    if (!v.groups.length)
      return dialog(
        "Compare payer benefits",
        info +
          help +
          note("No comparable calendar-year dental amounts. Review the full response in Details."),
        () => ({ skipReload: true }),
        "Done",
        true,
      );
    const request_id = requestId();
    let reviewed = null,
      revision = 0;
    dialog(
      "Compare payer benefits",
      info +
        note(
          "Select one network. Review other limitations and notes in Details. Only checked changes will be applied. A test eligibility response does not guarantee payment.",
        ) +
        v.notes.map(note).join("") +
        help +
        `<div class="wide" id="pb-choices">${select("group_id", "Network and plan option", choices, "", "required")}
      <div id="pb-offers"></div><div id="pb-manage" hidden>
      ${field("reason", "Review reason", "text", "", "required maxlength=400")}
      ${actions(b("Preview selected amounts", "pb-preview"))}</div></div>
      <div id="pb-results" class="wide" aria-live="polite"></div>`,
      (data) => {
        if (!reviewed) throw Error("Compare and preview the selected changes first.");
        return api("benefits/271/record", {
          draft: reviewed.draft,
          stamp: reviewed.result.stamp,
          request_id,
          network_checked: !!data.network_checked,
          shared_checked: !!data.shared_checked,
          usage_checked: !!data.usage_checked,
          decrease_checked: !!data.decrease_checked,
          confirm: !!data.confirm,
        });
      },
      "Publish selected benefits",
      true,
    );
    const form = $("#form"),
      input = form.elements,
      groupSelect = input.group_id,
      confirmationsBox = $("#pb-results"),
      source = $("#pb-choices"),
      submit = $("#form button[type=submit]");
    function reset() {
      revision++;
      confirmationsBox.replaceChildren();
      reviewed = null;
      submit.disabled = true;
      $("#form-error").textContent = "";
    }
    reset();
    $("#dialog").addEventListener(
      "close",
      () => {
        if (!$("#dialog").open) submit.disabled = false;
      },
      { once: true },
    );
    const currentGroup = () => v.groups.find((g) => g.id === Number(groupSelect.value));
    source.addEventListener("input", reset);
    groupSelect.addEventListener("change", () => {
      reset();
      const group = currentGroup();
      input.reason.value = "";
      const available = group?.fields.some((x) => x.changed);
      $("#pb-manage").hidden = !available;
      $("#pb-offers").innerHTML = group
        ? details(group) +
          amounts(group.fields, true) +
          (available ? "" : notice("There are no supported changes for this option."))
        : "";
    });
    // Keep a late result from another comparison out of a reopened dialog.
    source.querySelector("[data-work='pb-preview']").addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const group = currentGroup();
      if (!group) return;
      reset();
      const marker = revision;
      const live = () =>
        source.isConnected &&
        $("#dialog").open &&
        marker === revision &&
        epoch === window.enamelSessionEpoch &&
        version === serial;
      const fields = group.fields.filter((x) => input["pb_" + x.key]?.checked).map((x) => x.key);
      const draft = {
        patient_id: v.patient_id,
        inquiry_id: q.id,
        stamp: v.stamp,
        group_id: group.id,
        fields,
        reason: input.reason.value,
      };
      try {
        if (!fields.length) throw Error("Select at least one changed amount.");
        if (!draft.reason.trim()) throw Error("Enter a review reason.");
        confirmationsBox.textContent = "Comparing the current amounts…";
        const result = await api("benefits/271/preview", draft);
        if (!live()) return;
        reviewed = { draft, result };
        submit.disabled = false;
        confirmationsBox.innerHTML = confirmations(result);
        confirmationsBox.scrollIntoView({ block: "start" });
      } catch (error) {
        if (live()) {
          confirmationsBox.textContent = "";
          $("#form-error").textContent = error.message;
        }
      }
    });
  });
  action("pb-receipt", (id) => {
    const r = get(key, id);
    if (!r || !allowed()) return;
    const q = get("eligibility_inquiries", r.inquiry_id);
    paper(
      "Benefit review",
      `<article class="elig-report"><h2>Reviewed payer benefits</h2>${facts({
        Patient: `${q.name} · #${r.patient_id}`,
        Plan: `${r.carrier} · ${r.plan}`,
        Network: network({ ...r, plan: r.network_plan }),
        Source: `Test 271 #${r.response_id} · ${r.received_on}`,
        Service: r.service_date,
        "Benefit year": `${r.from} to ${r.through}`,
        Reviewer: r.recorded_by.name,
        Signed: new Date(r.created_at).toLocaleString(),
      })}<p>${esc(r.reason)}</p>${changes(r)}
   <p>${esc([r.published.terms_id ? "Plan change #" + r.published.terms_id : "", r.published.calendar_id ? "Calendar #" + r.published.calendar_id : "", r.published.usage_id ? "Outside usage #" + r.published.usage_id : ""].filter(Boolean).join(" · "))}</p></article>`,
      b("Export receipt", "pb-copy:" + r.id),
    );
  });
  action("pb-copy", (id) => {
    const r = get(key, id);
    if (!r || !allowed()) return;
    return download("benefit-review-" + r.id, r);
  });
})();

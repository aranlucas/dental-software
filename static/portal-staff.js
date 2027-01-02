"use strict";
(() => {
  const { role, action, button: b, dialog, section, notice, go } = workspace;
  const access = () => role("admin", "clinician", "receptionist");
  const forms = () =>
    related("patient_forms").filter(
      (f) =>
        f.status === "draft" &&
        !f.correction &&
        !f.prefill &&
        !Object.keys(f.answers || {}).length &&
        ["consent", "intake"].includes(f.template_snapshot.kind),
    );
  const composer = () => role("admin", "clinician", "billing", "receptionist");
  const passWindow = document.createElement("dialog");
  passWindow.id = "portal-pass-dialog";
  passWindow.setAttribute("aria-labelledby", "pass-heading");
  document.body.append(passWindow);
  let expiry;
  function conceal() {
    clearTimeout(expiry);
    passWindow.replaceChildren();
    if (passWindow.open) passWindow.close();
  }
  window.addEventListener("enamel-logout", conceal);
  window.addEventListener("pagehide", conceal);
  passWindow.addEventListener("close", conceal);
  const loginScreen = document.querySelector(".auth-card");
  if (loginScreen)
    loginScreen.insertAdjacentHTML(
      "beforeend",
      '<a class="open-kiosk" href="/portal.html">I have a patient pass →</a><a class="open-kiosk" href="/welcome.html">I have a welcome pass →</a><a class="open-kiosk" href="/specialist.html">I have a specialist pass →</a><a class="open-kiosk" href="/survey.html">I have a survey pass →</a>',
    );
  function draw() {
    const p = current();
    if (!p) return notice("Choose a patient in the header to manage local access.");
    const active = ["active", "prospective"].includes(p.status || "active");
    const drafts = forms();
    const share = access()
      ? panel(
          "Local access",
          `<div class="body">
        <p>Each pass works once for ${esc(p.name)}. It expires in 10 minutes. After sign-in the patient has up to 20 minutes to confirm visits, check in, complete assigned forms or message the office.</p>
        ${!active ? notice("This patient is inactive. New passes are unavailable.") : ""}
        <div class="actions">${active ? b("Create patient pass", "make-pass", "") + b("Booking options", "jump:Schedule:" + p.id + ":Patient booking") : ""}${b("Revoke access", "end-pass")}</div></div>`,
        )
      : "";
    const ready = role("admin", "clinician")
      ? panel(
          "Ready to share",
          `<div class="body">${drafts.length ? drafts.map((d) => `<div class="work-line"><b>${esc(d.template_snapshot.title)}</b>${badge(d.template_snapshot.kind)}</div>`).join("") : notice("Create a blank intake or consent draft in Forms to offer it here.")}<p class="muted">Only blank intake and consent forms can be released. Exam forms, corrections and saved answers stay in the chart.</p></div>`,
          b("Open forms", "portal-forms") +
            b("File sharing", "share-page") +
            b("Check uploads", "upload-patient"),
        )
      : "";
    const thread = window.enamelMailbox.patientPage();
    return (
      toolbar(
        "Patient portal",
        esc(p.name) + " · Fictional data only",
        b("All conversations", "conversations-all") +
          b("Refresh", "refresh") +
          (composer() ? b("Write message", "write-portal", "") : ""),
      ) +
      `<div class="portal-staff">${share}${ready}</div>` +
      panel(
        "Shared with this patient",
        `<div class="body"><p class="muted">Messages here appear in the patient portal. Internal contact notes stay in the staff contact log. Replies share one follow-up task. Read markers are personal to your staff account.</p>${thread}</div>`,
      )
    );
  }
  section("Inbox", "Team tasks", "Patient portal", draw);
  section("Patients", "Directory", "Patient portal", draw);
  action("portal-forms", () => go("Forms"));
  action("write-portal", (id) => {
    const p = current();
    const prev = related("communications").find(
      (c) => c.channel === "portal" && c.id === Number(id),
    );
    if (id && !prev) throw Error("Refresh the conversation before replying.");
    const req = workspace.requestId();
    dialog(
      `Message for ${p.name}`,
      (prev
        ? `<div class="wide work-note portal-message"><b>${esc(prev.subject)}</b><p>${esc(prev.body)}</p></div>`
        : field("subject", "Subject", "text", "", "required maxlength=160")) +
        field("message", "Message to patient", "textarea", "", "required maxlength=3000") +
        `<div class="procedure-checks"><label><input type="checkbox" name="publish" required>Share this message with ${esc(p.name)} in the local portal. Include fictional information only.</label></div>`,
      (d) =>
        api("portal/reply", {
          patient_id: p.id,
          ...(prev ? { reply_to: prev.id } : { subject: d.subject }),
          request_id: req,
          body: d.message,
          publish: !!d.publish,
        }),
      "Post to portal",
    );
  });
  action("end-pass", () => {
    const p = current();
    dialog(
      `Revoke access for ${p.name}`,
      `<div class="wide">${notice("Any unused pass or active portal session for this patient will stop working, including representative passes that share their details. Saved authorizations, messages and forms stay on file.")}</div>`,
      async () => api("portal/revoke", { patient_id: p.id }),
      "Revoke now",
    );
  });
  function present(result, p) {
    const welcome = result.welcome === true;
    if (result.feedback) passWindow.innerHTML = window.enamelFeedbackPass(result);
    else if (result.specialist) passWindow.innerHTML = window.enamelSpecialist.display(result);
    else
      passWindow.innerHTML = `<div class="body"><h2 id="pass-heading">${welcome ? "Welcome pass" : "Pass for " + esc(p.name)}</h2><p>Use once before ${esc(new Date(result.expires_at).toLocaleTimeString())}. The pass won’t be shown again.</p>
    <label>${welcome ? "Welcome pass" : "Patient pass"}<input readonly autocomplete="off" value="${esc(result.pass)}"></label><p>${welcome ? esc(result.label) + " · " + (result.count === 1 ? "1 time" : result.count + " times") + " · Reception review required" : result.representatives ? `Representative access · ${result.representatives} ${result.representatives === 1 ? "person" : "people"} · Selected details only` : `${result.collect_insurance ? "Insurance requested · " : ""}${result.allow_uploads ? "File upload enabled · " : ""}${result.share_id ? `File release #${result.share_id} · ` : ""}${result.summary_id ? `Health summary #${result.summary_id} · ` : ""}${result.form_count} forms · ${result.prefill_count ? `${result.prefill_count} with prior answers · ` : ""}${result.instruction_count ? `${result.instruction_count} instruction sheet(s) · ` : ""}${result.decision_id ? `Decision receipt #${result.decision_id} · ` : ""}${result.case_id ? `Case #${result.case_id} · ` : ""} ${result.offer_count} openings${result.contact_review ? " · Contact details" : ""}${result.collect_health ? " · New health history" : ""} · Current balance ${result.show_balance ? "included" : "hidden"}${result.membership_id ? ` · Membership offer #${result.membership_id}` : ""}${result.payment_request_id ? ` · Payment request #${result.payment_request_id}` : ""}${result.payment_plan_id ? ` · Plan #${result.payment_plan_id}` : ""}${result.show_payments ? " · Payment history" : ""}${result.financing_id ? ` · Payment options #${result.financing_id}` : ""}${result.walkout_id ? ` · Visit statement #${result.walkout_id}` : ""}`}</p>
    <p class="muted" id="pass-help" role="status">Copy the pass, sign out, then paste it on the patient sign-in screen. Only use fictional data on this device.</p><div class="actions">${b("Copy pass", "copy-pass", "")}${b("Sign out & open kiosk", welcome ? "open-kiosk:welcome" : "open-kiosk")}${b("Done", "close-pass")}</div></div>`;
    passWindow.showModal();
    passWindow.querySelector("input").select();
    expiry = setTimeout(conceal, Math.max(0, new Date(result.expires_at) - Date.now()));
  }
  window.enamelPresentPass = present;
  action("open-kiosk", async (kind) => {
    conceal();
    await window.enamelLogout();
    location.replace(
      kind === "feedback"
        ? "/survey.html"
        : kind === "specialist"
          ? "/specialist.html"
          : kind === "welcome"
            ? "/welcome.html"
            : "/portal.html",
    );
  });
  action("copy-pass", async () => {
    const input = passWindow.querySelector("input"),
      help = passWindow.querySelector("#pass-help");
    input.select();
    try {
      await navigator.clipboard.writeText(input.value);
      help.textContent = "Pass copied. It can be used once. Clear your clipboard after signing in.";
    } catch {
      help.textContent = "Press ⌘C or Ctrl+C to copy the selected pass.";
    }
  });
  action("close-pass", conceal);
  action("make-pass", makePass);
  window.enamelPacketPass = (ids, pid) => makePass(ids.join(","), pid);
  action("insurance-pass", () => makePass("", null, "", "", false, 0, true));
  action("upload-pass", () => makePass("", null, "", "", true));
  action("share-pass", (id) => makePass("", null, "", id));

  action("hs-pass", async (id) => {
    const copy = workspace.byId("clinical_summaries", id);
    if (!copy || copy.patient_id !== patientId)
      throw Error("Reopen this summary from the selected chart.");
    await window.enamelSummaries.checked(copy);
    makePass("", null, "", "", false, copy.id);
  });
  function makePass(
    preselect = "",
    target,
    instruction = "",
    share = "",
    upload = false,
    summaryId = 0,
    insurance = false,
  ) {
    if (target && Number(target) !== patientId) {
      if (!patient(Number(target))) throw Error("Refresh the patient roster.");
      go("Forms", "Forms due", Number(target));
    }
    const selected = preselect.split(",").filter(Boolean).map(Number);
    const p = current(),
      drafts = forms(),
      epoch = window.enamelSessionEpoch;

    if (selected.some((id) => !drafts.some((f) => f.id === id)))
      throw Error(
        "One of the requested forms changed. Refresh and review the patient’s outstanding forms.",
      );
    if (share && !window.enamelSharing?.active(share))
      throw Error("Review the current file release before issuing a pass.");
    const prev = related("appointments").at(-1);
    const providers = (state.providers || []).filter((i) => i.active),
      rooms = (state.operatories || []).filter((i) => i.active);
    const place = (key, label, items, found, defaultText) =>
      items.length
        ? workspace.select(
            key,
            label,
            items.map((i) => i.name),
            found,
            "required",
          )
        : field(key, label, "text", found || defaultText, "required maxlength=160");

    const cases = related("treatment_cases").filter((c) =>
      ["presented", "deferred"].includes(c.status),
    );

    const personal = role("admin")
      ? related("walkouts")
          .filter((x) => x.status === "saved" && x.selection.members.length === 1)
          .reverse()
      : [];
    const offerWalkout = personal.length
      ? `<div class="wide">${workspace.select("walkout_id", "Visit statement (optional)", [["", "No visit statement"], ...personal.map((x) => [x.id, `#${x.id} · ${x.snapshot.day} · ${x.snapshot.show_balance ? "Includes balances" : "Day only"}`])])}<small>Shares this personal statement, including any saved balance and patient message. Current account access is separate.</small></div>`
      : "";

    const terms = role("admin")
      ? related("financing_offers")
          .filter(
            (x) =>
              x.status === "offered" &&
              !x.snapshot.guarantor_id &&
              x.snapshot.valid_through >= localDate(),
          )
          .reverse()
      : [];
    const offerFinancing = terms.length
      ? `<div class="wide">${workspace.select("financing_id", "Payment options (optional)", [["", "No payment terms"], ...terms.map((x) => [x.id, `#${x.id} · ${x.snapshot.title} · ${money(x.snapshot.principal_cents)}`])])}<small>Release these terms for a personal signature. This does not share account activity or record a payment.</small></div>`
      : "";

    const selfPay = role("admin") && (!p.guarantor_id || p.guarantor_id === p.id);

    const clubs = selfPay
      ? related("membership_offers").filter(
          (r) =>
            r.status === "offered" &&
            r.snapshot.household.guarantor_id === p.id &&
            r.selection.member_ids.length === 1 &&
            r.snapshot.valid_through >= localDate(),
        )
      : [];
    const membership = clubs.length
      ? `<div class="wide">${workspace.select("membership_id", "Membership offer (optional)", [["", "No membership offer"], ...clubs.map((r) => [r.id, `#${r.id} · ${r.snapshot.name} · ${money(r.snapshot.household.price_cents)} · through ${r.snapshot.valid_through}`])])}<small>Share personal terms for a decision. Use a signed paper copy for household agreements.</small></div>`
      : "";
    const dueRequests = selfPay
      ? related("payment_requests").filter(
          (r) => r.status === "offered" && r.snapshot.expires_on >= localDate(),
        )
      : [];
    const paymentRequest = dueRequests.length
      ? `<div class="wide">${workspace.select("payment_request_id", "Payment request (optional)", [["", "No payment request"], ...dueRequests.map((x) => [x.id, `#${x.id} · ${x.snapshot.purpose === "deposit" ? "Visit deposit" : "Account payment"} · ${money(x.snapshot.amount_cents)} · through ${x.snapshot.expires_on}`])])}<small>Share the requested amount for an outside payment report. Staff must verify any reported payment.</small></div>`
      : "";
    const activePlans = selfPay
      ? related("payment_plans")
          .filter((x) => x.status === "active" && x.guarantor_at_start === p.id)
          .reverse()
      : [];
    const offerPlan = activePlans.length
      ? `<div class="wide">${workspace.select("payment_plan_id", "Active payment plan (optional)", [["", "No payment plan"], ...activePlans.map((x) => [x.id, `#${x.id} · ${x.title} · ${money(x.principal_cents)} principal`])])}<small>Share the selected installment schedule and current plan amounts. The account balance and payments are separate choices.</small></div>`
      : "";
    const offerHistory = selfPay
      ? '<label><input type="checkbox" name="payments">Include up to 50 payments, insurance payments and refunds for this patient</label>'
      : "";
    const sheets = role("admin", "clinician")
      ? related("aftercare_letters")
          .filter((x) => x.status === "signed" && x.patient_name === p.name)
          .reverse()
      : [];
    if (instruction && !sheets.some((x) => x.id === Number(instruction)))
      throw Error("Review the latest signed instructions before sharing.");

    const summaries = role("admin", "clinician")
      ? window.enamelSummaries.signed().slice().reverse()
      : [];
    const option = summaries.length
      ? `<div class="wide hs-offer">${workspace.select("summary_id", "Health summary (optional)", [["", "No summary"], ...summaries.map((s) => [s.id, `${s.title} · ${s.service_date} · #${s.id}`])], summaryId || "")}<div id="hs-offer-body"></div></div>`
      : "";
    const chosen = (id) => summaries.find((s) => s.id === Number(id));
    function reviewSummary() {
      const s = chosen($("#fields [name=summary_id]").value);
      const box = $("#hs-offer-body");
      box.innerHTML = s
        ? `<details open><summary>Review the patient copy</summary><div class="hs-print-area">${window.enamelSummaryDocument.render({ document: s.document, author: s.provider, signed_at: s.created_at })}</div></details>
         ${workspace.check("summary_print", "Offer printing on a private device")}
         ${workspace.check("summary_confirm", "I verified the patient and this signed summary for personal access.", "required")}`
        : "";
    }
    const summaryInput = (d) => {
      if (!d.summary_id) return null;
      const s = chosen(d.summary_id);
      if (!s || !d.summary_confirm) throw Error("Review the selected summary and patient first.");
      return {
        id: s.id,
        source_digest: s.source_digest,
        verified: true,
        allow_print: !!d.summary_print,
      };
    };
    const offerInstructions = sheets.length
      ? `<div class="wide"><b>Patient instructions</b><p class="muted">Share up to ten signed handouts. Internal notes stay in the chart.</p><div class="procedure-checks">${sheets.map((x) => workspace.check(`sheet_${x.id}`, `${x.title} · ${x.language} · ${x.service_date} · #${x.id}`, Number(instruction) === x.id ? "checked" : "")).join("")}</div></div>`
      : "";

    const receipts = role("admin", "clinician")
      ? related("treatment_decisions")
          .filter((d) => d.signer_role === "patient")
          .reverse()
      : [];
    const receipt = receipts.length
      ? `<div class="wide">${workspace.select("decision_id", "Personal decision receipt (optional)", [["", "No receipt"], ...receipts.map((d) => [d.id, `${d.title} · ${d.status} · #${d.id}`])])}<small>Shows the patient’s recorded choice and the selected option’s costs. The signature drawing and practice review stay in the chart.</small></div>`
      : "";
    const offerCase =
      cases.length && role("admin", "clinician")
        ? `<div class="wide">${workspace.select("case_id", "Treatment decision (optional)", [["", "No case shared"], ...cases.map((c) => [c.id, `${c.name} · #${c.id}`])])}<small>Releases the selected options, procedure descriptions and cost estimates for the patient’s decision. Staff notes stay private.</small></div>`
        : "";
    const languages = new Map(
      drafts.map((d) => [
        d.id,
        window.enamelTranslations
          .active(d.template_snapshot.id)
          .sort((a, b) => (a.language < b.language ? -1 : a.language > b.language ? 1 : 0)),
      ]),
    );
    const choices = drafts
      .map(
        (d) =>
          `<label><input type="checkbox" name="release_${d.id}" ${selected.includes(d.id) ? "checked" : ""}>${esc(d.template_snapshot.title)} · #${d.id}${
            languages.get(d.id).length
              ? " · Original + " +
                esc(
                  languages
                    .get(d.id)
                    .map((x) => window.enamelTranslations.tag(x))
                    .join(", "),
                )
              : ""
          }${d.consent ? " · " + esc(d.consent.services.map((p) => window.enamelConsentDocument.line(p)).join(", ")) : ""}</label>`,
      )
      .join("");
    let grants;
    dialog(
      `Patient pass · ${p.name}`,
      `<div class="wide">${notice("This replaces any prior pass or active session for this patient. Visits and the portal conversation are always included.")}</div>` +
        offerCase +
        receipt +
        offerWalkout +
        offerFinancing +
        offerPlan +
        paymentRequest +
        membership +
        option +
        offerInstructions +
        (window.enamelSharing?.options(share) || "") +
        `<div class="wide">${workspace.check("collect_insurance", "Request primary and secondary dental insurance for billing review", insurance ? "checked" : "")}</div>` +
        (role("admin", "clinician")
          ? `<div class="wide">${workspace.check("allow_uploads", "Allow this patient to submit up to five files for staff review", upload ? "checked" : "")}</div>`
          : "") +
        `<div class="procedure-checks"><label><input type="checkbox" name="contact_review">Share current contact details for a patient update</label>${role("admin", "clinician") ? '<label><input type="checkbox" name="collect_health">Collect health history for clinical review</label>' : ""}</div>` +
        `<div class="procedure-checks">${choices}${choices ? `<label><input type="checkbox" name="allow_form_print" disabled>Offer printing of forms signed on this pass · private device only</label>` : ""}${offerHistory}${role("admin") ? '<label><input type="checkbox" name="balance">Include current balance, recent activity and three latest statements</label>' : ""}<label><input type="checkbox" name="booking">Offer appointment times</label></div>` +
        `<div class="patient-field-grid wide" id="offer-details" hidden>${field("start", "First opening", "datetime-local", dayOffset(localDate(), 1) + "T09:00", "required")}${field("reason", "Visit label", "text", "Dental visit", "required maxlength=140")}${place("provider", "Provider", providers, prev?.provider, "Dr. Morgan")}${place("operatory", "Operatory", rooms, prev?.operatory, "Room 1")}${field("duration", "Minutes per visit", "number", 30, "required min=15 max=180 step=5")}${field("count", "Consecutive openings", "number", 2, "required min=1 max=12")}<p class="wide muted">Offer up to 12 consecutive times on one day. All times must be available. The patient may book one of them. Offering a time does not reserve it.</p></div>`,
      async (d) => {
        const formIds = drafts.filter((f) => d[`release_${f.id}`]).map((f) => f.id);
        const issued = await api("portal/issue", {
          patient_id: p.id,
          intake_prefills: grants(),
          form_ids: formIds,
          form_languages: Object.fromEntries(
            formIds.map((id) => [id, languages.get(id).map((x) => x.id)]),
          ),
          allow_form_print: !!d.allow_form_print,
          show_balance: !!d.balance,
          show_payments: !!d.payments,
          payment_plan_id: Number(d.payment_plan_id) || null,
          membership_id: Number(d.membership_id) || null,
          payment_request_id: Number(d.payment_request_id) || null,
          share_id: Number(d.share_id) || null,
          allow_uploads: !!d.allow_uploads,
          collect_insurance: !!d.collect_insurance,
          summary: summaryInput(d),
          instruction_ids: sheets.filter((x) => d[`sheet_${x.id}`]).map((x) => x.id),
          walkout_id: Number(d.walkout_id) || null,
          financing_id: Number(d.financing_id) || null,
          contact_review: !!d.contact_review,
          collect_health: !!d.collect_health,
          decision_id: Number(d.decision_id) || null,
          case_id: Number(d.case_id) || null,
          case_revision: cases.find((c) => c.id === Number(d.case_id))?.revision ?? null,
          offer: d.booking
            ? {
                start: d.start,
                reason: d.reason,
                provider: d.provider,
                operatory: d.operatory,
                duration: Number(d.duration),
                count: Number(d.count),
              }
            : null,
        });
        if (epoch === window.enamelSessionEpoch && patientId === p.id) {
          $("#dialog").close();
          present(issued, p);
          if (issued.summary_id) await load();
        }
        return { skipReload: true };
      },
      "Issue one-time pass",
      true,
    );

    grants = window.enamelIntakePrefill.grantControls(drafts);
    if (choices) {
      const print = $("#fields [name=allow_form_print]");
      const forms = Array.from(document.querySelectorAll('#fields [name^="release_"]'));
      function enablePrint() {
        print.checked = false;
        print.disabled = !forms.some((box) => box.checked);
      }
      for (const box of forms) box.addEventListener("change", enablePrint);
      enablePrint();
    }
    if (option) {
      $("#fields [name=summary_id]").addEventListener("change", reviewSummary);
      reviewSummary();
    }
    const booking = $("#fields [name=booking]"),
      details = $("#offer-details");
    function toggle() {
      details.hidden = !booking.checked;
      for (const control of details.querySelectorAll("input, select"))
        control.disabled = !booking.checked;
    }
    booking.addEventListener("change", toggle);
    toggle();
  }
})();

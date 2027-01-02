"use strict";
window.enamelPortalInsurance = (() => {
  const label = (n) => (n === 1 ? "Primary" : "Secondary");
  function panel(view, button) {
    const request = view.insurance_request;
    if (!request) return "";
    if (request.stale)
      return `<section><h2>Dental coverage</h2><p>Ask the office for a new pass to report insurance after a change to your details.</p></section>`;
    const intro = `<div class="mini">Insurance</div><h2>Dental coverage</h2><p>Report a plan you want the office to review. The team will check eligibility separately. Leave out payment card information.</p>`;
    const cards =
      view.uploads?.available && request.slots.some((slot) => !slot.sent)
        ? `<p>To include a card, upload it first using <b>Insurance card</b> as the file type. For separate photos, upload each side once. Use fictional documents only.</p>${button("Upload a card first", "coverage-upload")}`
        : "";
    return `<section id="insurance-request">${intro}${cards}${request.slots.map((slot) => `<div class="line"><h3>${label(slot.priority)} dental plan</h3>${slot.sent ? "<span>Received for review</span>" : button(`Report ${label(slot.priority).toLowerCase()} plan`, `coverage-add:${slot.priority}`)}</div>`).join("")}</section>`;
  }
  function open(view, priority, { ask, save, html, signature, signerEvents }) {
    if (!view.insurance_request?.slots?.some((r) => r.priority === priority && !r.sent)) return;
    const id = Array.from(crypto.getRandomValues(new Uint8Array(16)), (x) =>
      x.toString(16).padStart(2, "0"),
    ).join("");
    const files = (view.uploads?.items || [])
      .map((u, index) => ({ ...u, slot: index + 1 }))
      .filter((u) => u.kind === "insurance" && u.status !== "declined");
    const options = files
      .map((f) => `<option value="${f.slot}">${f.slot} · ${html(f.title)}</option>`)
      .join("");
    const cards = files.length
      ? `<hr><h3>Uploaded card (optional)</h3>
        <label>Front or complete card<select name="front_slot"><option value="">No file</option>${options}</select></label>
        <label>Back of card<select name="back_slot" disabled><option value="">No separate back</option>${options}</select></label>`
      : "";
    const input = (name, title, size = 140, required = false) =>
      `<label>${title}<input type="text" name="${name}" autocomplete="off" maxlength="${size}" ${required ? "required" : ""}></label>`;
    ask(
      label(priority) + " dental plan",
      `<div id="coverage-fields"><p>For ${html(view.name)}. Use fictional details only. Leave optional fields empty if you are unsure.</p>` +
        input("carrier", "Insurance carrier", 140, true) +
        input("member_id", "Subscriber or member ID", 100, true) +
        input("group_number", "Group number (optional)", 60) +
        input("plan_name", "Plan name (optional)") +
        input("employer", "Employer (optional)") +
        `<label>Your relationship to the subscriber<select name="coverage_relationship" required><option value="">Choose relationship</option><option value="self">Self</option><option value="spouse">Spouse</option><option value="child">Child</option><option value="other">Other</option></select></label>
         <div id="coverage-subscriber" hidden>${input("subscriber_name", "Subscriber full name", 150, true)}<label>Subscriber birth date (optional)<input type="date" name="subscriber_dob"></label></div>
         <label>Coverage start (optional)<input type="date" name="effective_date"></label><label>Last day covered (optional)<input type="date" name="end_date"></label>` +
        cards +
        signature() +
        "</div>",
      "Submit plan for review",
      (d) =>
        save(
          {
            action: "coverage_submission",
            priority,
            values: {
              carrier: d.carrier,
              member_id: d.member_id,
              group_number: d.group_number,
              plan_name: d.plan_name,
              employer: d.employer,
              relationship: d.coverage_relationship,
              subscriber_name: d.subscriber_name || "",
              subscriber_dob: d.subscriber_dob || "",
              effective_date: d.effective_date,
              end_date: d.end_date,
            },
            front_slot: Number(d.front_slot) || null,
            back_slot: Number(d.back_slot) || null,
            signer: d.signer,
            signer_role: d.signer_role,
            relationship: d.relationship || "",
            attest: !!d.attest,
            request_id: id,
          },
          "Your dental plan was sent for office review.",
        ),
    );
    signerEvents();
    const form = document.querySelector("#details"),
      inputs = form.elements,
      relationship = inputs.coverage_relationship;
    function subscriber() {
      const hide = !relationship.value || relationship.value === "self";
      const group = document.querySelector("#coverage-subscriber");
      group.hidden = hide;
      for (const input of group.querySelectorAll("input")) {
        input.disabled = hide;
        if (hide) input.value = "";
      }
    }
    subscriber();
    relationship.addEventListener("change", subscriber);
    if (inputs.front_slot)
      inputs.front_slot.addEventListener("change", () => {
        const back = inputs.back_slot;
        back.value = "";
        back.disabled = !inputs.front_slot.value;
        for (const o of back.options) o.disabled = !!o.value && o.value === inputs.front_slot.value;
      });
    document.querySelector("#coverage-fields").oninput = (event) => {
      if (event.target !== inputs.attest) inputs.attest.checked = false;
    };
  }
  return { panel, open };
})();

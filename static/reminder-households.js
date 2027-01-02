"use strict";
(() => {
  const {
    records,
    byId: get,
    check,
    actions,
    button: b,
    dialog,
    action,
    notice,
    paper,
    download,
    requestId,
    confirm,
  } = workspace;
  const keys = ["email", "text"];
  const address = (p, key) =>
    (key === "text" ? p?.mobile_phone?.trim() || p?.phone?.trim() : p?.email?.trim()) || "";
  const valid = (r) =>
    r.status === "active" && r.starts_on <= localDate() && (!r.ends_on || r.ends_on >= localDate());
  const name = (key) => (key === "email" ? "Email" : "Text");
  function form(p, settings) {
    const head = get("patients", p.guarantor_id || p.id);
    const other = head?.id !== p.id;
    const contact = other
      ? records("patient_contacts").find(
          (r) =>
            r.patient_id === p.id &&
            r.relative_id === head?.id &&
            r.name === head?.name &&
            valid(r) &&
            r.permissions.includes("scheduling"),
        )
      : null;
    const prior = settings?.household;
    const destinations = {};
    let problem = "";
    if (
      !head ||
      head.status !== "active" ||
      head.guarantor_id ||
      !["active", "prospective"].includes(p.status)
    )
      problem = "Choose an active household before combining reminders.";
    else if (other && !contact)
      problem =
        "Add the guarantor as a linked contact with scheduling permission in Patients first.";
    else {
      for (const key of keys) {
        if (key === "text" && (p.consent_text !== "yes" || head.consent_text !== "yes")) continue;
        const destination = address(p, key);
        if (
          destination &&
          destination === address(head, key) &&
          (!other || destination === contact[key === "text" ? "phone" : "email"])
        )
          destinations[key] = destination;
      }
      if (!Object.keys(destinations).length)
        problem =
          "Check the shared email or mobile number and current text consent for both patients and the scheduling contact.";
    }
    const html = `<details class="wide work-details rh-settings" ${prior ? "open" : ""}><summary>Combine household reminders (optional)</summary>
       <p>Allow ${esc(p.name)}’s appointment details in a same-day message to ${esc(head?.name || "the guarantor")}. This requires separate permission on each chart, including the guarantor’s. Clear all channels to stop combining.</p>
       ${prior ? `<p>Previously selected · ${esc(prior.channels.map(name).join(", "))} through ${esc(prior.through)}. Check the current details before saving.</p>` : ""}
       ${
         problem
           ? notice(problem)
           : `<div class="rh-options">${Object.entries(destinations)
               .map(([key, addr]) =>
                 check(
                   "rh_" + key,
                   `${name(key)} · ${addr}`,
                   prior?.channels.includes(key) && prior.through >= localDate() ? "checked" : "",
                 ),
               )
               .join("")}</div>
       ${field("rh_through", "Household permission through", "date", prior?.through >= localDate() ? prior.through : "", `min="${localDate()}"`)}
       ${check("rh_confirm", "I confirmed permission to share appointment names and times with this guarantor using the selected contact details.")}`
       }</details>`;
    return {
      html,
      read(d) {
        const channels = keys.filter((k) => d["rh_" + k]);
        if (!channels.length) return null;
        if (!d.rh_through || !d.rh_confirm)
          throw Error("Confirm permission and select its end date for the household reminder.");
        return {
          channels,
          guarantor_id: head.id,
          recipient_name: head.name,
          patient_name: p.name,
          contact_id: contact?.id ?? null,
          destinations: Object.fromEntries(channels.map((k) => [k, destinations[k]])),
          through: d.rh_through,
          confirm: true,
        };
      },
    };
  }
  const available = (i) =>
    !i.blocked &&
    ["email", "text"].includes(i.draft.channel) &&
    ["appointment", "confirmation"].includes(i.draft.event);
  const button = (ready) =>
    ready.filter(available).length > 1 ? b("Combine reminders", "rem-combine") : "";
  const refs = (list) => ({
    items: list.map(({ id, patient_id, revision }) => ({ id, patient_id, revision })),
  });
  let active = null;
  const current = (session) =>
    !!session && session === active && session.live() && $("#work-paper").open;
  const request = (selection) => api("reminders/household/check", selection);
  async function verify(session) {
    if (!current(session)) throw Error("Reopen this group of prepared reminders.");
    const fresh = await request(session.selection);
    if (!current(session) || fresh.digest !== session.output.digest)
      throw Error("These appointments or permissions changed. Review the reminders again.");
  }
  async function preview(list, live) {
    if (list.length < 2 || list.length > 20 || !list.every(available))
      throw Error("Choose 2–20 eligible appointment or confirmation drafts by email or text.");
    const selection = refs(list),
      output = await request(selection);
    if (!live()) return;
    const session = { selection, output, live };
    active = session;
    const html = `<article class="rh-paper"><small>HOUSEHOLD REMINDER · OUTSIDE CONTACT</small><h2>${esc(output.recipient)}</h2><p><b>${name(output.channel)}</b> · ${esc(output.destination)}</p>
       <div class="rh-stats">${output.appointments.length} appointments · ${esc(output.date)} · ${[...output.body].length} characters</div>
       <section lang="${esc(output.language || "")}" dir="auto">${output.subject ? `<h3>${esc(output.subject)}</h3>` : ""}<p class="rem-letter">${esc(output.body)}</p></section>
       <p class="muted">Combined for staff review only. Enamel has not sent this message. Each chart will retain only its own reminder.</p></article>`;
    paper(
      "Combined reminder",
      html,
      actions(b("Export message", "rh-export"), b("Record outside contact", "rh-record")),
      () => verify(session),
    );
    $("#work-paper").addEventListener(
      "close",
      () => {
        if (active === session) active = null;
      },
      { once: true },
    );
  }
  async function recheck() {
    const session = active;
    try {
      await verify(session);
    } catch (error) {
      if (active === session && $("#work-paper").open) $("#work-paper").close();
      throw error;
    }
    return session;
  }
  action("rh-export", async () => {
    const { output: r } = await recheck();
    await download(
      "household-reminder",
      [
        ["Recipient", "Channel", "Destination", "Subject", "Message", "Date", "Appointments"],
        [
          r.recipient,
          r.channel,
          r.destination,
          r.subject || "",
          r.body,
          r.date,
          r.appointments.length,
        ],
      ],
      "csv",
    );
  });
  action("rh-record", async () => {
    const { selection, output: r, live } = await recheck();
    const id = requestId();
    const panel = $("#work-paper");
    panel.addEventListener(
      "close",
      () => {
        if (!live() || panel.open) return;
        dialog(
          "Record combined reminder",
          `<div class="wide"><p><b>${esc(r.recipient)} · ${name(r.channel)}</b><br>${esc(r.destination)}</p>
         <p>${r.appointments.length} appointments · ${esc(r.date)}</p>
         ${r.subject ? `<b dir="auto">${esc(r.subject)}</b>` : ""}<p class="rem-letter rh-review" dir="auto">${esc(r.body)}</p></div>` +
            field("rh_note", "Internal outcome note", "textarea", "", "required maxlength=500") +
            confirm(
              "I contacted this guarantor outside Enamel using the reviewed combined message.",
            ),
          async (data) => {
            if (!live()) throw Error("Reopen the selection and confirm the current appointments.");
            await api("reminders/household/record", {
              selection,
              digest: r.digest,
              note: data.rh_note,
              request_id: id,
              confirm: !!data.confirm,
            });
          },
          "Record contact",
          true,
        );
      },
      { once: true },
    );
    panel.close();
  });
  document.addEventListener("change", (event) => {
    const input = event.target;
    if (!input.closest?.(".rh-settings") || input.name === "rh_confirm") return;
    const consent = $(".rh-settings [name=rh_confirm]");
    if (consent) consent.checked = false;
  });
  window.addEventListener("enamel-logout", () => (active = null));

  function history(item, onlyPatient) {
    const id = item.events?.at(-1)?.household_receipt_id;
    if (!id) return "";
    const log = get("household_reminder_receipts", id);
    if (onlyPatient || !log) return "<p>Combined reminder recorded</p>";
    return `<details class="rh-log"><summary>Household receipt #${esc(id)}</summary>
        <p>${esc(log.date)} · ${esc(name(log.channel))} · ${esc(log.count)} appointments</p>
        <p>Staff outcome · ${esc(log.note)}</p></details>`;
  }
  window.enamelReminderHouseholds = { form, button, preview, history };
})();

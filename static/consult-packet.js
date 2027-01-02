"use strict";
(() => {
  const {
    button: b,
    role,
    action,
    select,
    dialog,
    note,
    notice,
    check,
    confirm,
    paper,
    actions,
    byId: get,
    facts,
    requestId,
  } = workspace;
  const status = {
    prepared: "Approved",
    delivered: "Sent outside",
    received: "Receipt confirmed",
    returned: "Returned",
    withdrawn: "Withdrawn",
  };
  const methods = {
    hand: "Hand delivery",
    post: "Postal service",
    outside_exchange: "Outside exchange",
  };
  const titles = {
    delivered: "Log delivery",
    received: "Confirm receipt",
    returned: "Log return",
    withdrawn: "Withdraw packet",
  };
  const writable = () => role("admin", "clinician");
  const here = () => window.enamelConsults.currentReferral();
  const history = (id) => related("consult_packet_history").filter((v) => v.packet_id === id);
  const key = (x) => ({ packet_id: x.id, patient_id: x.patient_id, digest: x.digest });
  const date = (v) => new Date(v).toLocaleString();
  const latest = (x) => history(x.id).at(-1);
  const active = (r, x) =>
    !window.enamelConsults.ended(r) &&
    x.plan.revision === r.revision &&
    x.through >= localDate() &&
    latest(x)?.status !== "withdrawn";
  const find = (id) => {
    const r = here(),
      x = get("consult_packets", id);
    if (!r || !writable() || x?.referral_id !== r.id || x.patient_id !== patientId)
      throw Error("Refresh to review this referral packet.");
    return x;
  };
  const events = (x) =>
    history(x.id)
      .slice()
      .reverse()
      .map(
        (h) =>
          `<section class="work-event"><b>${esc(status[h.status] || h.status)}</b> ${esc(methods[h.method] || (h.method === "specialist" ? "Specialist pass" : ""))} · ${esc(h.recorded_by.name)} · ${esc(date(h.created_at))}<p>${esc(h.note)}</p></section>`,
      )
      .join("");
  const area = (s) => [s.tooth ? "Tooth " + s.tooth : "", s.surfaces].filter(Boolean).join(" ");
  const stamp = (s) => [s.code, s.description, area(s)].filter(Boolean).join(" · ");
  function letter(l) {
    return `<article class="cr-letter"><small>FICTIONAL RECORD · LOCAL DEMO</small><h2>${esc(l.subject)}</h2>
     <p>${esc(l.dated)} · ${esc(l.direction)} · ${esc(l.specialty)}</p>
     <p>To <b>${esc(l.recipient)}</b> ${esc(l.organization || "")}<br>From <b>${esc(l.sender)}</b> · ${esc(l.callback)}</p>
     <h3>${esc(l.patient.name)}</h3><p>Born ${esc(l.patient.dob || "")} ${esc(l.patient.phone || "")}</p><p class="cr-message">${esc(l.message)}</p>
     ${l.services.length ? `<h3>Referred services</h3><ul>${l.services.map((s) => `<li>${esc(stamp(s))}<br>Requested ${esc(s.requested_on)} · Target ${esc(s.target_date)}${s.performed_on ? `<br>Completed ${esc(s.performed_on)} · ${esc(s.provider)}` : ""}</li>`).join("")}</ul>` : ""}
     ${l.files.length ? `<h3>Attachments</h3><ol>${l.files.map((f) => `<li>${esc(f.title)} · ${esc(f.media_type)} · ${f.byte_count} bytes</li>`).join("")}</ol>` : ""}<p>Reviewed by ${esc(l.reviewer)} · ${esc(l.dated)}</p></article>`;
  }
  function packageCard(r, x) {
    const log = latest(x),
      state = log?.status || "prepared",
      usable = active(r, x),
      can = writable(),
      l = x.letter;
    const button = (k) => b(titles[k], `cr-delivery:${x.id}:${k}`);
    return `<section class="consult-report">
    <b>${esc(l.subject)} · #${x.id}</b><small>For ${esc(l.recipient)} · ${esc(l.reviewer)} · ${esc(l.dated)}</small>
    ${facts({ Status: status[state] || state, Through: x.through, Attachments: l.files.length, "Release basis": x.authority })}
    ${!usable && state !== "withdrawn" ? notice("This packet expired or the referral changed. Review a new packet before sharing.") : ""}
    ${actions(
      can && usable ? b("Print letter", `cr-print:${x.id}`) + b("Save ZIP", `cr-zip:${x.id}`) : "",
      can && usable && ["prepared", "returned"].includes(state) ? button("delivered") : "",
      can && state === "delivered" ? button("received") + button("returned") : "",
      can && state !== "withdrawn" ? button("withdrawn") : "",
    )}
    <small id="cr-progress-${x.id}" aria-live="polite"></small>
    ${window.enamelSpecialist?.staff(r, x, usable) || ""}
    <details><summary>Approved copy and activity</summary>${letter(l)}${events(x)}</details></section>`;
  }
  function card(r) {
    const packets = related("consult_packets")
      .filter((x) => x.referral_id === r.id)
      .reverse();
    return panel(
      "Referral packets",
      `<div class="body">${packets.length ? packets.map((x) => packageCard(r, x)).join("") : notice("Prepare a letter with just the selected services and attachments. Enamel sends no emails.")}</div>`,
      writable() && !window.enamelConsults.ended(r) ? b("Prepare packet", "cr-compose") : "",
    );
  }
  function picks(r) {
    const files = related("documents")
      .filter((d) => ["image/png", "image/jpeg", "application/pdf"].includes(d.media_type))
      .reverse();
    const services = (r.followup?.services || []).filter(
      (s) =>
        !s.result_id ||
        (r.direction === "incoming" &&
          get("referral_reviews", s.result_id)?.detail.result === "completed"),
    );
    return `<section class="wide cr-select"><h3>Optional services</h3>${services.map((s) => check("service_" + s.service_id, `#${s.service_id} · ${stamp(get("referral_reviews", s.service_id).detail)}${s.result_id ? " · Completed" : ""}`)).join("") || "<p>No eligible service requests.</p>"}
    <h3>Optional files</h3><p>Select up to ten files, 20 MiB total. The original bytes can contain private information, including embedded text. Inspect every file. Only the titles entered below appear in the letter.</p>
    ${files.map((d) => `<div class="cr-pick">${check("file_" + d.id, `#${d.id} · ${d.name} · ${d.media_type}`)}<a data-document="${d.id}" data-filename="${esc(d.name)}" href="/api/documents/${d.id}/file">Inspect file</a>${field("title_" + d.id, "Recipient title for file #" + d.id, "text", "", "maxlength=100")}</div>`).join("") || "<p>No PDF, PNG or JPEG files available.</p>"}</section>`;
  }
  function plan(r, d) {
    const files = related("documents")
      .filter((x) => d["file_" + x.id])
      .map((x) => ({ document_id: x.id, revision: x.revision, title: d["title_" + x.id]?.trim() }));
    if (files.some((f) => !f.title))
      throw Error("Give each selected file a title for the recipient.");
    const service_ids = (r.followup?.services || [])
      .filter((s) => d["service_" + s.service_id])
      .map((s) => s.service_id);
    return {
      referral_id: r.id,
      patient_id: r.patient_id,
      revision: r.revision,
      subject: d.subject,
      sender: d.sender,
      callback: d.callback,
      message: d.message,
      ...window.enamelEndo.handoff.selection(r, d),
      ...window.enamelPathology.handoff.selection(r, d),
      through: d.through,
      include_phone: !!d.include_phone,
      files,
      service_ids,
    };
  }
  let context = null;
  const matches = (c) =>
    c &&
    c === context &&
    c.marker.isConnected &&
    $("#dialog")?.open &&
    c.epoch === window.enamelSessionEpoch &&
    patientId === c.r.patient_id;
  function clear() {
    if (context) $("#form button[type=submit]").disabled = false;
    context = null;
  }
  window.addEventListener("enamel-logout", clear);
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) clear();
  });
  function invalidate(c) {
    c.seen = null;
    c.marker.innerHTML = "";
    c.version++;
    $("#form button[type=submit]").disabled = true;
  }
  action("cr-compose", () => {
    const r = here();
    if (!r || !writable()) throw Error("Open a referral before preparing a packet.");
    const today = localDate(),
      request_id = requestId(),
      c = { r, version: 0, epoch: window.enamelSessionEpoch };
    dialog(
      "Prepare referral packet",
      note(
        `${patient(r.patient_id).name} · ${r.contact} · ${r.specialty}. Confirm the current professional in the preview. Write only the message intended for this recipient.`,
      ) +
        `<div id="cr-draft" class="wide">
     ${field("subject", "Letter subject", "text", r.direction === "incoming" ? "Consultation update" : "Referral request", "required maxlength=140")}
     ${field("through", "Available through", "date", dayOffset(today, 7), `min="${today}" max="${dayOffset(today, 30)}" required`)}
     ${field("sender", "Practice or referring provider", "text", window.enamelStaff.display_name || "", "required maxlength=140")}
     ${field("callback", "Practice callback", "text", "", "required maxlength=140")}
     ${field("message", "Letter to the recipient", "textarea", "", "required")}
     <div class="wide">${check("include_phone", "Include the patient’s phone number in this letter")}</div>
     ${window.enamelEndo.handoff.options(r)}${window.enamelPathology.handoff.options(r)}${picks(r)}</div><div class="wide">${b("Preview packet", "cr-preview")}</div><div class="wide" id="cr-review" aria-live="polite"></div>`,
      (d) => {
        const q = plan(r, d);
        if (!matches(c) || !c.seen || JSON.stringify(q) !== c.plan)
          throw Error("Preview the current details first.");
        return api("consults/prepare", {
          plan: q,
          digest: c.seen.digest,
          recipient: d.recipient,
          authority: d.authority,
          originals_checked: !!d.originals_checked,
          confirm: !!d.confirm,
          request_id,
        });
      },
      "Approve packet",
      true,
    );
    c.marker = $("#cr-review");
    context = c;
    invalidate(c);
    $("#cr-draft").addEventListener("input", () => invalidate(c));
    $("#cr-draft").addEventListener("change", () => invalidate(c));
  });
  action("cr-preview", async () => {
    const c = context;
    if (!matches(c)) throw Error("Reopen this referral.");
    for (const e of $("#cr-draft").querySelectorAll("input,textarea"))
      if (!e.reportValidity()) return;
    invalidate(c);
    const q = plan(c.r, Object.fromEntries(new FormData($("#form")))),
      v = c.version;
    $("#form-error").textContent = "";
    const p = await api("consults/preview", q);
    if (!matches(c) || v !== c.version) return;
    c.plan = JSON.stringify(q);
    c.seen = p;
    c.marker.innerHTML = `<h3>Recipient preview</h3>${letter(p.letter)}
    ${field("recipient", "Type the recipient name exactly as shown", "text", "", "required autocomplete=off")}
    ${field("authority", "Basis for release (internal)", "textarea", "", "required")}
    ${p.files.length ? check("originals_checked", "I reviewed each full file, including details in the images and embedded information.", "required") : ""}
    ${confirm("I verified the patient, intended recipient and scope of this fictional release.")}`;
    $("#form button[type=submit]").disabled = false;
    c.marker.scrollIntoView({ block: "start" });
  });
  action("cr-delivery", (id, k) => {
    const x = find(id),
      request_id = requestId(),
      last_id = latest(x)?.id || null;
    dialog(
      titles[k],
      note(`Packet #${x.id} · ${x.letter.subject} · ${x.letter.recipient}`) +
        (k === "delivered"
          ? select("method", "Delivery method", Object.entries(methods))
          : k === "withdrawn"
            ? note(
                "Withdrawing blocks future access here. Existing printed and downloaded copies remain outside Enamel.",
              )
            : "") +
        field("note", "Internal handling note", "textarea", "", "required") +
        confirm("Record this action in the handoff history."),
      (d) =>
        api("consults/delivery", {
          patient_id: x.patient_id,
          packet_id: x.id,
          status: k,
          method: d.method,
          note: d.note,
          last_id,
          request_id,
          confirm: true,
        }),
      titles[k],
    );
  });
  action("cr-print", async (id) => {
    const x = find(id),
      epoch = window.enamelSessionEpoch;
    const check = () => api("consults/check", key(x));
    const data = await check();
    if (
      epoch === window.enamelSessionEpoch &&
      here()?.id === x.referral_id &&
      $(`#cr-progress-${x.id}`)
    )
      paper("Referral letter", letter(data.letter), "", check);
  });
  action("cr-zip", async (id) => {
    const x = find(id),
      epoch = window.enamelSessionEpoch,
      run = $(`#cr-progress-${x.id}`),
      body = key(x);
    const live = () =>
      epoch === window.enamelSessionEpoch && patientId === x.patient_id && run?.isConnected;
    if (!live()) return;
    run.textContent = "Checking the packet and attachments…";
    try {
      if (window.__TAURI__?.core?.invoke) {
        const path = await window.__TAURI__.core.invoke("save_referral", {
          body,
          sessionToken: window.enamelSessionToken,
        });
        if (live()) run.textContent = path ? `Saved to ${path}` : "Save cancelled.";
        return;
      }
      const response = await fetch("/api/consults/archive", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (!response.ok) throw Error((await response.json()).error || "The packet is unavailable.");
      if (response.headers.get("content-type") !== "application/zip")
        throw Error("Check the approved packet.");
      const bytes = await response.blob();
      if (!live()) return;
      const link = document.createElement("a");
      link.href = URL.createObjectURL(bytes);
      link.download = `enamel-referral-${x.id}.zip`;
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
      run.textContent =
        "Download started. Check the ZIP before sharing. This file contains unencrypted fictional records.";
    } catch (e) {
      if (live()) run.textContent = e?.message || String(e);
    }
  });
  window.enamelConsultPacket = { card, key, find };
})();

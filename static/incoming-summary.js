"use strict";
(() => {
  const {
    section,
    role,
    action,
    button: b,
    actions,
    go,
    records,
    byId: get,
    dialog,
    confirm,
    requestId,
    facts,
    notice,
  } = workspace;
  const canWrite = () => role("admin", "clinician") && current()?.status === "active";
  const headings = {
    allergy: "Allergies",
    condition: "Health conditions",
    medication: "Reported medications",
  };
  const active = () =>
    window.enamelMedical
      .snapshot(patientId)
      .entry_ids.map((id) => get("medical_entries", id))
      .filter((e) => e?.status === "active");
  const kind = "incoming_summaries",
    label = "Incoming summaries";
  const previews = new WeakMap();
  let selected = null;
  const names = (a, b) => a.trim().toLowerCase() === b.trim().toLowerCase();
  const info = (x) =>
    facts({
      Patient: x.patient.name,
      "Date of birth": x.patient.dob,
      Title: x.title,
      Format: x.format,
      "Source author": x.author,
      Organization: x.organization,
      "Document date": x.issued,
      "Document identifier": x.identifier,
    });
  const describe = (x, prior = []) => {
    const detail = [
      x.state,
      x.verification ? `Verification · ${x.verification}` : "Verification not stated",
      x.started_on && `Started ${x.started_on}`,
    ]
      .filter(Boolean)
      .join(" · ");
    const matched = prior.filter((e) => names(x.title, e.title));
    return `<article><strong>${esc(x.line)}. ${esc(x.title)}</strong><small>${esc(detail)}</small>${x.code ? `<small>${esc(x.system)} · ${esc(x.code)}</small>` : ""}${x.reaction ? `<span>${esc(x.reaction)} · ${esc(x.severity)}</span>` : ""}${x.directions ? `<span>Medication details · ${esc(x.directions)}</span>` : ""}${x.blocked ? `<small class="inc-block">${esc(x.blocked)}</small>` : matched.length ? `<span class="inc-strong">Same name in chart · ${matched.map((r) => `#${r.id}`).join(", ")}</span>` : ""}</article>`;
  };
  const local = (e) =>
    `<article><strong>${esc(e.title)} · #${e.id}</strong><small>${esc([e.source, e.service_date, e.flag ? "Visible alert" : ""].filter(Boolean).join(" · "))}</small>${e.reaction ? `<span>${esc(e.reaction)} · ${esc(e.severity)}</span>` : ""}<span>${esc(e.body)}</span></article>`;
  const compare = (x) => {
    const entries = active();
    return Object.entries(headings)
      .map(([key, name]) => {
        const rows = x.items.filter((i) => i.category === key),
          prior = entries.filter((e) => e.category === key);
        return `<div class="inc-compare"><h3>${name}</h3><p>${rows.length} outside · ${prior.length} active here</p></div>
        <div class="inc-side">
         <div><h4>Outside summary</h4>${rows.map((item) => describe(item, prior)).join("") || "<p>No structured items supplied. Check the source.</p>"}</div>
         <div><h4>Current chart</h4>${prior.map(local).join("") || "<p>No active entries recorded.</p>"}</div>
        </div>`;
      })
      .join("");
  };
  const limited = (x) =>
    notice(
      `Review the original separately. This screen shows selected structured list entries. ${x.other_entries} other entries and narrative text are omitted. A missing entry does not mean the patient has no history or has stopped a medicine.`,
    );
  const chart = () => {
    const p = current();
    if (!p) return notice("Select a patient first.");
    const list = related(kind).reverse();
    const record = list.find((r) => r.id === selected);
    const medical = b("Go to medical lists", `jump:Chart:${patientId}:Medical lists`);
    if (record) {
      const source = record.source;
      return `<div class="incoming-chart">${toolbar(esc(source.title), esc(`Received from ${record.received_from} · ${record.service_date} · #${record.id}`), actions(b("All incoming summaries", "inc-home"), medical))}
       ${panel("Document details", `<div class="body">${info(source)}${facts({ "Checked by": record.recorded_by.name, "SHA-256 of source text": source.checksum })}${limited(source)}</div>`)}
       ${window.enamelOutsideDecisions.log(record)}
       ${panel("Compare medical lists", `<div class="body">${notice("A matching name is a suggestion only. Check the person, reaction, details and dates against the original.")}${compare(source)}</div>`)}</div>`;
    }
    return `<div class="incoming-chart">${toolbar(label, esc(`${p.name} · ${p.dob || "No date of birth"} · Patient #${p.id}`), actions(medical, canWrite() ? b("Read summary file", "inc-file", "") : ""))}
      ${notice("Verify the source and patient before reviewing an unencrypted file. Saving a review list does not change the chart’s medical entries. Use fictional documents only.")}
      ${panel(
        "Received for review",
        list.length
          ? table(
              ["Received", "Document", "Received from", "Pending", "Checked by", "Actions"],
              list.map((r) =>
                row([
                  esc(r.service_date),
                  `<strong>${esc(r.source.title)}</strong><small>${esc(r.source.format)} · ${esc(r.source.author)}</small>`,
                  esc(r.received_from),
                  String(window.enamelOutsideDecisions.count(r)) + " of " + r.source.items.length,
                  esc(r.recorded_by.name),
                  b("Compare lists", "inc-show:" + r.id),
                ]),
              ),
            )
          : `<div class="body">${notice("No incoming summaries for this chart. Read a patient summary file to compare allergies, conditions and reported medications.")}</div>`,
      )}</div>`;
  };
  window.enamelOutside = {
    active,
    headings,
    local,
    describe,
    show(id, pid) {
      selected = Number(id);
      go("Chart", label, Number(pid));
    },
  };
  action("inc-home", () => {
    selected = null;
    go("Chart", label);
  });
  action("inc-show", (id) => {
    selected = Number(id);
    go("Chart", label);
  });
  action("inc-file", () => {
    if (!canWrite()) return;
    const patient = current(),
      epoch = window.enamelSessionEpoch;
    let checked = null;
    dialog(
      "Review incoming summary",
      `<div class="wide incoming-preview">${facts({ "Selected chart": patient.name, "Birth date": patient.dob, "Chart number": patient.id })}
      ${notice("Choose a FHIR R4 document (JSON) or C-CDA continuity of care document (XML), up to 4 MiB. Only direct structured list entries are read. The app does not verify the sender or a digital signature. The original file stays outside this chart.")}
      <label>Summary file<input id="inc-file" type="file" accept="application/json,application/xml,text/xml,.json,.xml" required></label>
      ${actions(b("Compare with chart", "inc-compare"))}
      <div id="inc-preview"></div></div>`,
      async (data) => {
        const file = $("#inc-file").files[0];
        if (!checked || checked.file !== file || !data.confirm)
          throw Error("Compare the file with this patient before saving.");
        const saved = await api("summaries/incoming/receive", {
          patient_id: patient.id,
          document: checked.text,
          digest: checked.digest,
          received_from: data.received_from,
          request_id: checked.key,
          confirm: true,
        });
        if (epoch === window.enamelSessionEpoch && patient.id === patientId) selected = saved.id;
      },
      "Save for review",
      true,
    );
    const input = $("#inc-file"),
      box = $("#inc-preview"),
      form = $("#dialog");
    input.addEventListener("change", () => {
      checked = null;
      box.replaceChildren();
      $("#form-error").textContent = "";
    });
    form.addEventListener(
      "close",
      () => {
        checked = null;
        previews.delete(input);
        input.value = "";
        box.replaceChildren();
      },
      { once: true },
    );
    previews.set(input, async () => {
      const file = input.files[0];
      if (!file || !file.size || file.size > 4 * 1024 * 1024)
        throw Error("Select a file up to 4 MiB.");
      checked = null;
      box.replaceChildren();
      const text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
      const currentFile = () =>
        input.isConnected &&
        form.open &&
        patient.id === patientId &&
        window.enamelSessionEpoch === epoch &&
        file === input.files[0];
      if (!currentFile()) return;
      const data = await api("summaries/incoming/preview", {
        patient_id: patient.id,
        document: text,
      });
      if (!currentFile()) return;
      checked = { file, text, digest: data.digest, key: requestId() };
      $("#form-error").textContent = "";
      box.innerHTML = `<h3>Matching name and birth date</h3>${info(data.source)}${limited(data.source)}${compare(data.source)}
       ${field("received_from", "Received from", "text", "", "required maxlength=200")}
       ${confirm("I verified the source, the correct patient and the original document. Save the selected details for review.")}`;
      box.scrollIntoView({ block: "start" });
    });
  });
  action("inc-compare", () => previews.get($("#inc-file"))?.());
  window.addEventListener("enamel-logout", () => {
    selected = null;
  });
  section("Chart", "Chart & history", label, chart, () => role("admin", "clinician", "read_only"));
})();

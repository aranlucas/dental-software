"use strict";
(() => {
  const { action, records: rows, byId: get, paper, role } = workspace;
  const join = (...words) =>
    words.filter((v) => v !== null && v !== undefined && v !== "").join(" · ");
  const name = (given, family) => [given, family].filter(Boolean).join(" ");
  const address = (v) => [v.street, v.city, v.region, v.zip].filter(Boolean).join(", ");
  const amount = (n) => (Number.isSafeInteger(n) ? money(n) : "");
  const areas = {
    "00": "Whole mouth",
    "01": "Upper arch",
    "02": "Lower arch",
    10: "Upper right",
    20: "Upper left",
    30: "Lower left",
    40: "Lower right",
  };
  function block(label, pairs) {
    const data = Object.entries(pairs).filter(([, v]) => v != null && v !== "");
    if (!data.length) return "";
    return `<section><h3>${esc(label)}</h3><dl>${data.map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`).join("")}</dl></section>`;
  }
  function billedLine(line, i, values) {
    const out = values.codes?.find((item) => item.procedure_id === line.procedure_id) || {};
    const location = join(
      areas[out.area],
      out.sites?.length
        ? `Teeth ${out.sites.join(", ")}`
        : line.tooth
          ? `#${line.tooth} ${line.surfaces || ""}`
          : "",
    );
    const placement =
      out.placement === "I"
        ? "Initial placement"
        : out.placement === "R"
          ? `Replacement · ${out.date_kind} prior placement ${out.prior_date}`
          : "";
    const pointers = (line.coding?.codes || [])
      .map((code) => "ABCD"[values.diagnoses?.indexOf(code)])
      .filter(Boolean);
    return `<tr><td>${i + 1}</td><td><strong>${esc(out.code || line.code)}</strong><small>${esc(out.code && out.code !== line.code ? `Internal ${line.code}` : "")}</small></td>
    <td>${esc(line.description)}<small>${esc(join(location, placement))}</small></td>
    <td>${pointers.join(", ") || "—"}</td><td>${esc(amount(line.fee_cents))}</td></tr>`;
  }

  const medicalLetters = "ABCDEFGHIJKL";
  function professionalPaper({ packet: p, profile, values: v, source, status, prior }, n, total) {
    const charges = p.lines.reduce((sum, line) => sum + line.fee_cents, 0);
    if (
      charges !== p.total_cents ||
      !Number.isSafeInteger(charges) ||
      !p.lines.length ||
      p.lines.length !== v.codes.length ||
      !v.diagnoses?.length ||
      v.diagnoses.length > 12 ||
      new Set(v.diagnoses).size !== v.diagnoses.length
    )
      throw Error(
        "Review the professional services, charges and signed diagnoses before printing.",
      );
    const { referring, place, facility, onset } = v.professional;
    const billing = join(profile.organization, profile.billing_npi);
    const patientName = name(v.given, v.family),
      subscriber = name(v.subscriber_given, v.subscriber_family);
    const diagnoses = v.diagnoses
      .map((code, i) => `<li><b>${medicalLetters[i]}</b> ${esc(code)}</li>`)
      .join("");
    const provider = name(profile.dentist_given, profile.dentist_family);
    const earlier = prior.map((q, i) =>
      join(q.carrier, amount(q.paid_cents), v.prior?.[i]?.response_date),
    );
    const sheets = Math.ceil(p.lines.length / 6);
    return Array.from({ length: sheets }, (_, idx) => {
      const first = idx * 6,
        lines = p.lines.slice(first, first + 6);
      const rows = lines
        .map((l, j) => {
          const c = v.codes[first + j];
          const pointers =
            l.coding?.codes?.map((code) => medicalLetters[v.diagnoses.indexOf(code)]) || [];
          if (
            l.procedure_id !== c.procedure_id ||
            !pointers.length ||
            pointers.length > 4 ||
            pointers.some((x) => !x) ||
            !Number.isSafeInteger(c.units) ||
            c.units < 1
          )
            throw Error("Check the service controls, units and diagnosis references.");
          return `<tr><td>${first + j + 1}</td><td>${esc(p.service_date)}<small>POS ${esc(place)}</small></td>
         <td><b>${esc(c.code)}</b>${c.modifiers.length ? `<small>${esc(c.modifiers.join(" · "))}</small>` : ""}</td>
         <td>${pointers.join(", ")}</td><td>${c.units}</td>
         <td>${esc(profile.dentist_npi)}<small>ENAMEL-${l.procedure_id}</small></td><td>${money(l.fee_cents)}</td></tr>`;
        })
        .join("");
      const subtotal = lines.reduce((sum, l) => sum + l.fee_cents, 0);
      return `<article class="cw-page cw-medical" data-fixed-letterhead>
       <div class="cw-origin"><span>${esc(source)}</span><span>Worksheet ${n} of ${total} · Sheet ${idx + 1} of ${sheets}</span></div>
       <div class="cw-top"><div><h2>Professional claim #${p.claim_id}</h2><p>${esc(join("837P", status, "Service " + p.service_date))}</p></div>
       <div><small>28 · Full claim</small><strong>${money(charges)}</strong></div></div>
       <div class="cw-grid">${block("Patient", { "2 · Name": patientName, "3 · Birth / sex": join(p.dob, v.sex), "5 · Address": address(v), "6 · Relationship": p.relationship, "26 · Record": `ENAMEL-${p.claim_id}` })}
       ${block("Coverage", { "1a · Member": p.subscriber_id, "4 · Subscriber": subscriber, "11 · Group": v.group, "11c · Plan": join(p.carrier, p.plan, profile.payer_id), "Earlier payers": earlier.join(" / ") })}</div>
       <h3>21 · Diagnoses in claim order</h3><ol class="cw-dx">${diagnoses}</ol>
       <h3>24 · Completed services</h3>
       <table aria-label="Professional service worksheet"><thead><tr><th>#</th><th>A, B · Date / place</th><th>D · Code / modifiers</th><th>E · Dx</th><th>G · Units</th><th>J · NPI / control</th><th>F · Charge</th></tr></thead>
       <tbody>${rows}</tbody><tfoot><tr><td colspan="6">${lines.length} ${lines.length === 1 ? "service" : "services"} on this sheet</td><td>${money(subtotal)}</td></tr></tfoot></table>
       <div class="cw-grid">${block("Visit details", { "14 · Onset": onset, "17 · Referrer": referring ? join(name(referring.given, referring.family), referring.npi) : "", "23 · Approval": v.authorization, "Referral ID": v.referral, "Attachment ID": v.attachment_ref, "32 · Location": facility ? join(facility.name, facility.npi, address(facility)) : "Billing office" })}
       ${block("Providers", { Rendering: join(provider, profile.dentist_npi), "33 · Billing": billing, Office: address(profile), Phone: profile.phone, "Assignment / release": join(v.assignment, v.release) })}</div>
       ${v.claim_note ? `<p class="cw-note"><b>Claim note</b> ${esc(v.claim_note)}</p>` : ""}
       <footer>Fictional data · Internal review only · Item numbers refer to CMS-1500 · Not valid for submission</footer>
     </article>`;
    }).join("");
  }
  function worksheet(
    { packet: p, values: v = {}, profile, prior = [], status, source, request = false },
    n,
    total,
  ) {
    const charges = p.lines.reduce((sum, l) => sum + l.fee_cents, 0);
    if (charges !== p.total_cents || !Number.isSafeInteger(charges))
      throw Error("Check the service amounts before printing.");
    const patientName = name(v.given, v.family) || p.name;
    const subscriber = name(v.subscriber_given, v.subscriber_family) || p.subscriber_name;
    const subject = request ? "Benefit request" : "Claim";
    const o = p.orthodontics;
    const attachments = (p.attachments || []).map((a) => a.name).join(", ");
    const teeth = (p.tooth_statuses || [])
      .filter((t) => v.tooth_status_ids?.includes(t.finding_id))
      .map((t) => `#${t.tooth} ${t.code === "M" ? "missing" : "extraction planned"}`);
    const codes = (v.diagnoses || []).map((code, i) => "ABCD"[i] + " " + code);
    const approvals = (p.authorizations || []).map((a) =>
      join(a.reference, a.status, a.expires && `through ${a.expires}`),
    );
    const earlier = prior.map((q, i) =>
      join(q.carrier, amount(q.paid_cents), v.prior?.[i]?.response_date),
    );
    return `<article class="cw-page">
    <div class="cw-origin"><span>${esc(source)}</span><span>Worksheet ${n} of ${total}</span></div>
    <div class="cw-top"><div><h2>${subject} #${p.claim_id ?? p.id}</h2>
    <p>${esc(join(status, request ? "Planned " + p.service_date : "Service " + p.service_date))}</p></div>
    <div><small>${request ? "Proposed fees" : "Total billed fees"}</small><strong>${money(charges)}</strong></div></div>
    <div class="cw-grid">${block("Patient", { "Full name": patientName, "Date of birth": p.dob, Address: address(v), Sex: v.sex, "Relationship to subscriber": p.relationship })}
    ${block("Coverage", { Carrier: join(p.carrier, profile?.payer_id), Plan: p.plan || p.plan_name, Subscriber: subscriber, "Member ID": p.subscriber_id, Group: v.group, Priority: p.priority })}
    ${
      profile
        ? block("Billing office", {
            Organization: profile.organization,
            Address: address(profile),
            Phone: profile.phone,
            NPI: profile.billing_npi,
          }) +
          block("Treating dentist", {
            Name: name(profile.dentist_given, profile.dentist_family),
            NPI: profile.dentist_npi,
            Taxonomy: profile.taxonomy,
            "Assignment / release": join(v.assignment, v.release),
          })
        : ""
    }</div>
    <h3>${request ? "Planned" : "Completed"} services</h3>
    <table aria-label="Service worksheet"><thead><tr><th>#</th><th>Code</th><th>Service and site</th><th>Dx</th><th>Fee</th></tr></thead>
    <tbody>${p.lines.map((l, i) => billedLine(l, i, v)).join("")}</tbody>
    <tfoot><tr><td colspan="4">${p.lines.length} ${p.lines.length === 1 ? "service" : "services"}</td><td>${money(charges)}</td></tr></tfoot></table>
    <div class="cw-grid">${block("Service details", { Diagnoses: codes.join(" · "), "Tooth status": teeth.join(", "), Orthodontics: o ? `Placement ${o.placement_date} · ${o.remaining} of ${o.months} months remaining` : "", "Prior insurers": earlier.join(" / "), Narrative: request ? p.narrative : "", "Claim note": v.claim_note })}
    ${block("Supporting information", { "Prior approvals": approvals.join(" / "), Authorization: v.authorization, Predetermination: profile ? v.predetermination : (p.predeterminations || []).map((q) => q.reference).join(", "), Referral: v.referral, "Documents held separately": attachments, "Attachment reference": v.attachment_ref, Response: request ? p.reference : "", "Approved amount": request ? amount(p.approved_cents) : "", Validity: request ? join(p.effective, p.expires) : "" })}</div>
    <footer>Fictional data · Internal review only · Not valid for submission${request ? " · No guarantee of benefits" : ""}</footer>
    </article>`;
  }
  function present(items, checkCurrent = null) {
    if (!role("admin", "billing", "read_only"))
      throw Error("Access to claim worksheets is restricted.");
    if (!items.length || items.length > 100) throw Error("Choose 1 to 100 worksheets.");
    const html = items.map((record, i) =>
      (record.packet.professional && record.values?.professional ? professionalPaper : worksheet)(
        record,
        i + 1,
        items.length,
      ),
    );
    const filters =
      items.length === 1
        ? ""
        : `<label class="cw-picker">Show<select id="cw-picker"><option value="">All ${items.length} worksheets</option>${items.map(({ packet: p }, i) => `<option value="${i}">#${p.claim_id ?? p.id} · ${esc(p.name)}</option>`).join("")}</select></label>`;
    paper("Insurance worksheets", html.join(""), filters, checkCurrent);
    const picker = document.querySelector("#cw-picker");
    if (picker)
      picker.addEventListener("change", () => {
        const holder = document.querySelector("#work-paper .paper-pages");
        holder.innerHTML = picker.value === "" ? html.join("") : html[Number(picker.value)];
        window.enamelOffice?.letterhead(holder.closest("dialog"));
        document.querySelector("#work-paper").scrollTop = 0;
      });
  }
  const demographics = (pid) => ({
    name: patient(pid)?.name || `Patient #${pid}`,
    dob: patient(pid)?.dob,
  });
  function live(claims) {
    present(
      claims.map((c) => {
        const docs = new Map();
        for (const activity of rows("claim_activities").filter(
          (e) => e.claim_id === c.id && e.patient_id === c.patient_id,
        ))
          for (const doc of activity.attachments || []) docs.set(doc.document_id, doc);
        const e = c.enrollment_snapshot || {};
        return {
          packet: {
            ...c,
            ...demographics(c.patient_id),
            claim_id: c.id,
            subscriber_id: e.subscriber_id,
            subscriber_name: e.subscriber_name,
            relationship: e.relationship,
            carrier: c.plan_snapshot?.carrier,
            plan: c.plan_snapshot?.plan_name,
            attachments: [...docs.values()],
          },
          status: c.status,
          source: "Claim worklist · Current patient details",
        };
      }),
    );
  }
  function fileItems(f, source, status) {
    return f.items.map((item) => ({
      packet: item.source.packet,
      prior: item.source.prior,
      values: item.values,
      profile: f.profile.values,
      source,
      status,
    }));
  }
  action("cw-file", (id) => {
    const f = get("claim_files", id);
    present(
      fileItems(f, `Test file ${String(f.control).padStart(9, "0")} · Saved details`, f.status),
    );
  });
  action("cw-batch", (id) => {
    const batch = get("claim_batches", id);
    const source = `Batch ${batch.reference} · Saved details`;
    const f = batch.exchange_file_id && get("claim_files", batch.exchange_file_id);
    present(
      f
        ? fileItems(f, source, batch.status)
        : batch.claims.map((packet) => ({ packet, source, status: batch.status })),
    );
  });
  action("cw-claim", (id) => live([get("claims", id)]));
  action("cw-recorded", (id) => {
    const c = get("claims", id);
    const f = c?.exchange_file_id && get("claim_files", c.exchange_file_id);
    if (f?.status !== "recorded" || f.profile.format !== "837P")
      throw Error("Choose a recorded professional test file.");
    const items = fileItems(
      f,
      `Test file ${String(f.control).padStart(9, "0")} · Saved details`,
      f.status,
    ).filter(({ packet: p }) => p.claim_id === c.id && p.patient_id === c.patient_id);
    if (items.length !== 1) throw Error("Review this claim in its original file.");
    present(items);
  });
  action("cw-request", (id) => {
    const a = get("preauthorizations", id);
    present([
      {
        packet: { ...a, ...demographics(a.patient_id) },
        source: "Preauthorization · Current patient details",
        request: true,
        status: a.status,
      },
    ]);
  });
  window.enamelClaimPaper = Object.freeze({
    live,
    professional: (batch, checkCurrent) => {
      if (batch.items.length !== 1 || batch.profile.format !== "837P")
        throw Error("Review one professional claim first.");
      present(fileItems(batch, "Reviewed draft · No test file prepared", "unsent"), checkCurrent);
    },
    proposal: (r) =>
      present([
        { packet: r, request: true, source: "Predetermination · Saved request", status: r.status },
      ]),
  });
})();

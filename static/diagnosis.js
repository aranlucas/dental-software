"use strict";
(() => {
  const {
    role,
    section,
    go,
    action,
    button: b,
    actions,
    dialog,
    confirm,
    notice,
    note,
    summary,
    requestId,
    records: rows,
    byId: get,
    select,
    paper,
    facts,
  } = workspace;
  const admin = () => role("admin"),
    write = () => role("admin", "clinician"),
    read = () => write() || role("read_only");
  const terms = () => rows("diagnosis_terms");
  const latestTerms = () =>
    [...new Map(terms().map((t) => [t.code, t])).values()].sort((a, z) =>
      a.code.localeCompare(z.code),
    );
  const activeTerms = () => latestTerms().filter((t) => t.active);
  const normalize = (code) => code.trim().toUpperCase().replace(".", "");
  const results = () => related("diagnosis_reviews").toReversed();
  const latest = (id) => results().find((r) => r.services.some((s) => s.procedure_id === id));
  const site = (p) =>
    [p.tooth && `Tooth ${p.tooth}`, p.surfaces].filter(Boolean).join(" · ") || "Whole mouth";
  const serviceName = (p) => `#${p.id} ${p.code} · ${p.description} · ${site(p)}`;
  const groupLabel = (record) => (record.action === "withdraw" ? "Withdrawn" : record.description);
  function entryLabel(p, last) {
    if (!last || last.action === "withdraw") return "Uncoded";
    const s = last.services.find((l) => l.procedure_id === p.id);
    return ["code", "description", "tooth", "surfaces"].every((k) => (s[k] || "") === (p[k] || ""))
      ? "Coded"
      : "Review changes";
  }
  const eligible = (p) => ["accepted", "planned", "completed", "referred"].includes(p.status);
  const printable = (label, description) =>
    `<b>${esc(label)}</b><small>${esc(description)}</small>`;
  let filter = "All",
    query = "";
  window.addEventListener("enamel-logout", () => {
    filter = "All";
    query = "";
  });
  function directory() {
    const stored = latestTerms();
    const visible = stored.filter((t) =>
      `${t.code} ${t.label}`.toLowerCase().includes(query.toLowerCase()),
    );
    const line = (t) =>
      row([
        `<b>${esc(t.code)}</b>`,
        esc(t.label),
        t.active ? "Active" : "Retired",
        `#${t.id} · ${esc(t.recorded_by?.name)}`,
        actions(
          b("Versions", `dx-versions:${t.id}`),
          admin() ? b("Edit term", `dx-term:${t.id}`) : "",
        ),
      ]);
    return `<div class="dx-area">${toolbar("Diagnosis list", "Manage fictional ICD-10-CM entries for procedure coding.", actions(admin() ? b("Add term", "dx-term", "") : "", b("Patient coding", "dx-chart")))}
      ${notice("Use generic terms without patient details. The list stores your entries. Code validation checks syntax only. Verify accuracy and applicability separately.")}
      ${panel("Practice terms", `<div class="body"><div class="dx-search">${field("dx_q", "Code or term", "search", query)}${b("Search list", "dx-find")}${b("Reset search", "dx-reset")}</div>${visible.length ? table(["Code", "Description", "Availability", "Version", ""], visible.map(line)) : notice(stored.length ? "No matching terms." : "Add a generic entry to start the practice pick list.")}</div>`)}</div>`;
  }
  section("Manage", "Practice setup", "Diagnosis list", directory, read);
  action("dx-find", () => {
    query = $('.dx-area [name="dx_q"]').value.trim();
    render();
  });
  action("dx-reset", () => {
    query = "";
    render();
  });
  action("dx-versions", (id) => {
    const term = get("diagnosis_terms", id);
    paper(
      "Diagnosis list history",
      `<article class="dx-area"><h2>${esc(term.code)}</h2>${table(
        ["Version", "Label", "Availability", "Published by", "Date"],
        terms()
          .filter((t) => t.code === term.code)
          .reverse()
          .map((t) =>
            row([
              `#${t.id}`,
              esc(t.label),
              t.active ? "Active" : "Retired",
              esc(t.recorded_by?.name),
              esc(date(t.created_at)),
            ]),
          ),
      )}</article>`,
    );
  });
  action("dx-term", (id) => {
    const t = id ? get("diagnosis_terms", id) : null;
    if (!admin()) throw Error("Use an administrator account.");
    const req = requestId();
    dialog(
      t ? `Edit ${t.code}` : "Add diagnosis term",
      note(
        "Publish a general term for fictional coding practice. Changes leave earlier signed records intact.",
      ) +
        field(
          "code",
          "ICD-10-CM code",
          "text",
          t?.code || "",
          `required maxlength=8 ${t ? "readonly" : ""}`,
        ) +
        (t
          ? select(
              "active",
              "Availability",
              [
                ["yes", "Active"],
                ["no", "Retired"],
              ],
              t.active ? "yes" : "no",
            )
          : "") +
        field("label", "Generic term", "text", t?.label || "", "required maxlength=180") +
        confirm("I checked the code and excluded patient information."),
      async (d) =>
        api("diagnosis/term", {
          code: d.code.trim(),
          label: d.label,
          active: d.active !== "no",
          last_id: t?.id ?? null,
          request_id: req,
          confirm: !!d.confirm,
        }),
      "Publish term",
    );
  });
  function displayReview(r) {
    const items = r.services.map((s) =>
      row([
        `#${s.procedure_id}`,
        esc(s.code),
        esc(s.description),
        esc(site(s)),
        esc(s.status),
        s.previous_id ? "#" + s.previous_id : "—",
      ]),
    );
    return `<section class="dx-review"><h3>${esc(groupLabel(r))} · #${r.id}</h3>${facts({ "Recorded date": r.service_date, Provider: r.provider, "Signed by": r.recorded_by?.name, "Signed at": date(r.created_at), Examination: r.exam_id && `#${r.exam_id}`, "Progress note": r.note_id && `#${r.note_id}`, Reason: r.reason, "Supporting note": r.notes })}
       ${
         r.codes.length
           ? table(
               ["Sequence", "Diagnosis code", "Practice term"],
               r.codes.map((c, i) =>
                 row([i ? `Additional ${i}` : "Primary", esc(c.code), esc(c.label || "—")]),
               ),
             )
           : ""
       }
       ${table(["Procedure", "Code", "Service", "Site", "Status then", "Previous entry"], items)}</section>`;
  }
  function cards() {
    const entries = results();
    return entries.length
      ? entries
          .map(
            (r) =>
              `<details class="work-details"><summary>${esc(r.service_date)} · ${esc(groupLabel(r))} · #${r.id} · ${r.services.length} ${r.services.length === 1 ? "procedure" : "procedures"}</summary>${displayReview(r)}${b("Print entry", `dx-copy:${r.id}`)}</details>`,
          )
          .join("")
      : notice("No diagnosis coding has been signed for this patient.");
  }
  function procedures() {
    const currentServices = related("procedures")
      .toReversed()
      .map((p) => ({ p, r: latest(p.id) }))
      .filter(({ p, r }) => eligible(p) || r);
    const all = currentServices.map(({ p, r }) => ({ p, r, status: entryLabel(p, r) }));
    const visible = all.filter(({ status }) => filter === "All" || status === filter);
    const count = (label) => all.filter((o) => o.status === label).length;
    const serviceRows = visible.map(({ p, r, status }) =>
      row([
        write() && eligible(p)
          ? `<input type="checkbox" data-dx-service="${p.id}" aria-label="Select procedure #${p.id}">`
          : "",
        printable(`#${p.id} · ${p.code}`, p.description),
        printable(site(p), p.status),
        printable(r ? groupLabel(r) : "—", r ? `#${r.id} · ${r.service_date}` : ""),
        esc(status),
        actions(
          write() && eligible(p)
            ? b(r?.action === "record" ? "Revise codes" : "Add codes", `dx-edit:${p.id}`)
            : "",
          r ? b("Details", `dx-copy:${r.id}`) : "",
          write() && r?.action === "record" ? b("Withdraw", `dx-withdraw:${p.id}`) : "",
        ),
      ]),
    );
    return (
      summary([
        ["Procedures", all.length, "Current and previously coded"],
        ["Coded", count("Coded"), "Signed coding"],
        ["Uncoded", count("Uncoded"), "No active codes"],
        ["Review changes", count("Review changes"), "Procedure updated"],
      ]) +
      panel(
        "Procedure codes",
        `<div class="body"><div class="dx-search">${select("dx_filter", "Filter procedures", ["All", "Coded", "Uncoded", "Review changes"], filter)}${b("Filter list", "dx-filter")}${write() ? b("Code selected", "dx-selected", "") : ""}</div>
      ${serviceRows.length ? table(["", "Treatment", "Site", "Last coding", "Review", ""], serviceRows) : notice("No matching procedures. Add treatment to the selected chart or choose another filter.")}</div>`,
      )
    );
  }
  function draw() {
    if (!current()) return notice("Select a patient to review procedure coding.");
    return `<div class="dx-area">${toolbar("Diagnosis coding", `${esc(current().name)} · ICD-10-CM entries by procedure`, actions(b("Diagnosis list", "dx-list"), b("Open chart", "dx-to-chart")))}
     ${notice("Enter documented codes only. Confirm the primary code and any additional codes before signing. The app checks format and links, without assessing clinical meaning or coverage.")}
     ${procedures()}${panel("Signed history", `<div class="body">${cards()}</div>`)}</div>`;
  }
  section("Chart", "Chart & history", "Diagnosis coding", draw, read);
  action("dx-filter", () => {
    filter = $('.dx-area [name="dx_filter"]').value;
    render();
  });
  action("dx-to-chart", () => go("Chart", "Chart & history"));
  action("dx-chart", () => go("Chart", "Diagnosis coding"));
  action("dx-list", () => go("Manage", "Diagnosis list"));
  action("dx-copy", (id) => {
    const r = results().find((o) => o.id === Number(id));
    if (!r) throw Error("Choose a review on this chart.");
    paper(
      "Diagnosis coding",
      `<article class="dx-area"><h2>${esc(current().name)} · Diagnosis coding</h2><p>Record #${patientId} · DOB ${esc(current().dob || "—")}</p>${displayReview(r)}</article>`,
    );
  });
  const reference = (kind, name, label, title, dateKey) =>
    select(name, label, [
      ["", "None"],
      ...related(kind)
        .toReversed()
        .map((r) => [r.id, `#${r.id} · ${r[dateKey]} · ${r[title] || r.provider || ""}`]),
    ]);
  function codeFields(prior, terms) {
    const inputs = Array.from({ length: 4 }, (_, i) => {
      const title = i ? `Additional code ${i}` : "Primary code";
      return `<div class="dx-code">${field(`code_${i}`, title, "text", prior?.codes[i]?.code || "", `maxlength=8 autocomplete=off list="dx-codes" spellcheck=false ${i ? "" : "required"}`)}${i ? b("Make primary", `dx-up:${i}`, "secondary", `aria-label="Make code ${i + 1} primary"`) : ""}</div>`;
    });
    return `<div class="wide dx-codes">${inputs.join("")}<datalist id="dx-codes">${terms.map((t) => `<option value="${esc(t.code)}">${esc(t.label)}</option>`).join("")}</datalist></div>`;
  }
  action("dx-up", (i) => {
    const first = $('#fields input[name="code_0"]'),
      other = $(`#fields input[name="code_${i}"]`);
    if (!other.value.trim()) throw Error("Enter the additional code first.");
    [first.value, other.value] = [other.value, first.value];
    first.focus();
    $("#form-error").textContent = "";
  });
  function edit(ids, withdraw = false) {
    if (!write() || !current()) throw Error("Select a chart with a clinical account.");
    const list = ids.map((id) => related("procedures").find((p) => p.id === Number(id)));
    if (!list.length || list.length > 50 || list.some((p) => !p))
      throw Error("Choose one to fifty procedures on this chart.");
    const terms = activeTerms(),
      req = requestId();
    const services = list.map((p) => ({
      procedure_id: p.id,
      code: p.code,
      description: p.description,
      tooth: p.tooth || "",
      surfaces: p.surfaces || "",
      status: p.status,
      previous_id: latest(p.id)?.id ?? null,
    }));
    const reason = services.some((s) => s.previous_id);
    const prior = services.length === 1 ? latest(list[0].id) : null;
    const details = list
      .map((p) => {
        const previous = latest(p.id);
        return `<li>${esc(serviceName(p))}${previous ? `<small>Previous #${previous.id} · ${esc(groupLabel(previous))}</small>` : ""}</li>`;
      })
      .join("");
    dialog(
      withdraw
        ? "Withdraw diagnosis coding"
        : `Code ${list.length === 1 ? "procedure" : "selected procedures"}`,
      note(
        `${current().name} · ${withdraw ? "The withdrawal keeps the original signed entry." : `Use the same codes in this order on all ${list.length} selected ${list.length === 1 ? "procedure" : "procedures"}. The sign-off applies only to these services.`}`,
      ) +
        `<ul class="wide dx-selected">${details}</ul>` +
        catalogField("providers", "provider", "Coding provider", prior?.provider || "") +
        field("service_date", "Review date", "date", localDate(), `required max="${localDate()}"`) +
        (withdraw ? "" : codeFields(prior, terms)) +
        reference("examinations", "exam_id", "Related examination", "exam_type", "exam_date") +
        reference("signed_notes", "note_id", "Signed progress note", "title", "service_date") +
        (reason
          ? `<div class="wide">${field("reason", "Reason for change", "text", "", "required maxlength=400")}</div>`
          : "") +
        field("notes", "Supporting note", "textarea", "", "maxlength=4000") +
        confirm(
          withdraw
            ? "I reviewed the coding to withdraw and the affected procedure."
            : "I checked the documented codes, their order and each linked procedure.",
        ),
      async (d) => {
        const codes = [];
        if (!withdraw) {
          for (let i = 0; i < 4; i++) {
            const code = d[`code_${i}`].trim();
            if (!code) continue;
            const term = terms.find((t) => normalize(t.code) === normalize(code));
            codes.push({ code, term_id: term?.id || null });
          }
        }
        await api("diagnosis/review", {
          patient_id: patientId,
          provider: d.provider,
          action: withdraw ? "withdraw" : "record",
          service_date: d.service_date,
          codes,
          services,
          note_id: Number(d.note_id) || null,
          exam_id: Number(d.exam_id) || null,
          reason: d.reason || "",
          notes: d.notes,
          confirm: !!d.confirm,
          request_id: req,
        });
      },
      withdraw ? "Sign withdrawal" : "Sign coding",
      true,
    );
  }
  action("dx-edit", (id) => edit([id]));
  action("dx-withdraw", (id) => edit([id], true));
  action("dx-selected", () =>
    edit(
      [...document.querySelectorAll(".dx-area [data-dx-service]:checked")].map(
        (el) => el.dataset.dxService,
      ),
    ),
  );
})();

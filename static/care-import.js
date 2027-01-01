"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    byId: get,
    records: rows,
    notice,
    summary,
    select,
    actions,
    dialog,
    confirm,
    requestId,
    paper,
    download,
    go,
    cents,
  } = workspace;
  const admin = () => role("admin");
  const sources = () => [...new Set(rows("patient_source_ids").map((l) => l.source))];
  let data = null;
  const discard = () => {
    data = null;
  };
  window.addEventListener("enamel-logout", discard);
  window.addEventListener("pagehide", discard);
  const cols = [
    "external_id",
    "record_id",
    "type",
    "description",
    "code",
    "tooth",
    "surfaces",
    "fee",
    "priority",
    "provider",
    "operatory",
    "start",
    "end",
    "confirmation",
    "due_date",
    "interval_months",
    "service_ids",
    "recall_id",
  ];
  function parse({ headers, lines }) {
    const keys = headers.map((k) => k.toLowerCase());
    if (keys.some((h) => !cols.includes(h)) || cols.slice(0, 4).some((k) => !keys.includes(k)))
      throw Error(
        "Use the template columns and include external_id, record_id, type and description.",
      );
    return lines.map((line, i) => {
      const r = {};
      for (const [j, k] of keys.entries()) {
        const val = line[j].trim();
        if (!val) continue;
        try {
          if (k === "fee") r.fee_cents = cents(val);
          else if (k === "service_ids") r.service_ids = val.split("|").map((id) => id.trim());
          else if (k === "interval_months" || k === "priority") {
            if (!/^\d{1,3}$/.test(val)) throw Error(`Use a whole number for ${k}.`);
            r[k] = Number(val);
          } else if (k === "start" || k === "end") r[k] = val.replace(" ", "T");
          else if (k === "type" || k === "confirmation") r[k] = val.toLowerCase();
          else r[k] = val;
        } catch (e) {
          throw Error(`Row ${i + 2} · ${e.message}`);
        }
      }
      return r;
    });
  }
  const resource = (k) =>
    rows(k === "provider" ? "providers" : "operatories")
      .filter((r) => r.active !== false)
      .map((r) => r.name);
  const example = () => {
    const date = dayOffset(localDate(), 14),
      provider = resource("provider")[0] || "Dr. Morgan",
      operatory = resource("operatory")[0] || "Room 1";
    const entries = [
      {
        external_id: "A001",
        record_id: "T1",
        type: "planned",
        description: "Example exam",
        code: "DEMO-EXAM",
        fee: "85.00",
        provider,
      },
      {
        external_id: "A001",
        record_id: "R1",
        type: "recall",
        description: "Example review",
        due_date: date,
        interval_months: 6,
        service_ids: "T1",
      },
      {
        external_id: "A001",
        record_id: "V1",
        type: "appointment",
        description: "Recall appointment",
        provider,
        operatory,
        start: `${date}T10:00`,
        end: `${date}T10:45`,
        recall_id: "R1",
      },
    ];
    return download(
      "care-template",
      [cols, ...entries.map((e) => cols.map((k) => e[k] ?? ""))],
      "csv",
    );
  };
  const metrics = ({ counts: c, patients, fee_cents }) =>
    summary([
      ["Patients", patients],
      ["Treatment", c.planned + c.accepted, `${c.accepted} accepted`],
      ["Appointments", c.appointment, `${c.recall} recall${c.recall === 1 ? "" : "s"}`],
      ["Planned fees", money(fee_cents), "No charges"],
    ]);
  const detail = (r) =>
    r.type === "appointment"
      ? `${esc(r.start.replace("T", " "))} – ${esc(r.end.replace("T", " "))}<br>${esc(r.provider)} · ${esc(r.operatory)} · ${esc(r.confirmation || "unconfirmed")}`
      : r.type === "recall"
        ? `${esc(r.due_date)} · ${r.interval_months ? r.interval_months + " months" : "Once"}`
        : `${esc(r.code)} ${r.tooth ? " · #" + esc(r.tooth) + " " + esc(r.surfaces || "") : ""} · ${money(r.fee_cents)}<br>${esc(r.provider || "Unassigned")} · Priority ${r.priority || 1}`;
  function activity(run) {
    return table(
      ["Chart · source", "Item", "Details", "Links"],
      run.items.map((i) => {
        const r = i.details,
          linked = [r.recall_id, ...(r.service_ids || [])].filter(Boolean);
        return row([
          `<b>${esc(i.name)} · #${i.patient_id}</b><br>${esc(i.dob || "No DOB")} · ${esc(i.external_id)}`,
          `${esc(i.record_id)} · ${esc(i.type)}${i.target_id ? " #" + i.target_id : ""}<br>${esc(r.description)}`,
          detail(r),
          linked.length
            ? esc(linked.join(" · ")) +
              i.references
                .map((p) => `<br>${esc(p.reference)} · ${esc(p.title)} · ${esc(p.status)}`)
                .join("")
            : "—",
        ]);
      }),
    );
  }
  function log() {
    const runs = rows("care_imports").slice().reverse();
    return runs.length
      ? panel(
          "Completed batches",
          table(
            ["Source", "Reviewed by", "Treatments", "Recalls", "Appointments", ""],
            runs.map((r) =>
              row([
                `<strong>${esc(r.source)} · #${r.id}</strong><br>${esc(date(r.created_at))}`,
                esc(r.recorded_by?.name),
                r.counts.planned + r.counts.accepted,
                r.counts.recall,
                r.counts.appointment,
                actions(
                  b("Open receipt", `care-import-print:${r.id}`),
                  b("Export IDs", `care-import-map:${r.id}`),
                ),
              ]),
            ),
          ),
        )
      : "";
  }
  const help = `<details><summary>Link a visit to care</summary>
 <p>Start with the patient roster’s source ID. Each record needs a distinct ID for that patient. The file can include planned or accepted procedures, recalls and future appointments. Leave unrelated fields blank.</p>
 <p>For treatment use a code, description and fee in dollars. Use Universal tooth numbers and standard surface letters. For a recall, supply due_date and optionally interval_months. Separate treatment references in service_ids with a vertical bar, such as T1|T2.</p>
 <p>Give each appointment a provider, operatory and local start and end like 2028-01-15T10:30. Reference a due recall using recall_id to inherit its procedures. The links must belong to the same patient and source. Check the resulting chair time and accepted fees before saving.</p></details>`;
  function form() {
    return `<div class="migrate-card"><h3>Load active care</h3><p>Choose a CSV or tab file with up to 500 rows. Start with the sample file to see how appointments and recalls link to treatment. Only fictional data is supported.</p>
   <div class="migrate-entry">${select("care-source", "Source system", sources(), sources().at(-1), "id=care-source")}
   <label>Care file<input type=file id=care-file accept=".csv,.tsv,.txt"></label>${b("Match resources", "care-import-read", "")}</div>${help}</div>${log()}`;
  }
  function mapFields() {
    return `<div class="migrate-card"><h3>Confirm providers and rooms</h3><p>${esc(data.filename)} · ${esc(data.source)} · ${data.rows.length} rows. Each appointment uses the exact local time in the source file. Verify all provider and room assignments before the preview.</p>
    <div class="migrate-map">${
      data.mappings
        .map(({ k, name, value }, i) => {
          const label = `${k === "provider" ? "Provider" : "Operatory"} · ${name}`,
            list = resource(k);
          return list.length
            ? select(
                `resource_${i}`,
                label,
                [["", "Choose…"], ...list],
                value,
                `data-resource="${i}"`,
              )
            : field(
                `resource_${i}`,
                esc(label),
                "text",
                value,
                `data-resource="${i}" maxlength=150`,
              );
        })
        .join("") || notice("This file has no provider or room names to match.")
    }</div>
    ${actions(b("Preview care", "care-import-preview", ""), b("Choose another file", "care-import-reset"))}${help}</div>`;
  }
  function draw() {
    return `<div class="migration" id="care-import">${toolbar("Care import", "Bring over planned visits, treatments and recalls for linked charts.", b("Download care template", "care-import-template"))}${!sources().length ? notice("Link a roster first.") + b("Open patient import", "care-import-roster", "") : data ? mapFields() : form()}</div>`;
  }
  section("Manage", "Practice setup", "Care import", draw, admin);
  action("care-import-template", example);
  action("care-import-roster", () => go("Manage", "Patient import"));
  action("care-import-reset", () => {
    discard();
    go("Manage", "Care import");
  });
  action("care-import-read", async () => {
    const box = $("#care-file"),
      source = $("#care-source").value;
    const { filename, data: file } = await window.enamelMigration.fileData(box);
    if (!box.isConnected || !admin()) return;
    const lines = parse(file);
    const mappings = ["provider", "operatory"].flatMap((k) =>
      [...new Set(lines.map((i) => i[k]).filter(Boolean))].map((name) => {
        const list = resource(k);
        return {
          k,
          name,
          value: list.length
            ? list.find((r) => r.toLowerCase() === name.toLowerCase()) || ""
            : name,
        };
      }),
    );
    data = { filename, source, rows: lines, mappings };
    go("Manage", "Care import");
  });
  document.addEventListener("input", (e) => {
    if (data && e.target.matches("#care-import [data-resource]"))
      data.mappings[Number(e.target.dataset.resource)].value = e.target.value.trim();
  });
  action("care-import-preview", async () => {
    const box = $("#care-import");
    if (data.mappings.some((d) => !d.value)) throw Error("Complete each provider and room match.");
    const plan = {
      source: data.source,
      rows: data.rows.map((r) => {
        const item = { ...r };
        for (const { k, name, value } of data.mappings) if (r[k] === name) item[k] = value;
        return item;
      }),
    };
    const { review, digest } = await api("migration/care/preview", plan);
    if (!box.isConnected || !admin()) return;
    const request_id = requestId(),
      warn = review.duplicates.length;
    dialog(
      "Confirm care import",
      `<div class="wide" tabindex="0" autofocus><h3>${esc(review.source)}</h3>${metrics(review)}
   ${
     warn
       ? notice(
           "A treatment code, tooth and surface set repeats. Check the existing items before continuing.",
         ) +
         table(
           ["Source row", "Chart", "Match", "Fee"],
           review.duplicates.map((d) =>
             row([
               esc(d.record_id),
               `#${d.patient_id}`,
               esc(d.description) + " · " + esc(d.status),
               money(d.fee_cents),
             ]),
           ),
         )
       : ""
   }${activity(review)}</div>
   ${warn ? field("match_review", "Why are the matching services separate?", "textarea", "", "required minlength=5 maxlength=500") : ""}
   ${confirm("I checked chart identity, treatment status, fees, recall links and appointment times.")}`,
      async (d) => {
        await api("migration/care/apply", {
          plan,
          digest,
          request_id,
          confirm: true,
          match_review: d.match_review || "",
        });
        discard();
      },
      "Import care",
      true,
    );
    $("#fields").scrollTop = 0;
  });
  action("care-import-print", (id) => {
    const r = get("care_imports", id);
    paper(
      "Care import",
      `<article><h2>${esc(r.source)} · #${r.id}</h2><p>${esc(date(r.created_at))} · ${esc(r.recorded_by?.name)}</p>${metrics(r)}${activity(r)}<p>${esc(r.match_review)}</p></article>`,
    );
  });
  action("care-import-map", (id) => {
    const r = get("care_imports", id);
    return download(
      `care-ids-${id}`,
      [
        ["system", "external_id", "record_id", "chart_id", "type", "target_id"],
        ...r.items.map((i) => [
          r.source,
          i.external_id,
          i.record_id,
          i.patient_id,
          i.type,
          i.target_id,
        ]),
      ],
      "csv",
    );
  });
})();

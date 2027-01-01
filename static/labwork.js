"use strict";
(() => {
  const {
    role,
    section,
    action,
    go,
    button: b,
    select,
    dialog,
    notice,
    note,
    summary,
    actions,
    check,
    confirm,
    requestId,
    facts,
    cents,
    events,
    records: rows,
    byId: get,
    paper,
    download,
  } = workspace;
  const admin = () => role("admin"),
    writer = () => role("admin", "clinician"),
    viewer = () => writer() || role("read_only");
  const labs = () => rows("laboratories"),
    lab = (id) => get("laboratories", id),
    services = () => rows("lab_services"),
    find = (id) => get("lab_services", id),
    slip = (id) => get("lab_slips", id),
    cases = (id) => get("lab_cases", id);
  const active = (s) => s.status === "active" && lab(s.laboratory_id)?.active;
  const short = (k, label, value = "", required = false) =>
    field(k, label, "text", value, `maxlength=200 ${required ? "required" : ""}`);
  const amount = (k, label, value) =>
    field(k, label, "number", (value / 100).toFixed(2), "min=0 max=1000000 step=0.01 required");
  const days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const dateList = (s) => s.weekdays.map((i) => days[i - 1]).join(", ");
  const description = (s) => `${s.code} · ${s.name}`;
  const dayCount = (s) => `${s.work_days} work + ${s.travel_days} travel`;
  const compact = (a, b) =>
    `<b class="lw-key">${esc(a)}</b><small class="lw-sub">${esc(b)}</small>`;
  let selected = "",
    search = "",
    archived = false,
    pending = null;
  function clear() {
    search = "";
    selected = "";
    archived = false;
    pending = null;
  }
  window.addEventListener("enamel-logout", clear);
  function list() {
    return services().filter(
      (s) =>
        (!selected || s.laboratory_id === Number(selected)) &&
        (archived || active(s)) &&
        [lab(s.laboratory_id)?.name, s.code, s.name, s.material, s.shade_guide]
          .join(" ")
          .toLowerCase()
          .includes(search.trim().toLowerCase()),
    );
  }
  function results() {
    const matches = list();
    return matches.length
      ? table(
          ["Lab and service", "Material", "Turnaround", "Unit cost", ""],
          matches.map((s) =>
            row([
              compact(description(s), lab(s.laboratory_id)?.name) +
                (active(s) ? "" : badge("Inactive")),
              compact(s.material || "—", s.shade_guide || ""),
              compact(dayCount(s), dateList(s)),
              money(s.unit_cents),
              actions(
                b("Details", `lw-info:${s.id}`),
                admin() ? b("Edit", `lw-service:${s.id}`) : "",
                active(s) && writer() && current() ? b("Order", `lw-start:${s.id}`) : "",
              ),
            ]),
          ),
        )
      : notice(
          "No services match this view. Add a laboratory, then define its products, costs and working calendar.",
        );
  }
  function catalog() {
    const available = services().filter(active);
    return (
      toolbar(
        "Lab services",
        "Set published turnaround and allow for travel. Changes apply to future orders.",
        b("View lab cases", "lw-back") +
          b("Export CSV", "lw-export") +
          (admin() ? b("Add laboratory", "lw-add-lab") + b("Add service", "lw-service", "") : ""),
      ) +
      summary([
        ["Laboratories", labs().filter((l) => l.active).length, "Active partners"],
        ["Services", available.length, "Available to order"],
        [
          "Detailed orders",
          new Set(rows("lab_slips").map((s) => s.case_id)).size,
          "Across the practice",
        ],
        [
          "Open cases",
          rows("lab_cases").filter((c) => !["cancelled", "delivered"].includes(c.status)).length,
          "All case types",
        ],
      ]) +
      panel(
        "Service catalog",
        `<div class="rcm-filters" id="lw-filters">${select("lab", "Laboratory", [["", "All laboratories"], ...labs().map((l) => [l.id, l.name])], selected)}${field("q", "Code, name or material", "search", search)}${select(
          "status",
          "Service status",
          [
            ["", "Available"],
            ["all", "Include archived"],
          ],
          archived ? "all" : "",
        )}</div><div id="lw-results">${results()}</div>`,
      )
    );
  }
  section("Supplies", "Inventory", "Lab services", catalog, viewer);
  action("lw-directory", () => go("Supplies", "Lab services"));
  action("lw-add-lab", () => act("lab-catalog"));
  action("lw-back", () => {
    pending = null;
    go("Supplies", "Lab work");
  });
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#lw-filters")) return;
    const { name, value } = e.target;
    if (name === "lab") selected = value;
    if (name === "q") search = value;
    if (name === "status") archived = !!value;
    $("#lw-results").innerHTML = results();
  });
  action("lw-export", () =>
    download(
      `laboratory-services-${localDate()}`,
      [
        [
          "Laboratory",
          "Code",
          "Service",
          "Material",
          "Shade guide",
          "Unit cost (cents)",
          "Lab days",
          "Travel days",
          "Weekdays",
          "Closures",
          "Status",
          "Version",
        ],
        ...list().map((s) => [
          lab(s.laboratory_id)?.name,
          s.code,
          s.name,
          s.material,
          s.shade_guide,
          s.unit_cents,
          s.work_days,
          s.travel_days,
          dateList(s),
          s.closures.join(", "),
          s.status,
          s.revision,
        ]),
      ],
      "csv",
    ),
  );
  action("lw-info", (id) => {
    const s = find(id);
    paper(
      "Lab service",
      `<article><h2>${esc(description(s))} · v${s.revision}</h2>${facts({ Laboratory: lab(s.laboratory_id)?.name, Status: s.status, Material: s.material, "Shade guide": s.shade_guide, "Unit cost": money(s.unit_cents), Turnaround: dayCount(s), "Working days": dateList(s), Closures: s.closures.join(", "), Instructions: s.instructions })}${events(s)}</article>`,
    );
  });
  action("lw-service", (id) => {
    const s = find(id) || {},
      choices = labs()
        .filter((l) => l.active || l.id === s.laboratory_id)
        .map((l) => [l.id, l.name]);
    if (!choices.length) throw Error("Add a dental laboratory first.");
    dialog(
      id ? "Edit lab service" : "Add lab service",
      select(
        "laboratory_id",
        "Laboratory",
        choices,
        s.laboratory_id || selected,
        id ? "disabled" : "required",
      ) +
        short("code", "Service code", s.code, true) +
        short("name", "Service name", s.name, true) +
        amount("price", "Unit cost ($)", s.unit_cents || 0) +
        short("material", "Default material", s.material) +
        short("shade_guide", "Shade guide", s.shade_guide) +
        field(
          "work_days",
          "Lab working days",
          "number",
          s.work_days || 1,
          "required min=1 max=180 step=1",
        ) +
        field(
          "travel_days",
          "Travel and buffer days",
          "number",
          s.travel_days || 0,
          "required min=0 max=60 step=1",
        ) +
        note(
          "Counting starts after planned dispatch. Both lab and travel days use the selected working calendar.",
        ) +
        `<div class="lw-days wide">${days.map((day, i) => check(`weekday_${i + 1}`, day, (s.weekdays || [1, 2, 3, 4, 5]).includes(i + 1) ? "checked" : "")).join("")}</div>` +
        field(
          "closures",
          "Closure dates (YYYY-MM-DD, one per line)",
          "textarea",
          s.closures?.join("\n") || "",
        ) +
        field("instructions", "Default work instructions", "textarea", s.instructions || "") +
        (id
          ? select("status", "Status", ["active", "archived"], s.status) +
            field("reason", "Reason for change", "textarea", "", "required")
          : ""),
      (d) =>
        api("labwork/services", {
          laboratory_id: s.laboratory_id || Number(d.laboratory_id),
          ...(id ? { id: s.id, revision: s.revision, reason: d.reason } : {}),
          code: d.code,
          name: d.name,
          material: d.material,
          shade_guide: d.shade_guide,
          instructions: d.instructions,
          unit_cents: cents(d.price),
          work_days: Number(d.work_days),
          travel_days: Number(d.travel_days),
          weekdays: days.map((_, i) => i + 1).filter((n) => d[`weekday_${n}`]),
          closures: d.closures
            .split(/\s+/)
            .map((k) => k.trim())
            .filter(Boolean),
          status: d.status || "active",
        }),
      "Save service",
      true,
    );
  });
  function serviceLine(index, lid, prev = {}) {
    const choices = services().filter((s) => active(s) && s.laboratory_id === lid);
    const key = "line_" + index + "_",
      found = choices.find((s) => s.id === prev.service_id);
    const changed = prev.service_id && (!found || found.revision !== prev.revision);
    const price = prev.unit_cents ?? found?.unit_cents ?? 0;
    return `<fieldset class="lw-line" data-index="${index}"><legend>Service ${index}</legend>
   ${select(key + "service", "Service", [["", "Choose a service"], ...choices.map((s) => [s.id, description(s)])], found?.id || "", "required")}
   ${field(key + "qty", "Units", "number", prev.quantity || 1, "required min=1 max=100 step=1")}
   ${changed ? note("The earlier service changed. Review the current turnaround, cost and service details before continuing.") : ""}
   ${select(
     key + "arch",
     "Area",
     [
       ["Sites", "Individual teeth"],
       ["Upper", "Upper arch"],
       ["Lower", "Lower arch"],
       ["Both", "Both arches"],
       ["Other", "Other"],
     ],
     prev.arch || "Sites",
   )}
   ${short(key + "teeth", "Tooth numbers", prev.teeth?.join(", "))}
   ${short(key + "material", "Material", prev.material ?? found?.material)}
   ${short(key + "shade", "Shade", prev.shade)}
   ${amount(key + "price", "Unit cost ($)", price)}
   ${short(key + "price_reason", "Cost override reason", prev.price_reason)}
   <p class="lw-guide wide"></p>
   ${field(key + "instructions", "Service instructions", "textarea", prev.instructions ?? found?.instructions ?? "")}
   <div class="wide actions">${b("Remove line", "lw-remove:" + index)}</div></fieldset>`;
  }
  const updateLine = (line, reset = false) => {
    const q = (name) => line.querySelector(`[name=line_${line.dataset.index}_${name}]`);
    const item = find(q("service").value);
    if (reset && item) {
      q("price").value = (item.unit_cents / 100).toFixed(2);
      q("material").value = item.material;
      q("instructions").value = item.instructions;
      q("price_reason").value = "";
    }
    const teeth = q("teeth");
    teeth.disabled = q("arch").value !== "Sites";
    teeth.required = !teeth.disabled;
    const reason = q("price_reason");
    reason.required = !!item && Math.round(Number(q("price").value) * 100) !== item.unit_cents;
    reason.parentElement.hidden = !reason.required && !reason.value;
    line.querySelector(".lw-guide").textContent = item
      ? [
          dayCount(item),
          money(item.unit_cents) + " per unit",
          item.shade_guide && "Shade guide · " + item.shade_guide,
        ]
          .filter(Boolean)
          .join(" · ")
      : "";
  };
  function extract(line, d) {
    const key = "line_" + line.dataset.index + "_",
      s = find(d[key + "service"]);
    if (!s) throw Error("Choose a service for each line.");
    return {
      service_id: s.id,
      revision: s.revision,
      quantity: Number(d[key + "qty"]),
      arch: d[key + "arch"],
      teeth: (d[key + "teeth"] || "")
        .split(/[\s,]+/)
        .filter(Boolean)
        .map((x) => x.toUpperCase()),
      material: d[key + "material"],
      shade: d[key + "shade"],
      unit_cents: cents(d[key + "price"]),
      price_reason: d[key + "price_reason"] || "",
      instructions: d[key + "instructions"],
    };
  }
  function form(lid, origin = {}, model = {}) {
    const pid = patientId,
      epoch = window.enamelSessionEpoch,
      l = lab(lid);
    if (!current() || !l?.active || !services().some((s) => s.laboratory_id === lid && active(s)))
      throw Error("Select an active lab with services and a patient.");
    const revise = !!origin.id,
      existing = model.lines?.length ? model.lines : [{}];
    let count = existing.length;
    const procedures = related("procedures").filter((p) =>
      ["planned", "accepted", "completed"].includes(p.status),
    );
    const appts = related("appointments").filter(
      (a) => !["cancelled", "broken"].includes(a.status),
    );
    const due = model.due_date || "";
    dialog(
      revise ? "Revise work order" : "Detailed lab order",
      note(
        `${current().name} · ${l.name}. Separate tooth numbers with spaces or commas. Leave the due date blank to calculate it from the work calendar.`,
      ) +
        short("description", "Order description", model.description, true) +
        short("provider", "Ordering provider", model.provider, true) +
        field("dispatch", "Planned dispatch", "date", model.dispatch || localDate(), "required") +
        field("due_date", "Due date override", "date", due) +
        field("due_time", "Due time", "time", model.due_time || "") +
        select(
          "appointment_id",
          "Delivery visit",
          [
            ["", "No linked visit"],
            ...appts.map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.reason}`]),
          ],
          model.appointment_id || "",
        ) +
        short("shipping", "Shipping method", model.shipping) +
        short("delivery_location", "Return location", model.delivery_location) +
        `<div id="lw-lines" class="wide" data-lab="${lid}">${existing.map((line, i) => serviceLine(i + 1, lid, line)).join("")}</div>
     <div class="wide actions">${b("Add service line", "lw-add-line")}</div>` +
        field("instructions", "Order instructions", "textarea", model.instructions || "") +
        `<details class="wide lw-links"><summary>Procedures and documents</summary><div class="procedure-checks">${
          procedures
            .map(
              (p) =>
                `<label><input type="checkbox" name="lw-procedure" value="${p.id}" ${model.procedure_ids?.includes(p.id) ? "checked" : ""}><span>${esc(`${p.code} · ${p.description} · ${p.status}`)}</span></label>`,
            )
            .join("") || "No procedures"
        }</div>${labDocumentFields(model.document_ids || [])}</details>` +
        (revise
          ? field("reason", "Reason for revision", "textarea", model.editReason || "", "required")
          : ""),
      async (d) => {
        const lines = [...document.querySelectorAll("#lw-lines .lw-line")].map((el) =>
          extract(el, d),
        );
        const input = {
          patient_id: pid,
          laboratory_id: lid,
          case_id: origin.id || null,
          revision: origin.revision || null,
          provider: d.provider,
          description: d.description,
          dispatch: d.dispatch,
          due_date: d.due_date,
          due_time: d.due_time,
          shipping: d.shipping,
          delivery_location: d.delivery_location,
          instructions: d.instructions,
          reason: d.reason || "",
          appointment_id: Number(d.appointment_id) || null,
          document_ids: checkedIds("lab_document"),
          procedure_ids: checkedIds("lw-procedure"),
          lines,
        };
        const review = await api("labwork/preview", input);
        if (epoch === window.enamelSessionEpoch && pid === patientId) {
          pending = { review, input, origin, epoch };
          go("Supplies", "Lab work");
        }
        return { skipReload: true };
      },
      "Preview order",
      true,
    );
    const lines = $("#lw-lines");
    lines.dataset.count = count;
    lines.querySelectorAll(".lw-line").forEach((el) => updateLine(el));
    lines.addEventListener("input", (e) => {
      const line = e.target.closest(".lw-line");
      if (!line) return;
      updateLine(line, e.target.name.endsWith("_service"));
    });
  }
  action("lw-add-line", () => {
    const list = $("#lw-lines");
    if (list.children.length >= 32) throw Error("Use up to 32 service lines per order.");
    list.dataset.count = Number(list.dataset.count) + 1;
    list.insertAdjacentHTML(
      "beforeend",
      serviceLine(Number(list.dataset.count), Number(list.dataset.lab)),
    );
    updateLine(list.lastElementChild);
    list.lastElementChild.querySelector("select").focus();
  });
  action("lw-remove", (index) => {
    const list = $("#lw-lines");
    if (list.children.length <= 1) throw Error("Keep one service on this order.");
    list.querySelector(`[data-index="${Number(index)}"]`)?.remove();
  });
  action("lw-start", (id) => {
    const s = find(id);
    if (s)
      return form(s.laboratory_id, {}, { lines: [{ service_id: s.id, revision: s.revision }] });
    if (!current()) throw Error("Select a patient before creating an order.");
    const options = labs().filter(
      (l) => l.active && services().some((s) => s.laboratory_id === l.id && active(s)),
    );
    if (!options.length) {
      go("Supplies", "Lab services");
      return;
    }
    if (options.length === 1) return form(options[0].id);
    dialog(
      "Choose a laboratory",
      note(current().name) +
        select(
          "lab",
          "Laboratory",
          options.map((l) => [l.id, l.name]),
        ),
      (d) => {
        const epoch = window.enamelSessionEpoch,
          pid = patientId;
        setTimeout(() => {
          if (epoch === window.enamelSessionEpoch && pid === patientId) form(Number(d.lab));
        }, 0);
        return { skipReload: true };
      },
      "Continue",
    );
  });
  function revise(c) {
    if (c.patient_id !== patientId) go("Supplies", "Lab work", c.patient_id);
    const previous = slip(c.slip_id);
    const model = {
      ...c,
      ...previous,
      due_date: previous?.expected === c.due_date ? "" : c.due_date,
      procedure_ids: c.procedure_ids,
      document_ids: c.document_ids,
    };
    return form(c.laboratory_id, c, model);
  }
  action("lw-revise", (id) => revise(cases(id)));
  function showLines(s, internal) {
    return `<div class="lw-items">${s.lines
      .map(
        (item) => `<section class="lw-item">
    <div class="lw-row"><strong>${esc(description(item))}</strong><b>${esc(item.quantity)} × ${esc(item.arch === "Sites" ? "#" + item.teeth.join(", #") : item.arch)}</b></div>
    ${facts({
      Material: item.material,
      Shade: [item.shade_guide, item.shade].filter(Boolean).join(" · "),
      "Service instructions": item.instructions,
      ...(internal
        ? {
            Turnaround: dayCount(item),
            Expected: item.expected,
            "Unit cost": money(item.unit_cents),
            Subtotal: money(item.total_cents),
            "Quoted cost": item.price_reason ? money(item.published_cents) : "",
            "Cost change": item.price_reason,
          }
        : {}),
    })}
   </section>`,
      )
      .join("")}</div>`;
  }
  function body(s, internal = true) {
    return `<div class="lw-overview">${internal ? s.warnings.map((w) => `<div class="lw-warning">${esc(w)}</div>`).join("") : ""}
     ${facts({
       Laboratory: s.lab_name,
       "Lab contact": [s.lab_phone, s.lab_email].filter(Boolean).join(" · "),
       Patient: s.chart_name,
       Provider: s.provider,
       "Planned dispatch": s.dispatch,
       "Due back": [s.due_date, s.due_time].filter(Boolean).join(" "),
       Shipping: s.shipping,
       "Return location": s.delivery_location,
       ...(internal
         ? {
             "Published return": s.expected,
             "Linked visit": s.appointment_start?.replace("T", " "),
             "Estimated cost": money(s.cost_cents),
             "Timing decision": s.timing_reason,
             "Revision reason": s.reason,
           }
         : {}),
     })}${showLines(s, internal)}
     ${facts({
       "Order instructions": s.instructions,
       ...(internal
         ? {
             Procedures: s.procedures.map((p) => `${p.code} · ${p.description}`).join(", "),
             Documents: s.documents.map((d) => d.name).join(", "),
           }
         : {}),
       "Recorded by": s.recorded_by?.name,
       Recorded: s.created_at && date(s.created_at),
     })}</div>`;
  }
  function print(id) {
    const s = slip(id),
      c = cases(s.case_id);
    const prior = s.id !== c.slip_id;
    paper(
      "Laboratory work order",
      `<article><small>Fictional data only · Case #${c.id} · Order #${s.id}</small>
    ${prior ? notice("Superseded work order · for reference only") : ""}${c.status === "cancelled" ? notice("Cancelled case") : ""}
    <h2>${esc(s.description)}</h2>${body(s, false)}<p>Provider signature __________________________________</p></article>`,
    );
  }
  action("lw-print", print);
  function preview() {
    if (
      !pending ||
      pending.epoch !== window.enamelSessionEpoch ||
      patientId !== pending.input.patient_id ||
      !writer()
    ) {
      pending = null;
      return "";
    }
    const { review: s } = pending;
    return (
      toolbar(
        "Review work order",
        "Verify the turnaround and service details. Saving records an order locally without sending it or charging the patient.",
        actions(
          b("Discard preview", "lw-back"),
          b("Edit details", "lw-edit"),
          b("Confirm order", "lw-sign", ""),
        ),
      ) + panel(esc(s.description), body(s), badge(s.case_id ? "Revision" : "New case"))
    );
  }
  action("lw-edit", () => {
    if (preview())
      form(pending.input.laboratory_id, pending.origin, {
        ...pending.input,
        editReason: pending.input.reason,
      });
  });
  let focus = 0;
  action("lw-sign", () => {
    if (!preview()) return;
    const { input, review } = pending;
    const request_id = (pending.key ??= requestId());
    dialog(
      "Confirm work order",
      note(
        `${review.chart_name} · ${review.lab_name} · Due ${review.due_date} · ${money(review.cost_cents)} estimated cost`,
      ) +
        (review.warnings.length
          ? note(review.warnings.join(" ")) +
            field("timing_reason", "Reason for timing exception", "textarea", "", "required")
          : "") +
        confirm("I reviewed the order, costs, linked records and return date."),
      async (d) => {
        const saved = await api("labwork/create", {
          input,
          digest: review.digest,
          confirm: !!d.confirm,
          request_id,
          timing_reason: d.timing_reason || "",
        });
        if (pending?.input === input) {
          pending = null;
          focus = saved.case_id;
          await load();
          if (slip(saved.id) && patientId === input.patient_id) go("Chart", "Lab cases");
        }
        return { skipReload: true };
      },
      "Save order",
    );
  });
  function open(id) {
    const c = cases(id);
    pending = null;
    focus = c.id;
    go("Chart", "Lab cases", c.patient_id);
  }
  action("lw-open", open);
  action("lw-reset", () => {
    focus = 0;
    go("Chart", "Lab cases");
  });
  action("lw-legacy", (id) => act(`lab-view:${id}`));
  action("lw-status", (id, status) => act(`lab-status:${id}:${status}`));
  function patientCases() {
    const all = related("lab_cases").slice().reverse(),
      c = all.find((x) => x.id === focus && x.slip_id);
    if (!c) {
      focus = 0;
      return (
        toolbar(
          "Laboratory cases",
          current()?.name
            ? `Orders and delivery history for ${esc(current().name)}.`
            : "Select a patient to get started.",
          actions(
            b("All lab work", "lw-back"),
            writer() && current() ? b("Detailed order", "lw-start", "") : "",
          ),
        ) +
        panel(
          "Orders",
          all.length
            ? table(
                ["Case", "Laboratory", "Due", "Status", ""],
                all.map((r) =>
                  row([
                    compact(r.description, r.slip_id ? "Order #" + r.slip_id : "Simple case"),
                    esc(r.lab_snapshot?.name),
                    esc(r.due_date),
                    badge(r.status),
                    actions(
                      b("Open case", (r.slip_id ? "lw-open:" : "lw-legacy:") + r.id),
                      writer() && !r.slip_id && ["draft", "sent"].includes(r.status)
                        ? b("Add order", "lw-revise:" + r.id)
                        : "",
                    ),
                  ]),
                ),
              )
            : notice("No laboratory cases have been recorded for this patient."),
        )
      );
    }
    const s = slip(c.slip_id),
      previous = rows("lab_slips")
        .filter((p) => p.case_id === c.id && p.id !== s.id)
        .reverse();
    const next =
      {
        draft: ["sent", "cancelled"],
        sent: ["received", "cancelled"],
        received: ["delivered", "cancelled"],
      }[c.status] || [];
    return (
      toolbar(
        esc(c.description),
        `Case #${c.id} · ${esc(s.chart_name)} · ${esc(c.status)} · Due ${esc(c.due_date)}`,
        actions(
          b("Patient cases", "lw-reset"),
          b("Print order", `lw-print:${s.id}`),
          writer() && ["draft", "sent"].includes(c.status)
            ? b("Revise order", `lw-revise:${c.id}`)
            : "",
          ...(writer()
            ? next.map((status, i) =>
                b(`Mark ${status}`, `lw-status:${c.id}:${status}`, i ? "secondary" : ""),
              )
            : []),
        ),
      ) +
      panel("Work order #" + s.id, body(s), badge(c.status)) +
      (previous.length
        ? panel(
            "Earlier work orders",
            previous
              .map(
                (o) =>
                  `<details class="lw-history"><summary>Order #${o.id} · ${esc(o.description)} · ${esc(money(o.cost_cents))}</summary>${body(o)}${b("Print earlier order", `lw-print:${o.id}`)}</details>`,
              )
              .join(""),
          )
        : "") +
      panel(
        "Case history",
        table(
          ["When", "Status", "Update", "Staff"],
          c.history
            .slice()
            .reverse()
            .map((h) => row([date(h.at), badge(h.status), esc(h.note), esc(h.actor_name)])),
        ),
      )
    );
  }
  window.addEventListener("enamel-logout", () => {
    focus = 0;
  });
  section("Chart", "Chart & history", "Lab cases", patientCases, viewer);
  window.enamelLabwork = { open, print, revise, preview };
})();

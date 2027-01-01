"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    notice,
    facts,
    requestId,
    paper,
    download,
    summary,
    actions,
    remote,
    byId: get,
    records: rows,
    note,
    confirm,
  } = workspace;
  const writable = () => role("admin", "clinician"),
    readable = () => writable() || role("read_only");
  const labels = {
    pending: "Needs review",
    assigned: "Assigned",
    attempted: "Contact attempted",
    callback: "Callback due",
    resolved: "Resolved",
    excluded: "Excluded after review",
    changed: "Match changed",
    open: "Open",
    closed: "Closed",
  };
  const badgeFor = (s) =>
    `<span class="notice-pill ${["resolved", "excluded", "closed"].includes(s) ? "done" : ""}">${esc(labels[s] || s)}</span>`;
  const personName = (pid) =>
    pid ? `${patient(pid)?.name || "Chart"} · #${pid}` : "Unassigned issues";
  const ownerField = (id = window.enamelStaff.id) =>
    select(
      "owner_id",
      "Reviewer",
      rows("team")
        .filter((s) => ["admin", "clinician"].includes(s.role))
        .map((s) => [s.id, s.name]),
      id,
      "required",
    );
  const active = (n) => n.status === "open",
    lastReview = (n, g) => n.reviews?.find((r) => r.id === g.last_id);
  const owner = (n, g) => lastReview(n, g)?.owner || n.owner;
  const when = (n, g) => lastReview(n, g)?.due_date || n.due_date;
  const dateField = (v = localDate()) =>
    field("due_date", "Review by", "date", v, `min="${localDate()}" required`);
  const same = (a, b) =>
    a &&
    b &&
    a.trim().replace(/[a-z]/g, (c) => c.toUpperCase()) ===
      b.trim().replace(/[a-z]/g, (c) => c.toUpperCase());
  const findMatches = (d) =>
    rows("product_notices").filter((n) => {
      if (!active(n) || d.status === "void") return false;
      const { item_id, batches, manufacturer, serials } = n.scope;
      const batch = batches.some((v) => same(v, d.batch));
      return (
        (item_id && item_id === d.item_id && batch) ||
        (same(manufacturer, d.manufacturer) && (batch || serials.some((s) => same(s, d.serial))))
      );
    });
  window.enamelNotices = {
    blocks: (l) => findMatches(l).length > 0,
    links(d, lot = false) {
      const matches = findMatches(d);
      return matches.length
        ? matches
            .map((n) => b(`Notice ${n.reference}`, `notice-open:${n.id}`, "secondary notice-link"))
            .join("")
        : lot && writable()
          ? b("New notice", `notice-new:${d.id}`)
          : "";
    },
  };
  let currentId = 0,
    data = [],
    preview = null,
    term = "",
    queue = "open",
    scope = "all";
  const chosen = () => data.find((n) => n.id === currentId);
  function reset() {
    currentId = 0;
    preview = null;
    data = [];
    term = "";
    queue = "open";
    scope = "all";
  }
  window.addEventListener("enamel-logout", reset);
  const overview = (s) =>
    [
      s.name ? `${s.sku} · ${s.name}` : "",
      s.manufacturer,
      s.batches.length ? `Lot ${s.batches.join(", ")}` : "",
      s.serials.length ? `Serial ${s.serials.join(", ")}` : "",
    ]
      .filter(Boolean)
      .join(" · ");
  const metrics = (t) =>
    summary([
      [
        "Patient charts",
        t.groups.filter((g) => g.patient_id).length,
        t.groups.some((g) => !g.patient_id) ? "Plus unassigned use" : "Matched history",
      ],
      [
        "Stock on hand",
        t.units,
        `${t.lots.length} stock ${t.lots.length === 1 ? "entry" : "entries"}`,
      ],
      ["Units issued", t.issued, "Across locations"],
      ["Devices", t.devices, "May share stock issues"],
    ]);
  const outstanding = (n) => n.trace.groups.filter((g) => !g.done),
    late = (n) =>
      active(n) &&
      (n.due_date < localDate() || outstanding(n).some((g) => when(n, g) < localDate()));
  const mine = (n) =>
    n.owner?.id === window.enamelStaff.id ||
    outstanding(n).some((g) => owner(n, g)?.id === window.enamelStaff.id);
  function listBody() {
    const list = data
      .filter(
        (n) =>
          queue === "all" ||
          (queue === "open"
            ? active(n) || n.trace.pending > 0
            : queue === "mine"
              ? mine(n) && active(n)
              : queue === "late"
                ? late(n)
                : n.status === queue),
      )
      .filter((n) =>
        [
          n.reference,
          n.issuer,
          n.owner.name,
          overview(n.scope),
          ...n.trace.groups.map((g) => personName(g.patient_id)),
        ]
          .join(" ")
          .toLowerCase()
          .includes(term.toLowerCase().trim()),
      );
    if (!list.length)
      return notice(
        data.length
          ? "No notices match those filters."
          : "Record a fictional supplier or manufacturer notice to review stock across locations and look up affected charts.",
      );
    return list
      .map(
        (n) =>
          `<article class="notice-row"><div><small>${esc(n.issuer)} · ${esc(n.received)}</small><h3>${esc(n.reference)}</h3><p>${esc(overview(n.scope))}</p></div><div>${!active(n) && n.trace.pending ? badgeFor("changed") : badgeFor(n.status)}<p>${n.trace.pending} to review · ${n.trace.units} in stock</p></div><div><b>${esc(n.owner.name)}</b><p class="${late(n) ? "notice-late" : ""}">${active(n) ? `Due ${esc(n.due_date)}` : "Closed"}</p></div>${b("View notice", `notice-open:${n.id}`)}</article>`,
      )
      .join("");
  }
  function worklist() {
    const all = data.filter(active),
      toReview = all.flatMap(outstanding);
    return (
      toolbar(
        "Product notices",
        "Track manually entered supplier and manufacturer notices. No messages are sent.",
        b("Refresh", "refresh") + (writable() ? b("New notice", "notice-new", "") : ""),
      ) +
      summary([
        ["Open notices", all.length, `${data.length} total`],
        ["Follow-ups", toReview.length, "Including unassigned use"],
        ["Overdue", all.filter(late).length, "Notices or follow-ups"],
        [
          "Changed after close",
          data.filter((n) => !active(n) && n.trace.pending).length,
          "Check for new matches",
        ],
      ]) +
      panel(
        "Practice register",
        `<div class="rcm-filters" id="notice-filters">${field("q", "Patient, lot or reference", "search", term)}${select(
          "queue",
          "Show notices",
          [
            ["open", "Open or changed"],
            ["mine", "Assigned to me"],
            ["late", "Overdue"],
            ["closed", "Closed"],
            ["all", "All notices"],
          ],
          queue,
        )}</div><div id="notice-results">${listBody()}</div>`,
      )
    );
  }
  function scopeInfo(n) {
    const s = n.scope;
    return `<div class="notice-text">${facts({ Reference: n.reference, Issuer: n.issuer, Received: n.received, Reviewer: n.owner.name, "Review by": n.due_date, "Stock item": s.name ? `${s.sku} · ${s.name}` : "No inventory hold", Manufacturer: s.manufacturer, Lots: s.batches.join(", "), Serials: s.serials.join(", ") })}<p>${esc(n.details)}</p></div>`;
  }
  function inventory(t) {
    if (!t.holds.length)
      return notice("Device matching only. No inventory item is covered by this notice.");
    const h = t.holds.map((l) => `${l.batch} · ${l.held ? "On hold" : "No hold"}`).join(" / ");
    return (
      `<p class="notice-keys">${esc(h)}</p>` +
      (t.lots.length
        ? table(
            ["Lot", "Location", "Expiry", "Remaining"],
            t.lots.map((l) =>
              row([
                esc(l.batch),
                esc(l.location),
                esc(l.expiry || "—"),
                `${esc(l.quantity)} ${esc(l.unit)}`,
              ]),
            ),
          )
        : notice("No stock entries yet. Holds apply when a matching lot is received."))
    );
  }
  function explain(e) {
    if (e.type === "issue")
      return `Issue #${e.id} · ${e.quantity} ${e.quantity === 1 ? "unit" : "units"} · Lot ${e.batch} · ${e.location} · ${date(e.created_at)}`;
    return [
      `${e.component} #${e.id} · Tooth ${e.tooth}`,
      e.manufacturer,
      e.system,
      e.serial ? `Serial ${e.serial}` : "",
      e.batch ? `Lot ${e.batch}` : "",
      e.use_id ? `Issue #${e.use_id}` : "",
      e.source === "outside" ? "Outside placement" : "",
      e.placed_on,
      e.status,
    ]
      .filter(Boolean)
      .join(" · ");
  }
  const listEvidence = (g) =>
    g.evidence.length
      ? `<ul class="notice-evidence">${g.evidence.map((e) => `<li>${esc(explain(e))}</li>`).join("")}</ul>`
      : notice(
          "This entry matched earlier. The current register no longer matches. Review the earlier evidence before deciding.",
        );
  function event(r) {
    return `<div class="notice-event">${badgeFor(r.outcome)} <small>${esc(r.recorded_by.name)} · ${esc(date(r.created_at))}</small><p>${esc(r.note)}</p>${r.due_date ? `<small>${esc(r.owner.name)} · Due ${esc(r.due_date)}</small>` : ""}</div>`;
  }
  function matches(n, printing = false, initial = false) {
    const groups = n.trace.groups.filter(
      (g) =>
        printing ||
        initial ||
        scope === "all" ||
        (scope === "pending" && !g.done) ||
        (scope === "mine" && !g.done && owner(n, g).id === window.enamelStaff.id) ||
        (scope === "done" && g.done),
    );
    return (
      groups
        .map((g) => {
          const pid = g.patient_id,
            reviewer = owner(n, g),
            dt = when(n, g);
          const history = (n.reviews || []).filter((r) => r.patient_id === pid).reverse();
          const opening = n.at_open?.find((v) => v.patient_id === pid);
          const chart = pid
            ? g.evidence.find((e) => e.type === "device")
              ? "Implants"
              : "Materials"
            : "";
          return `<article class="notice-group" data-subject="${pid}"><header><div><h3>${esc(personName(pid))}</h3><small>${esc(reviewer.name)}${g.done ? "" : ` · <span class="${dt < localDate() ? "notice-late" : ""}">Due ${esc(dt)}</span>`}</small></div>${badgeFor(g.status)}</header>${listEvidence(g)}
    ${history.length || opening ? `<details ${printing ? "open" : ""}><summary>Earlier evidence and reviews · ${history.length}</summary>${history.map((r) => event(r) + listEvidence(r)).join("")}${opening ? `<small>At opening</small>${listEvidence(opening)}` : ""}</details>` : ""}
    ${printing || initial ? "" : actions(pid ? b(`View ${chart.toLowerCase()}`, `jump:Chart:${pid}:${chart}`) : "", active(n) && writable() ? b("Record review", `notice-review:${pid}`, "") : "")}</article>`;
        })
        .join("") ||
      notice(
        n.trace.groups.length
          ? "No matches in this view."
          : "No linked issues or devices match the entered identifiers.",
      )
    );
  }
  function journal(n) {
    return `<div class="notice-journal">${n.reviews
      .filter((r) => r.trace)
      .reverse()
      .map(
        (r) =>
          `<details><summary>${esc(labels[r.outcome])} · ${esc(date(r.created_at))} · ${esc(r.recorded_by.name)}</summary>${event(r)}${inventory(r.trace)}${r.trace.groups.map((g) => `<b>${esc(personName(g.patient_id))}</b> · ${badgeFor(g.status)}${listEvidence(g)}`).join("")}</details>`,
      )
      .join("")}
  <details><summary>Opened · ${esc(date(n.created_at))} · ${esc(n.recorded_by.name)}</summary>${n.opening_stock.map((s) => `<p>${esc(s.batch)} · ${esc(s.location)} · ${s.quantity} ${esc(s.unit)}</p>`).join("") || "<p>No on-hand entries at opening.</p>"}</details></div>`;
  }
  function detail(n, initial = false) {
    const title = initial ? "Review affected records" : `Notice ${n.reference}`;
    const actionButtons = initial
      ? b("Edit notice", "notice-edit") + b("Confirm notice", "notice-confirm", "")
      : b("Print trace", "notice-print") +
        b("Export trace", "notice-export") +
        (role("admin")
          ? b(
              active(n) ? "Close notice" : "Reopen notice",
              "notice-status",
              "",
              active(n) && n.trace.pending ? "disabled" : "",
            )
          : "");
    return (
      toolbar(
        esc(title),
        initial
          ? "Preview only. Review all locations, patients and unassigned issues."
          : `${esc(n.issuer)} · ${labels[n.status]}`,
        b("All notices", "notice-back") + actionButtons,
      ) +
      metrics(n.trace) +
      panel("Notice details", scopeInfo(n)) +
      panel(
        "Inventory by location",
        inventory(n.trace) +
          (initial && n.trace.holds.length
            ? notice(
                "Opening places all listed lots on hold, including future receipts. Closing leaves the holds in place.",
              )
            : ""),
      ) +
      panel(
        `Matched records · ${n.trace.pending} to review`,
        (!initial && !active(n) && n.trace.pending
          ? notice(
              "Matches changed after closure. Ask an administrator to review and reopen this notice.",
            )
          : "") +
          (!initial
            ? `<div class="rcm-filters" id="notice-scope">${select(
                "scope",
                "Matching records",
                [
                  ["all", "All matches"],
                  ["pending", "Needs review"],
                  ["mine", "Assigned to me"],
                  ["done", "Resolved or excluded"],
                ],
                scope,
              )}</div>`
            : "") +
          `<div class="notice-groups" id="notice-matches">${matches(n, false, initial)}</div>`,
      ) +
      (initial ? "" : panel("Notice history", journal(n)))
    );
  }
  function draw() {
    if (preview) return detail({ ...preview.notice, trace: preview.trace }, true);
    return remote("notices/view", (items) => {
      data = items.reverse();
      return chosen() ? detail(chosen()) : worklist();
    });
  }
  section("Supplies", "Inventory", "Product notices", draw, readable);
  function navigate(id = 0) {
    if ($("#work-paper")?.open) $("#work-paper").close();
    currentId = Number(id);
    preview = null;
    scope = "all";
    go("Supplies", "Product notices");
  }
  action("notice-back", () => navigate());
  action("notice-open", navigate);
  document.addEventListener("input", (e) => {
    if (e.target.closest("#notice-filters")) {
      if (e.target.name === "q") term = e.target.value;
      if (e.target.name === "queue") queue = e.target.value;
      $("#notice-results").innerHTML = listBody();
    }
    if (e.target.closest("#notice-scope") && chosen()) {
      scope = e.target.value;
      $("#notice-matches").innerHTML = matches(chosen());
    }
  });
  function compose(input = {}) {
    const lines = (s) =>
      s
        .split(/\r?\n/)
        .map((t) => t.trim())
        .filter(Boolean);
    const epoch = window.enamelSessionEpoch;
    dialog(
      "New product notice",
      note(
        "Transcribe a fictional notice. Use an inventory item to hold exact lot numbers. Enter a manufacturer to include outside device placements by lot or serial number.",
      ) +
        field(
          "reference",
          "Notice reference",
          "text",
          input.reference || "",
          "required maxlength=200",
        ) +
        field("issuer", "Issuer", "text", input.issuer || "", "required maxlength=200") +
        field(
          "received",
          "Date received",
          "date",
          input.received || localDate(),
          `max="${localDate()}" required`,
        ) +
        ownerField(input.owner_id) +
        dateField(input.due_date) +
        select(
          "item_id",
          "Inventory item",
          [
            ["", "Devices only · no stock hold"],
            ...rows("supply_items").map((i) => [
              i.id,
              `${i.sku} · ${i.name}${i.active ? "" : " · archived"}`,
            ]),
          ],
          input.item_id || "",
        ) +
        field(
          "manufacturer",
          "Device manufacturer",
          "text",
          input.manufacturer || "",
          "maxlength=200",
        ) +
        note(
          "Use one identifier per line, up to 25 in each list. The search matches exact values and ignores capitalization for A–Z. Verify spelling and punctuation.",
        ) +
        field("batches", "Lot numbers", "textarea", input.batches?.join("\n") || "") +
        field("serials", "Device serial numbers", "textarea", input.serials?.join("\n") || "") +
        field("details", "Notice details", "textarea", input.details || "", "required"),
      async (d) => {
        const input = {
          ...d,
          item_id: Number(d.item_id) || null,
          owner_id: Number(d.owner_id),
          batches: lines(d.batches),
          serials: lines(d.serials),
        };
        const result = await api("notices/preview", input);
        if (epoch === window.enamelSessionEpoch) {
          preview = { input, ...result };
          currentId = 0;
          scope = "all";
          go("Supplies", "Product notices");
        }
        return { skipReload: true };
      },
      "Preview matches",
      true,
    );
  }
  action("notice-new", (id) => {
    const l = get("supply_lots", id);
    if ($("#work-paper")?.open) $("#work-paper").close();
    compose(l ? { item_id: l.item_id, batches: [l.batch] } : {});
  });
  action("notice-edit", () => compose(preview.input));
  action("notice-confirm", () => {
    const { input, trace } = preview,
      request_id = requestId(),
      epoch = window.enamelSessionEpoch;
    dialog(
      "Open notice",
      note(
        `${input.reference} · ${trace.groups.length} review groups. ${trace.holds.length ? `Keep ${trace.holds.length} listed lots on hold across the practice.` : "Device matching only. No inventory hold."}`,
      ) + confirm("I reviewed the identifiers and matched records."),
      async (d) => {
        const saved = await api("notices/open", {
          notice: input,
          digest: trace.digest,
          request_id,
          confirm: !!d.confirm,
        });
        if (epoch === window.enamelSessionEpoch) {
          currentId = saved.id;
          preview = null;
        }
      },
      "Open notice",
    );
  });
  const base = (n) => ({
    notice_id: n.id,
    revision: n.revision,
    digest: n.trace.digest,
    request_id: requestId(),
  });
  action("notice-review", (id) => {
    const n = chosen(),
      pid = Number(id),
      g = n.trace.groups.find((g) => g.patient_id === pid),
      q = base(n);
    const options = [
      "assigned",
      ...(pid ? ["attempted", "callback"] : []),
      "resolved",
      "excluded",
    ].map((k) => [k, labels[k]]);
    dialog(
      "Record review",
      note(
        `${n.reference} · ${personName(pid)}. Document work performed outside Enamel. No contact is sent.`,
      ) +
        select("outcome", "Review outcome", options) +
        ownerField(owner(n, g).id) +
        dateField(when(n, g) < localDate() ? localDate() : when(n, g)) +
        field("note", "Review notes", "textarea", "", "required") +
        confirm("I reviewed the matching records and confirm this entry."),
      (d) =>
        api("notices/review", {
          ...q,
          patient_id: pid,
          note: d.note,
          outcome: d.outcome,
          owner_id: Number(d.owner_id),
          due_date: d.due_date || "",
          confirm: !!d.confirm,
        }),
      "Save review",
    );
    const form = $("#form");
    form.elements.outcome.onchange = () => {
      const due = form.elements.due_date,
        done = ["resolved", "excluded"].includes(form.elements.outcome.value);
      due.disabled = done;
      due.required = !done;
      due.parentElement.hidden = done;
    };
  });
  action("notice-status", () => {
    const n = chosen(),
      closing = active(n),
      q = base(n);
    const title = closing ? "Close notice" : "Reopen notice";
    dialog(
      title,
      note(
        closing
          ? "Closing keeps stock on hold. Administrators can release individual lots in Inventory after every related notice is closed."
          : "Reopening reapplies all listed lot holds. Earlier evidence and follow-up history are preserved.",
      ) +
        (closing ? "" : ownerField(n.owner.id) + dateField()) +
        field(
          "note",
          closing ? "Resolution and stock disposition" : "Reason for reopening",
          "textarea",
          "",
          "required",
        ) +
        confirm(`I confirm the change for ${n.reference}.`),
      (d) =>
        api("notices/status", {
          ...q,
          status: closing ? "closed" : "open",
          note: d.note,
          confirm: !!d.confirm,
          ...(closing ? {} : { owner_id: Number(d.owner_id), due_date: d.due_date }),
        }),
      title,
    );
  });
  action("notice-print", () => {
    const n = chosen();
    paper(
      "Product notice trace",
      `<article><small>Internal review · ${esc(localDate())}</small><h2>${esc(n.reference)} · ${esc(labels[n.status])}</h2>${scopeInfo(n)}${inventory(n.trace)}<h3>Patient and issue history</h3>${matches(n, true)}${journal(n).replaceAll("<details>", "<details open>")}</article>`,
    );
  });
  action("notice-export", () => {
    const n = chosen();
    return download(
      `notice-${n.id}-${localDate()}`,
      [
        [
          "Notice",
          "Issuer",
          "Status",
          "Patient ID",
          "Chart",
          "Review",
          "Reviewer",
          "Due",
          "Record type",
          "ID",
          "Lot",
          "Serial",
          "Location",
          "Quantity issued",
          "Tooth",
          "Linked issue",
          "Details",
        ],
        ...n.trace.groups.flatMap((g) =>
          (g.evidence.length ? g.evidence : [null]).map((e) => [
            n.reference,
            n.issuer,
            n.status,
            g.patient_id || "",
            personName(g.patient_id),
            labels[g.status],
            owner(n, g).name,
            g.done ? "" : when(n, g),
            e?.type,
            e?.id,
            e?.batch,
            e?.serial,
            e?.location,
            e?.quantity,
            e?.tooth,
            e?.use_id,
            e ? explain(e) : "Historical match only",
          ]),
        ),
      ],
      "csv",
    );
  });
})();

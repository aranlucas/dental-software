"use strict";
(() => {
  const {
    byId: get,
    records,
    role,
    section,
    go,
    action,
    button: b,
    actions,
    paper,
    download,
    dialog,
    confirm,
    requestId,
    facts,
    notice,
    summary,
    select,
    remote,
  } = workspace;
  const { read, write, at, label } = window.enamelInstrumentDirectory;
  const { name, stages, loadKind, open, last, mark, time } = window.enamelInstruments;
  const title = "Pack trace",
    steps = "instrument_trace_reviews",
    signs = "instrument_trace_signoffs",
    base = "instruments/trace",
    eventKind = "instrument_pack_events";
  const outcomes = {
    assigned: "Assigned for review",
    missing: "Location unknown",
    located: "Located",
    withdrawn: "Permanently withdrawn",
    verified: "Correction reviewed",
    callback: "Callback planned",
    attempted: "Contact attempted",
    resolved: "Follow-up completed",
    excluded: "No further action recorded",
  };
  const pending = new Set(["assigned", "missing", "attempted", "callback"]);
  const blank = () => ({ state: "", machine: "", q: "", from: "", through: "", owner: "" });
  let filters = blank(),
    focus = 0,
    choices = [],
    board = [];
  const withdrawn = () =>
    new Set(
      records(steps)
        .filter((a) => a.outcome === "withdrawn")
        .flatMap((a) => a.rows.map((r) => r.code)),
    );
  const reviewers = () => choices.map((p) => [p.id, p.name]);
  const identity = (r) =>
    r.patient_id ? `${patient(r.patient_id)?.name || "Chart"} · #${r.patient_id}` : "";
  const packTitle = (r) =>
    r.removed
      ? "Withdrawn"
      : r.patient_id
        ? "Linked to visit"
        : r.corrected
          ? "Retracted link"
          : "No use recorded";
  const outcome = (r) =>
    r.removed
      ? outcomes.withdrawn
      : outcomes[r.current?.outcome] || (r.pending ? "Review needed" : "—");
  const latest = (id) => board.find((x) => x.load_id === +id);
  const assigned = (r) => r.pending && r.current?.owner;
  const choose = (r, t) => {
    const q = filters.q.toLowerCase();
    if (filters.owner && assigned(r)?.id !== +filters.owner) return false;
    switch (filters.state) {
      case "open":
        if (!t.incident || t.closed) return false;
        break;
      case "pending":
        if (!r.pending) return false;
        break;
      case "due":
        if (!assigned(r) || r.current.due_date > localDate()) return false;
        break;
      case "linked":
        if (!r.patient_id) return false;
        break;
      case "affected":
        if (!r.patient_id || !t.incident || t.closed) return false;
        break;
      case "closed":
        if (!t.closed) return false;
        break;
      case "withdrawn":
        if (!r.removed) return false;
        break;
      case "corrected":
        if (!r.corrected) return false;
        break;
    }
    return (
      !q ||
      [
        r.code,
        r.label,
        t.l.reference,
        label(at(t.l.device_id)),
        t.l.site?.name,
        identity(r),
        r.appointment_id && `#${r.appointment_id}`,
        r.provider,
      ].some((s) => s?.toLowerCase().includes(q))
    );
  };
  function query() {
    const machines = [...new Map(board.map(({ l }) => [l.machine, label(at(l.device_id))]))];
    const owners = [
      ...new Map([
        ...board.flatMap((t) =>
          t.rows.filter(assigned).map((r) => [r.current.owner.id, r.current.owner.name]),
        ),
        ...reviewers(),
      ]),
    ];
    return `<div id="it-query" class="rcm-filters">${field("q", "Pack, load, visit or patient", "search", filters.q)}
     ${select("machine", "Machine", [["", "All machines"], ...machines], filters.machine)}
     ${select(
       "state",
       "Trace status",
       [
         ["", "All packs"],
         ["open", "Open loads"],
         ["pending", "Packs to review"],
         ["due", "Due by today"],
         ["affected", "Linked visits on open loads"],
         ["linked", "All visit links"],
         ["closed", "Signed off"],
         ["withdrawn", "Withdrawn"],
         ["corrected", "Retracted links"],
       ],
       filters.state,
     )}
     ${select("owner", "Assigned to", [["", "Any reviewer"], ...owners], filters.owner)}
     ${field("from", "Load date from", "date", filters.from)}${field("through", "Through", "date", filters.through)}
     ${actions(b("Find packs", "it-filter", ""), b("Clear", "it-reset"))}</div>`;
  }
  function matched() {
    return board.flatMap((t) => {
      const l = t.l,
        day = l.ran_at.slice(0, 10);
      if (
        (filters.machine && l.machine !== +filters.machine) ||
        (filters.from && day < filters.from) ||
        (filters.through && day > filters.through)
      )
        return [];
      return t.rows.filter((r) => choose(r, t)).map((r) => ({ r, t }));
    });
  }
  const status = (t) =>
    t.closed
      ? "Signed off"
      : t.incident
        ? t.pending
          ? `${t.pending} to review`
          : "Ready for sign-off"
        : "";
  const loadCount = (list) => {
    const n = new Set(list.map((x) => x.t.load_id)).size;
    return n === 1 ? "1 load" : n + " loads";
  };
  const overview = (list) =>
    summary([
      ["Packs", list.length, loadCount(list)],
      [
        "Patients",
        new Set(list.filter((x) => x.r.patient_id).map((x) => x.r.patient_id)).size,
        "Active visit links",
      ],
      ["Need review", list.filter((x) => x.r.pending).length, "Held or failed loads"],
      [
        "Due by today",
        list.filter(({ r }) => assigned(r) && r.current.due_date <= localDate()).length,
        "Assigned follow-up",
      ],
    ]);
  function grid(list, detail = false, print = false) {
    if (!list.length) return notice("No packs match this selection.");
    return table(
      [
        ...(detail ? [] : ["Load"]),
        "Pack",
        "Visit link",
        "Review",
        "Owner & due date",
        ...(print ? [] : ["Actions"]),
      ],
      list.map(({ r, t }) =>
        row([
          ...(detail
            ? []
            : [
                `<strong>${esc(name(t.l))}</strong><small>${esc(t.l.ran_at.slice(0, 10))}</small>${mark(t.status)}<small>${esc(status(t))}</small>`,
              ]),
          `<code>${esc(r.code)}</code><small>${esc(r.label)}</small>${r.expires ? `<small>Exp ${esc(r.expires)}</small>` : ""}`,
          r.patient_id
            ? `${esc(identity(r))}<small>Visit #${r.appointment_id} · ${esc(time(r.used_at))}</small><small>${esc(r.provider)}</small>`
            : esc(packTitle(r)),
          `<span class="${r.pending ? "inst-flag" : ""}">${esc(outcome(r))}</span>`,
          assigned(r)
            ? `${esc(r.current.owner.name)}<small class="${r.current.due_date <= localDate() ? "inst-flag" : ""}">${esc(r.current.due_date)}</small>`
            : "—",
          ...(print
            ? []
            : [
                actions(
                  !detail ? b("View load", "it-focus:" + t.load_id) : "",
                  r.patient_id ? b("View chart", "iv-open:" + r.appointment_id) : "",
                  write() && t.incident && !t.closed && !r.removed
                    ? b("Review", "it-step:" + t.load_id + ":" + r.code, "")
                    : "",
                ),
              ]),
        ]),
      ),
    );
  }
  function register() {
    const list = matched();
    return (
      toolbar(
        title,
        "Search by code or visit, then account for each pack on a hold or failed load.",
        actions(
          b("Load register", "il-back"),
          b("Open reviews", "it-open"),
          b("My follow-ups", "it-mine"),
        ),
      ) +
      query() +
      overview(list) +
      panel(
        "Matching packs",
        grid(list),
        list.length ? actions(b("Print trace", "it-print"), b("Export register", "it-csv")) : "",
      )
    );
  }
  function history(t) {
    const items = [...records(steps), ...records(signs)]
      .filter((r) => r.load_id === t.load_id)
      .sort((a, b) => b.id - a.id);
    const links = records(eventKind)
      .filter((e) => e.load_id === t.load_id)
      .reverse();
    return (
      (links.length
        ? panel(
            "Visit link history",
            table(
              ["Date", "Code", "Record", "Chart", "Visit"],
              links.map((r) =>
                row([
                  esc(new Date(r.created_at).toLocaleString()),
                  `<code>${esc(r.code)}</code>`,
                  esc(r.action === "used" ? "Linked" : "Retracted"),
                  esc(identity(r)),
                  b(`Visit #${r.appointment_id}`, "iv-open:" + r.appointment_id),
                ]),
              ),
            ),
          )
        : "") +
      (items.length
        ? panel(
            "Trace history",
            table(
              ["Recorded", "Decision", "Packs", "Outcome", "Staff note"],
              items.map((e) =>
                row([
                  `${esc(new Date(e.created_at).toLocaleString())}<small>${esc(e.recorded_by.name)}</small>`,
                  `#${e.decision_id}${e.decision_id === t.decision_id ? "" : "<small>Earlier decision</small>"}`,
                  e.status
                    ? `All ${e.rows.length}`
                    : e.rows.map((v) => `<code>${esc(v.code)}</code>`).join("<br>"),
                  `${esc(e.status ? (e.status === "closed" ? "Signed off" : "Reopened") : outcomes[e.outcome])}${e.owner ? `<small>${esc(e.owner.name)} · ${esc(e.due_date)}</small>` : ""}`,
                  esc(e.note),
                ]),
              ),
            ),
          )
        : "")
    );
  }
  function detail(t) {
    if (!t) return notice("This load has no packs to trace. Refresh the register.");
    const { l } = t,
      list = t.rows.map((r) => ({ r, t })),
      decision = last(l);
    return (
      toolbar(
        esc(name(l)),
        esc(time(l.ran_at) + " · " + stages[t.status]),
        actions(
          b("All packs", "it-back"),
          b("Load record", "il-open:" + l.id),
          b("Print trace", "it-print"),
        ),
      ) +
      (t.incident
        ? panel(
            "Trace review",
            `<div class="body">${facts({ "Load decision": stages[t.status], "Evidence reference": decision.reference, "Recorded by": decision.recorded_by.name, Progress: status(t), "Decision note": decision.note })}${notice(t.closed ? "This review is signed. Any change to a recorded visit link reopens the review." : t.pending ? "Account for unused packs together. Review each patient link or correction separately." : "An administrator can sign this review. A separate decision is required to release a held load.")}</div>`,
            actions(
              !t.closed && write() && t.rows.some((x) => !x.link_id && !x.removed)
                ? b("Review unused packs", "it-bulk:" + l.id)
                : "",
              role("admin") && !t.pending
                ? b(t.closed ? "Reopen review" : "Sign off", "it-sign:" + l.id, "")
                : "",
            ),
          )
        : "") +
      overview(list) +
      panel("All packs in this load", grid(list, true)) +
      history(t)
    );
  }
  function draw() {
    return `<div class="inst it-trace">${remote(base, (data) => {
      choices = data.reviewers;
      board = data.loads.map((t) => ({ ...t, l: get(loadKind, t.load_id) }));
      if (
        board.some(
          (t) =>
            !t.l ||
            (last(t.l)?.id || 0) !== t.decision_id ||
            t.rows.some(
              (r) =>
                (r.link_id && !get(eventKind, r.link_id)) ||
                (r.current && !get(steps, r.current.id)),
            ) ||
            (t.last_id && !get(signs, t.last_id)),
        )
      ) {
        board = [];
        return (
          notice("The pack records changed. Reload before reviewing this trace.") +
          b("Reload records", "refresh")
        );
      }
      board.sort(
        (a, b) =>
          Number(b.incident && !b.closed) - Number(a.incident && !a.closed) ||
          b.l.ran_at.localeCompare(a.l.ran_at) ||
          b.load_id - a.load_id,
      );
      return (
        (focus ? detail(latest(focus)) : register()) +
        `<p class="inst-caption">Staff records only. Follow-up entries do not send messages. Printed traces name the linked patients. CSV exports use chart numbers and omit staff notes.</p>`
      );
    })}</div>`;
  }
  function navigate(id = 0) {
    focus = +id;
    go("Supplies", title);
  }
  const criteria = (t) => ({
    load_id: t.load_id,
    decision_id: t.decision_id,
    digest: t.digest,
    last_id: t.last_id,
    confirm: true,
    request_id: requestId(),
  });
  function step(id, code) {
    const t = latest(id),
      selectRows = t.rows.filter((r) => (code ? r.code === code : !r.link_id && !r.removed));
    if (!selectRows.length || !t.incident || t.closed)
      throw Error("Reload this trace to check the current review.");
    const single = code ? selectRows[0] : null,
      cur = single?.current;
    const kinds = single?.patient_id
      ? ["assigned", "callback", "attempted", "resolved", "excluded"]
      : single?.corrected
        ? ["assigned", "verified", "withdrawn"]
        : ["assigned", "missing", "located", "withdrawn"];
    const choices = selectRows
      .map(
        (r) =>
          `<label class="work-check"><input type="checkbox" name="trace_pack" value="${esc(r.code)}" ${r.pending ? "checked" : ""}> <span><code>${esc(r.code)}</code> · ${esc(r.label)} · ${esc(outcome(r))}</span></label>`,
      )
      .join("");
    const data = criteria(t);
    dialog(
      single ? "Review pack " + code : "Review unused packs",
      `<div class="wide">${facts({ Load: name(t.l), Status: stages[t.status], Record: single ? packTitle(single) : null, Patient: single && identity(single), Visit: single?.appointment_id ? `#${single.appointment_id} · ${time(single.used_at)} · ${single.provider}` : null, "Last review": single && outcome(single), "Staff note": cur && get(steps, cur.id)?.note })}</div>` +
        (single
          ? ""
          : `<fieldset class="it-choose wide"><legend>Unused packs on this load</legend>${choices}</fieldset>`) +
        select(
          "outcome",
          "Review outcome",
          [["", "Choose outcome"], ...kinds.map((k) => [k, outcomes[k]])],
          "",
          'id="it-kind" required',
        ) +
        `<div class="wide it-follow" id="it-follow" hidden>${select("owner", "Clinical reviewer", [["", "Select reviewer"], ...reviewers()], cur?.owner?.id || window.enamelStaff.id)}${field("due", "Review due", "date", cur?.due_date >= localDate() ? cur.due_date : localDate(), `min="${esc(localDate())}"`)}</div>
       <div class="wide" id="it-withdraw" hidden>${notice("Withdrawal is permanent. These codes will remain unavailable for use and printing, even if this load is released.")}${workspace.check("permanent", "Permanently withdraw the selected codes")}</div>` +
        field("note", "Private review note", "textarea", "", "required") +
        confirm("I checked these packs and the recorded outcome."),
      async (d) => {
        const codes = single
          ? [code]
          : [...document.querySelectorAll('#fields [name="trace_pack"]:checked')].map(
              (x) => x.value,
            );
        if (!codes.length) throw Error("Select at least one pack.");
        if (d.outcome === "withdrawn" && !d.permanent)
          throw Error("Confirm the permanent withdrawal.");
        await api(base + "/review", {
          ...data,
          codes,
          outcome: d.outcome,
          note: d.note,
          ...(pending.has(d.outcome) ? { owner_id: +d.owner, due_date: d.due } : {}),
        });
      },
      "Save review",
      !single,
    );
    const change = () => {
      const kind = $("#it-kind").value,
        follow = pending.has(kind);
      $("#it-follow").hidden = !follow;
      $("#it-follow")
        .querySelectorAll("input,select")
        .forEach((node) => {
          node.disabled = !follow;
          node.required = follow;
        });
      $("#it-withdraw").hidden = kind !== "withdrawn";
      const permanent = $("#it-withdraw input");
      permanent.required = kind === "withdrawn";
      permanent.checked = false;
      permanent.disabled = !permanent.required;
      $('#fields [name="confirm"]').checked = false;
    };
    $("#it-kind").addEventListener("change", change);
    $("#fields .it-choose")?.addEventListener("change", () => {
      $('#fields [name="confirm"]').checked = false;
      $("#it-withdraw input").checked = false;
    });
    change();
  }
  function sign(id) {
    const t = latest(id),
      data = criteria(t);
    const status = t.closed ? "reopened" : "closed";
    dialog(
      t.closed ? "Reopen review" : "Sign off load review",
      `<div class="wide">${facts({ Load: name(t.l), Decision: stages[t.status], Packs: t.rows.length, "Visit links": t.linked, Withdrawn: t.rows.filter((r) => r.removed).length })}${notice(t.closed ? "A reopened review blocks lifting the hold. Prior signatures remain on file." : "This closes the trace review only. The recorded decision remains in force.")}</div>` +
        field("note", "Sign-off note", "textarea", "", "required") +
        confirm(
          t.closed
            ? "I reviewed the reason to reopen this trace."
            : "I reviewed the load, all pack records and visit follow-up.",
        ),
      async (d) => {
        await api(base + "/status", { ...data, status, note: d.note });
      },
      t.closed ? "Reopen trace" : "Confirm sign-off",
    );
  }
  function filtered(overrides) {
    filters = { ...blank(), ...overrides };
    navigate();
  }
  section("Supplies", "Inventory", title, draw, read);
  action("it-filter", () => {
    const obj = Object.fromEntries(
      [...document.querySelectorAll("#it-query input,#it-query select")].map((el) => [
        el.name,
        el.value.trim(),
      ]),
    );
    if (obj.from && obj.through && obj.through < obj.from)
      throw Error("Choose a valid load date range.");
    filtered(obj);
  });
  action("it-open", () => filtered({ state: "open" }));
  action("it-mine", () => filtered({ state: "pending", owner: String(window.enamelStaff.id) }));
  action("it-reset", () => filtered({}));
  action("it-focus", navigate);
  action("it-back", () => navigate());
  action("it-bulk", step);
  action("it-step", step);
  action("it-sign", sign);
  const fingerprint = (loads) =>
    JSON.stringify(loads.map((t) => [t.load_id, t.digest, t.last_id]).sort((a, b) => a[0] - b[0]));
  function guard() {
    const selected = focus;
    const value = (loads) =>
      fingerprint(selected ? loads.filter((t) => t.load_id === selected) : loads);
    const original = value(board),
      epoch = window.enamelSessionEpoch;
    return async () => {
      const data = await api(base, undefined, "GET");
      if (epoch !== window.enamelSessionEpoch || original !== value(data.loads))
        throw Error("The trace changed. Reload before printing or exporting.");
    };
  }
  action("it-print", () => {
    const items = focus ? latest(focus).rows.map((r) => ({ r, t: latest(focus) })) : matched();
    paper(
      title,
      `<article class="inst"><h1>Instrument pack trace</h1><p>Confidential · ${esc(localDate())} · ${items.length} packs · current visit links only</p>${grid(items, false, true)}</article>`,
      "",
      guard(),
    );
  });
  action("it-csv", async () => {
    const list = matched();
    await guard()();
    download(
      "pack-trace",
      [
        [
          "Load",
          "Date",
          "Machine",
          "Office",
          "Load record",
          "Sign-off",
          "Code",
          "Type",
          "Expiry",
          "Use",
          "Patient number",
          "Visit",
          "Use time",
          "Review",
          "Owner",
          "Due date",
        ],
        ...list.map(({ r, t }) => [
          t.l.reference,
          t.l.ran_at,
          label(at(t.l.device_id)),
          t.l.site?.name || "",
          stages[t.status],
          status(t),
          r.code,
          r.label,
          r.expires || "",
          packTitle(r),
          r.patient_id || "",
          r.appointment_id || "",
          r.used_at || "",
          outcome(r),
          r.current?.owner?.name || "",
          r.current?.due_date || "",
        ]),
      ],
      "csv",
    );
  });
  function flag(id) {
    if (!read()) return false;
    const used = new Map(
      records(eventKind)
        .filter((e) => e.patient_id === id)
        .map((e) => [e.code, e]),
    );
    return [...used.values()].some((e) => {
      if (e.action !== "used") return false;
      const d = last(get(loadKind, e.load_id));
      if (!["held", "failed"].includes(d?.status)) return false;
      const check = records(steps)
        .filter(
          (v) =>
            v.decision_id === d.id && v.rows.some((c) => c.code === e.code && c.link_id === e.id),
        )
        .at(-1);
      return !check?.complete;
    });
  }
  window.enamelInstrumentTrace = { withdrawn, flag, navigate };
  window.addEventListener("enamel-logout", () => {
    filters = blank();
    choices = [];
    focus = 0;
    board = [];
  });
})();

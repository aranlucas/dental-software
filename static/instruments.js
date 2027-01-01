"use strict";
(() => {
  const {
    byId: get,
    records,
    role,
    section,
    go,
    button: b,
    actions,
    action,
    requestId,
    notice,
    dialog,
    confirm,
    note,
    select,
    summary,
    paper,
    download,
    facts,
  } = workspace;
  const {
    at,
    read,
    write,
    current: entries,
    packs,
    label,
    describe,
    home,
  } = window.enamelInstrumentDirectory;
  const title = "Instrument loads",
    loadKind = "instrument_loads",
    decisionKind = "instrument_decisions";
  const stages = {
    pending: "Pending review",
    released: "Released",
    passed: "Test passed",
    held: "On hold",
    failed: "Failed",
    voided: "Voided",
  };
  const dateTime = () =>
    new Date(Date.now() - new Date().getTimezoneOffset() * 60000).toISOString().slice(0, 16);
  const blank = () => ({ q: "", from: "", through: "", machine: "", stage: "", kind: "" });
  let filter = blank(),
    focus = null,
    next = 0;
  const decisions = (l) => records(decisionKind).filter((e) => e.load_id === l.id);
  const last = (l) => decisions(l).at(-1);
  const stage = (l) => last(l)?.status || "pending";
  const time = (s) => s.replace("T", " · ");
  const mark = (s) => `<span class="inst-badge inst-${s}">${esc(stages[s])}</span>`;
  const name = (l) => `${at(l.device_id)?.details.code} / ${l.reference}`;
  const currentList = () => {
    const q = filter.q.toLowerCase();
    return records(loadKind)
      .filter(
        (l) =>
          (!filter.machine || l.machine === +filter.machine) &&
          (!filter.stage || stage(l) === filter.stage) &&
          (!filter.kind || (l.test ? "test" : "pack") === filter.kind) &&
          (!filter.from || l.ran_at.slice(0, 10) >= filter.from) &&
          (!filter.through || l.ran_at.slice(0, 10) <= filter.through) &&
          (!q ||
            [
              l.reference,
              l.operator,
              label(at(l.device_id)),
              label(at(l.program_id)),
              l.site?.name,
              ...l.packs.flatMap((p) => [p.code, p.name, p.type_code]),
            ].some((s) => s?.toLowerCase().includes(q))),
      )
      .sort((a, b) => b.ran_at.localeCompare(a.ran_at) || b.id - a.id);
  };
  const help =
    "Record fictional equipment activity and staff decisions only. Enamel does not operate a device or determine whether instruments are safe.";
  function grid() {
    const machines = [
      ...new Map(records(loadKind).map((l) => [l.machine, label(at(l.device_id))])).entries(),
    ];
    return `<div class="rcm-filters" id="inst-query">${field("q", "Load, pack or operator", "search", filter.q)}
       ${select("machine", "Machine", [["", "All machines"], ...machines], filter.machine)}
       ${select("stage", "Review status", [["", "All statuses"], ...Object.entries(stages)], filter.stage)}
       ${select(
         "kind",
         "Record type",
         [
           ["", "All loads"],
           ["test", "Test only"],
           ["pack", "With packs"],
         ],
         filter.kind,
       )}
       ${field("from", "Load date from", "date", filter.from)}${field("through", "Through", "date", filter.through)}
       ${actions(b("Apply filters", "il-filter", ""), b("Clear", "il-clear"))}</div>`;
  }
  function rows(items, printing = false) {
    return table(
      ["Load", "Recorded time", "Cycle type", "Packs", "Review", ...(printing ? [] : [""])],
      items.map((l) =>
        row([
          `<strong>${esc(name(l))}</strong><small>${esc(l.site?.name || "All offices")}</small>`,
          `${esc(time(l.ran_at))}<small>${esc(l.operator)}</small>`,
          `${esc(at(l.program_id).details.name)}<small>${l.test ? "Test" : "Instruments"}</small>`,
          String(l.packs.length),
          mark(stage(l)),
          ...(printing ? [] : [b("Open", "il-open:" + l.id)]),
        ]),
      ),
    );
  }
  function register() {
    const all = currentList();
    const pending = all.filter((l) => stage(l) === "pending");
    const active = all.filter((l) => stage(l) === "released");
    const problem = all.filter((l) => ["held", "failed"].includes(stage(l)));
    const known = entries("device").length && entries("program").length;
    return `${toolbar(title, "Review machine loads, pack labels and recorded decisions.", actions(b("Find a pack", "it-reset"), b("Equipment", "il-equipment"), write() && known ? b("Record load", "il-new", "") : ""))}
       ${!known ? notice("Add a machine and cycle type in Instrument setup to start. Only an administrator can change equipment.") : ""}${grid()}
       ${summary([
         ["Loads", all.length, "Matching filters"],
         ["Pending review", pending.length, "Awaiting a decision"],
         ["Released", active.length, "Loads with packs"],
         ["Hold or failure", problem.length, "Review history"],
       ])}
       ${panel("Load register", all.length ? rows(all) : notice("No loads match this selection."), all.length ? actions(b("Print register", "il-print"), b("Export packs", "il-csv")) : "")}
       <p class="inst-caption">${esc(help)}</p>`;
  }
  function choices(l) {
    const prior = decisions(l),
      s = stage(l);
    const out = [];
    if (s === "pending" || (s === "held" && role("admin")))
      out.push(l.test ? "passed" : "released");
    if (["pending", "passed", "released"].includes(s)) out.push("held");
    if (["pending", "passed", "released", "held"].includes(s)) out.push("failed");
    if (
      role("admin") &&
      ["pending", "held"].includes(s) &&
      !prior.some((e) => ["passed", "released"].includes(e.status))
    )
      out.push("voided");
    return out.map((x) => [x, stages[x]]);
  }
  const details = (l, printing = false) => {
    const h = decisions(l),
      status = stage(l);
    const info = facts({
      Machine: label(at(l.device_id)),
      Serial: at(l.device_id).details.serial,
      Office: l.site?.name || "All offices",
      "Cycle type": label(at(l.program_id)),
      "Load reference": l.reference,
      "Recorded time": time(l.ran_at),
      Operator: l.operator,
      "Entered by": l.recorded_by.name,
      "Entry date": new Date(l.created_at).toLocaleString(),
      Review: stages[status],
      "Staff note": l.note,
    });
    const history = h.length
      ? table(
          ["Status", "Entry date", "Recorded by", "Evidence reference", "Note"],
          h
            .slice()
            .reverse()
            .map((v) =>
              row([
                mark(v.status),
                esc(new Date(v.created_at).toLocaleString()),
                esc(v.recorded_by.name),
                esc(v.reference),
                esc(v.note),
              ]),
            ),
        )
      : notice("No decision recorded. This load is pending review.");
    const change =
      !printing && write() && choices(l).length
        ? b("Record decision", "il-review:" + l.id, "")
        : "";
    const contents = l.test
      ? ""
      : panel(
          `Individual packs · ${l.packs.length}`,
          table(
            ["Label code", "Pack type", "Contents on record", "Expiry"],
            l.packs.map((p) =>
              row([
                `<code>${esc(p.code)}</code>`,
                esc(p.name),
                describe(at(p.pack_id)),
                `${esc(p.expires || "Not specified")}${p.expires && p.expires < localDate() ? '<small class="inst-flag">Expired</small>' : ""}`,
              ]),
            ),
          ),
        );
    return (
      panel("Load record", `<div class="body">${info}</div>`, change) +
      (!printing && !l.test && ["held", "failed"].includes(status)
        ? notice(
            "Review every pack and visit link in Pack trace. An administrator must sign off before lifting a hold.",
          )
        : "") +
      contents +
      panel("Decision history", history) +
      window.enamelPackLabels.log(l)
    );
  };
  function draw() {
    if (!focus) return `<div class="inst">${register()}</div>`;
    const l = get(loadKind, focus);
    return `<div class="inst">${toolbar(esc(name(l)), esc(time(l.ran_at) + " · " + stages[stage(l)]), actions(b("Load register", "il-back"), l.test ? "" : b("Trace packs", "it-focus:" + l.id), window.enamelPackLabels.button(l), b("Print record", "il-sheet:" + l.id)))}${details(l)}${notice(help)}</div>`;
  }
  function open(id) {
    focus = +id;
    go("Supplies", title);
  }
  function list() {
    focus = null;
    go("Supplies", title);
  }
  section("Supplies", "Inventory", title, draw, read);
  action("il-equipment", home);
  action("il-open", open);
  action("il-back", list);
  action("il-clear", () => {
    filter = blank();
    render();
  });
  action("il-filter", () => {
    const fields = [...document.querySelectorAll("#inst-query [name]")];
    const data = Object.fromEntries(fields.map((x) => [x.name, x.value.trim()]));
    if (data.from && data.through && data.through < data.from)
      throw Error("Choose the load dates in order.");
    filter = data;
    render();
  });
  const choicesFor = (items) => [["", "Select…"], ...items.map((r) => [r.id, label(r)])];
  function packLine() {
    const i = ++next;
    return `<div class="inst-line" data-line="${i}">
      ${select("pack_" + i, "Pack type", choicesFor(packs()), "", "required")}
      ${field("units_" + i, "Number of packs", "number", 1, 'required min="1" max="60"')}
      ${field("expires_" + i, "Expiry if recorded", "date")}
      ${field("codes_" + i, "Label codes · one per pack, one per line", "textarea", "", 'placeholder="Leave empty to assign unique codes" rows="2"')}
      ${b("Remove row", "il-remove:" + i)}</div>`;
  }
  function toggle() {
    const group = $("#inst-pack-list"),
      p = at($("#fields [name=program]").value);
    if (!group) return;
    group.disabled = group.hidden = !!p?.details.test;
  }
  action("il-new", () => {
    const key = requestId();
    const machines = entries("device").filter(
      (r) => !r.details.site_id || get("office_sites", r.details.site_id)?.active,
    );
    const programs = entries("program");
    if (!machines.length || !programs.length)
      throw Error("Complete the machine and cycle type setup first.");
    const options = packs();
    dialog(
      "Record load",
      select(
        "machine",
        "Machine",
        choicesFor(machines),
        machines.length === 1 ? machines[0].id : "",
        "required",
      ) +
        select(
          "program",
          "Cycle type",
          choicesFor(programs),
          programs.length === 1 ? programs[0].id : "",
          "required",
        ) +
        field("reference", "Load reference", "text", "", 'required maxlength="32"') +
        field("ran", "Recorded time", "datetime-local", dateTime(), "required") +
        field(
          "operator",
          "Recorded operator",
          "text",
          window.enamelStaff.display_name,
          'required maxlength="100"',
        ) +
        `<fieldset id="inst-pack-list" class="wide inst-contents"><legend>Packs in this load</legend>${
          options.length
            ? `<div id="inst-lines">${packLine()}</div>${b("Add pack row", "il-add")}`
            : notice(
                "Add or update a pack definition in Instrument setup first. Test entries require no packs.",
              )
        }</fieldset>` +
        field("note", "Staff note", "textarea") +
        confirm("I checked the load and its contents against the fictional equipment log."),
      async (d) => {
        const test = at(d.program).details.test;
        const selected = test
          ? []
          : [...document.querySelectorAll("#inst-lines [data-line]")].map((r) => {
              const i = r.dataset.line;
              return {
                pack_id: +d["pack_" + i],
                quantity: +d["units_" + i],
                expires: d["expires_" + i],
                codes: d["codes_" + i]
                  .split(/\r?\n/)
                  .map((s) => s.trim())
                  .filter(Boolean),
              };
            });
        if (!test && !selected.length) throw Error("Add at least one pack to this load.");
        const saved = await api("instruments/load", {
          device_id: +d.machine,
          program_id: +d.program,
          reference: d.reference,
          operator: d.operator,
          ran_at: d.ran,
          note: d.note,
          packs: selected,
          confirm: !!d.confirm,
          request_id: key,
        });
        focus = saved.id;
      },
      "Save pending load",
      true,
    );
    $("#fields [name=program]").addEventListener("change", toggle);
    toggle();
  });
  action("il-add", () => {
    if (document.querySelectorAll("#inst-lines .inst-line").length >= 60)
      throw Error("Use at most 60 packs.");
    $("#inst-lines").insertAdjacentHTML("beforeend", packLine());
    $("#inst-lines .inst-line:last-child select").focus();
  });
  action("il-remove", (n) => {
    $(`#inst-lines [data-line="${+n}"]`)?.remove();
  });
  action("il-review", (id) => {
    const l = get(loadKind, id),
      key = requestId();
    dialog(
      "Record decision",
      note(
        `${name(l)} · ${l.test ? "Test cycle" : l.packs.length + " packs"} · ${stages[stage(l)]}. ${help}`,
      ) +
        select("status", "Reported outcome", [["", "Select…"], ...choices(l)], "", "required") +
        field("reference", "Evidence reference", "text", "", 'required maxlength="120"') +
        field("note", "Decision note", "textarea", "", "required") +
        confirm("I confirm the reported outcome and reference for this load."),
      (d) =>
        api("instruments/decision", {
          load_id: l.id,
          previous_id: last(l)?.id || null,
          status: d.status,
          reference: d.reference,
          note: d.note,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Sign decision",
      true,
    );
  });
  action("il-print", () =>
    paper(
      title,
      `<article class="inst"><h1>Instrument load register</h1><p>${esc(new Date().toLocaleString())}</p>${rows(currentList(), true)}<p>${esc(help)}</p></article>`,
    ),
  );
  action("il-sheet", (id) => {
    const l = get(loadKind, id);
    paper(
      "Load record",
      `<article class="inst"><h1>${esc(name(l))}</h1>${details(l, true)}<p>${esc(help)}</p></article>`,
    );
  });
  action("il-csv", () =>
    download(
      "instrument-loads",
      [
        [
          "Machine",
          "Serial",
          "Office",
          "Load",
          "Time",
          "Operator",
          "Cycle type",
          "Outcome",
          "Pack code",
          "Pack type",
          "Contents",
          "Expiry",
        ],
        ...currentList().flatMap((l) =>
          (l.test ? [null] : l.packs).map((p) => [
            label(at(l.device_id)),
            at(l.device_id).details.serial,
            l.site?.name || "All offices",
            l.reference,
            l.ran_at,
            l.operator,
            label(at(l.program_id)),
            stages[stage(l)],
            p?.code,
            p?.name,
            p
              ? at(p.pack_id)
                  .details.contents.map((r) => `${r.quantity} x ${label(at(r.item_id))}`)
                  .join(" | ")
              : "",
            p?.expires,
          ]),
        ),
      ],
      "csv",
    ),
  );
  window.addEventListener("enamel-logout", () => {
    filter = blank();
    focus = null;
  });
  window.enamelInstruments = {
    list,
    open,
    stage,
    last,
    mark,
    name,
    time,
    stages,
    loadKind,
    decisionKind,
    decisions,
    choicesFor,
    dateTime,
  };
})();

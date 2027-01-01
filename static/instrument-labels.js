"use strict";
(() => {
  const {
    action,
    button: b,
    check,
    confirm,
    dialog,
    note,
    requestId,
    select,
    records,
    byId: get,
    paper,
  } = workspace;
  const { stage, name, last, loadKind } = window.enamelInstruments;
  const { write } = window.enamelInstrumentDirectory;
  const history = (l) => records("instrument_label_sheets").filter((r) => r.load_id === l.id);
  const eligible = (l) => {
    const seen = new Set(records("instrument_pack_events").map((r) => r.code));
    const withdrawn = window.enamelInstrumentTrace?.withdrawn() || new Set();
    return l.packs.filter(
      (p) =>
        !withdrawn.has(p.code) && !seen.has(p.code) && (!p.expires || p.expires >= localDate()),
    );
  };
  const canPrepare = (l) => write() && stage(l) === "released" && eligible(l).length;
  const button = (l) => (canPrepare(l) ? b("Prepare labels", "ip-labels:" + l.id) : "");
  function log(l) {
    const rows = history(l);
    if (!rows.length) return "";
    return panel(
      "Label approvals",
      table(
        ["Sheet", "Approval", "By", "Codes", "Reason"],
        rows
          .reverse()
          .map((r) =>
            row([
              `#${r.id}<small>${r.reprint ? "Includes reprints" : "First issue"}</small>`,
              esc(new Date(r.created_at).toLocaleString()),
              esc(r.recorded_by.name),
              r.codes.map((x) => `<code>${esc(x)}</code>`).join("<br>"),
              esc(r.reason),
            ]),
          ),
      ),
    );
  }
  const label = (v) => `<div class="mail-cell ip-label">
    <img alt="" src="data:image/svg+xml;base64,${esc(v.qr)}">
    <div class="mail-text"><b>${esc(v.code)}</b><span>${esc(v.type_code)}</span><span>Load #${v.load_id} · ${esc(v.day)}</span><span>${v.expires ? "Exp " + esc(v.expires) : "No expiry recorded"}</span></div>
    </div>`;
  const sheet = (items, i) =>
    `<article class="mail-sheet" data-fixed-letterhead aria-label="Pack labels, sheet ${i}">${items.map((p) => (p ? label(p) : '<div class="mail-cell" aria-hidden="true"></div>')).join("")}</article>`;
  function preview(data) {
    const items = [...Array(data.start - 1).fill(null), ...data.labels],
      pages = [];
    for (let i = 0; i < items.length; i += 30)
      pages.push(sheet(items.slice(i, i + 30), pages.length + 1));
    const checkSheet = async () => {
      const nodes = [...document.querySelectorAll("#work-paper .ip-label")];
      if (nodes.length !== data.labels.length) throw Error("Reopen and check the label selection.");
      for (const cell of nodes) {
        const img = cell.querySelector("img"),
          text = cell.querySelector(".mail-text");
        if (
          !img.complete ||
          !img.naturalWidth ||
          text.scrollHeight > text.clientHeight + 1 ||
          text.scrollWidth > text.clientWidth + 1
        )
          throw Error("The code or label did not fit. Review the sheet before printing.");
      }
      await api("instruments/check-labels", { sheet_id: data.sheet_id });
    };
    paper(
      `Pack labels · Approval #${data.sheet_id} · Start at ${data.start}`,
      pages.join(""),
      "",
      checkSheet,
    );
    $("#work-paper .ip-label")?.scrollIntoView({
      block: "center",
      inline: "center",
      behavior: "instant",
    });
  }
  action("ip-labels", (id) => {
    const load = get(loadKind, id),
      list = eligible(load),
      prior = history(load),
      before = prior.at(-1),
      printed = new Set(prior.flatMap((r) => r.codes));
    if (!canPrepare(load)) throw Error("Choose a released load with eligible packs.");
    const key = requestId(),
      epoch = window.enamelSessionEpoch;
    const starts = Array.from({ length: 30 }, (_, i) => [
      i + 1,
      `${i + 1} · Row ${1 + Math.floor(i / 3)}, column ${(i % 3) + 1}`,
    ]);
    dialog(
      "Prepare pack labels",
      note(
        `${name(load)} · US Letter, 30 labels, 2⅝ × 1 inch. Print at actual size without margins or headers. Confirm the label sheet before printing. Only the pack code is encoded.`,
      ) +
        `<fieldset class="wide inst-contents"><legend>Individual packs</legend><div class="ip-select">${list.map((p, i) => check("item_" + i, `${p.code} · ${p.name}${printed.has(p.code) ? " · Previously approved" : ""}`, printed.has(p.code) ? "" : "checked")).join("")}</div></fieldset>` +
        select("start", "First unused position", starts, 1) +
        field("reason", "Approval note", "textarea", "", "required") +
        (printed.size
          ? check("reprint", "I verified the replacement labels and accounted for earlier copies.")
          : "") +
        confirm("The selected labels identify only the listed packs. I checked the paper layout."),
      async (d) => {
        const codes = list.filter((_, i) => d["item_" + i]).map((p) => p.code);
        if (!codes.length) throw Error("Select one or more packs.");
        const reprint = codes.some((code) => printed.has(code));
        if (reprint && !d.reprint)
          throw Error("A label was already approved. Review the earlier copies first.");
        const data = await api("instruments/labels", {
          load_id: load.id,
          decision_id: last(load).id,
          previous_id: before?.id || null,
          codes,
          start: +d.start,
          reason: d.reason,
          reprint,
          request_id: key,
          confirm: !!d.confirm,
        });
        if (epoch === window.enamelSessionEpoch && $("#dialog").open) preview(data);
      },
      "Approve labels",
      true,
    );
  });
  window.enamelPackLabels = { button, log };
})();

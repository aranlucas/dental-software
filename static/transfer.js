"use strict";
(() => {
  const {
    section,
    role,
    button: b,
    actions,
    action,
    check,
    notice,
    summary,
    go,
    download,
  } = workspace;
  const datasets = [
    ["roster", "Patient roster", "Demographics, family links and source IDs"],
    ["balances", "Opening entries", "Remaining charges and credits with their aging dates"],
    ["care", "Active care", "Planned and accepted services, recalls and future bookings"],
    ["history", "Prior care", "Historical visits, procedures and chart notes for review"],
    [
      "structured",
      "All structured records",
      "JSON Lines for every stored practice collection and visit change history, including internal notes and financial records. No original file bytes or authentication tables.",
    ],
  ];
  let draft;
  const discard = () => {
    draft = null;
  };
  window.addEventListener("enamel-logout", discard);
  window.addEventListener("pagehide", discard);
  const errors = (items) =>
    items.length
      ? panel(
          `Review exceptions · ${items.length}`,
          table(
            ["Collection", "ID", "What to check"],
            items.slice(0, 100).map((x) => row([esc(x.kind), `#${x.id}`, esc(x.reason)])),
          ) +
            (items.length > 100
              ? notice("Showing the first 100. Save the report for the complete list.")
              : ""),
          b("Save review", "transfer-report"),
        )
      : "";
  const kb = (n) =>
    n < 1024
      ? `${n} B`
      : `${(n / 1024).toLocaleString(undefined, { maximumFractionDigits: 1 })} KiB`;
  function report() {
    const { manifest: m } = draft,
      r = m.totals,
      acc = r.account;
    const stats = [["Files", m.files.length, kb(m.size)]];
    if (r.roster != null) stats.push(["Patient charts", r.roster, "Heads before dependents"]);
    if (acc) stats.push(["Open balance", money(acc.net), `${acc.lines} entries`]);
    if (r.care)
      stats.push([
        "Scheduled visits",
        r.care.visits,
        `${r.care.treatments} services · ${r.care.recalls} recalls`,
      ]);
    if (r.history != null) stats.push(["Prior records", r.history, "Review after import"]);
    if (r.collections)
      stats.push(["Collections", r.collections, `${r.change_history} visit changes`]);
    return (
      summary(stats) +
      (acc
        ? notice(
            `As of ${m.as_of}, open debits ${money(acc.debits)} less unapplied credits ${money(acc.credits)} reconcile to ${money(acc.net)}.`,
          )
        : "") +
      errors(m.exceptions) +
      panel(
        "File manifest",
        table(
          ["File", "Rows", "Size"],
          m.files.map((f) => row([esc(f.path), f.rows, kb(f.bytes)])),
        ),
        b("Save manifest", "transfer-report"),
      ) +
      `<div class="migrate-card" id="transfer-approval"><h3>Protect the exported files</h3>
      <p>This unencrypted ZIP is for practice transfer. It may contain information about every patient. The server checks for changes again when preparing the file. Inspect the manifest and readme before using the conversion files.</p>
      ${check("review", "I reviewed the included records, totals and exceptions.", 'id="transfer-confirm"')}
      <div class="migrate-entry">${b("Download transfer ZIP", "transfer-export", "")}${b("Change export", "transfer-change")}</div></div>`
    );
  }
  function draw() {
    return `<div class="migration" id="transfer">${toolbar("Practice transfer", "Administrator · export fictional practice data", draft ? b("New selection", "transfer-change") : b("Open backup tools", "transfer-backup"))}
   ${
     draft
       ? report()
       : `<div class="migrate-card"><h3>Select data for another practice system</h3>
   <p>Export conversion files in import order. Each CSV contains up to 500 rows. A final marker column preserves text that starts with a formula character. Keep it intact. For a complete copy with original documents and staff accounts use Backup & recovery.</p>
   ${datasets.map(([id, name, body]) => `<div class="copy-file">${check(id, name, `data-transfer="${id}" ${id === "roster" ? "checked" : ""}`)}<p>${esc(body)}</p></div>`).join("")}
   ${actions(b("Review transfer", "transfer-review", ""))}</div>
   <div class="migrate-card"><h3>Check the receiving practice</h3><p>Use the same source name for every part. Review families, independently reconcile balances and verify providers, rooms and date ranges before importing. A prior care file creates records for clinical review. Signed notes and forms remain in the source. Structured files include information outside these conversion workflows.</p>
   ${actions(...["Patient import", "Opening balances", "Care import", "History import"].map((label) => b("Open " + label, "transfer-go:" + label)))}</div>`
   }</div>`;
  }
  action("transfer-review", async () => {
    const node = $("#transfer"),
      epoch = window.enamelSessionEpoch;
    const selection = {
      sections: [...node.querySelectorAll("[data-transfer]:checked")].map(
        (n) => n.dataset.transfer,
      ),
    };
    if (!selection.sections.length) throw Error("Choose at least one section.");
    const reply = await api("transfer/preview", selection);
    if (!node.isConnected || epoch !== window.enamelSessionEpoch) return;
    draft = { selection, ...reply };
    render();
    $("#transfer").scrollIntoView({ block: "start" });
  });
  action("transfer-change", () => {
    const before = draft.selection.sections;
    discard();
    render();
    for (const node of document.querySelectorAll("[data-transfer]"))
      node.checked = before.includes(node.dataset.transfer);
  });
  action("transfer-report", () => download("transfer-manifest", draft));
  action("transfer-go", (label) => go("Manage", label));
  action("transfer-backup", () => go("Manage", "Backup & recovery"));
  action("transfer-export", async () => {
    if (!$("#transfer-confirm").checked)
      throw Error("Review and confirm the included data and exceptions.");
    const current = draft,
      elem = $("#transfer"),
      body = { selection: draft.selection, digest: draft.digest, confirmed: true };
    if (window.__TAURI__?.core?.invoke) {
      let path;
      try {
        path = await window.__TAURI__.core.invoke("save_transfer", {
          body,
          sessionToken: window.enamelSessionToken,
        });
      } catch (e) {
        throw Error(e?.message || String(e));
      }
      if (elem.isConnected && draft === current)
        notify(path ? `Saved to ${path}` : "Save cancelled.");
      return;
    }
    const response = await fetch("/api/transfer/export", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (!response.ok) throw Error((await response.json()).error || "Unable to prepare transfer.");
    const blob = await response.blob();
    if (!elem.isConnected || draft !== current) return;
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = "enamel-practice-transfer.zip";
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    notify("Transfer prepared. Verify the extracted files before continuing.");
  });
  section("Manage", "Practice setup", "Practice transfer", draw, () => role("admin"));
})();

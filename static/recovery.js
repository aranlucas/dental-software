"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    actions,
    summary,
    notice,
    facts,
    download,
    remote,
  } = workspace;
  const size = (n) =>
    n < 1024
      ? `${n} B`
      : n < 1048576
        ? `${(n / 1024).toFixed(1)} KiB`
        : `${(n / 1048576).toFixed(1)} MiB`;
  const stamp = (r) => new Date(r.at).toLocaleString();
  const history = () => api("recovery/history", undefined, "GET");
  const details = (r, title) =>
    panel(
      title,
      '<div class="recovery-details">' +
        summary([
          ["Patient charts", r.patients, `${r.records} total records`],
          ["Appointments", r.appointments, `${r.procedures} procedures`],
          ["Original files", r.documents, size(r.document_bytes)],
          [
            "Ledger balance",
            money(r.account_cents),
            `${r.ledger} ${r.ledger === 1 ? "entry" : "entries"}`,
          ],
        ]) +
        facts({
          Snapshot: stamp(r),
          "Created by": r.by,
          Schema: r.schema,
          "File size": size(r.bytes),
          "Audit events": r.audit,
          "Staff accounts": r.staff,
          "Active sessions": r.sessions,
          "Patient pictures": r.patient_pictures ?? 0,
          "Pending uploads and office files": r.pending_uploads ?? 0,
        }) +
        `<details><summary>SHA-256 file fingerprint</summary><code class="recovery-fingerprint">${esc(r.sha256)}</code></details></div>`,
      b("Save check report", "recovery-report:" + r.sha256),
    );
  const instructions = `<div class="migrate-card">
  <details><summary>Verify an older file or restore to a new practice</summary>
  <p>Use trusted fictional Enamel exports only. Run these commands in the project directory. Replace the example paths with your backup and an unused destination.</p>
  <ol>
    <li>Inspect the saved file. Compare the fingerprint, attachments and ledger totals with a saved check report.<pre>cargo run --locked -- --verify-backup enamel-backup.sqlite3</pre></li>
    <li>Restore a separate copy. The original backup stays in place. Existing files, database sidecars and incompatible schemas stop recovery.<pre>ENAMEL_DB=rehearsal.sqlite3 cargo run --locked -- --restore-backup enamel-backup.sqlite3</pre></li>
    <li>Open only that new copy on a free local port. Sign in again using credentials from the backup. Check a sample chart, file, visit and account.<pre>ENAMEL_DB=rehearsal.sqlite3 ENAMEL_PORT=0 cargo run --locked</pre></li>
  </ol>
  <p>The first two commands exit after checking the data. The third starts a separate local workspace. Use Control+C to stop it.</p></details></div>`;
  const recent = (list) =>
    list.length
      ? table(
          ["Prepared", "Check", "Patients", "Files", "Balance", "Staff", ""],
          list.map((r) =>
            row([
              esc(stamp(r)),
              r.trial ? "Trial" : "Download prepared",
              r.patients,
              r.documents,
              esc(money(r.account_cents)),
              esc(r.by),
              b("Details", "recovery-details:" + r.sha256),
            ]),
          ),
        )
      : notice("No checks since this workspace started.");
  function draw() {
    return `<section class="recovery-area migration">${toolbar("Backup & recovery", "Fictional practice · administrator only", actions(b("Run recovery trial", "recovery-trial"), '<a class="button" href="/api/backup" download>Download practice copy</a>'))}
    <div class="migrate-card"><h3>Check a saved copy</h3>
    <p>Each download is reopened in isolation. Enamel checks the database structure, patient links, original files and ledger amounts. Staff passwords stay hashed. Active logins are removed. Keep each unencrypted backup in a protected location.</p>
    <div class="migrate-entry"><label>Backup file<input type="file" id="recovery-file" accept=".sqlite3,.sqlite,.db,application/vnd.sqlite3"></label>${b("Compare saved file", "recovery-file", "")}</div>
    <p>Only the fingerprint is compared in this browser. Your file stays on this device. For older copies, follow the offline instructions below.</p></div>
    <div id="recovery-result" role="status" tabindex="-1"></div>
    ${panel("Recent checks", notice("The last 12 results are available until the workspace restarts. Save a report with each backup.") + remote("recovery/history", recent), b("Refresh checks", "recovery-refresh"))}
    ${instructions}</section>`;
  }
  async function result(check) {
    const node = $("#recovery-result"),
      epoch = window.enamelSessionEpoch;
    if (!node) return;
    const current = () => node.isConnected && epoch === window.enamelSessionEpoch;
    node.innerHTML = notice("Checking copy…");
    try {
      const output = await check();
      if (!current()) return;
      render();
      const panel = $("#recovery-result");
      panel.innerHTML = output;
      panel.focus({ preventScroll: true });
      panel.scrollIntoView({ block: "nearest" });
    } catch (error) {
      if (current()) node.innerHTML = notice(error.message);
    }
  }
  action("recovery-trial", () =>
    result(async () =>
      details(await api("recovery/trial", {}), "Recovery trial passed · no file saved"),
    ),
  );
  action("recovery-file", () =>
    result(async () => {
      const file = $("#recovery-file").files[0];
      if (!file || !file.size) throw Error("Choose a saved backup first.");
      if (!crypto.subtle || file.size > 128 * 1024 * 1024)
        throw Error("Use the offline verification command below for this file.");
      const listing = await history();
      const candidates = listing.filter((r) => !r.trial && r.bytes === file.size);
      if (candidates.length) {
        const bytes = new Uint8Array(
          await crypto.subtle.digest("SHA-256", await file.arrayBuffer()),
        );
        const digest = Array.from(bytes, (n) => n.toString(16).padStart(2, "0")).join("");
        const found = candidates.find((r) => r.sha256 === digest);
        if (found) return details(found, "Saved file matches verified download");
      }
      return notice(
        "No matching download in the recent checks. Verify this file offline before use.",
      );
    }),
  );
  async function lookup(key) {
    const item = (await history()).find((r) => r.sha256 === key);
    if (!item) throw Error("This report has expired. Check the saved backup offline.");
    return item;
  }
  action("recovery-details", (key) =>
    result(async () => {
      const r = await lookup(key);
      return details(
        r,
        r.trial
          ? "Recovery trial passed · no file saved"
          : "Verified snapshot · check the saved file",
      );
    }),
  );
  action("recovery-report", async (key) => {
    const epoch = window.enamelSessionEpoch;
    const report = await lookup(key);
    if (epoch === window.enamelSessionEpoch) await download(`recovery-${key.slice(0, 12)}`, report);
  });
  action("recovery-refresh", () => render());
  section("Manage", "Practice setup", "Backup & recovery", draw, () => role("admin"));
})();

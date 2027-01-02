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
  const details = (r, title, matched = false) =>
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
          "File format": r.protection === "age" ? "age · encrypted SQLite" : "SQLite · unencrypted",
          "Audit events": r.audit,
          "Staff accounts": r.staff,
          "Active sessions": r.sessions,
          "Patient pictures": r.patient_pictures ?? 0,
          "Pending uploads and office files": r.pending_uploads ?? 0,
        }) +
        `<details><summary>SHA-256 file fingerprint</summary><code class="recovery-fingerprint">${esc(r.sha256)}</code></details>${r.protection === "age" ? `<details><summary>Decrypted database · ${esc(size(r.content_bytes))}</summary><code class="recovery-fingerprint">${esc(r.content_sha256)}</code></details>` : ""}</div>`,
      actions(
        matched ? window.enamelRecoveryLog.matched(r) : "",
        b("Save check report", "recovery-report:" + r.sha256),
      ),
    );
  const instructions = `<div class="migrate-card">
  <details><summary>Verify an older file or restore to a new practice</summary>
  <p>Use trusted fictional Enamel exports only. Run these commands in the project directory. Replace the example paths with your backup and an unused destination.</p>
  <p>For a protected file, use the same commands with the full <b>.sqlite3.age</b> filename. Enamel requests the passphrase privately in your terminal. Restoring produces an unencrypted SQLite database. Keep that database and the original file in protected locations.</p>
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
              r.trial
                ? "Trial"
                : r.protection === "age"
                  ? "Protected copy prepared"
                  : "Download prepared",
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
    return `<section class="recovery-area migration">${toolbar("Backup & recovery", "Fictional practice · administrator only", actions(b("Run recovery trial", "recovery-trial")))}
    <div class="migrate-card recovery-guide"><h3>Choose a backup format</h3>
      <div class="recovery-types"><div><b>Protected backup · .sqlite3.age</b><p>Encrypt a verified copy with a passphrase you keep separately. Enamel cannot recover a lost passphrase.</p>${b("Protect a backup", "recovery-protect", "")}</div>
      <div><b>Practice copy · .sqlite3</b><p>Unencrypted. Contains the full fictional workspace, including staff password hashes, documents and photos. Store it in a protected location.</p><a class="button secondary" href="/api/backup" download>Download practice copy</a></div></div></div>
    <div class="migrate-card"><h3>Check a saved copy</h3>
    <p>Each download is reopened in isolation. Enamel checks the database structure, patient links, original files and ledger amounts. Staff passwords stay hashed. Active logins are removed. The live database remains unencrypted.</p>
    <div class="migrate-entry"><label>Backup file<input type="file" id="recovery-file" accept=".age,.sqlite3,.sqlite,.db,application/vnd.sqlite3"></label>${b("Compare saved file", "recovery-file", "")}</div>
    <p>Only the fingerprint is compared in this browser. Your file stays on this device. For older copies, follow the offline instructions below.</p></div>
    <div id="recovery-result" role="status" tabindex="-1"></div>
    ${window.enamelRecoveryLog.status()}
    ${panel("Recent checks", notice("The last 12 results are available until the workspace restarts. Save a report with each backup.") + remote("recovery/history", recent), b("Refresh checks", "recovery-refresh"))}
    ${window.enamelRecoveryLog.history()}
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

  let modal = null;
  function clear() {
    if (!modal) return;
    const panel = modal;
    modal = null;
    panel.controller?.abort();
    panel.querySelector("form")?.reset();
    if (panel.open) panel.close();
    panel.remove();
  }
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  async function saveProtected(payload, panel, live) {
    const invoke = window.__TAURI__?.core?.invoke;
    if (invoke) {
      try {
        const path = await invoke("save_protected_backup", {
          body: payload,
          sessionToken: window.enamelSessionToken || null,
        });
        return path
          ? "Protected copy saved. Compare the saved file with its check report."
          : "Save cancelled. No new file was saved.";
      } catch (e) {
        throw Error(typeof e === "string" ? e : "Unable to save the protected copy.");
      }
    }
    const response = await fetch("/api/recovery/protected", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      cache: "no-store",
      body: JSON.stringify(payload),
      signal: panel.controller.signal,
    });
    if (!response.ok) throw await responseError(response);
    const blob = await response.blob();
    if (!live()) return;
    if ((await blob.slice(0, 22).text()) !== "age-encryption.org/v1\n")
      throw Error("Missing encrypted backup. No file was downloaded.");
    if (!live()) return;
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = "enamel-backup.sqlite3.age";
    try {
      link.click();
    } finally {
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    }
    return "Protected download prepared. Compare the saved file with its check report.";
  }
  action("recovery-protect", () => {
    if (!role("admin") || modal) return;
    const epoch = window.enamelSessionEpoch;
    const panel = document.createElement("dialog");
    panel.className = "protected-dialog";
    panel.setAttribute("aria-labelledby", "protect-heading");
    panel.innerHTML = `<form autocomplete="off">
         <h2 id="protect-heading">Protect a backup</h2>
         <p>Choose a new passphrase of at least 16 characters. Save it separately from the encrypted file. Use a different passphrase from your staff password.</p>
         <label>Backup passphrase<input type="password" name="passphrase" autocomplete="new-password" spellcheck="false" required maxlength="1024"></label>
         <label>Repeat passphrase<input type="password" name="repeat" autocomplete="new-password" spellcheck="false" required maxlength="1024"></label>
         ${workspace.check("stored", "I saved the passphrase separately. If I lose it, this copy cannot be opened.", "required")}
         <p role="status" aria-live="polite"></p>
         <div class="actions"><button type="button" class="secondary">Cancel</button><button type="submit">Create protected copy</button></div>
       </form>`;
    document.body.append(panel);
    modal = panel;
    panel.controller = new AbortController();
    const form = panel.querySelector("form"),
      status = form.querySelector('[role="status"]');
    const submit = form.querySelector('[type="submit"]');
    const pass = form.elements.passphrase,
      repeat = form.elements.repeat;
    const live = () =>
      epoch === window.enamelSessionEpoch && panel === modal && panel.isConnected && panel.open;
    function dismiss() {
      if (modal === panel) clear();
    }
    panel.addEventListener("close", dismiss);
    panel.querySelector('[type="button"]').onclick = dismiss;
    form.addEventListener("input", (event) => {
      if (event.target.type === "password") {
        form.elements.stored.checked = false;
        status.textContent = "";
      }
    });
    function error(text) {
      status.className = "recovery-error";
      status.textContent = text;
    }
    form.onsubmit = async (event) => {
      event.preventDefault();
      if (!live() || submit.disabled) return;
      if (pass.value !== repeat.value) return error("The backup passphrases do not match.");
      if ([...pass.value.trim()].length < 16 || new TextEncoder().encode(pass.value).length > 1024)
        return error("Use at least 16 characters and at most 1,024 bytes.");
      const payload = {
        passphrase: pass.value,
        repeat: repeat.value,
        confirm: form.elements.stored.checked,
      };
      form.reset();
      submit.disabled = pass.disabled = repeat.disabled = form.elements.stored.disabled = true;
      status.className = "";
      status.textContent = "Checking the database, encrypting and verifying the copy…";
      try {
        const text = await saveProtected(payload, panel, live);
        if (!live()) return;
        clear();
        render();
        const box = $("#recovery-result");
        if (box) {
          box.innerHTML = notice(text);
          box.focus();
        }
      } catch (e) {
        if (live()) {
          error(e.message || "Unable to prepare this backup.");
          submit.disabled = pass.disabled = repeat.disabled = form.elements.stored.disabled = false;
          pass.focus();
        }
      } finally {
        payload.passphrase = payload.repeat = "";
      }
    };
    panel.showModal();
  });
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
        if (found) return details(found, "Saved file matches verified download", true);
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

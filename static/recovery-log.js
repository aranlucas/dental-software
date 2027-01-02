"use strict";
(() => {
  const {
    role,
    go,
    button: b,
    action,
    actions,
    dialog,
    requestId,
    confirm,
    check,
    select,
    note,
    facts,
    notice,
    records: rows,
    download,
  } = workspace;
  const admin = () => role("admin");
  const stores = {
    local: "Same device",
    external: "Separate device",
    offsite: "Separate offsite copy",
  };
  const reasons = {
    retired: "Replaced or discarded",
    unavailable: "Unavailable or passphrase lost",
    failed: "Failed a check or restore",
    mistake: "Signed in error",
  };
  const criteria = {
    protected: "Protected copies only",
    either: "Protected or plain copies",
    off: "Reminders off",
  };
  const review = () => recoveryModel.review(state, localDate(), dayOffset);
  const by = (id) => review().saved.find((s) => s.check.id === Number(id));
  const nameOf = (r) => r?.recorded_by?.name || "Administrator";
  const stamp = (at) => new Date(at).toLocaleString();
  const sign = (action, request_id, fields) =>
    api("recovery/record", { action, request_id, confirm: true, ...fields });
  const format = (r) => (r.protection === "age" ? "Protected" : "Plain SQLite");
  let page = 0;
  const limit = 12;
  function summary(r) {
    return `<div class="wide">${facts({ Snapshot: stamp(r.at), Format: format(r), "Patient charts": r.patients, "Ledger balance": money(r.account_cents), Files: r.documents })}<code class="recovery-fingerprint">${esc(r.sha256)}</code></div>`;
  }
  function matched(r) {
    const exists = rows("backup_checks").find((c) => c.report.sha256 === r.sha256);
    return exists
      ? b("View signed check", "recovery-detail:" + exists.id)
      : b("Sign saved file check", "recovery-sign:" + r.sha256, "");
  }
  function when(label, last, due) {
    const today = localDate();
    const status = !due
      ? "Off"
      : !last
        ? "Due now"
        : due < today
          ? "Overdue"
          : due === today
            ? "Due today"
            : "Next check";
    return `<div class="recovery-when ${due && due <= today ? "due" : ""}"><b>${esc(label)}</b><strong>${esc(status)}${due && last ? " · " + esc(due) : ""}</strong><span>${last ? "Last qualifying date · " + esc(last) : "No qualifying check"}</span></div>`;
  }
  function status() {
    if (!admin()) return "";
    const { plan, snapshot, drill, copyDue, drillDue, enabled } = review();
    const mode = enabled
      ? criteria[plan.mode] + (plan.separate ? " · separate storage required" : " · any storage")
      : "Turn on reminders to see due checks in My work.";
    return panel(
      "Backup reminders",
      `<div class="recovery-banner"><div class="recovery-dates">${when("Saved copy", snapshot, copyDue)}${when("Restore rehearsal", drill, drillDue)}</div><p>${esc(mode)} No files are created automatically.</p></div>`,
      b("Set reminders", "recovery-settings"),
    );
  }
  function history() {
    if (!admin()) return "";
    const data = review(),
      all = data.saved;
    page = Math.min(Math.max(0, Math.ceil(all.length / limit) - 1), Math.max(0, page));
    const entries = all.length
      ? table(
          ["Snapshot", "File", "Storage", "Checked by", "Restore rehearsal", "Status", ""],
          all.slice(page * limit, (page + 1) * limit).map((item) => {
            const { check: c, reason, drills, active } = item;
            return row([
              esc(c.snapshot_day),
              format(c.report) + `<br><small>${esc(c.report.sha256.slice(0, 12))}…</small>`,
              esc(stores[c.storage]),
              esc(nameOf(c)),
              esc(drills[0]?.drill_day || "None"),
              esc(reason),
              actions(
                b("View check", "recovery-detail:" + c.id),
                active ? b("Record rehearsal", "recovery-drill:" + c.id) : "",
                active ? b("Retire copy", "recovery-retire:" + c.id) : "",
              ),
            ]);
          }),
        )
      : notice(
          "Compare the saved backup with its recent download, then sign the check to keep a record here.",
        );
    const controls =
      all.length > limit
        ? `<div class="recovery-pages">${page ? b("Newer checks", "recovery-list:-1") : ""}<span>Page ${page + 1} of ${Math.ceil(all.length / limit)}</span>${(page + 1) * limit < all.length ? b("Older checks", "recovery-list:1") : ""}</div>`
        : "";
    const record = rows("backup_plans");
    const rules = record.length
      ? `<details class="recovery-policy-log"><summary>Reminder history · ${record.length}</summary>${table(
          ["Recorded", "By", "Qualifying copy", "Storage", "Copy interval", "Rehearsal interval"],
          [...record]
            .reverse()
            .map((r) =>
              row([
                esc(stamp(r.created_at)),
                esc(nameOf(r)),
                esc(criteria[r.mode]),
                r.separate ? "Separate" : "Any",
                r.mode === "off" ? "—" : `${r.copy_days} days`,
                r.mode === "off" ? "—" : `${r.drill_days} days`,
              ]),
            ),
        )}</details>`
      : "";
    const tools = all.length ? b("Export check log", "recovery-csv") : "";
    return `<div id="recovery-log" tabindex="-1">${panel("Signed backup checks", entries + controls + rules, tools)}</div>`;
  }
  action("recovery-home", () => go("Manage", "Backup & recovery"));
  action("recovery-list", (n) => {
    page += Number(n);
    render();
    $("#recovery-log")?.focus();
  });
  action("recovery-settings", () => {
    const { plan: p } = review();
    const request = requestId();
    dialog(
      "Backup reminders",
      note(
        "Manage the dates shown in My work for administrators. A download or a trial alone never counts. Saved copies use the snapshot date. Rehearsals use the restore date.",
      ) +
        `<div class="wide">${select("mode", "Qualifying copies", Object.entries(criteria), p?.mode || "protected", "required")}</div>` +
        field(
          "copy_days",
          "Days between saved copies",
          "number",
          p?.copy_days || 1,
          'min="1" max="366" required',
        ) +
        field(
          "drill_days",
          "Days between restore rehearsals",
          "number",
          p?.drill_days || 30,
          'min="1" max="366" required',
        ) +
        `<div class="wide">${check("separate", "Count only copies held on a separate device or offsite.", p?.separate === false ? "" : "checked")}</div>` +
        confirm("Apply this reminder rule to active copies in this practice."),
      (data) =>
        sign("policy", request, {
          previous_id: p?.id ?? null,
          mode: data.mode,
          copy_days: Number(data.copy_days),
          drill_days: Number(data.drill_days),
          separate: !!data.separate,
        }),
      "Save reminders",
    );
  });
  action("recovery-sign", async (key) => {
    const epoch = window.enamelSessionEpoch;
    const reports = await api("recovery/history", undefined, "GET");
    const report = reports.find((r) => !r.trial && r.sha256 === key);
    if (
      !admin() ||
      epoch !== window.enamelSessionEpoch ||
      !$("#recovery-result")?.querySelector(`[data-work="recovery-sign:${key}"]`)
    )
      return;
    if (!report) throw Error("This download report expired. Prepare a new backup.");
    const request = requestId();
    dialog(
      "Sign saved file check",
      summary(report) +
        `<div class="wide">${select("storage", "Where is the checked copy?", [["", "Choose storage"], ...Object.entries(stores)], "", "required")}</div>` +
        note(
          "Record only the type of storage. Keep the passphrase and location private. This records a file comparison. Sign a restore rehearsal separately.",
        ) +
        confirm(
          "I selected the saved file, reviewed the matching fingerprint and confirmed where I kept it.",
        ),
      (data) => {
        page = 0;
        return sign("saved", request, {
          sha256: report.sha256,
          bytes: report.bytes,
          storage: data.storage,
        });
      },
      "Sign file check",
    );
  });
  action("recovery-detail", (id) => {
    const item = by(id);
    if (!item) return;
    const { check: c, drills, retirement } = item;
    dialog(
      "Saved file check",
      summary(c.report) +
        `<div class="wide">${facts({ "Checked by": nameOf(c), Signed: stamp(c.created_at), Storage: stores[c.storage], Status: item.reason, Retired: retirement && stamp(retirement.created_at), "Retired by": retirement && nameOf(retirement), Reason: retirement && reasons[retirement.reason] })}</div>` +
        `<div class="wide"><h3>Restore rehearsals</h3>${drills.length ? drills.map((d) => `<div class="work-event">${facts({ Restored: stamp(d.restored_at), "Verified by": nameOf(d), Signed: stamp(d.created_at) })}<p>Sign-in, chart, schedule, account and files checked.</p><code class="recovery-fingerprint">${esc(d.restored_sha256)}</code></div>`).join("") : notice("No signed rehearsal for this copy.")}</div>`,
      async () => {
        await download(`backup-check-${c.id}`, { check: c, drills, retirement });
        return { skipReload: true };
      },
      "Download check history",
    );
  });
  action("recovery-retire", (id) => {
    const item = by(id);
    if (!item?.active) return;
    const request = requestId();
    dialog(
      "Retire a saved copy",
      summary(item.check.report) +
        `<div class="wide">${select("reason", "Reason for retirement", [["", "Choose a reason"], ...Object.entries(reasons)], "", "required")}</div>` +
        note(
          "The copy and its rehearsals will stop counting toward reminders. Signed history stays available. This action leaves the file on disk.",
        ) +
        confirm("Remove this copy from the qualifying list."),
      (data) => sign("retire", request, { check_id: item.check.id, reason: data.reason }),
      "Retire copy",
    );
  });
  action("recovery-drill", (id) => {
    const item = by(id);
    if (!item?.active) return;
    const request = requestId();
    const instructions = `<div class="wide"><details><summary>Get the restore report</summary><p>Follow the offline restore steps below the backup checks. Use an unused destination and the saved backup for this check. Copy the complete JSON printed by the restore command. Open the new practice, verify the items below, then return here to the original practice.</p><pre class="recovery-command">ENAMEL_DB=rehearsal.sqlite3 cargo run --locked -- --restore-backup enamel-backup.sqlite3${item.protectedFile ? ".age" : ""}</pre></details></div>`;
    const checks = [
      ["signin", "I signed in to the restored copy with a fresh session."],
      ["chart", "I checked a patient chart or verified there were no charts."],
      ["schedule", "I compared the schedule with the saved snapshot."],
      ["account", "I compared the account totals."],
      ["files", "I opened a sample file or confirmed no files were expected."],
    ];
    dialog(
      "Record restore rehearsal",
      summary(item.check.report) +
        instructions +
        `<label class="wide">Restore report JSON<textarea name="report" rows="4" maxlength="16000" required spellcheck="false" autocomplete="off"></textarea></label>` +
        note(
          "Paste only the restore command’s JSON result. Leave out passphrases and paths. Enamel compares counts and fingerprints. Your signature confirms the checks in the recovered practice.",
        ) +
        `<div class="wide recovery-drill-list">${checks.map(([k, title]) => check(k, title, "required")).join("")}</div>` +
        confirm("I verified the restored practice for this backup."),
      (data) => {
        let report;
        try {
          report = JSON.parse(data.report);
        } catch {
          throw Error("Paste the complete JSON report from the restore command.");
        }
        return sign("drill", request, {
          check_id: item.check.id,
          report,
          ...Object.fromEntries(checks.map(([key]) => [key, !!data[key]])),
        });
      },
      "Sign rehearsal",
      true,
    );
  });
  action("recovery-csv", async () => {
    if (!admin()) return;
    const { saved } = review();
    await download(
      "backup-checks-" + localDate(),
      [
        [
          "Snapshot",
          "Format",
          "SHA-256",
          "Checked",
          "By",
          "Storage",
          "Current status",
          "Retired",
          "Reason",
          "Retired by",
          "Restored",
          "Restored SHA-256",
          "Rehearsal signed",
          "Signed by",
        ],
        ...saved.flatMap(({ check: c, reason, retirement: r, drills }) =>
          (drills.length ? drills : [null]).map((d) => [
            c.report.at,
            format(c.report),
            c.report.sha256,
            c.created_at,
            nameOf(c),
            stores[c.storage],
            reason,
            r?.created_at || "",
            r ? reasons[r.reason] : "",
            r ? nameOf(r) : "",
            d?.restored_at || "",
            d?.restored_sha256 || "",
            d?.created_at || "",
            d ? nameOf(d) : "",
          ]),
        ),
      ],
      "csv",
    );
  });
  window.enamelWorkday?.source(
    "recovery_checks",
    "Backup reminders",
    "Team",
    () => recoveryModel.reminders(review(), localDate()),
    admin,
  );
  window.addEventListener("enamel-logout", () => {
    page = 0;
  });
  window.enamelRecoveryLog = { history, status, matched };
})();

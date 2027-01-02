"use strict";
const recoveryModel = (() => {
  function review(records, today, offset) {
    const plan = records.backup_plans?.at(-1) || null;
    const enabled = !!plan && plan.mode !== "off";
    const closed = new Map((records.backup_retirements || []).map((r) => [r.check_id, r]));
    const drills = new Map();
    for (const drill of records.recovery_drills || []) {
      if (!drills.has(drill.check_id)) drills.set(drill.check_id, []);
      drills.get(drill.check_id).push(drill);
    }
    const saved = (records.backup_checks || [])
      .map((check) => {
        const retirement = closed.get(check.id);
        const inherited = check.epoch !== (records.recovery_epoch || 0);
        const active = !retirement && !inherited;
        const protectedFile = check.report.protection === "age";
        const qualifies =
          active &&
          (!enabled ||
            ((protectedFile || plan.mode === "either") &&
              (!plan.separate || check.storage !== "local")));
        const reason = retirement
          ? "Retired"
          : inherited
            ? "Before restore"
            : qualifies
              ? "Checked"
              : !protectedFile && plan.mode === "protected"
                ? "Needs encryption"
                : "Needs separate storage";
        return {
          check,
          retirement,
          inherited,
          active,
          protectedFile,
          qualifies,
          reason,
          drills: (drills.get(check.id) || []).sort(
            (a, b) => b.drill_day.localeCompare(a.drill_day) || b.id - a.id,
          ),
        };
      })
      .sort(
        (a, b) =>
          b.check.snapshot_day.localeCompare(a.check.snapshot_day) || b.check.id - a.check.id,
      );
    const eligible = saved.filter((item) => item.qualifies);
    const snapshot = eligible[0]?.check.snapshot_day || "";
    const drill =
      eligible
        .flatMap((item) => item.drills.map((d) => d.drill_day))
        .sort()
        .at(-1) || "";
    const due = (base, days) => (enabled ? (base ? offset(base, days) : today) : "");
    return {
      saved,
      enabled,
      plan,
      snapshot,
      drill,
      copyDue: due(snapshot, plan?.copy_days),
      drillDue: due(drill, plan?.drill_days),
    };
  }
  function reminders(data, today) {
    if (!data.enabled) return [];
    const entry = (id, label, due, last) => ({
      id,
      label,
      due,
      detail: last ? `Last qualifying check on ${last}` : "No qualifying check in this practice",
      priority: due <= today ? "priority" : undefined,
      action: "recovery-home",
    });
    return [
      entry(1, "Check a saved practice backup", data.copyDue, data.snapshot),
      entry(2, "Rehearse a practice restore", data.drillDue, data.drill),
    ];
  }
  return { review, reminders };
})();
if (typeof module !== "undefined" && module.exports) module.exports = recoveryModel;

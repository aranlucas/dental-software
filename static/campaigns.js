"use strict";
(() => {
  const {
    role,
    section,
    action,
    remote,
    button: b,
    notice,
    dialog,
    confirm,
    select,
    requestId,
    check,
    note,
  } = workspace;
  const title = "Campaign preferences",
    names = { portal: "Patient portal", email: "Email", text: "Text message" };
  const sources = {
    staff: "Recorded by staff",
    portal: "Patient choice",
    chart: "Contact details changed",
  };
  let active;
  const who = (r) =>
    r.origin === "staff"
      ? r.by.name +
        " · " +
        {
          written: "Written approval",
          phone: "Telephone",
          in_person: "In person",
          opt_out: "Opt out",
        }[r.source]
      : sources[r.origin];
  function body(data) {
    active = data;
    const status = data.routes.map((r) =>
      row([
        esc(names[r.channel]),
        esc(r.destination || "Missing"),
        badge(r.opted ? "Approved" : "No permission"),
        esc(r.blocked || "Available"),
      ]),
    );
    const history = data.history.map((r) =>
      row([
        esc(new Date(r.at).toLocaleString()),
        esc(who(r)),
        esc(r.channels.map((k) => names[k]).join(", ") || "No channels"),
        esc(r.pause_through || "—"),
        esc(r.note),
      ]),
    );
    return (
      panel(
        "Campaign channels",
        table(["Channel", "Destination", "Permission", "Current availability"], status),
        b("Record campaign choice", "cp-choice", ""),
      ) +
      (data.pause_through && data.pause_through >= localDate()
        ? notice("Campaigns paused through " + data.pause_through)
        : "") +
      panel(
        "Preference history",
        history.length
          ? table(["When", "Recorded by", "Approved channels", "Paused through", "Reason"], history)
          : notice("No campaign permission has been recorded. No channels are enabled by default."),
      )
    );
  }
  function draw() {
    const p = current();
    if (!p) return notice("Select a patient first.");
    return `<div class="cp-settings">${toolbar(title, `${esc(p.name)} · Review announcements separately from visit reminders and direct messages.`)}
    ${remote("campaigns/settings", body, { patient_id: p.id })}</div>`;
  }
  section("Patients", "Directory", title, draw, () => role("admin", "receptionist"));
  action("cp-choice", () => {
    const x = active,
      req = requestId();
    if (x?.patient_id !== patientId) throw Error("Refresh the selected chart.");
    dialog(
      "Record campaign choice",
      note(
        `${x.name} · Record explicit permission for each destination. Uncheck a channel to stop it. When all channels are off, select Stop all.`,
      ) +
        x.routes
          .map(
            (r) =>
              `<div class="wide cp-route">${check("cp_" + r.channel, `${names[r.channel]} · ${r.destination || "Unavailable"}`, `${r.opted ? "checked" : ""} ${!r.enabled && !r.opted ? "disabled" : ""}`)}${!r.enabled ? `<small>${esc(r.blocked)}</small>` : ""}</div>`,
          )
          .join("") +
        select(
          "source",
          "Permission source",
          [
            ["", "Choose a source"],
            ["written", "Written approval"],
            ["in_person", "In person"],
            ["phone", "Telephone"],
            ["opt_out", "Stop all"],
          ],
          "",
          "required",
        ) +
        field(
          "pause_through",
          "Pause through (optional)",
          "date",
          x.pause_through >= localDate() ? x.pause_through : "",
          `min="${localDate()}"`,
        ) +
        field("note", "Source or reason", "textarea", "", "required") +
        confirm("I verified this patient's identity and current campaign choices."),
      (d) =>
        api("campaigns/preference", {
          patient_id: x.patient_id,
          channels: x.routes.filter((r) => d["cp_" + r.channel]).map((r) => r.channel),
          source: d.source,
          digest: x.digest,
          request_id: req,
          pause_through: d.pause_through,
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Record choices",
    );
    const source = document.querySelector("#fields [name=source]");
    source.onchange = () => {
      if (source.value === "opt_out") {
        document.querySelectorAll("#fields .cp-route input").forEach((el) => (el.checked = false));
        document.querySelector("#fields [name=pause_through]").value = "";
      }
    };
  });
  window.addEventListener("enamel-logout", () => {
    active = null;
  });
  window.enamelCampaigns = { names, title };
})();

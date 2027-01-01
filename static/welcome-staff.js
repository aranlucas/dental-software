"use strict";
(() => {
  const {
    role,
    button: b,
    action,
    section,
    select,
    dialog,
    confirm,
    records: rows,
    go,
    facts,
    note,
    actions,
    notice,
  } = workspace;
  const title = "Welcome passes",
    desk = () => role("admin", "receptionist"),
    inq = window.enamelProspects;
  let pending = null;
  window.addEventListener("enamel-logout", () => {
    pending = null;
  });
  action("welcome-start", () => go("Schedule", title));
  const time = (stamp) => new Date(stamp * 1000).toLocaleTimeString();
  function draw() {
    const invitations = rows("first_visit_access").filter((s) => s.expires * 1000 > Date.now());
    const holds = rows("first_visit_holds")
      .filter(inq.holding)
      .sort((a, b) => a.expires - b.expires);
    return `<div class="booking-center">${toolbar(title, "Review new visitor requests before opening a patient chart.", actions(b("Inquiries", "welcome-inbox"), b("Refresh", "refresh"), b("New welcome pass", "welcome-config", "")))}
     ${pending ? release(pending) : notice("A visitor can request a time here without a patient account. After the visitor submits a request, check for matching charts in Inquiries and confirm the visit there.")}
     ${panel(
       "Times held for review",
       holds.length
         ? table(
             ["Time", "Provider", "Room", "Held until", "Inquiry"],
             holds.map((h) =>
               row([
                 esc(h.slot.start.replace("T", " ") + "–" + h.slot.end.slice(11)),
                 esc(h.slot.provider),
                 esc(h.slot.operatory),
                 esc(time(h.expires)),
                 b(`Review #${h.inquiry_id}`, `welcome-open:${h.inquiry_id}`),
               ]),
             ),
           )
         : `<div class="body">${notice("No first visit times are currently held.")}</div>`,
     )}
     ${panel(
       "Current passes",
       invitations.length
         ? table(
             ["Visit", "Issued by", "Status", "Expires", "Access"],
             invitations.map((s) =>
               row([
                 `<strong>${esc(s.label)}</strong><p>${esc(s.ref.slice(0, 6))}</p>`,
                 esc(s.staff),
                 s.active ? "In use" : "Unused",
                 esc(time(s.expires)),
                 role("admin") || s.issued_by === window.enamelStaff.id
                   ? b("End pass", `welcome-end:${s.ref}`)
                   : "Issuer only",
               ]),
             ),
           )
         : `<div class="body">${notice("No passes in use. A new pass is shown once and can be opened for ten minutes.")}</div>`,
     )}
     <div class="booking-help">${notice("Sign out before handing over the device. Use the welcome pass link on the sign-in screen. No messages are sent.")}</div></div>`;
  }
  section("Schedule", "Appointments", title, draw, desk);
  action("welcome-open", (id) => inq.open(id));
  action("welcome-inbox", () => inq.open(0));
  action("welcome-end", (ref) => {
    const s = rows("first_visit_access").find((x) => x.ref === ref);
    dialog(
      "End welcome pass",
      note(`${s.label} · ${s.staff} · ${s.ref.slice(0, 6)} · Expires ${time(s.expires)}`) +
        confirm("End this pass and any session using it. Unsubmitted details will be lost."),
      (d) => api("prospects/revoke", { ref, confirm: !!d.confirm }),
      "End access",
    );
  });
  const numberOfTimes = (v, n) =>
    field(`count_${n}`, "Consecutive times", "number", v, `min="1" max="12" required`);
  function configure(prior) {
    const epoch = window.enamelSessionEpoch;
    const windows = prior?.windows || [];
    const first = windows[0];
    const pick = (k, label, table, value) => {
      const list = rows(table).filter((s) => s.active !== false);
      return list.length
        ? select(
            k,
            label,
            list.map((s) => s.name),
            value,
            "required",
          )
        : field(k, label, "text", value, "required maxlength=200");
    };
    const templates = Array.from(
      { length: 7 },
      (
        _,
        i,
      ) => `<fieldset class="wide welcome-config" data-welcome="${i}" hidden disabled><legend>Group ${i + 1}</legend>
      ${field(`start_${i}`, "First start", "datetime-local", windows[i]?.start || dayOffset(localDate(), i + 1) + "T09:00", "required")}${numberOfTimes(windows[i]?.count || 3, i)}</fieldset>`,
    ).join("");
    dialog(
      "New welcome pass",
      note(
        "One request per pass. Visitors see the visit label and office contact details. Keep all names and private information out of the label.",
      ) +
        field(
          "label",
          "Public visit label",
          "text",
          prior?.label || "First dental visit",
          "required maxlength=100",
        ) +
        select(
          "site_id",
          "Visit location",
          [["", "Practice · Unassigned rooms"], ...inq.offices().slice(1)],
          prior?.site_id || "",
        ) +
        select(
          "assignee_id",
          "Owner",
          inq.owners(true),
          prior ? (prior.route ? "auto" : prior.assignee_id || "") : inq.defaultOwner(),
        ) +
        select(
          "source_version_id",
          "Office-only referral source",
          inq.sourceOptions(),
          prior?.source_version_id || "",
        ) +
        select(
          "professional",
          "Form for",
          [
            ["visitor", "New patient"],
            ["doctor", "Referring office · clinical intake"],
          ],
          prior?.professional ? "doctor" : "visitor",
        ) +
        workspace.check(
          "allow_files",
          "Allow up to five referral files (5 MiB total)",
          prior?.allow_files ? "checked" : "",
        ) +
        note(
          "For a referring office, select its current professional source above. Confirm the sender separately. Reception will see contact and scheduling details, and the clinical team will review the referral.",
        ) +
        select(
          "groups",
          "Time options",
          [
            ["0", "Contact only"],
            ...Array.from({ length: 7 }, (_, i) => [
              i + 1,
              `${i + 1} ${i ? "groups" : "group"} of times`,
            ]),
          ],
          prior ? windows.length : 1,
        ) +
        `<fieldset id="welcome-options" class="wide welcome-config"><legend>Scheduling</legend>
       ${pick("provider", "Provider", "providers", first?.provider || "Dr. Morgan")}
       ${pick("operatory", "Room", "operatories", first?.operatory || "Room 1")}
       ${field("minutes", "Visit minutes", "number", first?.minutes || 30, "min=15 max=180 step=5 required")}
       ${select(
         "hold_minutes",
         "Hold after request",
         [15, 30, 60, 120].map((n) => [n, `${n} minutes`]),
         prior?.hold_minutes || 30,
       )}
       <div class="wide">${notice("Choose up to 36 times over seven groups. A group is a series of consecutive times on one day. Check the room belongs to the selected location.")}</div></fieldset>` +
        templates,
      async (d) => {
        const plan = {
          label: d.label,
          professional: d.professional === "doctor",
          allow_files: !!d.allow_files,
          site_id: +d.site_id || null,
          source_version_id: +d.source_version_id || null,
          ...inq.assigneeBody(d),
          hold_minutes: +d.hold_minutes || 30,
          windows: Array.from({ length: +d.groups }, (_, n) => ({
            start: d[`start_${n}`],
            minutes: +d.minutes,
            count: +d[`count_${n}`],
            provider: d.provider,
            operatory: d.operatory,
          })),
        };
        const review = await api("prospects/prepare", plan);
        if (epoch === window.enamelSessionEpoch) {
          pending = { plan, review };
          render();
          window.scrollTo(0, 0);
        }
        return { skipReload: true };
      },
      "Review options",
      true,
    );
    const groups = $("#fields [name=groups]");
    const refresh = () => {
      const options = $("#welcome-options");
      options.disabled = options.hidden = +groups.value === 0;
      for (const field of document.querySelectorAll("#fields [data-welcome]"))
        field.disabled = field.hidden = +field.dataset.welcome >= +groups.value;
    };
    groups.addEventListener("change", refresh);
    refresh();
  }
  action("welcome-config", () => configure(null));
  action("welcome-edit", () => configure(pending.plan));
  action("welcome-cancel", () => {
    pending = null;
    render();
  });
  function release({ review: r }) {
    const list = new Map();
    for (const [i, t] of r.times.entries()) {
      const date = t.start.slice(0, 10);
      if (!list.has(date)) list.set(date, []);
      list
        .get(date)
        .push(
          `<label class="booking-slot"><input type="checkbox" data-welcome-choice="${i}">${esc(t.start.slice(11))}–${esc(t.end.slice(11))}</label>`,
        );
    }
    const slots = [...list]
      .map(
        ([date, items]) =>
          `<div class="booking-day"><strong>${esc(date)}</strong><div>${items.join("")}</div></div>`,
      )
      .join("");
    return panel(
      "Review visitor options",
      `<div class="body">${facts({ "Public visit label": r.label, Files: r.allow_files ? "Allow up to five" : "No attachments", Form: r.professional ? "Referring office · clinical intake" : "New patient", Location: r.office?.name || "Practice", Address: r.office?.address, "Office phone": r.office?.phone, Owner: r.route ? "By office rules" : r.owner?.name || "Unassigned", "Internal source": r.source?.name, Provider: r.times[0]?.provider, Room: r.times[0]?.operatory })}
    ${slots ? `<p>Choose specific times to offer. A time is held for up to ${r.hold_minutes} minutes once requested. ${r.unavailable ? `${r.unavailable} unavailable times excluded.` : ""}</p>${slots}` : notice("Contact only. This pass offers no appointments.")}
    <div class="booking-footer"><strong id="welcome-count" role="status">${slots ? "0 times selected" : "Contact only"}</strong>${actions(b("Change options", "welcome-edit"), b("Discard", "welcome-cancel"), b("Review pass", "welcome-review", ""))}</div></div>`,
    );
  }
  const checked = () =>
    Array.from(
      document.querySelectorAll("[data-welcome-choice]:checked"),
      (e) => pending.review.times[+e.dataset.welcomeChoice],
    );
  document.addEventListener("change", (e) => {
    if (e.target.matches("[data-welcome-choice]"))
      $("#welcome-count").textContent =
        `${checked().length} ${checked().length === 1 ? "time" : "times"} selected`;
  });
  action("welcome-review", () => {
    const epoch = window.enamelSessionEpoch,
      { review: r, plan } = pending,
      choice = checked();
    if (!choice.length && r.times.length) throw Error("Select at least one available time.");
    dialog(
      "Confirm welcome pass",
      `<div class="wide">${facts({ Visit: r.label, Files: r.allow_files ? "Allow up to five" : "No attachments", Form: r.professional ? "Referring office · clinical intake" : "New patient", Location: r.office?.name || "Practice", Address: r.office?.address, "Office phone": r.office?.phone, "Internal source": r.source?.name, Owner: r.route ? "By office rules" : r.owner?.name || "Unassigned", Hold: choice.length ? `${r.hold_minutes} minutes` : null })}
    ${choice.map((t) => `<p>${esc(t.start.replace("T", " "))}–${esc(t.end.slice(11))} · ${esc(t.provider)} · ${esc(t.operatory)}</p>`).join("")}</div>` +
        note(
          "This local pass opens a visitor form once. It cannot open an existing patient chart. Sign out before handing over the device.",
        ) +
        confirm("I checked the visit details, available times and handoff instructions."),
      async (d) => {
        const result = await api("prospects/issue", {
          plan,
          digest: r.digest,
          starts: choice.map((s) => s.start),
          confirm: !!d.confirm,
        });
        if (epoch === window.enamelSessionEpoch) {
          pending = null;
          $("#dialog").close();
          window.enamelPresentPass({ ...result, welcome: true, expires_at: result.expires * 1000 });
        }
      },
      "Issue welcome pass",
      true,
    );
  });
})();

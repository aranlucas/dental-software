"use strict";
(() => {
  const { role, records, action, actions, button: b, notice } = workspace;
  const mayWrite = () => role("admin", "clinician", "billing", "receptionist");
  const root = (m) => m.thread_id || m.id;
  function groups(rows) {
    const map = new Map();
    const events = records("mail_events");
    for (const m of rows) {
      if (m.channel !== "portal") continue;
      const id = root(m);
      if (!map.has(id))
        map.set(id, { id, patient_id: m.patient_id, subject: m.subject, items: [], events: [] });
      const t = map.get(id);
      if (t.patient_id !== m.patient_id) continue;
      t.items.push(m);
      t.last = m;
      if (m.direction === "inbound") t.incoming = m;
    }
    for (const event of events) {
      const t = map.get(event.thread_id);
      if (!t || t.patient_id !== event.patient_id) continue;
      t.events.push(event);
      if (event.action === "patient_seen") t.receipt = event;
      else if (
        event.recorded_by.id === window.enamelStaff.id &&
        ["read", "unread"].includes(event.action)
      )
        t.marker = event;
    }
    const items = Array.from(map.values());
    for (const t of items)
      t.unread =
        t.marker?.action === "unread" || (t.incoming?.id || 0) > (t.marker?.message_id || 0);
    return items.sort((a, b) => b.last.id - a.last.id);
  }
  function stamp(t, m) {
    const received = m.direction === "inbound",
      read = m.id <= (t.receipt?.message_id || 0);
    return `<div class="mb-line ${received ? "mb-in" : "mb-out"}"><small>${esc(received ? patient(t.patient_id)?.name || "Patient" : m.recorded_by?.name || "Office")} · ${esc(date(m.created_at))}${received ? "" : read ? " · Patient marked read" : " · Posted"}</small><p>${esc(m.body)}</p></div>`;
  }
  function body(t, all = false) {
    const earlier = t.items.slice(0, -1),
      history = earlier.map((m) => stamp(t, m)).join("");
    const before = all
      ? history
      : history
        ? `<details><summary>${earlier.length} earlier ${earlier.length === 1 ? "message" : "messages"}</summary>${history}</details>`
        : "";
    return `<div class="mb-subject"><h3>${esc(t.subject)}</h3>${t.unread ? '<span class="mb-unread">Unread</span>' : ""}</div>${before}${stamp(t, t.last)}`;
  }
  function tools(t) {
    return mayWrite()
      ? actions(
          b("Reply", `write-portal:${t.last.id}`, ""),
          b(
            t.unread ? "Mark read" : "Mark unread",
            `mb-status:${t.last.id}:${t.unread ? "read" : "unread"}`,
          ),
        )
      : "";
  }
  function patientPage() {
    const threads = groups(related("communications"));
    return threads.length
      ? threads
          .map(
            (t) =>
              `<article class="mb-thread" data-mb-thread="${t.id}">${body(t)}${tools(t)}</article>`,
          )
          .join("")
      : notice("No patient portal messages yet.");
  }
  action("mb-status", async (id, action) => {
    const item = records("communications").find((m) => m.id === +id && m.channel === "portal");
    if (!item) throw Error("Refresh the portal conversation.");
    const epoch = window.enamelSessionEpoch;
    await api("mailbox/status", { patient_id: item.patient_id, latest_id: +id, action });
    if (epoch === window.enamelSessionEpoch) await load();
  });
  window.enamelMailbox = { patientPage, groups, body, tools };
})();

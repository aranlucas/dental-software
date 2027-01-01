"use strict";
const firstVisitsModel = (() => {
  const stages = {
    unbooked: "Needs a visit",
    cancelled: "Cancelled",
    broken: "Missed",
    unresolved: "Check attendance",
    scheduled: "Booked",
    arrived: "Arrived",
    seated: "Seated",
    completed: "Completed",
    closed: "Follow-up closed",
  };
  const needs = new Set(["unbooked", "cancelled", "broken", "unresolved"]);
  const booked = new Set(["scheduled", "arrived", "seated", "completed"]);
  function status(visit, latest, now) {
    if (latest?.closed) return "closed";
    if (!visit) return "unbooked";
    if (visit.status === "scheduled" && Date.parse(visit.end) <= now) return "unresolved";
    return visit.status;
  }
  function response(inquiry, now) {
    const event = inquiry.events.find((e) => ["attempted", "contacted"].includes(e.action));
    const target = inquiry.routing?.target_minutes || null;
    const elapsed = (Date.parse(event?.recorded_at) - Date.parse(inquiry.created_at)) / 60000;
    const minutes = Number.isFinite(elapsed) ? Math.max(0, elapsed) : null;
    const overdue =
      !event && target !== null && now > Date.parse(inquiry.created_at) + target * 60000;
    return {
      minutes,
      target,
      met: target && event ? minutes <= target : null,
      overdue,
      conversation: inquiry.events.some((e) => e.action === "contacted"),
    };
  }
  const index = (rows) => new Map((rows || []).map((r) => [r.id, r]));
  function list(state, now = Date.now()) {
    const patients = index(state.patients),
      visits = index(state.appointments),
      registrations = index(state.prospect_registrations);
    const log = new Map();
    const tasks = index(state.tasks);
    for (const e of state.first_visit_reviews || []) {
      if (!log.has(e.registration_id)) log.set(e.registration_id, []);
      log.get(e.registration_id).push(e);
    }
    return (state.prospect_inquiries || []).map((inquiry) => {
      const reg = registrations.get(inquiry.registration_id);
      const item = { inquiry, reg, response: response(inquiry, now) };
      if (!reg) return item;
      const events = log.get(reg.id) || [],
        last = events.at(-1);
      const person = patients.get(reg.patient_id);
      const first = visits.get(reg.appointment_id);
      const visit = visits.get(last ? last.appointment_id : reg.appointment_id);
      const activeTasks = events
        .map((e) => tasks.get(e.task_id))
        .filter((t) => t?.status === "open");
      const stage = status(visit, last, now);
      const owner = last ? last.assignee : inquiry.assignee;
      const next = last?.next_on || null;
      return {
        ...item,
        events,
        last,
        person,
        first,
        visit,
        activeTasks,
        owner,
        next,
        stage,
        needs: needs.has(stage),
        booked: booked.has(stage),
        attended: stage === "completed",
        replaced:
          !!visit &&
          events.some(
            (e) =>
              e.previous_appointment?.id &&
              e.previous_appointment.id !== visit.id &&
              ["broken", "cancelled"].includes(e.previous_appointment.status),
          ),
      };
    });
  }
  return { list, stages, response, status };
})();
if (typeof module !== "undefined") module.exports = firstVisitsModel;

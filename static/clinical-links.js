"use strict";
(() => {
  const { records: rows, select, byId: get } = workspace;
  const team = () => rows("team").filter((r) => ["clinician", "admin"].includes(r.role));
  const owners = () => team().map((p) => [p.id, `${p.name} · ${p.role}`]);
  const contacts = (pid) =>
    rows("patient_contacts")
      .filter(
        (p) =>
          p.patient_id === pid &&
          p.status === "active" &&
          p.starts_on <= localDate() &&
          (!p.ends_on || p.ends_on >= localDate()),
      )
      .flatMap((r) =>
        r.permissions
          .filter((p) => ["guardian", "caregiver"].includes(p))
          .map((permission) => ({ id: r.id, revision: r.revision, name: r.name, permission })),
      );
  function contactSelect(list, old) {
    const index = old
      ? list.findIndex((r) => r.id === old.id && r.permission === old.permission)
      : -1;
    const missing = old && index < 0;
    const choices = [
      ["patient", "Patient"],
      ...list.map((r, i) => [String(i), r.name + " · " + r.permission]),
    ];
    if (missing) choices.unshift(["", "Choose the person again"]);
    return select(
      "contact",
      "Contacted person",
      choices,
      missing ? "" : old ? String(index) : "patient",
      "required",
    );
  }
  function chosenContact(list, id) {
    if (id === "patient") return null;
    const r = id ? list[Number(id)] : null;
    if (!r) throw Error("Select the person contacted.");
    return { id: r.id, revision: r.revision, permission: r.permission };
  }
  const appointment = (v) => ({ id: v.id, provider: v.provider, start: v.start, status: v.status });
  const bookingState = (v, pid) => {
    if (!v) return "";
    const a = get("appointments", v.id);
    if (!a || a.patient_id !== pid || ["cancelled", "broken"].includes(a.status)) return "Rebook";
    if (v.start !== a.start || v.provider !== a.provider) return "Visit changed";
    if (a.status === "completed") return "Visit completed";
    if (a.start.slice(0, 10) < localDate()) return "Check attendance";
    return "Booked";
  };
  window.enamelClinicalLinks = {
    team,
    owners,
    contacts,
    contactSelect,
    chosenContact,
    appointment,
    bookingState,
  };
})();

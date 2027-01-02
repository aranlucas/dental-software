"use strict";
(() => {
  const {
    action,
    button: b,
    actions,
    section,
    role,
    select,
    dialog,
    check,
    confirm,
    requestId,
    go,
    notice,
  } = workspace;
  const title = "Households",
    path = "households/";
  const visible = () => role("admin", "receptionist", "billing", "read_only");
  const can = (permission) =>
    !state.my_permissions?.blocked?.some((entry) => entry.key === permission);
  const register = () => role("admin", "receptionist") && can("new_patient");
  const edit = () => role("admin", "receptionist", "billing") && can("patient");
  const eligible = (p) =>
    p.status === "active" && !p.guarantor_id && !state.duplicate_charts?.[p.id];
  const name = (p) => `#${p.id} · ${p.name}`;
  const linked = (id) =>
    state.patients
      .filter((p) => (p.guarantor_id || p.id) === id)
      .sort((a, b) => Number(b.id === id) - Number(a.id === id));
  const currentHead = () => current()?.guarantor_id || patientId;
  const address = (p) =>
    [p.address, p.address2, p.city, p.region, p.postal_code].filter(Boolean).join(", ");
  let input, preview, created, base, token;
  const letters = [
    ["address", "Street address"],
    ["address2", "Unit or additional line"],
    ["city", "City"],
    ["region", "State or region"],
    ["postal_code", "Postal code"],
    ["phone", "Household phone"],
    ["email", "Household email"],
  ];
  const member = () => ({
    first_name: "",
    last_name: "",
    preferred_name: "",
    dob: "",
    primary_provider: "",
    status: "active",
    phone: "",
    email: "",
    address_shared: true,
    phone_shared: false,
    email_shared: false,
  });
  function reset() {
    input = created = preview = base = token = null;
  }
  window.addEventListener("enamel-logout", reset);
  function start(id = 0) {
    if (!register()) return;
    reset();
    base = patientId;
    const head = id && patient(id);
    if (head && !eligible(head)) throw Error("Choose an active guarantor.");
    input = {
      guarantor_id: head ? +id : null,
      head_index: head ? null : 0,
      shared: {},
      registration_location: window.enamelOfficePicker?.defaultID(head?.id) || "",
      use_current: !!head,
      people: head ? [member()] : [member(), member()],
    };
    go("Patients", title);
  }
  function directory() {
    const h = patient(currentHead());
    const members = h ? linked(h.id) : [];
    const buttons = actions(
      register() ? b("New household", "hh-new", "") : "",
      register() && h && eligible(h) ? b("Add family members", `hh-new:${h.id}`) : "",
      b("Manage contacts", "hh-contacts"),
    );
    const tools = window.enamelHouseholds.tools.map((fn) => fn(h, members)).join("");
    return (
      toolbar(
        title,
        "Each patient keeps a separate chart. The guarantor is responsible for the household account.",
        buttons,
      ) +
      (h
        ? panel(
            `Guarantor · ${esc(name(h))}`,
            table(
              ["Member", "Birthdate", "Phone", "Address", "Open"],
              members.map((p) =>
                row([
                  `<strong>${esc(name(p))}</strong><small>${p.id === h.id ? "Guarantor" : "Member"} · ${esc(p.status)}</small>`,
                  esc(p.dob || "—"),
                  esc(p.phone || p.mobile_phone || "—"),
                  esc(address(p) || "—"),
                  b("Open member", `jump:Patients:${p.id}:Overview`),
                ]),
              ),
            ),
          )
        : notice("Add a patient or register several people together.")) +
      tools
    );
  }
  const caption = (p, i) =>
    [`Person ${i + 1}`, p.first_name, p.last_name].filter(Boolean).join(" ");
  const choices = () => [
    ["", "Choose guarantor"],
    ...input.people.map((p, i) => ["new-" + i, caption(p, i)]),
    ...state.patients.filter(eligible).map((p) => ["id-" + p.id, name(p)]),
  ];
  const currentValue = () =>
    input.guarantor_id
      ? "id-" + input.guarantor_id
      : input.head_index !== null
        ? "new-" + input.head_index
        : "";
  function card(p, i) {
    return `<fieldset class="hh-card"><legend>Person ${i + 1}</legend><div class="hh-grid">
      ${field("first_name", "Given name", "text", p.first_name, 'required maxlength="200"')}
      ${field("last_name", "Surname", "text", p.last_name, 'maxlength="200"')}
      ${field("preferred_name", "Preferred name", "text", p.preferred_name, 'maxlength="200"')}
      ${field("dob", "Date of birth", "date", p.dob, `max="${localDate()}"`)}
      ${field("primary_provider", "Primary provider", "text", p.primary_provider, 'maxlength="200" list="hh-providers"')}
      ${select(
        "status",
        "Registration status",
        [
          ["active", "Active"],
          ["prospective", "Prospective"],
        ],
        p.status,
      )}
      </div><div class="hh-share">
      ${check("address_shared", "Use household address", p.address_shared ? "checked" : "")}
      ${check("phone_shared", "Use household phone", p.phone_shared ? "checked" : "")}
      ${check("email_shared", "Use household email", p.email_shared ? "checked" : "")}</div>
      <div class="hh-grid">${field("phone", "Individual phone", "tel", p.phone, p.phone_shared ? "disabled" : 'maxlength="100"')}${field("email", "Individual email", "email", p.email, p.email_shared ? "disabled" : 'maxlength="500"')}</div>
      ${input.people.length > 1 ? actions(b(`Remove person ${i + 1}`, "hh-remove:" + i)) : ""}
    </fieldset>`;
  }
  function common() {
    return `<div class="body">
    ${select("head", "Guarantor", choices(), currentValue(), "required")}
    ${window.enamelOfficePicker?.registration(input.registration_location) || ""}
    <div class="hh-share">${input.guarantor_id ? check("use_current", "Use this guarantor’s saved address, phone and email", input.use_current ? "checked" : "") : ""}</div>
    ${input.use_current ? notice("Each person below can use the saved contact details. Review the values on the next step.") : `<div class="hh-grid">${letters.map(([k, label]) => field(k, label, k === "email" ? "email" : k === "phone" ? "tel" : "text", input.shared[k] || "", "")).join("")}</div>`}
   </div>`;
  }
  function entry() {
    return (
      toolbar(
        "Register a household",
        "Choose one guarantor. Select the contact details to share for each person.",
        b("Cancel registration", "hh-cancel"),
      ) +
      `<form id="hh-register" autocomplete="off">
    <div id="hh-common">${panel("Billing & contact details", common())}</div>
    <datalist id="hh-providers">${(state.providers || [])
      .filter((p) => p.active !== false)
      .map((p) => `<option value="${esc(p.name)}"></option>`)
      .join("")}</datalist>
    ${input.people.map(card).join("")}
    ${notice("New charts start with unknown text consent. Registering a family grants no portal or representative access.")}
    <div class="actions hh-save">${input.people.length < 20 ? b("Add another person", "hh-add") : ""}<button type="submit">Review registration</button></div></form>`
    );
  }
  const value = (el, k) => el.querySelector(`[name="${k}"]`)?.value || "";
  function readInput() {
    const node = $("#hh-register");
    if (!node || !input) return;
    const head = $("#hh-common");
    if (!input.use_current)
      input.shared = Object.fromEntries(letters.map(([k]) => [k, value(head, k)]));
    input.people = [...node.querySelectorAll("fieldset.hh-card")].map((f) =>
      Object.fromEntries(
        Object.keys(member()).map((k) => [
          k,
          k.endsWith("_shared") ? f.querySelector(`[name=${k}]`).checked : value(f, k),
        ]),
      ),
    );
    input.registration_location = value(head, "registration_location");
    const selected = value(head, "head");
    input.head_index = selected.startsWith("new-") ? +selected.slice(4) : null;
    input.guarantor_id = selected.startsWith("id-") ? +selected.slice(3) : null;
    input.use_current = !!input.guarantor_id && !!head.querySelector("[name=use_current]")?.checked;
  }
  function body() {
    return {
      ...(window.enamelOfficePicker?.register(input) || input),
      shared: input.use_current ? null : input.shared,
      people: input.people.map((p) => ({
        ...p,
        phone: p.phone_shared ? "" : p.phone,
        email: p.email_shared ? "" : p.email,
      })),
    };
  }
  document.addEventListener("input", (e) => {
    const t = e.target;
    if (!t.closest("#hh-register")) return;
    const p = t.closest(".hh-card");
    if (p && ["phone_shared", "email_shared"].includes(t.name))
      p.querySelector(`[name="${t.name.split("_")[0]}"]`).disabled = t.checked;
    if (p && ["first_name", "last_name"].includes(t.name)) {
      const i = [...$("#hh-register").querySelectorAll(".hh-card")].indexOf(p);
      $(`#hh-common option[value="new-${i}"]`).textContent = caption(
        { first_name: value(p, "first_name"), last_name: value(p, "last_name") },
        i,
      );
    }
  });
  document.addEventListener("change", (e) => {
    if (!input || !e.target.closest("#hh-register")) return;
    if (["head", "use_current"].includes(e.target.name)) {
      readInput();
      $("#hh-common").innerHTML = panel("Billing & contact details", common());
    }
  });
  action("hh-new", (id) => start(id ? +id : 0));
  action("hh-contacts", () => go("Patients", "Family & contacts"));
  action("hh-cancel", () => {
    reset();
    render();
  });
  action("hh-add", () => {
    readInput();
    if (input.people.length >= 20) return;
    input.people.push({ ...member(), last_name: input.people[0].last_name });
    render();
    [...document.querySelectorAll(".hh-card")].at(-1)?.querySelector("input")?.focus();
  });
  action("hh-remove", (i) => {
    readInput();
    input.people.splice(+i, 1);
    if (input.head_index === +i) input.head_index = null;
    else if (input.head_index !== null && input.head_index > +i) input.head_index--;
    render();
  });
  document.addEventListener("submit", async (event) => {
    const f = event.target;
    if (f.id !== "hh-register") return;
    event.preventDefault();
    const epoch = window.enamelSessionEpoch;
    if (!register() || f.dataset.busy) return;
    readInput();
    const form = body();
    f.dataset.busy = "yes";
    try {
      const data = await api(path + "preview", form);
      if (epoch !== window.enamelSessionEpoch || !f.isConnected) return;
      readInput();
      if (JSON.stringify(body()) !== JSON.stringify(form))
        throw Error("Registration changed. Review the updated details.");
      preview = data;
      token = requestId();
      render();
      window.scrollTo(0, 0);
    } catch (error) {
      if (epoch === window.enamelSessionEpoch && f.isConnected) notify(error);
    } finally {
      delete f.dataset.busy;
    }
  });
  const evidence = {
    name: "same name",
    birthdate: "same birthdate",
    shared_email: "shared email",
    shared_phone: "shared phone",
    different_birthdate: "different birthdate",
  };
  function review() {
    return (
      toolbar(
        "Check registration",
        `${preview.people.length} new charts · Guarantor ${esc(preview.head.id ? name(preview.head) : preview.head.name + " (new)")}`,
        b("Change details", "hh-edit"),
      ) +
      (preview.office ? notice("Home office for all new charts · " + preview.office.name) : "") +
      panel(
        "New household members",
        table(
          ["Name", "Birthdate", "Contact", "Address", "Provider"],
          preview.people.map(({ person: p, index }) =>
            row([
              `<strong>${esc(p.name)}</strong><small>${esc(p.status)}${preview.head_index === index ? " · Guarantor" : ""}</small>`,
              esc(p.dob || "Missing"),
              `${esc(p.phone || "—")}<small>${esc(p.email || "—")}</small>`,
              esc(address(p) || "—"),
              esc(p.primary_provider || "—"),
            ]),
          ),
        ),
      ) +
      (preview.existing_members.length
        ? notice("Already in this household · " + preview.existing_members.map(name).join(", "))
        : "") +
      preview.people
        .filter((r) => r.match_count)
        .map(({ person: p, match_count: n, matches, verify, index }) =>
          panel(
            `Person ${index + 1} · ${esc(p.name)}`,
            `<div class="body">
      <strong>${verify ? "Check for existing charts" : "Check shared contact details"} · ${n}</strong>
      <ul>${matches.map((m) => `<li>${esc(name(m))} · ${esc(m.dob || "birthdate missing")} · ${esc(m.status)} · ${esc(m.reasons.map((k) => evidence[k]).join(", "))}</li>`).join("")}</ul>
      ${n > matches.length ? `<p>First ${matches.length} shown. Check other matches in Duplicate review.</p>` : ""}
      </div>`,
          ),
        )
        .join("") +
      notice(
        "Check whether any of these people already have a record. Creating charts keeps each new person separate from all previous records.",
      ) +
      `<div class="actions hh-save">${b("Confirm registration", "hh-submit", "")}</div>`
    );
  }
  action("hh-edit", () => {
    preview = null;
    render();
  });
  action("hh-submit", () => {
    if (!register() || !preview) return;
    const form = body(),
      snapshot = preview,
      request = token;
    const needs = snapshot.people.filter((p) => p.verify);
    dialog(
      "Confirm registration",
      `<div class="wide">${notice(`Create ${snapshot.people.length} new patient charts under ${snapshot.head.name}. Each patient has independent contact and portal permissions.`)}</div>` +
        needs
          .map((r) =>
            field(
              "check_" + r.index,
              `Why does ${esc(r.person.name)} need a separate chart?`,
              "textarea",
              "",
              "required maxlength=500",
            ),
          )
          .join("") +
        confirm(
          "I reviewed the matches and verified each new patient, guarantor and contact choice.",
        ),
      async (values) => {
        const epoch = window.enamelSessionEpoch;
        const result = await api(path + "register", {
          form,
          digest: snapshot.digest,
          verified: needs.map((r) => ({ index: r.index, reason: values["check_" + r.index] })),
          request_id: request,
          confirm: true,
        });
        if (epoch !== window.enamelSessionEpoch) return;
        created = result;
        preview = input = token = null;
      },
      "Create charts",
      true,
    );
  });
  function done() {
    const result = created;
    return (
      toolbar(
        "Registration saved",
        `Household #${result.guarantor_id} · ${result.patient_ids.length} new charts`,
        b("View household", "hh-complete:" + result.guarantor_id, ""),
      ) +
      panel(
        "Registered patients",
        table(
          ["Chart", "Status", "Next step"],
          result.patient_ids.map((id) => {
            const p = patient(id);
            return row([
              esc(p ? name(p) : "#" + id),
              esc(p?.status || ""),
              actions(b("Open chart", "hh-chart:" + id), b("Schedule visit", "hh-book:" + id)),
            ]);
          }),
        ),
      )
    );
  }
  action("hh-complete", (id) => {
    reset();
    go("Patients", title, +id);
  });
  action("hh-chart", (id) => {
    reset();
    go("Patients", "Overview", +id);
  });
  action("hh-book", async (id) => {
    reset();
    go("Schedule", "Appointments", +id);
    await act("appointment");
  });
  function draw() {
    if (base !== null && base !== undefined && patientId !== base && !created) reset();
    return `<div class="hh-content">${created ? done() : preview ? review() : input ? entry() : directory()}</div>`;
  }
  section("Patients", "Directory", title, draw, visible);
  window.enamelHouseholds = {
    tools: [],
    title,
    eligible,
    name,
    linked,
    edit,
    register,
    address,
    shortcut: () => (register() ? b("Add household", "hh-new") : ""),
  };
})();

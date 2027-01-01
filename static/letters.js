"use strict";
(() => {
  const {
    section,
    action,
    go,
    role,
    records,
    byId,
    summary,
    dialog,
    confirm,
    select,
    actions,
    button: b,
    requestId,
    notice,
    note,
    paper,
    check,
  } = workspace;
  const methods = { hand: "Hand delivery", mail: "Postal mail" },
    purposes = {
      general: "Practice letter",
      appointment: "Appointment",
      recall: "Recall",
      treatment: "Unscheduled care",
    };
  const tokens = {
    name: "Full name",
    greeting: "Preferred or first name",
    first_name: "First name",
    last_name: "Last name",
    provider: "Primary provider",
    practice: "Office name",
    phone: "Office phone",
    office_address: "Office address",
    office_email: "Office email",
    staff: "Staff name",
    today: "Issue date",
    appointment_date: "Next visit date",
    appointment_time: "Next visit time",
    appointment_provider: "Next visit provider",
    recall_date: "Open recall date",
    recall_type: "Recall type",
  };
  const templates = () => records("letter_templates"),
    letters = () => records("patient_letters");
  const family = (x) => x.family_id || x.id;
  const latest = () => [...new Map(templates().map((x) => [family(x), x])).values()];
  const library = () => latest().filter((x) => x.active);
  const editable = () => role("admin", "clinician", "receptionist", "billing");
  const outcome = (x) => records("letter_actions").find((event) => event.letter_id === x.id);
  const stage = (l) =>
    ({ void: "Withdrawn", delivered: "Delivered" })[outcome(l)?.action] || "Prepared";
  let filters = {};
  const title = "Letters",
    inbox = "Correspondence";
  window.addEventListener("enamel-logout", () => {
    filters = {};
  });
  function editor(original = {}) {
    return `<div class="wide corr-editor">${field("subject", "Letter subject", "text", original.subject || "", "required maxlength=160")}
 ${field("body", "Letter body", "textarea", original.body || "Dear {greeting},\n\n\n\nKind regards,\n{staff}", 'required maxlength="6400" rows="9"')}
 <div class="corr-tokens">${select("insert", "Personalize with", [["", "Choose a field"], ...Object.entries(tokens)], "")}${b("Insert field", "corr-insert")}</div>
 <small>Place the cursor in the subject or body before inserting a field. Missing values will be flagged in preview.</small></div>`;
  }
  function useFields() {
    const form = $("#fields"),
      body = form.querySelector("[name=body]"),
      subject = form.querySelector("[name=subject]");
    let selected = body;
    for (const input of [body, subject])
      input.addEventListener("focus", () => {
        selected = input;
      });
    form.querySelector('[data-work="corr-insert"]').addEventListener("click", () => {
      const target = form.querySelector("[name=insert]"),
        key = target.value;
      if (!key) return;
      selected.setRangeText("{" + key + "}", selected.selectionStart, selected.selectionEnd, "end");
      selected.focus();
      target.value = "";
      selected.dispatchEvent(new Event("input", { bubbles: true }));
    });
  }
  function admin() {
    return (
      toolbar(
        "Letter templates",
        "Shared practice wording · Plain text",
        b("New template", "corr-edit", ""),
      ) +
      panel(
        "Published and archived",
        `<div class="body">${
          latest().length
            ? latest()
                .map(
                  (x) => `<div class="corr-item">
 <div class="corr-row"><div><strong>${esc(x.name)}</strong><small>${esc(purposes[x.purpose])} · Version ${x.version} · ${x.active ? "Published" : "Archived"}</small></div>
 ${actions(b(x.active ? "Edit template" : "Restore", "corr-edit:" + x.id), x.active ? b("Archive", "corr-archive:" + x.id) : "", b("Duplicate", "corr-edit:" + x.id + ":copy"))}</div>
 <details><summary>Wording and versions</summary>${templates()
   .filter((v) => family(v) === family(x))
   .reverse()
   .map(
     (t) =>
       `<div class="corr-version"><small>Version ${t.version} · ${esc(t.recorded_by.name)} · ${esc(t.created_at.slice(0, 10))}${t.active ? "" : " · Archived"}</small><b>${esc(t.subject)}</b><p>${esc(t.body)}</p></div>`,
   )
   .join("")}</details></div>`,
                )
                .join("")
            : notice("Create a shared letter or write a single letter from the patient directory.")
        }</div>`,
      )
    );
  }
  section("Manage", "Practice setup", "Letter templates", admin, () => role("admin"));
  action("corr-edit", (id, duplicate) => {
    const t = byId("letter_templates", id),
      key = requestId();
    dialog(
      !t || duplicate
        ? "New letter template"
        : t.active
          ? "Revise letter template"
          : "Restore letter template",
      field(
        "name",
        "Template name",
        "text",
        duplicate ? t.name + " copy" : t?.name || "",
        "required maxlength=100",
      ) +
        select("purpose", "Purpose", Object.entries(purposes), t?.purpose || "general") +
        editor(t) +
        confirm("I reviewed this wording for use with fictional patients."),
      (d) =>
        api("letters/templates", {
          request_id: key,
          previous_id: !duplicate && t ? t.id : null,
          name: d.name,
          subject: d.subject,
          body: d.body,
          purpose: d.purpose,
          active: true,
          confirm: !!d.confirm,
        }),
      "Publish template",
      true,
    );
    useFields();
  });
  action("corr-archive", (id) => {
    const t = byId("letter_templates", id),
      key = requestId();
    dialog(
      "Archive letter template",
      note(`${t.name} · Version ${t.version}. Existing patient copies stay on file.`) +
        confirm("Remove this template from new letters."),
      (d) =>
        api("letters/templates", {
          name: t.name,
          subject: t.subject,
          body: t.body,
          purpose: t.purpose,
          previous_id: t.id,
          active: false,
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Archive template",
    );
  });
  function page(x) {
    const p = x.practice;
    return `<article class="corr-sheet" data-fixed-letterhead>
 ${p.show_letterhead ? `<div class="corr-heading"><b>${esc(p.name)}</b><span>${esc([p.phone, p.email].filter(Boolean).join(" · "))}</span><p>${esc(p.address || "")}</p></div>` : ""}
 <div class="corr-address"><div><b>${esc(x.name)}</b>${x.lines.map((line) => `<br>${esc(line)}`).join("")}</div><span>${esc(x.issued)}</span></div>
 <h3>${esc(x.subject)}</h3><p class="corr-copy">${esc(x.body)}</p>
 ${p.show_letterhead && p.footer ? `<small>${esc(p.footer)}</small>` : ""}</article>`;
  }
  function compose(ids, fromList = false) {
    if (!editable() || ids.length < 1 || ids.length > 50)
      throw Error("Select 1–50 patients for correspondence.");
    const many = ids.length > 1,
      active = library(),
      epoch = window.enamelSessionEpoch;
    let approved,
      token = 0;
    const draft = () => {
      const fields = $("#fields"),
        value = (k) => fields.querySelector(`[name="${k}"]`).value;
      return {
        patient_ids: ids,
        draft: {
          template_id: +value("template") || null,
          method: value("method"),
          purpose: value("purpose"),
          subject: value("subject"),
          body: value("body"),
        },
      };
    };
    dialog(
      many ? "Prepare letters" : "Write a letter",
      note(
        many
          ? `Review ${ids.length} selected charts. Choose individual copies after preview.`
          : `Patient · ${patient(ids[0]).name} #${ids[0]}`,
      ) +
        select("template", "Template", [
          ["", "One-time wording"],
          ...active.map((t) => [t.id, t.name + " · v" + t.version]),
        ]) +
        select(
          "method",
          "Prepare for",
          Object.entries(methods).filter(([key]) => !many || key === "mail"),
          many ? "mail" : "hand",
        ) +
        select("purpose", "Letter purpose", Object.entries(purposes)) +
        editor() +
        `<div class="wide">${b("Preview letters", "corr-preview")}</div><div id="corr-preview" role="status" class="wide"></div>`,
      async (d) => {
        if (!approved || JSON.stringify(draft()) !== JSON.stringify(approved.query))
          throw Error("Preview the current letter text and select copies first.");
        const selected = approved.ready
          .filter((x) => d["copy_" + x.patient_id])
          .map(({ patient_id, digest }) => ({ patient_id, digest }));
        if (!selected.length) throw Error("Select at least one approved letter.");
        const run = await api("letters/prepare", {
          query: approved.query,
          selected,
          confirm: !!d.confirm,
          request_id: approved.request,
        });
        if (epoch === window.enamelSessionEpoch && fromList) {
          filters = { batch: String(run.id) };
          go("Inbox", inbox);
        }
      },
      "Save prepared copies",
      true,
    );
    useFields();
    const form = $("#fields"),
      area = $("#corr-preview"),
      template = form.querySelector("[name=template]"),
      purpose = form.querySelector("[name=purpose]");
    const invalidate = () => {
      token++;
      approved = null;
      area.innerHTML = "";
    };
    const changed = (ev) => {
      if (!area.contains(ev.target) && ev.target.name !== "insert") invalidate();
    };
    form.addEventListener("input", changed);
    template.addEventListener("change", () => {
      const t = active.find((t) => t.id === +template.value);
      purpose.disabled = !!t;
      if (t) {
        purpose.value = t.purpose;
        form.querySelector('[name="subject"]').value = t.subject;
        form.querySelector('[name="body"]').value = t.body;
      }
      invalidate();
    });
    form.querySelector('[data-work="corr-preview"]').addEventListener("click", async (ev) => {
      const btn = ev.currentTarget,
        query = draft(),
        run = ++token;
      btn.disabled = true;
      approved = null;
      area.innerHTML = notice("Checking the selected charts…");
      $("#form-error").textContent = "";
      try {
        const r = await api("letters/preview", query);
        if (
          epoch !== window.enamelSessionEpoch ||
          !area.isConnected ||
          run !== token ||
          !$("#dialog").open
        )
          return;
        approved = { query, ready: r.ready, request: requestId() };
        area.innerHTML = `<h3>${r.ready.length} ready · ${r.blocked.length} excluded</h3>
      ${r.template?.edited ? notice("Personalized wording differs from the template. The template will stay unchanged.") : ""}
      ${r.blocked.map((x) => notice(`${x.name} #${x.patient_id} · ${x.reason}`)).join("")}
      ${r.ready.length > 1 ? b("Select all ready letters", "corr-all") : ""}
      ${r.ready.map((x) => `<div class="corr-approve">${check("copy_" + x.patient_id, `Prepare for ${x.name} #${x.patient_id}`, ids.length === 1 ? "checked" : "")}<details ${ids.length === 1 ? "open" : ""}><summary>Review ${esc(x.subject)}</summary>${page(x)}</details></div>`).join("")}
      ${r.ready.length ? confirm("I reviewed the recipients and wording. This prepares copies only.") : ""}`;
        area.scrollIntoView({ block: "start" });
      } catch (err) {
        if (run === token && area.isConnected) area.innerHTML = notice(err.message);
      } finally {
        btn.disabled = false;
      }
    });
    $("#dialog").addEventListener(
      "close",
      () => {
        token++;
        form.removeEventListener("input", changed);
      },
      { once: true },
    );
  }
  action("corr-all", () =>
    $("#corr-preview")
      .querySelectorAll('[name^="copy_"]')
      .forEach((e) => (e.checked = true)),
  );
  action("corr-new", () => compose([patientId]));
  window.enamelLetters = { compose, selected };
  function entry(item, personal) {
    const x = item.copy,
      event = outcome(item),
      status = stage(item);
    return `<div class="corr-item" data-letter-id="${item.id}">
 <div class="corr-row">
 <div>${!personal && !event ? check("corr_" + item.id, `Select ${x.name} #${item.patient_id}`, `data-corr-select="${item.id}"`) : `<strong>${esc(x.name)}</strong>`}
 <small>${esc(x.subject)} · ${esc(x.issued)} · ${esc(methods[x.method])}</small>
 <small>Batch #${item.batch_id} · Letter #${item.id} · ${esc(x.author.name)}</small></div>
 <div class="corr-status">${badge(status)}${event ? `<small>${esc(event.recorded_by.name)} · ${esc(event.created_at.slice(0, 10))}</small>` : ""}</div></div>
 <details><summary>Review saved copy</summary><div class="corr-archive">${page(x)}</div>
 ${event ? notice(`${status} · ${event.note}`) : ""}</details>
 ${actions(!personal ? b("Patient letters", "corr-patient:" + item.patient_id) : "", ...tools([item], false))}
 </div>`;
  }
  function tools(items, all) {
    if (!items.length || items.every((x) => outcome(x))) return [];
    const id = all ? "batch-" + items[0].batch_id : items[0].id;
    const label = (single, multi) => (all ? multi : single);
    return [
      b(label("Print letter", "Print selected"), "corr-print:" + id),
      b(label("Save Word copy", "Word file"), "mail-word:" + id),
      items[0].copy.method === "mail"
        ? b(label("Address label", "Mailing labels"), "mail-label:" + id)
        : "",
      editable()
        ? b(
            label("Record delivery", "Record selected deliveries"),
            "corr-event:" + id + ":delivered",
          )
        : "",
      editable()
        ? b(label("Withdraw copy", "Withdraw selected"), "corr-event:" + id + ":void")
        : "",
    ];
  }
  function patientPage() {
    if (!current()) return notice("Choose a patient to review letters.");
    const own = letters()
      .filter((x) => x.patient_id === patientId)
      .reverse();
    return (
      toolbar(
        title,
        `${esc(current().name)} · Prepared and prior copies`,
        actions(
          b("Correspondence", "corr-inbox"),
          editable() ? b("Write letter", "corr-new", "") : "",
        ),
      ) +
      panel(
        "Patient correspondence",
        `<div class="body">${own.length ? own.map((x) => entry(x, true)).join("") : notice("No letters have been prepared for this patient.")}</div>`,
      )
    );
  }
  section("Patients", "Directory", title, patientPage);
  function board() {
    const v = letters().filter(
      (x) =>
        (!filters.batch || String(x.batch_id) === filters.batch) &&
        (!filters.status || stage(x) === filters.status) &&
        (!filters.search ||
          (x.copy.name + " " + x.copy.subject + " #" + x.patient_id)
            .toLowerCase()
            .includes(filters.search.toLowerCase())),
    );
    const groups = new Map();
    for (const x of [...v].reverse()) {
      if (!groups.has(x.batch_id)) groups.set(x.batch_id, []);
      groups.get(x.batch_id).push(x);
    }
    const counts = (k) => v.filter((x) => stage(x) === k).length;
    const batches = records("letter_batches")
      .slice()
      .reverse()
      .map((x) => [x.id, `Batch #${x.id} · ${x.count} · ${x.method === "mail" ? "Mail" : "Hand"}`]);
    return `<div id="corr-board">${toolbar(inbox, "Practice letters · Review before printing or outside delivery", actions(b("Patient lists", "corr-lists"), role("admin") ? b("Letter templates", "corr-templates") : "", current() ? b("Patient letters", "corr-patient:" + patientId) : ""))}
 <form id="corr-filter" class="rcm-filters">${field("search", "Patient or subject", "search", filters.search || "")}
 ${select("batch", "Letter run", [["", "All batches"], ...batches], filters.batch)}
 ${select("status", "Letter status", [["", "All statuses"], "Prepared", "Delivered", "Withdrawn"], filters.status)}
 <div class="actions">${b("Clear", "corr-clear")}<button type="submit">Apply filters</button></div></form><div id="corr-status" role="status"></div><div id="corr-list">
 ${summary([
   ["Letters", v.length, `${groups.size} ${groups.size === 1 ? "batch" : "batches"}`],
   ["Prepared", counts("Prepared"), "Awaiting handoff"],
   ["Delivered", counts("Delivered"), "Recorded by staff"],
   ["Withdrawn", counts("Withdrawn"), "History only"],
 ])}
 ${!groups.size ? notice("No letters match. Write a letter from a patient or choose charts in Patient lists.") : ""}
 ${[...groups.entries()].map(([id, g]) => `<div data-corr-batch="${id}">${panel(`Batch #${id}`, `<div class="body">${g.some((x) => !outcome(x)) ? actions(b("Select prepared", "corr-mark:" + id), b("Clear selection", "corr-clear-mark:" + id)) : ""}${g.map((x) => entry(x, false)).join("")}</div>`, actions(...tools(g, true)))}</div>`).join("")}
 </div></div>`;
  }
  section("Inbox", "Team tasks", inbox, board);
  document.addEventListener("input", (ev) => {
    if (!ev.target.closest("#corr-filter")) return;
    $("#corr-list").inert = true;
    $("#corr-status").textContent = "Apply your filter changes before using this list.";
  });
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "corr-filter") return;
    e.preventDefault();
    filters = Object.fromEntries(new FormData(e.target));
    render();
  });
  action("corr-inbox", () => {
    filters = {};
    go("Inbox", inbox);
  });
  action("corr-lists", () => go("Patients", "Patient lists"));
  action("corr-templates", () => go("Manage", "Letter templates"));
  action("corr-patient", (id) => go("Patients", title, +id));
  action("corr-clear", () => {
    filters = {};
    render();
  });
  function batchInputs(id) {
    return [...document.querySelectorAll(`[data-corr-batch="${+id}"] [data-corr-select]`)];
  }
  action("corr-mark", (id) => batchInputs(id).forEach((e) => (e.checked = true)));
  action("corr-clear-mark", (id) => batchInputs(id).forEach((e) => (e.checked = false)));
  function selected(key) {
    const ids = key.startsWith("batch-")
      ? batchInputs(key.slice(6))
          .filter((e) => e.checked)
          .map((e) => Number(e.dataset.corrSelect))
      : [+key];
    const items = ids.map((id) => byId("patient_letters", id));
    if (!items.length || items.some((x) => !x || outcome(x)))
      throw Error("Select prepared letters in this batch.");
    return { items, letter_ids: ids };
  }
  action("corr-print", async (key) => {
    const { letter_ids } = selected(key),
      epoch = window.enamelSessionEpoch,
      origin = $("#content").firstElementChild,
      chart = patientId;
    const result = await api("letters/check", { letter_ids });
    if (epoch !== window.enamelSessionEpoch || !origin?.isConnected || patientId !== chart) return;
    paper("Prepared letters", result.copies.map(page).join(""), "", () =>
      api("letters/check", { letter_ids }),
    );
  });
  action("corr-event", (key, status) => {
    const { items, letter_ids } = selected(key),
      req = requestId(),
      remove = status === "void";
    dialog(
      remove ? "Withdraw correspondence" : "Record outside delivery",
      note(
        remove
          ? "Keep the original and its withdrawal reason in the chart. No contact will be logged."
          : "Record handoff only after it occurred outside this app. Enamel will add a contact log for each selected patient.",
      ) +
        `<div class="wide">${items.map((x) => `<p>${esc(x.copy.name)} · #${x.patient_id} · ${esc(methods[x.copy.method])} · ${esc(x.copy.subject)}</p>`).join("")}</div>` +
        field(
          "note",
          remove ? "Withdrawal reason" : "Delivery note",
          "textarea",
          "",
          "required maxlength=500",
        ) +
        confirm(
          remove
            ? "I checked the copies to withdraw."
            : "I verified the recipients and completed the outside handoff.",
        ),
      (d) =>
        api("letters/action", {
          letter_ids,
          action: status,
          note: d.note,
          request_id: req,
          confirm: !!d.confirm,
        }),
      remove ? "Withdraw letters" : "Record delivery",
    );
  });
})();

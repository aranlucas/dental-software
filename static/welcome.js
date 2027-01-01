"use strict";
(() => {
  const $ = (sel) => document.querySelector(sel);
  const app = $("#app"),
    bar = $("#session"),
    message = $("#problem");
  const esc = (value) =>
    String(value ?? "").replace(
      /[&<>'"]/g,
      (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "'": "&#39;", '"': "&quot;" })[c],
    );
  const btn = (key, title, alt = true) =>
    `<button type="button" data-action="${key}" class="${alt ? "secondary" : ""}">${title}</button>`;
  const dateLabel = (t) =>
    new Date(t.slice(0, 10) + "T12:00").toLocaleDateString("en-US", {
      weekday: "short",
      month: "long",
      day: "numeric",
      year: "numeric",
    });
  const range = (t) => `${t.start.slice(11)}–${t.end.slice(11)}`;
  const idle = 3 * 60 * 1000;
  let token = "",
    view = null,
    epoch = 0,
    timer = null,
    idleAt = 0,
    busy = false,
    receiptTimer;
  const warn = (msg) => {
    message.textContent = msg;
    if (msg) {
      message.focus();
      message.scrollIntoView({ block: "nearest" });
    }
  };
  function reset() {
    epoch++;
    token = "";
    view = null;
    clearInterval(timer);
    clearTimeout(receiptTimer);
    bar.replaceChildren();
    app.replaceChildren();
    warn("");
    busy = false;
  }
  function login(info = "") {
    reset();
    app.innerHTML = `<section class="welcome intro-card">
    <div class="intro">
    <div class="mini">New to the practice</div>
    <h1>Request a first visit</h1>
    <p>Enter the one-time welcome pass from the front desk. Use the form selected by the practice for a first visit or an incoming referral.</p>
    </div>
    <form id="access" autocomplete="off" method="post">
    <h2>Welcome pass</h2>
    <label>One-time pass<input type="password" name="pass" required autocomplete="off" spellcheck="false" autocapitalize="none" minlength="32" maxlength="32"></label>
    <button type="submit">Continue</button>
    <small>Use fictional details only. This demo does not contact a real practice.</small>
    <a href="/portal.html">I have an existing patient pass</a><a href="/">Staff sign-in</a></form>
    </section>`;
    if (info) warn(info);
  }
  function end(info = "") {
    const old = token;
    login(info);
    if (old)
      fetch("/api/welcome/respond", {
        method: "POST",
        body: JSON.stringify({ action: "exit" }),
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${old}` },
        cache: "no-store",
        keepalive: true,
      }).catch(() => {});
  }
  function tick() {
    if (!view) return;
    const seconds = Math.ceil((Math.min(view.expires * 1000, idleAt) - Date.now()) / 1000);
    if (seconds <= 0) {
      end("Your session ended and your details were cleared. Ask the front desk for a new pass.");
      return;
    }
    bar.querySelector("time").textContent =
      `Clears in ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  }
  function active() {
    if (!view) return;
    if (Date.now() >= idleAt) {
      tick();
      return;
    }
    idleAt = Date.now() + idle;
    tick();
  }
  for (const event of ["pointerdown", "keydown", "input", "touchmove"])
    window.addEventListener(event, active, { passive: true });
  window.addEventListener("pagehide", () => end());
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) tick();
  });
  async function send(data, display) {
    if (busy) return;
    const seq = epoch;
    busy = true;
    const buttons = app.querySelectorAll("button");
    buttons.forEach((b) => (b.disabled = true));
    warn("");
    try {
      const headers = { "Content-Type": "application/json" };
      if (token) headers.Authorization = `Bearer ${token}`;
      const response = await fetch("/api/welcome/" + (token ? "respond" : "enter"), {
        method: "POST",
        cache: "no-store",
        headers,
        body: JSON.stringify(data),
      });
      const result = await response.json();
      if (seq !== epoch) return;
      if (response.status === 401) {
        login(result.error);
        return;
      }
      if (!response.ok) throw Error(result.error || "Check your entries and try again.");
      display(result);
    } catch (e) {
      if (epoch === seq) {
        if ($("#review")) edit();
        warn(e.message || "Could not reach reception. Ask the front desk for help.");
      }
    } finally {
      if (seq === epoch) {
        busy = false;
        buttons.forEach((b) => (b.disabled = false));
      }
    }
  }
  function choices(value) {
    const groups = new Map();
    for (const slot of view.times) {
      const d = slot.start.slice(0, 10);
      if (!groups.has(d)) groups.set(d, []);
      groups.get(d).push(slot);
    }
    const radio = (v, label) =>
      `<label><input type="radio" name="start" value="${esc(v)}" ${v === value ? "checked" : ""} required>${esc(label)}</label>`;
    $("#times").innerHTML =
      `<legend>Time preference</legend>` +
      [...groups.entries()]
        .map(
          ([d, times]) =>
            `<h3>${esc(dateLabel(d))}</h3>${times.map((t) => radio(t.start, range(t))).join("")}`,
        )
        .join("") +
      radio("", "Choose a time with reception");
  }
  function refresh() {
    const picked = $("#times input:checked")?.value;
    return send({ action: "refresh" }, (result) => {
      view = result;
      choices(picked);
      $("#time-hint").textContent =
        picked && !view.times.some((s) => s.start === picked)
          ? "That time is no longer available. Please select a different option."
          : `Updated · ${view.times.length} available`;
    });
  }
  function preference() {
    const f = $("#request").elements;
    f.phone.required = f.callback.value === "phone";
    f.email.required = f.callback.value === "email";
    f.permission.checked = false;
    f.permission.required = f.callback.value !== "none";
    f.permission.disabled = !f.permission.required;
    $("#permission-row").hidden = !f.permission.required;
  }

  const acceptable = ["image/png", "image/jpeg", "application/pdf"];
  function fileFields() {
    if (!view.allow_files) return "";
    const fields = Array.from(
      { length: 5 },
      (_, i) => `<fieldset class="incoming-file" hidden disabled><legend>File ${i + 1}</legend>
     <label>Attachment ${i + 1}<input type="file" name="original_${i}" required accept="${acceptable.join(",")}"></label>
     <div class="row"><label>Title ${i + 1}<input name="caption_${i}" maxlength="100" placeholder="Describe the document" required></label>
     <label>Date taken ${i + 1} (optional)<input type="date" name="taken_${i}"></label></div></fieldset>`,
    ).join("");
    return `<h3>Supporting files</h3><p>Share up to five fictional PNG, JPEG or PDF files, 5 MiB combined. Check each original and its metadata.</p>
    <label>Number of attachments<select name="quantity"><option value="0">No files</option>${[1, 2, 3, 4, 5].map((i) => `<option value="${i}">${i}</option>`).join("")}</select></label>${fields}`;
  }
  function bindFiles() {
    const el = $("#request").elements.quantity;
    if (!el) return;
    el.onchange = () => {
      $("#request")
        .querySelectorAll(".incoming-file")
        .forEach((row, i) => {
          const off = i >= Number(el.value);
          row.disabled = row.hidden = off;
          if (off) row.querySelectorAll("input").forEach((input) => (input.value = ""));
        });
    };
  }
  function selectedFiles() {
    const inputs = $("#request").elements;
    const items = Array.from({ length: +(inputs.quantity?.value || 0) }, (_, i) => ({
      title: inputs[`caption_${i}`].value,
      taken_on: inputs[`taken_${i}`].value || null,
      file: inputs[`original_${i}`].files[0],
    }));
    if (
      items.some((x) => !x.file?.size || !acceptable.includes(x.file.type)) ||
      items.reduce((n, r) => n + r.file.size, 0) > 5242880
    )
      throw Error("Choose up to five PNG, JPEG or PDF files within 5 MiB combined.");
    return items;
  }
  async function submitForm(confirm) {
    const op = payload();
    if (!view.allow_files) return send({ ...op, confirm }, finish);
    const n = epoch,
      button = $("#submit button[type=submit]");
    if (button.disabled) return;
    button.disabled = true;
    try {
      const items = selectedFiles();
      op.referral.files = [];
      for (const { title, taken_on, file } of items) {
        const content_base64 = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(reader.result.split(",")[1]);
          reader.onerror = () => reject(Error("Select the original file again."));
          reader.readAsDataURL(file);
        });
        if (epoch !== n || !view || button !== $("#submit button[type=submit]")) return;
        op.referral.files.push({ title, taken_on, media_type: file.type, content_base64 });
      }
      tick();
      if (epoch === n && view) await send({ ...op, confirm }, finish);
    } catch (e) {
      if (epoch === n && button.isConnected) {
        edit();
        warn(e.message || "Select the original files again.");
      }
    } finally {
      if (n === epoch) button.disabled = false;
    }
  }

  function referralForm() {
    if (!view.professional) return "";
    const perm = Array.from({ length: 32 }, (_, i) => i + 1),
      prim = "ABCDEFGHIJKLMNOPQRST".split("");
    const grid = (label, teeth) =>
      `<fieldset class="intake-teeth"><legend>${label}</legend><div>${teeth.map((k) => `<label><input type="checkbox" name="tooth" value="${k}"><span>${k}</span></label>`).join("")}</div></fieldset>`;
    return `<section class="intake-referral">
 <div class="mini">Referring office</div><h2>Clinical referral</h2>
 <p>For the receiving clinical team. Use fictional patient information only. Keep clinical details out of reception's time preferences.</p>
 <div class="row"><label>Your name and role<input name="author" maxlength="140" required></label><label>Requested specialty<input name="specialty" maxlength="100" required></label></div>
 <label>Procedure or consultation<input name="service" maxlength="200" required></label>
 <label>Requested priority<select name="priority"><option value="routine">Routine</option><option value="urgent">Urgent</option></select></label>
 <p>This demo has no live notifications. The priority is a label in the clinical queue.</p>
 <details><summary>Teeth (optional) · Universal numbering</summary>
 ${grid("Permanent · upper", perm.slice(0, 16))}${grid("Permanent · lower", perm.slice(16).reverse())}
 ${grid("Primary · upper", prim.slice(0, 10))}${grid("Primary · lower", prim.slice(10).reverse())}</details>
 <label>Clinical notes<textarea name="clinical" maxlength="5000" rows="5" required></textarea></label>
${fileFields()}
 <label class="check"><input type="checkbox" name="verified" required>I am authorized by the referring office to share this referral for this patient.</label></section>`;
  }
  function open(data) {
    token = data.token;
    view = data.view;
    idleAt = Date.now() + idle;
    const o = view.office;
    const contact = [o?.name, o?.address, o?.phone].filter(Boolean).join("\n");
    bar.innerHTML = `<time></time>${btn("end", "End session")}`;
    app.innerHTML = `<form id="request" method="post" autocomplete="off">
    <section><div class="mini">First visit request</div><h1>${esc(view.label)}</h1>
    ${contact ? `<p class="office-info">${esc(contact)}</p>` : ""}
    <div class="line"><h2>Choose a time</h2>${btn("refresh", "Refresh times")}</div>
    <p id="time-hint" role="status">Times use the practice’s local clock.</p>
    <fieldset id="times"></fieldset>
    <label>Other time preferences (optional)<input name="preference" maxlength="250" placeholder="For example, Friday mornings"></label>
    <p data-notice>Reception needs to confirm your visit. A requested time may be held for up to ${esc(view.hold_minutes)} minutes while the team checks your details.</p>
    </section>
    <section><h2>${view.professional ? "About the patient" : "About you"}</h2><p>Use fictional details only. Leave out anything about medical conditions, insurance or payments.</p>
    <label>Full name<input name="name" required maxlength="200"></label>
    <label>Date of birth<input name="dob" type="date" required></label>
    <div class="row"><label>Phone<input name="phone" type="tel" maxlength="60"></label>
    <label>Email<input name="email" type="email" maxlength="254" autocapitalize="none"></label></div>
    <label>How may reception reply?<select name="callback">
    <option value="none">No calls or emails</option><option value="phone">By phone</option><option value="email">By email</option></select></label>
    <label class="check" id="permission-row"><input type="checkbox" name="permission">${view.professional ? "The patient authorized a reply about this visit using the selected method." : "I agree to a reply using this method for this request only."}</label>
    ${view.professional ? "</section>" + referralForm() + '<section class="intake-submit">' : ""}<button type="submit">${view.professional ? "Review referral" : "Review my request"}</button><p>Your entries clear after three minutes without activity or when this pass expires.</p>
    </section></form>`;
    bindFiles();
    choices(view.times.length ? undefined : "");
    $("#request").elements.callback.addEventListener("change", preference);
    preference();
    timer = setInterval(tick, 1000);
    tick();
    window.scrollTo(0, 0);
  }
  function payload() {
    const d = Object.fromEntries(new FormData($("#request")));
    return {
      action: "submit",
      ...(view.professional
        ? {
            referral: {
              author: d.author,
              specialty: d.specialty,
              request: d.service,
              priority: d.priority,
              teeth: Array.from(
                $("#request").querySelectorAll("input[name=tooth]:checked"),
                (el) => el.value,
              ),
              reason: d.clinical,
              confirmed: !!d.verified,
            },
          }
        : {}),
      start: d.start || null,
      preference: d.preference,
      contact: {
        name: d.name,
        dob: d.dob,
        phone: d.phone,
        email: d.email,
        callback: d.callback,
        permission: !!d.permission,
      },
    };
  }
  function review() {
    const p = payload(),
      c = p.contact;
    const chosen = view.times.find((s) => s.start === p.start);
    const data = [
      ["Visit", view.label],
      ["Office", view.office?.name],
      [
        "Preferred time",
        chosen ? `${dateLabel(chosen.start)} · ${range(chosen)}` : "Choose with reception",
      ],
      ["Preferences", p.preference],
      ["Name", c.name],
      ["Date of birth", c.dob],
      ["Phone", c.phone],
      ["Email", c.email],
      [
        "Reply",
        { none: "No calls or emails", phone: "Phone only", email: "Email only" }[c.callback],
      ],
    ];
    if (p.referral) {
      const f = p.referral;
      data.push(
        ["Sender", f.author],
        ["Specialty", f.specialty],
        ["Service", f.request],
        ["Requested priority", f.priority],
        ["Teeth", f.teeth.join(", ")],
        ["Clinical notes", f.reason],
      );
    }
    if (view.allow_files) {
      try {
        for (const [i, a] of selectedFiles().entries())
          data.push([
            "File " + (i + 1),
            [a.title, a.taken_on, a.file.type, Math.ceil(a.file.size / 1024) + " KiB"]
              .filter(Boolean)
              .join(" · "),
          ]);
      } catch (e) {
        warn(e.message);
        return;
      }
    }
    $("#request").hidden = true;
    app.insertAdjacentHTML(
      "beforeend",
      `<section id="review"><div class="mini">Check your details</div>
    <h1>Review your request</h1>
    <dl>${data
      .filter(([, v]) => v)
      .map(([k, v]) => `<dt>${esc(k)}</dt><dd>${esc(v)}</dd>`)
      .join("")}</dl>
    <form id="submit" method="post" autocomplete="off">
    <label class="check"><input name="confirm" type="checkbox" required>${view.professional ? "I verified the referral and understand staff must review it before adding it to a chart." : "I checked these fictional details. I understand the front desk needs to confirm my appointment."}</label>
    <div class="actions">${btn("edit", "Edit details")}<button type="submit">${view.professional ? "Submit referral" : "Send request to reception"}</button></div>
    </form></section>`,
    );
    window.scrollTo(0, 0);
    $("#submit input").focus({ preventScroll: true });
  }
  function edit() {
    $("#review")?.remove();
    $("#request").hidden = false;
    window.scrollTo(0, 0);
  }
  function finish() {
    const referral = view?.professional;
    reset();
    app.innerHTML = `<section id="review"><div class="mini">Thank you</div><h1>${referral ? "Referral received" : "Request received"}</h1><p>${referral ? "Sent for staff review." : "Please check with the front desk to confirm your appointment."} Your details have been cleared from this screen.</p><div class="actions">${btn("end", "Done", false)}</div></section>`;
    window.scrollTo(0, 0);
    receiptTimer = setTimeout(login, 30000);
  }
  document.addEventListener("submit", (e) => {
    e.preventDefault();
    if (busy) return;
    warn("");
    if (e.target.id === "access") {
      const pass = e.target.elements.pass.value.trim();
      e.target.reset();
      return send({ pass }, open);
    }
    if (e.target.id === "request") return review();
    if (e.target.id === "submit") return submitForm(e.target.elements.confirm.checked);
  });
  document.addEventListener("click", (e) => {
    switch (e.target.closest("[data-action]")?.dataset.action) {
      case "end":
        end();
        break;
      case "refresh":
        refresh();
        break;
      case "edit":
        edit();
        break;
    }
  });
  login();
})();

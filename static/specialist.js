"use strict";
(() => {
  const $ = (s) => document.querySelector(s);
  const esc = (v) =>
    String(v ?? "").replace(
      /[&<>'"]/g,
      (k) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "'": "&#39;", '"': "&quot;" })[k],
    );
  const app = $("#app"),
    session = $("#session"),
    message = $("#problem"),
    idle = 180000;
  let epoch = 0,
    busy = false,
    token = "",
    view = null,
    timer,
    idleAt = 0,
    expires = 0,
    lastChecked = 0;
  const btn = (key, label) =>
    `<button type="button" data-key="${key}" class="secondary">${label}</button>`;
  const touching = () => {
    if (token) idleAt = Date.now() + idle;
  };
  const alert = (msg) => {
    message.textContent = msg;
    if (msg) message.focus();
  };
  function reset(info = "") {
    epoch++;
    const old = token;
    token = "";
    view = null;
    busy = false;
    clearInterval(timer);
    session.replaceChildren();
    app.replaceChildren();
    alert("");
    app.innerHTML = `<section class="sp-login"><div class="intro"><div class="mini">Practice collaboration</div><h1>Review a referral</h1><p>Enter the recipient name and one-time pass provided by the sending office. You’ll see one approved letter and its attachments.</p></div>
   <form id="access" autocomplete="off" method="post"><h2>Specialist pass</h2>
   <label>Recipient name<input name="recipient" required maxlength="140" autocomplete="off"></label>
   <label>One-time pass<input type="password" name="pass" autocomplete="off" spellcheck="false" autocapitalize="none" minlength="32" maxlength="32" required></label>
   <button type="submit">Review referral</button>
   <small>Local demonstration with fictional data. No external identity service is connected.</small><a href="/">Staff sign-in</a></form></section>`;
    if (info) alert(info);
    if (old)
      fetch("/api/specialist/action", {
        method: "POST",
        headers: { Authorization: `Bearer ${old}`, "Content-Type": "application/json" },
        body: JSON.stringify({ action: "exit" }),
        keepalive: true,
      }).catch(() => {});
  }
  function valid() {
    return token && Date.now() < Math.min(idleAt, expires);
  }
  async function call(data) {
    const n = epoch,
      enter = "pass" in data;
    const response = await fetch(enter ? "/api/specialist/enter" : "/api/specialist/action", {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        ...(enter ? {} : { Authorization: `Bearer ${token}` }),
      },
      cache: "no-store",
      body: JSON.stringify(data),
    });
    if (n !== epoch) throw Error("Session closed.");
    if (response.status === 401 || response.status === 403) {
      reset(
        "The pass or referral is unavailable. Check the recipient name or ask the sending office for a new pass.",
      );
      throw Error("Session closed.");
    }
    if (!response.ok)
      throw Error((await response.json()).error || "The request could not be completed.");
    return data.action === "open_file" ? response.blob() : response.json();
  }
  async function run(task) {
    if (busy) return;
    if (token && !valid()) return reset("This session expired.");
    const n = epoch;
    busy = true;
    alert("");
    try {
      await task(n);
    } catch (e) {
      if (n === epoch) alert(e.message || String(e));
    } finally {
      if (n === epoch) busy = false;
    }
  }
  function responseForm() {
    const host = $("#response");
    if (!view.allow_reply || !view.acknowledged || host.children.length) return;
    host.hidden = false;
    host.innerHTML = `<form id="reply" autocomplete="off" method="post"><h2>Reply to the practice</h2>
   <p>This pass allows one reply. Staff review the details before making changes. Sending ends your session.</p>
   <label>Your name and role<input name="author" required maxlength="140"></label>
   <label>Reply type<select name="kind"><option value="message">Message</option><option value="report">Consult report</option>${view.letter.direction === "outgoing" ? '<option value="visit">Outside visit</option>' : ""}<option value="decline">Unable to see patient</option></select></label>
   <fieldset data-show="report" hidden disabled><label>Report date<input type="date" name="report_date" value="${esc(view.today)}" max="${esc(view.today)}" required></label></fieldset>
   <fieldset data-show="visit" hidden disabled><label>Visit date<input type="date" name="visit_date" required></label><label>Provider<input name="provider" maxlength="140" required></label><label>Location<input name="location" maxlength="140" required></label></fieldset>
   <label>Message or report summary<textarea name="message" maxlength="5000" required></textarea></label>
   ${view.allow_file ? `<label>Optional attachment<input type="file" name="document" accept="image/png,image/jpeg,application/pdf"></label><small>One fictional PNG, JPEG or PDF up to 5 MiB. Check the full file and any embedded details.</small><label>Title for the attachment<input type="text" name="title" maxlength="100" disabled></label>` : ""}
   <label class="sp-check"><input type="checkbox" required>I verified this patient and the reply, including any attachment.</label>
   <button type="submit">Send reply and sign out</button></form>`;
    const form = $("#reply");
    form.elements.kind.onchange = () => {
      for (const e of form.querySelectorAll("[data-show]"))
        e.disabled = e.hidden = e.dataset.show !== form.elements.kind.value;
    };
    if (view.allow_file)
      form.elements.document.onchange = () => {
        const enabled = !!form.elements.document.files.length;
        form.elements.title.disabled = !enabled;
        form.elements.title.required = enabled;
      };
  }
  async function send(n, d) {
    const information =
      d.kind === "visit"
        ? { visit_date: d.visit_date, provider: d.provider, location: d.location }
        : d.kind === "report"
          ? { report_date: d.report_date }
          : {};
    let file = null;
    if (d.document?.name) {
      if (
        !["image/png", "image/jpeg", "application/pdf"].includes(d.document.type) ||
        !d.document.size ||
        d.document.size > 5 * 1024 * 1024
      )
        throw Error("Choose one PNG, JPEG or PDF up to 5 MiB.");
      const content_base64 = await new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result.split(",")[1]);
        reader.onerror = () => reject(Error("Select the file again."));
        reader.readAsDataURL(d.document);
      });
      file = { title: d.title, media_type: d.document.type, content_base64 };
    }
    if (n !== epoch || !valid()) return;
    await call({
      action: "reply",
      kind: d.kind,
      author: d.author,
      message: d.message,
      information,
      file,
      confirm: true,
    });
    if (n === epoch) {
      token = "";
      reset("Reply submitted for staff review. You are signed out.");
    }
  }

  function fileList() {
    responseForm();
    const files = view.letter.files,
      opened = view.opened;
    $("#files").innerHTML = files.length
      ? `<h2>Attachments</h2><p>Save each original to review it on this device. A saved copy remains after sign-out.</p>${files.map((f, i) => `<div class="sp-file"><div><b>${esc(f.title)}</b><small>${esc(f.media_type)} · ${Math.ceil(f.byte_count / 1024)} KB · ${opened.includes(i) ? "Requested" : "Not opened"}</small></div>${btn("save:" + i, "Save file " + (i + 1))}</div>`).join("")}`
      : "<h2>No attachments</h2>";
    $("#receipt").innerHTML = view.acknowledged
      ? `<h2>Receipt recorded</h2><p>The sending office can see your acknowledgment. This does not indicate acceptance of treatment.</p>`
      : `<form id="ack" method="post" autocomplete="off"><h2>Confirm receipt</h2><label class="sp-check"><input type="checkbox" required>I received the referral and its listed attachments.</label><button type="submit" ${files.length === opened.length ? "" : "disabled"}>Acknowledge receipt</button>
     ${files.length === opened.length ? "" : "<small>Open all attachments first.</small>"}</form>`;
  }
  function draw() {
    const l = view.letter;
    session.innerHTML = `<span id="time"></span>${btn("exit", "Sign out")}`;
    app.innerHTML = `<div class="sp-sheet"><section class="sp-letter"><div class="mini">For ${esc(l.recipient)} ${esc(l.organization)}</div><h1>${esc(l.subject)}</h1>
    <p>${esc(l.dated)} · ${esc(l.specialty)}</p><p>From <b>${esc(l.sender)}</b> · ${esc(l.callback)}</p>
    <div class="sp-patient"><h2>${esc(l.patient.name)}</h2><p>Born ${esc(l.patient.dob)} ${esc(l.patient.phone)}</p></div><p class="sp-message">${esc(l.message)}</p>
    ${l.services.length ? `<h2>Referred services</h2>${l.services.map((s) => `<div class="sp-service"><b>${esc(s.code)} ${esc(s.description)}</b><br>${s.tooth ? "Tooth " + esc(s.tooth) + " " + esc(s.surfaces) : ""}<small>Requested ${esc(s.requested_on)} · Target ${esc(s.target_date)}</small>${s.performed_on ? `<small>Completed ${esc(s.performed_on)} · ${esc(s.provider)}</small>` : ""}</div>`).join("")}` : ""}
    <small>Reviewed by ${esc(l.reviewer)} · Fictional information</small></section>
    <div><section id="files"></section><section id="receipt"></section><section id="response" hidden></section><p class="sp-hint">This view clears after three minutes without activity. Sign out before returning the device.</p></div></div>`;
    fileList();
    tick();
  }
  async function refresh(n) {
    const updated = await call({ action: "refresh" });
    if (n !== epoch || !valid()) return;
    view = updated;
    lastChecked = Date.now();
  }
  function tick() {
    if (!valid()) return reset("This session ended. Ask the office for another pass if needed.");
    const seconds = Math.ceil((Math.min(idleAt, expires) - Date.now()) / 1000);
    $("#time").textContent =
      `Signs out in ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
    if (!busy && Date.now() - lastChecked >= 15000) run(refresh);
  }
  async function save(i, n) {
    const file = view.letter.files[i];
    if (!file) throw Error("Choose a listed file.");
    if (window.__TAURI__?.core?.invoke) {
      try {
        const path = await window.__TAURI__.core.invoke("save_specialist_file", {
          index: i,
          sessionToken: token,
        });
        if (n !== epoch || !valid()) return;
        if (!path) return;
      } catch (e) {
        if (n === epoch) await refresh(n);
        throw e;
      }
    } else {
      const blob = await call({ action: "open_file", index: i });
      if (n !== epoch || !valid()) return;
      const ext = { "application/pdf": "pdf", "image/jpeg": "jpg", "image/png": "png" }[
        file.media_type
      ];
      if (!ext || blob.type !== file.media_type || blob.size !== file.byte_count)
        throw Error("The file could not be checked.");
      const link = document.createElement("a");
      link.download = `enamel-specialist-${i + 1}.${ext}`;
      link.href = URL.createObjectURL(blob);
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    }
    await refresh(n);
    if (n === epoch && valid()) fileList();
  }
  document.addEventListener("submit", (e) => {
    e.preventDefault();
    const data = Object.fromEntries(new FormData(e.target));
    if (e.target.id === "access")
      run(async (n) => {
        const result = await call({ pass: data.pass.trim(), recipient: data.recipient.trim() });
        if (n !== epoch) return;
        token = result.token;
        view = result.view;
        expires = view.expires * 1000;
        lastChecked = Date.now();
        touching();
        timer = setInterval(tick, 1000);
        draw();
      });
    if (e.target.id === "reply") run((n) => send(n, data));
    if (e.target.id === "ack")
      run(async (n) => {
        const result = await call({ action: "acknowledge", confirm: true });
        if (n === epoch && valid()) {
          view = result;
          fileList();
        }
      });
  });
  document.addEventListener("click", (e) => {
    const key = e.target.closest("[data-key]")?.dataset.key;
    if (key === "exit") reset();
    if (key?.startsWith("save:")) run((n) => save(+key.split(":")[1], n));
  });
  window.addEventListener("pagehide", () => reset());
  document.addEventListener("visibilitychange", () => {
    if (token && !document.hidden) {
      lastChecked = 0;
      tick();
    }
  });
  for (const event of ["pointerdown", "keydown", "input", "wheel"])
    document.addEventListener(
      event,
      () => {
        if (valid()) touching();
      },
      { passive: true },
    );
  reset();
})();

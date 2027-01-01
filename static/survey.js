"use strict";
(() => {
  const $ = (s) => document.querySelector(s),
    app = $("#app"),
    session = $("#session"),
    message = $("#problem");
  const { html, fields, extract } = surveyModel;
  let token = "",
    epoch = 0,
    busy = false,
    form = null,
    last = 0,
    idleAt = 0,
    timer;
  const valid = () => token && Date.now() < Math.min(form.expires * 1000, idleAt);
  function warn(info) {
    message.textContent = info;
    message.classList.toggle("sv-thanks", info.startsWith("Thank you"));
    if (info) message.focus();
  }
  function reset(info = "") {
    const prior = token;
    token = "";
    epoch++;
    busy = false;
    form = null;
    clearInterval(timer);
    session.replaceChildren();
    app.replaceChildren();
    warn("");
    app.innerHTML = `<section class="welcome"><div class="intro"><div class="mini">Practice feedback</div><h1>Tell us about your visit</h1><p>Taking a survey is optional. After entering your pass, check how your answers will be stored before deciding to continue.</p></div>
    <form id="access" method="post" autocomplete="off">
    <h2>Survey pass</h2><label>One-time pass<input name="pass" type="password" required minlength="32" maxlength="32" spellcheck="false" autocapitalize="none" autocomplete="off"></label>
    <button type="submit">Open survey</button><p>This device is for fictional demo feedback only.</p><a href="/">Staff sign-in</a></form></section>`;
    if (info) warn(info);
    if (prior)
      fetch("/api/survey/action", {
        method: "POST",
        keepalive: true,
        headers: { "Content-Type": "application/json", Authorization: "Bearer " + prior },
        body: JSON.stringify({ action: "exit" }),
      }).catch(() => {});
  }
  function tick() {
    if (!token) return;
    if (!valid()) return reset("The session expired and your answers were cleared.");
    const secs = Math.ceil((Math.min(form.expires * 1000, idleAt) - Date.now()) / 1000);
    session.querySelector("time").textContent =
      `Clears in ${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
    if (Date.now() - last >= 15000 && !busy) send({ action: "refresh" });
  }
  function touch() {
    if (!token) return;
    if (!valid()) return tick();
    idleAt = Date.now() + 180000;
  }
  function draw() {
    const linked = form.mode === "visit";
    session.innerHTML =
      '<time></time><button class="secondary" type="button" id="exit">End survey</button>';
    app.innerHTML = `<section class="sv-form"><div class="mini">${linked ? `Visit · ${html(form.date)}` : "Aggregate only"}</div><h1>${html(form.name)}</h1>
    <p class="sv-intro">${html(form.intro)}</p>
    <div class="sv-disclosure">${linked ? "These answers are linked to your visit. Practice administrators can see your answers, including comments. Please leave clinical or payment details out of comments." : "There is no patient or visit link. The practice keeps counts for each option. This form has no free text or individual response history. Small counts or timing may still reveal a response."} You can end the survey without submitting.</div>
    <form id="response" autocomplete="off" method="post">${fields(form)}
     ${linked ? '<label class="check"><input type="checkbox" name="followup">I would like the practice to follow up about my feedback.</label>' : ""}
     <label class="check"><input type="checkbox" name="confirm" required>I checked my answers and understand how the practice will store them.</label>
     <button type="submit">Submit feedback</button>
     <p>Use fictional information only. This form is not monitored for urgent requests.</p></form></section>`;
    last = Date.now();
    idleAt = last + 180000;
    timer = setInterval(tick, 1000);
    tick();
    window.scrollTo(0, 0);
  }
  async function send(data) {
    if (busy) return;
    const entering = "pass" in data;
    if (!entering && !valid()) return reset("Survey expired.");
    const n = epoch;
    busy = true;
    last = Date.now();
    const submit = app.querySelector("button[type=submit]");
    if (submit) submit.disabled = true;
    if (data.action !== "refresh") warn("");
    try {
      const r = await fetch(entering ? "/api/survey/enter" : "/api/survey/action", {
        method: "POST",
        cache: "no-store",
        headers: {
          "Content-Type": "application/json",
          ...(entering ? {} : { Authorization: "Bearer " + token }),
        },
        body: JSON.stringify(data),
      });
      const res = await r.json();
      if (n !== epoch) return;
      if ([401, 403].includes(r.status))
        return reset("The pass has expired or is unavailable. Ask the practice for a new one.");
      if (!r.ok) throw Error(res.error || "Review the survey.");
      if (entering) {
        token = res.token;
        form = res.view;
        draw();
      }
      if (res.received) {
        token = "";
        reset("Thank you. Feedback received and this screen has been cleared.");
      }
    } catch (error) {
      if (epoch === n) warn(error.message || "Check the connection and try again.");
    } finally {
      if (epoch === n) {
        busy = false;
        if (submit) submit.disabled = false;
      }
    }
  }

  app.addEventListener("click", (e) => {
    const clear = e.target.closest(".sv-clear");
    if (clear && !busy)
      clear
        .closest(".sv-question")
        .querySelectorAll('input[type="radio"]')
        .forEach((r) => (r.checked = false));
  });
  document.addEventListener("submit", (e) => {
    e.preventDefault();
    if (busy) return;
    const data = new FormData(e.target);
    if (e.target.id === "access") {
      e.target.reset();
      return send({ pass: String(data.get("pass")).trim() });
    }
    if (e.target.id === "response" && form) {
      try {
        return send({
          action: "submit",
          answers: extract(form, data),
          ...(form.mode === "visit" ? { followup: data.has("followup") } : {}),
          confirm: data.has("confirm"),
        });
      } catch (error) {
        warn(error.message);
      }
    }
  });
  session.addEventListener("click", (e) => {
    if (e.target.closest("#exit")) reset("Your entries have been cleared.");
  });
  for (const type of ["pointerdown", "keydown", "input", "touchmove"])
    window.addEventListener(type, touch, { passive: true });
  window.addEventListener("pagehide", () => reset());
  document.addEventListener("visibilitychange", () => {
    if (token && !document.hidden) {
      last = 0;
      tick();
    }
  });
  reset();
})();

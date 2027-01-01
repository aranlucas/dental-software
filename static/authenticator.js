"use strict";
(() => {
  const { action, button: b, actions, confirm, dialog, note, select } = workspace;
  let state = null;
  const modal = document.createElement("dialog");
  modal.id = "factor-dialog";
  modal.setAttribute("aria-labelledby", "factor-title");
  document.body.append(modal);
  const currentPassword = () =>
    field(
      "current_password",
      "Your current password",
      "password",
      "",
      "autocomplete=current-password required maxlength=256",
    );
  function proofField(info) {
    return info?.enabled
      ? field(
          "factor_code",
          "Your authenticator or recovery code",
          "text",
          "",
          "required maxlength=80 autocomplete=one-time-code spellcheck=false",
        )
      : "";
  }
  function summary(info) {
    state = info;
    const description = info.enabled
      ? `Since ${date(info.enabled_at)}. ${info.remaining} of 8 recovery codes remaining.`
      : "Require a code from an authenticator app in addition to your password.";
    return panel(
      "Two-factor sign-in",
      `<div class="factor-row"><div><span class="factor-status ${info.enabled ? "on" : ""}">${info.enabled ? "Enabled" : "Off"}</span> <span>${esc(description)}</span></div>
    ${actions(info.enabled ? b("Replace recovery codes", "factor-change:replace") + b("Turn off", "factor-change:disable") : b("Set up authenticator", "factor-setup", ""), info.others.length ? b("Account recovery", "factor-recover") : "")}
    ${info.enabled && info.remaining <= 2 ? `<strong>Replace your recovery codes before you run out.</strong>` : ""}</div>`,
    );
  }
  window.enamelFactor = {
    panel: summary,
    proofField,
    replenished: (list) => showCodes(list, true),
  };
  let expiry,
    step = 0;
  function clear() {
    clearTimeout(expiry);
    step++;
    modal.replaceChildren();
    if (modal.open) modal.close();
  }
  modal.addEventListener("cancel", (event) => {
    event.preventDefault();
    clear();
  });
  modal.addEventListener("click", (e) => {
    if (e.target.closest("[data-factor-cancel]")) clear();
  });
  window.addEventListener("enamel-logout", () => {
    state = null;
    clear();
  });
  const heading = (title) => `<h2 id="factor-title">${esc(title)}</h2>`;
  const footer = (label) =>
    `<div class="actions"><button class="secondary" type="button" data-factor-cancel>Cancel</button><button type="submit">${label}</button></div>`;
  const cancelTimer = () => {
    expiry = setTimeout(() => {
      clear();
      notify("Authenticator setup expired. Start again.");
    }, 300000);
  };
  function showCodes(list, replaced = false) {
    clear();
    modal.innerHTML =
      heading(replaced ? "Last code used. Save this new set." : "Keep these recovery codes") +
      `<p>Save all eight in a private, secure place separate from your authenticator. Each code works once, in place of an app code. They will disappear when this window closes.</p>
      <div id="factor-codes">${list.map((c) => `<code>${esc(c)}</code>`).join("")}</div>
      <p>You can select and copy the list. Store these like passwords. A different administrator can reset your account if you lose access.</p>
      <div class="actions"><button type="button" data-factor-cancel>I saved my codes</button></div>`;
    modal.showModal();
  }
  action("factor-setup", () => {
    clear();
    const epoch = window.enamelSessionEpoch;
    const ticket = step;
    modal.innerHTML =
      heading("Set up an authenticator") +
      `<form>
      <p>Use an authenticator app that supports 30-second codes. You’ll need it for future sign-ins. Other sessions will end after setup.</p>
      <p>If you are the only administrator, losing access to both the app and your recovery codes can lock you out.</p>
      ${currentPassword()}<div role="alert"></div>${footer("Show setup key")}</form>`;
    const form = modal.querySelector("form");
    let reference;
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const submit = form.querySelector("button[type=submit]");
      if (submit.disabled) return;
      submit.disabled = true;
      form.querySelector('[role="alert"]').textContent = "";
      const valid = () => step === ticket && window.enamelSessionEpoch === epoch && modal.open;
      try {
        const d = Object.fromEntries(new FormData(form));
        if (!reference) {
          const info = await api("factor/begin", d);
          if (!valid()) return;
          reference = info.reference;
          const password = form.elements.current_password;
          password.parentElement.hidden = true;
          form.querySelectorAll("p").forEach((p) => p.remove());
          form.insertAdjacentHTML(
            "afterbegin",
            `<div class="factor-setup">
           <img width="210" height="210" alt="Scan to add your Enamel account" src="data:image/svg+xml;base64,${esc(info.qr)}">
           <div><strong>Scan with your app</strong><p>Or enter this setup key manually for ${esc(window.enamelStaff.username)}.</p><code>${esc(info.manual)}</code><p>This setup expires in five minutes. Keep the key private.</p></div></div>
            ${field("factor_code", "Six-digit code", "text", "", "inputmode=numeric pattern=[0-9]{6} required maxlength=6 autocomplete=one-time-code")}
            ${confirm("I can save the recovery codes on the next screen.")}`,
          );
          submit.textContent = "Enable two-factor sign-in";
          form.elements.factor_code.focus();
          cancelTimer();
          return;
        }
        const result = await api("factor/enable", { ...d, reference, confirm: true });
        if (epoch !== window.enamelSessionEpoch) return;
        if (valid()) showCodes(result.codes);
        else notify("Authenticator enabled. Replace the recovery codes if you missed them.");
        await load();
      } catch (error) {
        if (valid()) form.querySelector('[role="alert"]').textContent = error.message;
      } finally {
        submit.disabled = false;
      }
    });
    modal.showModal();
  });
  action("factor-change", (operation) => {
    const disable = operation === "disable";
    const epoch = window.enamelSessionEpoch;
    dialog(
      disable ? "Turn off two-factor sign-in" : "Replace recovery codes",
      note(
        disable
          ? "Your password alone will allow future sign-ins. All other sessions will end."
          : "You’ll see eight new codes once. Other sessions will end. Keep your current authenticator app.",
      ) +
        currentPassword() +
        proofField(state) +
        confirm("Invalidate all my previous recovery codes."),
      async (d) => {
        const result = await api("factor/change", { ...d, operation, confirm: true });
        if (result.codes && epoch === window.enamelSessionEpoch) showCodes(result.codes);
      },
      disable ? "Turn off two-factor sign-in" : "Show new codes",
    );
  });
  action("factor-recover", () => {
    const others = state.others;
    dialog(
      "Recover another account",
      note(
        "Verify identity in person first. This resets the selected staff member’s password, disables their authenticator, revokes all recovery codes and ends their sessions. Have them change the new password and set up their app again.",
      ) +
        select(
          "staff_id",
          "Staff account",
          [
            ["", "Choose a staff member"],
            ...others.map((o) => [o.id, `${o.name} (${o.username})`]),
          ],
          "",
          "required",
        ) +
        field("username", "Retype their username", "text", "", "autocomplete=off required") +
        currentPassword() +
        proofField(state) +
        field(
          "password",
          "New password for staff member",
          "password",
          "",
          "autocomplete=new-password required minlength=12 maxlength=256",
        ) +
        field(
          "repeat",
          "Repeat their new password",
          "password",
          "",
          "autocomplete=new-password required minlength=12 maxlength=256",
        ) +
        confirm("I verified this person’s identity and reviewed the reset."),
      async ({ repeat, ...d }) => {
        if (d.password !== repeat) throw Error("The new passwords do not match.");
        const person = others.find((o) => o.id === +d.staff_id);
        if (!person || person.username !== d.username) throw Error("Check the selected username.");
        await api("factor/reset", {
          ...d,
          staff_id: person.id,
          enabled_at: person.enabled_at,
          confirm: true,
        });
      },
      "Reset account",
    );
  });
  document.querySelector("#dialog").addEventListener("close", () => {
    for (const node of document.querySelectorAll('#dialog input[name="factor_code"]'))
      node.value = "";
  });
  window.addEventListener("enamel-recovery-used", () => {
    clear();
    modal.innerHTML =
      heading("Recovery code used") +
      `<p>That code has been retired. Open your staff name and check the remaining codes under Sign-in &amp; sessions. If you have lost access to the app, use another code to turn off two-factor sign-in, then set it up again. A different administrator can help with account recovery.</p><div class="actions"><button type="button" data-factor-cancel>Continue to practice</button></div>`;
    modal.showModal();
  });
})();

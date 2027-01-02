"use strict";
(() => {
  function fields(office = false, form = false, spanish = false) {
    const tr = (original, es) => (spanish ? es : original);
    return `<div class="case-ink wide" ${form ? "data-portal-form" : ""} ${spanish ? "data-ink-es" : ""}>
   <div class="ci-select">
   <label>${tr("Signature method", "Método de firma")}<select data-method>${office ? '<option value="reported">Record verbal or paper choice</option>' : ""}<option value="typed">${tr("Type name", "Escribir nombre")}</option><option value="drawn">${tr("Draw on screen", "Dibujar en pantalla")}</option></select></label>
   <label data-role-label>${tr("Signing as", "Firmo como")}<select data-role ${form ? 'name="signer_role"' : ""}><option value="patient">${tr("Patient", "Paciente")}</option><option value="guardian">${tr("Guardian", "Tutor")}</option></select></label>
   </div>
   <label data-relation hidden>${tr("Relationship to patient", "Parentesco con el paciente")}<input ${form ? 'name="guardian_relationship"' : ""} maxlength="200" autocomplete="off"></label>
   <div data-drawing hidden>
    <div class="ci-hint"><strong>${tr("Draw a fictional signature", "Dibuje una firma ficticia")}</strong><button type="button" class="secondary" data-clear>${tr("Clear drawing", "Borrar firma")}</button></div>
    <canvas aria-label="${tr("Draw a fictional signature or choose Type name above", "Dibuje una firma ficticia o elija Escribir nombre")}" width="880" height="240"></canvas>
   </div>
   <small data-info></small>
   </div>`;
  }
  function bind(parent) {
    const el = parent.querySelector(".case-ink");
    const form = el.hasAttribute("data-portal-form");
    const tr = (english, es) => (el.hasAttribute("data-ink-es") ? es : english);
    const get = (k) => el.querySelector(`[data-${k}]`);
    const method = get("method"),
      role = get("role"),
      relation = get("relation").querySelector("input"),
      canvas = el.querySelector("canvas");
    const ctx = canvas.getContext("2d");
    let strokes = [],
      pointer = null,
      points = 0,
      full = false;
    function resetAcknowledgement() {
      if (form) parent.querySelector('[name="acknowledged"]').checked = false;
    }
    function clear() {
      resetAcknowledgement();
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      strokes = [];
      pointer = null;
      points = 0;
      full = false;
    }
    const warning = tr(
      "Finish the signature or choose Type name.",
      "Termine de firmar o elija Escribir nombre.",
    );
    function clearWarning() {
      const box = parent.querySelector("#form-error, #problem");
      if (box?.textContent === warning) box.textContent = "";
    }
    function update() {
      clearWarning();
      clear();
      const reported = method.value === "reported",
        draw = method.value === "drawn";
      get("drawing").hidden = !draw;
      get("role-label").hidden = reported;
      get("relation").hidden = reported || role.value !== "guardian";
      relation.required = !get("relation").hidden;
      get("info").textContent = form
        ? draw
          ? tr(
              "Sign above with a finger, stylus or mouse. Editing your answers clears the drawing.",
              "Firme arriba con el dedo, un lápiz digital o el ratón. Si cambia sus respuestas, se borrará la firma.",
            )
          : tr(
              "Your typed name will serve as your signature.",
              "El nombre que escriba será su firma.",
            )
        : reported
          ? "Staff record of a reported decision. No patient signature will be stored."
          : "The signer declares this choice using their name" +
            (draw ? " and the drawing above." : ".") +
            " This is separate from consent to a procedure.";
    }
    method.addEventListener("change", update);
    role.addEventListener("change", update);
    get("clear").addEventListener("click", update);
    const signer = parent.querySelector(form ? '[name="signer_name"]' : '[name="signer"]');
    if (form)
      for (const answer of parent.querySelectorAll('[name^="answer-"]'))
        answer.addEventListener("input", clear);
    for (const input of [signer, relation]) input.addEventListener("input", clear);
    function point(e) {
      const r = canvas.getBoundingClientRect(),
        unit = (n) => Math.round(Math.max(0, Math.min(1, n)) * 10000) / 10000;
      return { x: unit((e.clientX - r.left) / r.width), y: unit((e.clientY - r.top) / r.height) };
    }
    function stop(e) {
      if (pointer !== e.pointerId) return;
      if (strokes.at(-1).length < 2) {
        strokes.pop();
        points--;
      }
      pointer = null;
    }
    function limit() {
      full = true;
      pointer = null;
      get("info").textContent = tr(
        "Drawing limit reached. Clear and sign again or choose Type name.",
        "Se alcanzó el límite del dibujo. Borre la firma y vuelva a firmar o elija Escribir nombre.",
      );
    }
    canvas.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || pointer !== null || full) return;
      if (strokes.length >= 100 || points >= 9999) return limit();
      clearWarning();
      resetAcknowledgement();
      canvas.setPointerCapture(e.pointerId);
      pointer = e.pointerId;
      strokes.push([point(e)]);
      points++;
    });
    canvas.addEventListener("pointermove", (e) => {
      if (pointer !== e.pointerId) return;
      const line = strokes.at(-1),
        a = line.at(-1),
        z = point(e);
      if (a.x === z.x && a.y === z.y) return;
      if (line.length >= 1000 || points >= 10000) return limit();
      resetAcknowledgement();
      line.push(z);
      points++;
      ctx.beginPath();
      ctx.strokeStyle = "#173b38";
      ctx.lineWidth = 4;
      ctx.lineCap = "round";
      ctx.moveTo(a.x * canvas.width, a.y * canvas.height);
      ctx.lineTo(z.x * canvas.width, z.y * canvas.height);
      ctx.stroke();
    });
    for (const k of ["pointerup", "lostpointercapture"]) canvas.addEventListener(k, stop);
    canvas.addEventListener("pointercancel", update);
    update();
    return () => {
      if (method.value === "reported") return null;
      if (method.value === "drawn" && (pointer !== null || full || !strokes.length))
        throw Error(warning);
      return {
        signature_method: method.value,
        signer_role: role.value,
        guardian_relationship: role.value === "guardian" ? relation.value.trim() : "",
        strokes: method.value === "drawn" ? strokes : [],
      };
    };
  }
  function drawing(s) {
    if (s?.method !== "drawn") return "";
    return `<svg class="ci-mark" role="img" aria-label="Recorded signature" viewBox="0 0 880 240">${s.strokes.map((line) => `<polyline points="${line.map((p) => `${Number(p.x) * 880},${Number(p.y) * 240}`).join(" ")}" fill="none" stroke="#173b38" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>`).join("")}</svg>`;
  }
  window.enamelCaseInk = { fields, bind, drawing };
})();

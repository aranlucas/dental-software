"use strict";
(() => {
  const gate = document.querySelector(".vv-gate"),
    form = gate.querySelector("form");
  const button = gate.querySelector("button"),
    result = gate.querySelector(".vv-result");
  let entered = false,
    epoch = 0;
  window.addEventListener("pagehide", () => {
    epoch++;
    form.reset();
  });
  form.onsubmit = async (event) => {
    event.preventDefault();
    if (entered || button.disabled) return;
    button.disabled = true;
    result.textContent = "";
    const generation = epoch;
    try {
      const body = new FormData(form);
      const { room, token } = await enamelVirtual.post("/api/virtual/enter", {
        pass: body.get("pass").trim(),
        visitor: body.get("visitor").trim(),
        consent: body.has("agree"),
      });
      if (epoch !== generation) return;
      form.reset();
      gate.hidden = true;
      entered = true;
      enamelVirtual.open({
        container: document.getElementById("vv-container"),
        staff: null,
        room,
        request: (input, keepalive) =>
          enamelVirtual.post("/api/virtual/guest", input, token, keepalive),
        valid: () => entered && epoch === generation,
        closed: (reason) => {
          entered = false;
          gate.hidden = false;
          result.textContent = reason;
          form.elements.pass.focus();
        },
      });
    } catch (e) {
      gate.hidden = false;
      entered = false;
      result.textContent = e.message;
    } finally {
      button.disabled = false;
    }
  };
})();

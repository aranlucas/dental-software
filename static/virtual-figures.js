"use strict";
(() => {
  window.enamelVirtualFigures = ({ area, staff, send, current, error }) => {
    const box = document.createElement("section");
    box.className = "vv-figure";
    box.hidden = true;
    box.innerHTML = `<div class="vf-toolbar"><h3>Chart illustration</h3><span class="vf-hint" role="status"></span></div>
    <div class="vf-actions"></div>
    <div class="vf-scroll" hidden><img alt="Reviewed illustration of the teeth" draggable="false"></div>
    <div class="vf-options" hidden><button class="vf-size" type="button">Enlarge</button><span>Illustration only · No diagnostic measurements</span></div>
    <div class="vf-review" hidden><label><input type="checkbox" /> I checked this image for the admitted visitor.</label>
      <button class="vf-share" type="button" disabled>Show to visitor</button>
      <button class="vf-cancel" type="button">Cancel preview</button></div>`;
    area.querySelector(".vv-foot").before(box);
    const get = (s) => box.querySelector(s);
    const hint = get(".vf-hint"),
      controls = get(".vf-actions"),
      frame = get(".vf-scroll"),
      img = get("img"),
      confirm = get(".vf-review input"),
      review = get(".vf-review"),
      options = get(".vf-options"),
      share = get(".vf-share");
    let receipt = null,
      disposed = false,
      serial = 0,
      preview = null,
      select = null;
    const active = (mark) => !disposed && current() && mark === serial;
    const issue = (operation, data = {}) => send({ action: "figure", operation, ...data });
    function reset() {
      serial++;
      img.removeAttribute("src");
      frame.hidden = true;
      frame.classList.remove("vf-full");
      get(".vf-size").textContent = "Enlarge";
      options.hidden = true;
      confirm.checked = false;
      share.disabled = true;
      review.hidden = true;
      preview = null;
    }
    function display(bytes) {
      img.src = "data:image/png;base64," + bytes;
      frame.hidden = options.hidden = false;
    }
    get(".vf-size").onclick = (e) => {
      e.currentTarget.textContent = frame.classList.toggle("vf-full") ? "Fit image" : "Enlarge";
    };
    get(".vf-cancel").onclick = () => {
      reset();
      hint.textContent = "Visible only to staff until you share.";
    };
    confirm.onchange = () => {
      share.disabled = !confirm.checked;
    };
    share.onclick = async () => {
      if (!preview || !confirm.checked || receipt) return;
      share.disabled = true;
      const mark = serial;
      await issue("show", { illustration_id: preview.id, digest: preview.digest, confirm: true });
      if (active(mark) && !receipt) share.disabled = !confirm.checked;
    };
    const control = (text, action) => {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = text;
      b.onclick = async () => {
        error("");
        b.disabled = true;
        try {
          await action(b);
        } finally {
          b.disabled = false;
        }
      };
      controls.append(b);
    };
    function picker() {
      const list = staff.illustrations || [];
      box.hidden = !list.length;
      if (!list.length) return;
      hint.textContent = "Visible only to staff until you share.";
      select = document.createElement("select");
      select.setAttribute("aria-label", "Filed illustration");
      for (const r of [...list].reverse()) {
        const d = r.created_at?.slice(0, 10) || "";
        select.add(
          new Option(
            `#${r.id} · ${d} · Tooth ${r.frame.selected} · ${r.frame.mode === "single" ? "Chart" : "Comparison"}`,
            r.id,
          ),
        );
      }
      select.onchange = () => {
        reset();
        hint.textContent = "Preview the selected illustration.";
      };
      controls.append(select);
      control("Preview illustration", async () => {
        reset();
        const mark = serial;
        const response = await issue("preview", { illustration_id: Number(select.value) });
        if (
          !active(mark) ||
          receipt ||
          !response?.image ||
          response.image.id !== Number(select.value)
        )
          return;
        display(response.image.bytes);
        try {
          await img.decode();
        } catch {
          if (active(mark)) {
            reset();
            error("This illustration could not be decoded.");
          }
          return;
        }
        if (!active(mark) || receipt) return;
        preview = { id: response.image.id, digest: response.image.digest };
        review.hidden = false;
        hint.textContent = "Private preview · Check all details before sharing.";
      });
    }
    function update(displayed) {
      if (disposed || !current()) return;
      const handle = displayed?.receipt || null;
      if (receipt === handle) {
        if (staff && receipt)
          hint.textContent = displayed.opened ? "Opened by visitor" : "Waiting for visitor to open";
        return;
      }
      receipt = handle;
      controls.replaceChildren();
      if (!receipt) {
        reset();
        if (staff) picker();
        else {
          box.hidden = true;
          hint.textContent = "";
        }
        return;
      }
      box.hidden = false;
      if (staff) {
        serial++;
        if (displayed.illustration_id !== preview?.id) reset();
        review.hidden = true;
        hint.textContent = displayed.opened ? "Opened by visitor" : "Waiting for visitor to open";
        control("Stop sharing", () => issue("hide", { receipt: handle }));
      } else {
        reset();
        hint.textContent = "Your clinician is sharing an illustration. Opening it is recorded.";
        control("Open illustration", async (b) => {
          const mark = serial;
          const response = await issue("open", { receipt: handle });
          if (!active(mark) || receipt !== handle || response?.image?.receipt !== handle) return;
          display(response.image.bytes);
          b.remove();
          hint.textContent = "Shared by your clinician for this visit.";
          control("Close illustration", () => {
            reset();
            controls.replaceChildren();
            receipt = null;
            update(displayed);
          });
        });
      }
    }
    if (staff) picker();
    return {
      update,
      stop() {
        disposed = true;
        reset();
        controls.replaceChildren();
        box.remove();
      },
    };
  };
})();

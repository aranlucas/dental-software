"use strict";
(() => {
  const names = {
    chart: "illustration",
    photo: "photo",
    radiograph: "X-ray display",
    window: "X-ray display",
    plan: "estimate",
  };
  const amount = (cents) =>
    Number.isSafeInteger(cents)
      ? new Intl.NumberFormat("en-US", { style: "currency", currency: "USD" }).format(cents / 100)
      : "Not estimated";
  function add(where, tag, text) {
    const node = document.createElement(tag);
    node.textContent = text;
    where.append(node);
    return node;
  }
  function present(where, quote) {
    where.replaceChildren();
    add(where, "h3", quote.name);
    add(
      where,
      "p",
      "Discussion only · Estimated amounts can change. Opening this plan does not accept or authorize treatment.",
    );
    for (const o of quote.options) {
      const part = document.createElement("section");
      add(part, "h4", o.name);
      for (const line of o.lines) {
        const row = document.createElement("div");
        row.className = "vf-service";
        const desc = add(row, "div", line.description);
        add(
          desc,
          "small",
          [`Phase ${line.phase}`, line.tooth ? `Tooth ${line.tooth}` : "", line.surfaces]
            .filter(Boolean)
            .join(" · "),
        );
        add(row, "strong", amount(line.fee_cents));
        part.append(row);
      }
      const totals = document.createElement("div");
      totals.className = "vf-totals";
      const changes = o.reductions_cents;
      const entries = [
        ["Fees", o.total_cents],
        ["Estimated insurance", o.insurance_cents],
        ...(changes > 0 ? [["Estimated reductions", changes]] : []),
        ["Estimated patient share", o.patient_cents],
      ];
      for (const [label, value] of entries) {
        const cell = add(totals, "div", label);
        add(cell, "b", amount(value));
      }
      part.append(totals);
      where.append(part);
    }
  }
  window.enamelVirtualFigures = ({ area, staff, send, current, error }) => {
    const box = document.createElement("section");
    box.className = "vv-figure";
    box.hidden = true;
    box.innerHTML = `<div class="vf-toolbar"><h3>Visit materials</h3><span class="vf-hint" role="status"></span></div>
 <div class="vf-actions"></div>
 <div class="vf-scroll" hidden><img alt="Reviewed chart image" draggable="false"></div>
 <div class="vf-options" hidden><button class="vf-size" type="button">Enlarge</button><span></span></div>
 <div class="vf-plan" hidden></div>
 <div class="vf-review" hidden><label><input type="checkbox" /><span></span></label>
 <button class="vf-share" type="button" disabled>Show to visitor</button><button class="vf-cancel" type="button">Cancel preview</button></div>`;
    area.querySelector(".vv-foot").before(box);
    const shortcut = document.createElement("button");
    shortcut.type = "button";
    shortcut.className = "vf-jump";
    shortcut.hidden = true;
    shortcut.textContent = "Shared item available";
    shortcut.onclick = () => {
      box.scrollIntoView({ block: "nearest" });
      controls.querySelector("button")?.focus({ preventScroll: true });
    };
    area.querySelector(".vv-private").after(shortcut);
    const get = (s) => box.querySelector(s),
      hint = get(".vf-hint"),
      controls = get(".vf-actions"),
      frame = get(".vf-scroll"),
      img = get("img"),
      plan = get(".vf-plan"),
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
      plan.hidden = true;
      plan.replaceChildren();
      get(".vf-size").textContent = "Enlarge";
      options.hidden = true;
      confirm.checked = false;
      share.disabled = true;
      review.hidden = true;
      preview = null;
    }
    async function display(image, kind, mark) {
      if (kind === "plan") {
        present(plan, image.plan);
        plan.hidden = false;
      } else {
        img.src = "data:image/png;base64," + image.bytes;
        frame.hidden = options.hidden = false;
        get(".vf-options span").textContent =
          kind === "chart"
            ? "Illustration only · No diagnostic measurements"
            : kind === "photo"
              ? "Original capture orientation · Check image details"
              : "Display copy for discussion · No measurements";
        try {
          await img.decode();
        } catch {
          if (active(mark)) {
            reset();
            error("The selected image could not be decoded.");
          }
          return false;
        }
      }
      return active(mark);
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
      await issue("show", { reference: preview.ref, digest: preview.digest, confirm: true });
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
      return b;
    };
    function picker() {
      const list = staff.choices || [];
      box.hidden = !list.length;
      if (!list.length) return;
      hint.textContent = "Visible only to staff until you share.";
      select = document.createElement("select");
      select.setAttribute("aria-label", "Material to review");
      list.forEach((r, i) => select.add(new Option(r.label, String(i))));
      controls.append(select);
      const chosen = () => list[Number(select.value)].ref;
      const button = control("Preview " + names[chosen().kind], async () => {
        reset();
        const mark = serial,
          ref = chosen();
        const response = await issue("preview", { reference: ref });
        if (!active(mark) || receipt || !response?.image || response.image.id !== ref.id) return;
        if (!(await display(response.image, ref.kind, mark)) || receipt) return;
        preview = { ref, digest: response.image.digest };
        get(".vf-review label span").textContent =
          ref.kind === "plan"
            ? "I checked the proposed care, amounts and visitor’s authority to see this estimate."
            : "I checked this image for the admitted visitor.";
        review.hidden = false;
        hint.textContent = "Private preview · Check all details before sharing.";
      });
      select.onchange = () => {
        reset();
        button.textContent = "Preview " + names[chosen().kind];
        hint.textContent = "Review the selected item.";
      };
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
      shortcut.hidden = !!staff || !receipt;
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
        if (!preview || displayed.digest !== preview.digest) reset();
        review.hidden = true;
        hint.textContent = displayed.opened ? "Opened by visitor" : "Waiting for visitor to open";
        control("Stop sharing", () => issue("hide", { receipt: handle }));
      } else {
        reset();
        const kind = displayed.format || "chart",
          label = names[kind];
        hint.textContent = "Your clinician is sharing a visit item. Opening it is recorded.";
        control("Open " + label, async (b) => {
          const mark = serial,
            response = await issue("open", { receipt: handle });
          if (!active(mark) || receipt !== handle || response?.image?.receipt !== handle) return;
          if (!(await display(response.image, kind, mark)) || receipt !== handle) return;
          b.remove();
          hint.textContent = "Shared by your clinician for this visit.";
          box.scrollIntoView({ block: "nearest" });
          control("Close " + label, () => {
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
        shortcut.remove();
        box.remove();
      },
    };
  };
})();

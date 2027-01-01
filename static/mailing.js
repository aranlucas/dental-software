"use strict";
(() => {
  const { action, dialog, confirm, note, select, paper, notice } = workspace;
  const format = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
  function context() {
    const chart = patientId,
      epoch = window.enamelSessionEpoch,
      origin = $("#content").firstElementChild;
    return () => origin?.isConnected && chart === patientId && epoch === window.enamelSessionEpoch;
  }
  action("mail-word", async (key) => {
    const { letter_ids } = window.enamelLetters.selected(key),
      current = context();
    if (window.__TAURI__?.core?.invoke) {
      try {
        const path = await window.__TAURI__.core.invoke("save_letters", {
          body: { letter_ids },
          sessionToken: window.enamelSessionToken,
        });
        if (current()) notify(path ? "Editable copy saved to " + path : "Save cancelled.");
      } catch (e) {
        throw Error(e?.message || String(e));
      }
      return;
    }
    const response = await fetch("/api/letters/word", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ letter_ids }),
    });
    if (!response.ok)
      throw Error((await response.json()).error || "Review correspondence before saving.");
    if (response.headers.get("content-type") !== format)
      throw Error("The document could not be verified.");
    const blob = await response.blob();
    if (!current()) return;
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = "enamel-correspondence.docx";
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    notify(
      "The editable Word copy is separate from the saved record. Changes to this file stay outside Enamel.",
    );
  });
  function labelSheet(group, index) {
    const labels = group
      .map((x) =>
        x
          ? `<div class="mail-cell"><div class="mail-text"><b>${esc(x.name)}</b>${x.lines.map((line) => `<span>${esc(line)}</span>`).join("")}</div></div>`
          : `<div class="mail-cell" aria-hidden="true"></div>`,
      )
      .join("");
    return `<article class="mail-sheet" data-fixed-letterhead aria-label="Label sheet ${index + 1}">${labels}</article>`;
  }
  action("mail-label", (key) => {
    const { items, letter_ids } = window.enamelLetters.selected(key),
      current = context();
    if (items.some((r) => r.copy.method !== "mail"))
      throw Error("Select only prepared postal copies.");
    const opts = Array.from({ length: 30 }, (_, i) => [
      i + 1,
      `${i + 1} · Row ${Math.floor(i / 3) + 1}, column ${(i % 3) + 1}`,
    ]);
    dialog(
      "Address labels",
      note(
        `${items.length} mailing ${items.length === 1 ? "address" : "addresses"}. US Letter, three across and ten down, 2⅝ × 1 inch. Use actual size, no margins and no browser headers or footers. Test on plain paper before using label stock.`,
      ) +
        select("start", "First unused position", opts, 1) +
        note(
          "Only the patient name and postal address appear on each label. Review each address before printing.",
        ) +
        confirm("I checked the destinations and paper size."),
      async (d) => {
        const start = Number(d.start) - 1;
        if (!Number.isInteger(start) || start < 0 || start > 29 || !d.confirm)
          throw Error("Choose a starting position and verify the addresses.");
        const result = await api("letters/check", { letter_ids });
        if (!current() || !$("#dialog").open) return { skipReload: true };
        const cells = [...Array(start).fill(null), ...result.copies];
        const pages = [];
        for (let i = 0; i < cells.length; i += 30)
          pages.push(labelSheet(cells.slice(i, i + 30), pages.length));
        const before = async () => {
          if (!current() || tooBig())
            throw Error("Review address lengths and label stock before printing.");
          return api("letters/check", { letter_ids });
        };
        paper("Mailing labels", pages.join(""), "", before);
        const root = $("#work-paper");
        if (tooBig()) {
          const warning = notice(
            "An address does not fit on this label stock. Use a larger format or review the address before printing.",
          );
          root.querySelector(".paper-controls").insertAdjacentHTML("beforeend", warning);
          root.querySelector('[data-work="print"]').disabled = true;
          root.querySelectorAll(".mail-text").forEach((el) => {
            if (overflow(el)) el.parentElement.classList.add("mail-long");
          });
        }
        return { skipReload: true };
      },
      "Preview labels",
    );
  });
  const overflow = (el) =>
    el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1;
  function tooBig() {
    return [...document.querySelectorAll("#work-paper .mail-text")].some(overflow);
  }
})();

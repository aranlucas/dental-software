"use strict";
(() => {
  const { check, notice, select, records } = workspace,
    { explain } = window.enamelMemberships,
    editors = new WeakMap(),
    describe = (price) =>
      `Membership savings ${money(price.savings_cents)} · Est. patient ${money(price.patient_cents)}`,
    phaseText = (s) =>
      `${s.day} · ${s.office || "Unassigned office"} · ${s.membership ? s.membership.name + " v" + s.membership.edition : "Outside member term"}`;
  function breakdown(q) {
    return (
      `<p><strong>${esc(describe(q))}</strong></p>` +
      q.schedule
        .map(
          (s) =>
            `<p><b>Phase ${s.phase}</b> · ${esc(phaseText(s))}</p>` +
            table(
              ["Procedure", "Original", "Savings", "Estimated cost"],
              q.lines
                .filter((l) => l.phase === s.phase)
                .map((l) =>
                  row([
                    `${esc(l.description)}<small>${esc(l.line.code)} · ${esc(explain(l.line))}</small>`,
                    money(l.line.fee_cents),
                    money(l.line.discount_cents),
                    money(l.line.net_cents),
                  ]),
                ),
            ),
        )
        .join("") +
      `<p>Pricing follows the selected order. Other visits, office changes or changes to coverage can affect these estimates. No allowances are reserved.</p>`
    );
  }
  function draft(root) {
    return [...root.querySelectorAll("[name=case_procedure]:checked")].map((box) => {
      const p = related("procedures").find((p) => p.id === +box.value);
      return {
        procedure_id: p.id,
        phase: +box.closest(".work-procedure").querySelector("[name=phase]").value,
        fee_cents: p.fee_cents,
      };
    });
  }
  function attach(root, option) {
    const terms = related("case_memberships").sort((a, b) => a.start.localeCompare(b.start));
    if ((!terms.length && !option?.membership) || editors.has(root)) return;
    const provider = root.querySelector(".care-quote"),
      insurance = root.querySelector("[name=insurance]"),
      node = document.createElement("div"),
      epoch = window.enamelSessionEpoch,
      pid = patientId;
    node.className = "wide member-price-fields";
    node.innerHTML = `${check("use_membership", "Price with membership", option?.membership ? "checked" : "")}
      <div data-options hidden>
      ${notice(terms.length ? terms.map((x) => `${x.name} · ${x.start} – ${x.through}`).join(" / ") : "No current or upcoming membership. Clear this price before continuing.")}
      <div data-phases></div>
      <button class="secondary" type="button" data-preview>Calculate savings</button>
      <div data-result aria-live="polite"></div></div>`;
    provider.before(node);
    const input = node.querySelector("input"),
      list = node.querySelector("[data-phases]"),
      options = node.querySelector("[data-options]"),
      btn = node.querySelector("[data-preview]"),
      out = node.querySelector("[data-result]"),
      lines = () =>
        (option
          ? option.lines.map((l) => ({
              procedure_id: l.procedure_id,
              phase: l.phase,
              fee_cents: l.fee_cents,
            }))
          : draft(root)
        ).sort((a, b) => a.phase - b.phase);
    const pick = () =>
      [...list.children].map((el, i) => ({
        phase: i + 1,
        day: el.querySelector("input").value,
        site_id: Number(el.querySelector("select").value) || null,
      }));
    let review = null,
      generation = 0;
    function invalidate() {
      review = null;
      generation++;
      out.replaceChildren();
    }
    function sync() {
      provider.hidden = input.checked || !provider.querySelector("[name=quote]");
      provider.querySelectorAll("select").forEach((e) => (e.disabled = input.checked));
      insurance.disabled = input.checked || !!provider.querySelector("[name=quote]")?.value;
      insurance.parentElement.hidden = insurance.disabled;
    }
    function update() {
      invalidate();
      sync();
      options.hidden = !input.checked;
      const prev = pick(),
        data = lines(),
        numbers = [...new Set(data.map((l) => l.phase))];
      list.replaceChildren();
      if (!input.checked) return;
      if (!numbers.length || numbers.length > 20 || numbers.some((n, i) => n !== i + 1)) {
        out.innerHTML = notice("Select procedures and number phases consecutively from 1.");
        btn.disabled = true;
        return;
      }
      btn.disabled = false;
      const sites = records("office_sites")
        .filter((o) => o.active)
        .map((o) => [o.id, o.name]);
      const today = localDate(),
        initial = terms.find((x) => x.start <= today) ? today : terms[0]?.start || today;
      list.innerHTML = numbers
        .map((n, i) => {
          const old = prev[i] || option?.membership?.visits[i];
          return `<div class="work-grid">${field(`price_day_${n}`, `Phase ${n} service date`, "date", old?.day || initial, `min="${today}" max="${dayOffset(today, 730)}" required`)}
        ${select(`price_office_${n}`, `Phase ${n} office`, [["", "Home office on service date"], ...sites], old?.site_id ?? "")}</div>`;
        })
        .join("");
    }
    const details = () => ({ patient_id: pid, lines: lines(), visits: pick() });
    btn.addEventListener("click", async () => {
      invalidate();
      if ([...list.querySelectorAll("input")].some((el) => !el.reportValidity())) return;
      const request = details(),
        v = generation,
        live = () =>
          v === generation &&
          epoch === window.enamelSessionEpoch &&
          pid === patientId &&
          out.isConnected &&
          $("#dialog").open;
      btn.disabled = true;
      try {
        const price = await api("memberships/estimate", request);
        if (live()) {
          review = { request, price };
          out.innerHTML = breakdown(price);
          out.scrollIntoView({ block: "nearest" });
        }
      } catch (e) {
        if (live()) out.innerHTML = notice(e.message);
      } finally {
        if (btn.isConnected) btn.disabled = !list.childElementCount;
      }
    });
    const capture = () => {
      if (!input.checked) return null;
      if (!review || JSON.stringify(review.request) !== JSON.stringify(details()))
        throw Error("Calculate and review current membership savings for this option.");
      return { visits: review.price.visits, digest: review.price.digest };
    };
    editors.set(root, { sync, capture });
    input.addEventListener("change", update);
    list.addEventListener("input", invalidate);
    list.addEventListener("change", invalidate);
    if (!option) {
      root.addEventListener("change", (e) => {
        if (["phase", "case_procedure"].includes(e.target.name)) update();
      });
      root.addEventListener("input", (e) => {
        if (e.target.name === "phase") invalidate();
      });
    }
    update();
  }
  window.enamelMemberPricing = Object.freeze({
    attach,
    describe,
    phaseText,
    capture: (root) => editors.get(root)?.capture(),
    sync: (root) => editors.get(root)?.sync(),
  });
})();

"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    dialog,
    select,
    note,
    notice,
    confirm,
    check,
    events,
    facts,
    actions,
    download,
    paper,
    summary,
    records: rows,
    byId: get,
  } = workspace;
  const canWrite = () => role("admin", "billing");
  const collection = "electronic_advice";
  let filterKey = "unposted",
    review = null,
    generation = 0;
  window.addEventListener("enamel-logout", () => {
    filterKey = "unposted";
    review = null;
    generation++;
  });
  const path = (id, op) => `era/${id}/${op}`;
  function reason(line) {
    return (
      line.adjustments
        .map((item) => `${esc(item.group)} ${esc(item.reason)} · ${money(item.amount_cents)}`)
        .join("<br>") + line.remarks.map((code) => `<p>Remark · ${esc(code)}</p>`).join("")
    );
  }
  function evidence(a) {
    return (
      facts({
        Payer: [a.carrier, a.payer_id].filter(Boolean).join(" · "),
        Payee: [a.payee, a.payee_npi].filter(Boolean).join(" · "),
        Trace: a.reference,
        Received: a.received_on,
        Method: a.method,
        Total: money(a.deposit_cents),
      }) +
      a.claims
        .map(
          (q) =>
            `<h4>${esc(q.patient || q.control)} · ${esc(q.service_date)} · ${q.status === "4" ? "Denial" : money(q.payment_cents)}</h4><p>Control ${esc(q.control)} · Payer claim ${esc(q.payer_reference || "—")} · Member ${esc(q.member_id || "—")}</p>${table(
              ["Service", "Billed", "Paid", "Adjustments and remarks"],
              q.lines.map((l) =>
                row([
                  `${esc(window.enamelProfessional.paymentLabel(l))}<small>${esc(l.control)}</small>`,
                  money(l.fee_cents),
                  money(l.payment_cents),
                  reason(l),
                ]),
              ),
            )}`,
        )
        .join("")
    );
  }
  function draw() {
    generation++;
    if (review && get(collection, review.id)?.status !== "unposted") review = null;
    const all = rows(collection),
      list = all.filter((e) => !filterKey || e.status === filterKey).reverse();
    const pending = all.filter((e) => e.status === "unposted");
    const posted = all.filter((e) => e.status === "posted");
    const totals = summary([
      ["Unposted", pending.length, "Awaiting review"],
      [
        "Pending amount",
        money(pending.reduce((n, e) => n + e.advice.deposit_cents, 0)),
        "From payer files",
      ],
      ["Posted", posted.length, "Reconciled batches"],
      [
        "Denials",
        pending.reduce((n, e) => n + e.advice.claims.filter((c) => c.status === "4").length, 0),
        "In pending files",
      ],
    ]);
    const preview = review
      ? panel(
          "Review before posting",
          `<div class="body">${window.enamelReceiptTable(review.data)}${notice("Review every allocation. Posting records receipts, outcomes and any selected CO 45 adjustments in one transaction. Denied claims get a follow-up entry.")}</div>`,
          actions(
            b("Adjust matches", `era-match:${review.id}`),
            b("Cancel review", "era-clear"),
            b("Confirm remittance", "era-post", ""),
          ),
        )
      : "";
    const grid = list.length
      ? table(
          ["Payer", "Received", "Trace", "Claims", "Amount", "Status", "Actions"],
          list.map((e) =>
            row([
              `<b>${esc(e.carrier)}</b><p>${esc(e.advice.payee || "")}</p>`,
              esc(e.received_on),
              esc(e.reference),
              e.advice.claims.length,
              money(e.advice.deposit_cents),
              badge(e.status),
              actions(
                canWrite() && e.status === "unposted"
                  ? b("Match claims", `era-match:${e.id}`, "")
                  : "",
                b("Details", `era-detail:${e.id}`),
                b("Export", `era-export:${e.id}`),
                canWrite() && e.status === "unposted" ? b("Dismiss", `era-dismiss:${e.id}`) : "",
              ),
            ]),
          ),
        )
      : `<div class="body">${notice("No matching electronic advice. Import a fictional 835 transaction to start.")}</div>`;
    return `<div class="era-center">${toolbar("Electronic remittances", "Review fictional 835 payment files. Importing a file leaves the ledger unchanged.", actions(b("Refresh", "refresh"), canWrite() ? b("Import 835", "era-import", "") : ""))}
 ${preview}${totals}${panel(
   "Payment files",
   grid,
   select(
     "era_status",
     "Status",
     [
       ["unposted", "Unposted"],
       ["posted", "Posted"],
       ["dismissed", "Dismissed"],
       ["", "All files"],
     ],
     filterKey,
   ),
 )}
 ${notice("One test-mode 5010 transaction per file. For professional services, include the original payer ID, billing NPI, claim and service controls, modifiers and units. Use manual review for reversals, provider adjustments, multi-day claims and other unsupported formats.")}</div>`;
  }
  section("Claims", "Claim worklist", "Electronic advice", draw, () =>
    role("admin", "billing", "read_only"),
  );
  document.addEventListener("change", (e) => {
    if (e.target.name === "era_status") {
      filterKey = e.target.value;
      render();
    }
  });
  action("era-import", () => {
    const epoch = window.enamelSessionEpoch;
    dialog(
      "Import payment advice",
      note(
        "Choose a fictional 835 file or paste a single ST*835 transaction. The original file and banking fields are not saved. The normalized payer, member, service and adjustment details are retained.",
      ) +
        `<label class="wide">Payment file<input id="era-file" type="file" accept=".835,.edi,.txt"></label>` +
        field("contents", "Or paste transaction", "textarea", "", "rows=6 maxlength=1000000") +
        confirm("I verified that the file contains only fictional demo data."),
      async (d) => {
        const file = $("#era-file").files?.[0];
        if (!!file === !!d.contents?.trim()) throw Error("Choose either a file or pasted data.");
        if (file && file.size > 1000000) throw Error("Select a file of 1 MB or less.");
        const content = file ? await file.text() : d.contents;
        if (epoch !== window.enamelSessionEpoch)
          throw Error("Your session changed. Start the import again.");
        await api("era/import", { content, confirm: !!d.confirm });
        filterKey = "unposted";
        review = null;
      },
      "Import for review",
      true,
    );
  });
  action("era-clear", () => {
    review = null;
    render();
  });
  action("era-detail", (id) => {
    const item = get(collection, id);
    paper(
      "Electronic advice",
      `<article><h2>Payment advice · ${esc(item.reference)}</h2>${evidence(item.advice)}${item.review ? `<h3>Posted remittance #${item.remittance_id}</h3>${window.enamelReceiptTable(item.review)}` : ""}${events(item)}</article>`,
    );
  });
  action("era-export", async (id) => download(`advice-${id}`, get(collection, id)));
  action("era-dismiss", (id) => {
    const item = get(collection, id);
    dialog(
      "Dismiss unposted file",
      note(
        `${item.carrier} · ${item.reference}. The import and your reason will remain in history.`,
      ) + field("note", "Dismissal reason", "textarea", "", "required maxlength=800"),
      async (d) => api(path(id, "dismiss"), { revision: item.revision, note: d.note }),
      "Dismiss import",
    );
  });
  function serviceChoices(q, match, index, prior) {
    if (!match) return notice("Select a matching patient claim to review the services.");
    const inputs = q.lines
      .map((l, j) => {
        const options = match.options[j];
        const initial =
          prior?.procedure_ids[j] || (options.length === 1 ? options[0].procedure_id : "");
        const selectService = select(
          `line_${index}_${j}`,
          `Procedure for line ${j + 1}`,
          [
            ["", "Select procedure"],
            ...options.map((p) => [
              p.procedure_id,
              `#${p.procedure_id} · ${p.description} ${p.tooth || ""} ${p.surfaces || ""}`,
            ]),
          ],
          initial,
          "required",
        );
        return `<div class="era-line"><div><b>${esc(window.enamelProfessional.paymentLabel(l))} · ${money(l.fee_cents)}</b><p>Paid ${money(l.payment_cents)}</p><small>${reason(l)}</small></div>${selectService}</div>`;
      })
      .join("");
    return (
      inputs +
      (match.certain
        ? ""
        : check(
            `manual_${index}`,
            "I verified the patient, reference and individual service matches.",
            "required",
          ))
    );
  }
  action("era-match", async (id) => {
    const epoch = window.enamelSessionEpoch,
      gen = generation,
      item = get(collection, id);
    const res = await fetch("/api/" + path(id, "matches"));
    if (!res.ok) throw await responseError(res);
    const m = await res.json();
    if (gen !== generation || epoch !== window.enamelSessionEpoch || !$(".era-center")) return;
    const a = item.advice;
    const previous = review?.id === item.id ? review.plan : null;
    const blocked = m.rows.some((r) => !r.candidates.length);
    const forms = m.rows
      .map((r, i) => {
        const q = a.claims[i];
        const candidates = r.candidates;
        const prior = previous?.assignments?.[i];
        const choice =
          candidates.find((c) => c.claim_id === prior?.claim_id) ||
          (candidates.length === 1 && candidates[0].certain ? candidates[0] : null);
        const picker = candidates.length
          ? select(
              `claim_${i}`,
              `Match claim ${i + 1}`,
              [
                ["", "Select matching claim"],
                ...candidates.map((c) => [c.claim_id, `#${c.claim_id} · ${c.name} · ${c.member}`]),
              ],
              choice?.claim_id || "",
              "required",
            ) + `<div id="era-lines-${i}">${serviceChoices(q, choice, i, prior)}</div>`
          : notice(
              "No eligible submitted claim. Check payer, billing provider, control, member, date, codes, units, modifiers and fees. Review the file manually.",
            );
        return `<section class="wide era-claim"><b>${esc(q.patient || "Patient not listed")} · ${esc(q.control)} · ${money(q.fee_cents)}</b>
 <p>${esc(q.member_id || "No member ID")} · ${esc(q.service_date)} · ${q.status === "4" ? "Denial" : `Paid ${money(q.payment_cents)}`}</p>${picker}</section>`;
      })
      .join("");
    dialog(
      "Match claim services",
      note(
        `${a.carrier} · ${a.reference} · ${a.received_on} · ${money(a.deposit_cents)}. Compare the payer controls, member IDs and every service before posting.`,
      ) +
        forms +
        (blocked
          ? note("All claims must match before the deposit can be posted.")
          : `<div class="wide">${check("adjust", "Post CO 45 amounts as ledger adjustments", previous?.post_writeoffs ? "checked" : "")}</div>` +
            note(
              "Other adjustment codes stay in the advice for review. PR 1 is recorded as a deductible. No ledger entries are made during preview.",
            )),
      async (d) => {
        if (blocked) return { skipReload: true };
        const assignments = m.rows.map((r, i) => {
          const candidate = r.candidates.find((c) => c.claim_id === Number(d[`claim_${i}`]));
          if (!candidate) throw Error("Select a claim for each response.");
          return {
            claim_id: candidate.claim_id,
            control: r.control,
            patient_id: candidate.patient_id,
            manual_review: !!d[`manual_${i}`],
            procedure_ids: candidate.options.map((_, j) => +d[`line_${i}_${j}`]),
          };
        });
        const plan = { revision: m.revision, assignments, post_writeoffs: !!d.adjust };
        const data = await api(path(id, "preview"), plan);
        if (epoch === window.enamelSessionEpoch && gen === generation && $(".era-center")) {
          review = { id: item.id, plan, data };
          render();
          window.scrollTo(0, 0);
        }
        return { skipReload: true };
      },
      blocked ? "Close" : "Preview remittance",
      true,
    );
    if (blocked) {
      $("#fields")
        .querySelectorAll("input,select")
        .forEach((el) => {
          el.disabled = true;
        });
      return;
    }
    m.rows.forEach((row, i) => {
      $("#fields [name=claim_" + i + "]")?.addEventListener("change", (e) => {
        const selected = row.candidates.find((c) => c.claim_id === Number(e.target.value));
        $(`#era-lines-${i}`).innerHTML = serviceChoices(a.claims[i], selected, i);
      });
    });
  });
  action("era-post", () => {
    const { id, data, plan } = review;
    dialog(
      "Post reviewed remittance",
      note(
        `${data.carrier} · ${data.reference} · ${money(data.deposit_cents)} received. ${money(data.adjustment_cents)} in adjustments. Posted ledger entries are permanent.`,
      ) + confirm("I verified the deposit and reviewed all claim allocations."),
      async (d) => {
        await api(path(id, "post"), { review: data, plan, confirm: !!d.confirm });
        filterKey = "posted";
        review = null;
      },
      "Post remittance",
    );
  });
})();

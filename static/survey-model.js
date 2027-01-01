"use strict";
const surveyModel = (() => {
  const kinds = {
    rating: "Satisfaction · 1–5",
    recommend: "Recommend · 0–10",
    yes_no: "Yes or no",
    choice: "Choose one",
    multiple: "Select several",
    comment: "Comment",
  };
  const modes = {
    visit: "Linked to a completed visit",
    unlinked: "Aggregate only · no chart link",
  };
  const options = (q) =>
    q.kind === "yes_no"
      ? ["No", "Yes"]
      : q.kind === "rating"
        ? ["1", "2", "3", "4", "5"]
        : q.kind === "recommend"
          ? Array.from({ length: 11 }, (_, i) => String(i))
          : q.options || [];
  const display = (q, a) =>
    a === null
      ? "Skipped"
      : q.kind === "comment"
        ? a
        : q.kind === "rating" || q.kind === "recommend"
          ? String(a)
          : []
              .concat(a)
              .map((i) => options(q)[i])
              .join(", ");
  const html = (x) =>
    String(x ?? "").replace(
      /[<>"'&]/g,
      (c) => ({ "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;", "&": "&amp;" })[c],
    );
  function fields(form, disabled = false) {
    return form.questions
      .map((q, i) => {
        const name = "ans_" + i,
          attr = q.required ? "required" : "";
        const range = ["rating", "recommend"].includes(q.kind);
        const input =
          q.kind === "comment"
            ? `<textarea name="${name}" rows="4" maxlength="1500" aria-label="${html(q.prompt)}" ${attr}></textarea>`
            : `<div class="sv-answers ${range ? "sv-rating" : ""} ${q.kind === "recommend" ? "sv-scale" : ""}">${options(
                q,
              )
                .map((title, k) => {
                  const multi = q.kind === "multiple";
                  return `<label><input type="${multi ? "checkbox" : "radio"}" name="${name}" value="${k + (q.kind === "rating" ? 1 : 0)}" ${!multi ? attr : ""}><span>${html(title)}</span></label>`;
                })
                .join("")}</div>`;
        const hint =
          q.kind === "multiple"
            ? "Select all that apply."
            : q.kind === "rating"
              ? "1 · Very dissatisfied  —  5 · Very satisfied"
              : q.kind === "recommend"
                ? "0 · Not at all likely  —  10 · Extremely likely"
                : "";
        return `<fieldset class="sv-question" ${disabled ? "disabled" : ""}><legend>${i + 1}. ${html(q.prompt)} <small>${q.required ? "Required" : "Optional"}</small></legend>${hint ? `<p>${hint}</p>` : ""}${input}${!q.required && !disabled && !["comment", "multiple"].includes(q.kind) ? '<button class="sv-clear secondary" type="button">Clear selection</button>' : ""}</fieldset>`;
      })
      .join("");
  }
  function extract(form, data) {
    const values = form.questions.map((q, i) => {
      const input = data.getAll("ans_" + i);
      const value =
        q.kind === "comment"
          ? (input[0] || "").trim() || null
          : input.length
            ? q.kind === "multiple"
              ? input.map(Number)
              : Number(input[0])
            : null;
      if (value === null && q.required) throw Error(`Please answer question ${i + 1}.`);
      return value;
    });
    if (values.every((x) => x === null))
      throw Error("Answer at least one question or end the survey.");
    return values;
  }
  function analyze(form, entries, tally) {
    const rows = form.questions.map((q, i) => {
      const record = tally?.questions[i];
      const counts = record ? record.counts.slice() : options(q).map(() => 0);
      let answered = record?.answered || 0;
      const comments = [];
      for (const r of entries) {
        const a = r.answers[i];
        if (a === null) continue;
        answered++;
        if (q.kind === "comment") comments.push(a);
        else for (const value of [].concat(a)) counts[value - Number(q.kind === "rating")]++;
      }
      const r = { q, counts, comments, answered };
      if (q.kind === "rating") r.satisfied = counts[3] + counts[4];
      if (q.kind === "recommend") {
        r.promoters = counts[9] + counts[10];
        r.passives = counts[7] + counts[8];
        r.detractors = answered - r.promoters - r.passives;
      }
      return r;
    });
    const rated = rows.filter((r) => r.q.kind === "rating");
    const nps = rows.find((r) => r.q.kind === "recommend");
    const count = rated.reduce((t, r) => t + r.answered, 0);
    return {
      rows,
      total: (tally?.total || 0) + entries.length,
      ratings: count,
      recommendations: nps?.answered || 0,
      satisfaction: count ? (100 * rated.reduce((t, r) => t + r.satisfied, 0)) / count : null,
      nps: nps?.answered ? (100 * (nps.promoters - nps.detractors)) / nps.answered : null,
    };
  }
  return { kinds, modes, options, display, html, fields, extract, analyze };
})();
if (typeof module !== "undefined") module.exports = surveyModel;

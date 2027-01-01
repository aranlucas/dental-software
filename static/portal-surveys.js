"use strict";
(() => {
  const { html, fields, extract } = surveyModel;
  function panel(s, button, actions) {
    if (!s) return "";
    const list = s.entries
      .map(
        (
          i,
        ) => `<div class="visit"><h3>${html(i.name)}</h3><p>Visit · ${html(i.date)} · Open until ${html(new Date(i.expires * 1000).toLocaleString())}</p>
   ${actions(button("Take survey", "survey-open:" + i.key, true), button("Decline survey", "survey-decline:" + i.key))}</div>`,
      )
      .join("");
    const prefs =
      s.status === "stopped"
        ? "Survey requests are stopped. Ask the practice to change your choice."
        : s.status === "manual"
          ? "Only in-person survey passes are enabled."
          : "You opted in to visit surveys. Participation is optional.";
    return `<section><h2>Visit surveys</h2><p>${prefs}</p>${list}${s.status === "stopped" ? "" : actions(button("Stop survey requests", "survey-stop"))}</section>`;
  }
  function action(key, id, s, ask, save) {
    if (!s) return;
    if (key === "survey-stop") {
      return ask(
        "Stop survey requests",
        "<p>This ends pending visit invitations and linked survey passes. It leaves your appointments, reminders and previous responses unchanged.</p>",
        "Stop requests",
        () =>
          save({ action: "stop_surveys", key: s.key, confirm: true }, "Survey requests stopped."),
      );
    }
    const f = s.entries.find((x) => x.key === id);
    if (!f) return;
    if (key === "survey-decline")
      return ask(
        "Decline this survey",
        `<p>${html(f.name)} · ${html(f.date)}</p><p>This will close this survey for the visit. No answers will be recorded.</p>`,
        "Decline this survey",
        () => save({ action: "decline_survey", key: f.key, confirm: true }, "Survey declined."),
      );
    if (key === "survey-open") {
      ask(
        f.name,
        `<p class="sv-intro">${html(f.intro)}</p><div class="sv-disclosure">Optional survey for ${html(f.date)}. Your answers are linked to this visit and visible to practice administrators. Use fictional information. Leave clinical and payment details out of comments.</div>
    ${fields(f)}<label class="check"><input name="followup" type="checkbox">I would like the practice to follow up.</label>
    <label class="check"><input type="checkbox" name="confirm" required>I checked the visit and my answers.</label>`,
        "Submit feedback",
        (d) =>
          save(
            {
              action: "answer_survey",
              key: f.key,
              answers: extract(f, new FormData(document.querySelector("#details"))),
              followup: !!d.followup,
              confirm: !!d.confirm,
            },
            "Thank you. Your feedback was recorded.",
          ),
      );
    }
  }
  document.addEventListener("click", (e) => {
    const b = e.target.closest("#details .sv-clear");
    if (!b) return;
    b.closest("fieldset")
      .querySelectorAll('input[type="radio"]')
      .forEach((n) => (n.checked = false));
  });
  window.enamelPortalSurveys = { panel, action };
})();

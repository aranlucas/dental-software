"use strict";
async function returningIntake(page, { api }) {
  const template = await api("form-templates/create", {
    title: "Welcome back",
    kind: "intake",
    body: "Please check your current information.",
    fields: [
      {
        type: "select",
        key: "contact",
        label: "How should we get in touch?",
        required: true,
        options: ["Phone", "In person"],
      },
      {
        type: "text",
        key: "timing",
        label: "Best time",
        required: false,
        show_if: { field: "contact", values: ["Phone"] },
      },
      { type: "checkbox", key: "late", label: "Evening calls", required: false },
      { type: "text", key: "questions", label: "Questions or concerns", required: false },
      {
        type: "checkbox",
        key: "review",
        label: "I reviewed the information above",
        required: true,
      },
      {
        type: "text",
        key: "initials",
        label: "Initials",
        required: false,
        show_if: { field: "review", values: [true] },
      },
    ],
  });
  const blank = () => api("patient-forms/create", { patient_id: 1, template_id: template.id });
  const original = await blank();
  const saved = await api(
    `patient-forms/${original.id}`,
    {
      revision: original.revision,
      answers: {
        contact: "Phone",
        timing: "Morning\n8–10 am",
        late: false,
        questions: "Ask <only me>",
        review: true,
        initials: "AR",
      },
    },
    "PUT",
  );
  const prior = await api(`patient-forms/${original.id}/finalize`, {
    revision: saved.revision,
    signer_role: "patient",
    signer_name: "Original Signer",
    signature_method: "typed",
    acknowledged: true,
    strokes: [],
  });
  const target = await blank();
  await page.evaluate(() => load());
  const correct = () =>
    api(`patient-forms/${prior.id}/correct`, {
      revision: prior.revision,
      reason: "Record recently reported changes",
    });
  return { prior, target, correct };
}
module.exports = { returningIntake };

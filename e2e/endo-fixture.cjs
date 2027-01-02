async function endoCase(practice, page, tooth = "14") {
  const { api } = practice;
  const [started, last, today] = await page.evaluate(() =>
    [-3, -1, 0].map((i) => dayOffset(localDate(), i)),
  );
  const base = {
    patient_id: 1,
    tooth,
    provider: "Dr. Morgan",
    series_ids: [],
    plan: "Discuss findings",
    confirm: true,
  };
  const exam = await api("endo/record", {
    ...base,
    action: "assessment",
    revision: 0,
    stage: "planned",
    service_date: started,
    request_id: `case-${tooth}-assessment-1`,
    assessment: {
      complaint: "Fictional sensitivity",
      pulpal: "Fictional observation",
      apical: "Example assessment",
      tests: [{ tooth, bite: "Recorded response" }],
    },
  });
  const request = {
    ...base,
    case_id: exam.case_id,
    service_date: last,
    revision: 1,
    action: "treatment",
    stage: "treating",
    request_id: `case-${tooth}-treatment-1`,
    treatment: {
      procedure: "Canal visit example",
      approach: "initial",
      canals: [
        {
          name: "MB1",
          status: "measured",
          working_length: "20.25",
          reference: "Example cusp",
          working_method: "Device A",
          length_file: "File A",
        },
        { name: "DB", status: "located", notes: "Located" },
      ],
    },
  };
  return { started, last, today, base, exam, request };
}
module.exports = { endoCase };

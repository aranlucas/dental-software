"use strict";
const sheetData = async ({ api }, page, provided = {}) => {
  const add = (details) =>
    api("instruments/directory", {
      details,
      previous_id: null,
      archived: false,
      reason: "Records",
      request_id: "instrument-setup-" + details.code,
      confirm: true,
    });
  const device = await add({
    kind: "device",
    name: "Office unit",
    code: "D1",
    serial: "S-0001",
    site_id: null,
  });
  const program = await add({
    kind: "program",
    name: "Instrument log",
    code: "TYPE1",
    test: false,
  });
  const item = await add({ kind: "item", name: "Mirror", code: "MIR" });
  const pack = await add({
    kind: "pack",
    name: "Exam kit",
    code: "EX",
    contents: [{ item_id: item.id, quantity: 1 }],
  });
  const dates = await page.evaluate(() => ({
    past: dayOffset(localDate(), -2),
    today: localDate(),
    later: dayOffset(localDate(), 10),
  }));
  const load = await api("instruments/load", {
    device_id: device.id,
    program_id: program.id,
    reference: "LOAD-101",
    ran_at: dates.past + "T08:45",
    operator: "Fictional operator",
    note: "A private record",
    confirm: true,
    request_id: "instrument-load-first",
    packs: [
      { pack_id: pack.id, quantity: 2, codes: ["EXAM-42", "SCAN-ME-04"], expires: dates.later },
      { pack_id: pack.id, quantity: 1, codes: ["EXPIRED"], expires: dates.past },
    ],
    ...provided,
  });
  const decide = (status, previous_id) =>
    api("instruments/decision", {
      load_id: load.id,
      status,
      previous_id,
      note: "Demonstration",
      reference: "Fictional report",
      request_id: `unit-decision-${status}-${previous_id}`,
      confirm: true,
    });
  const release = await decide("released", null);
  await page.evaluate(() => load());
  return { load, release, decide, dates };
};
module.exports = { sheetData };

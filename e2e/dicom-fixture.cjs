"use strict";
// A fictional Part 10 test object. Only a synthetic stepped grayscale gradient.
const word = (n) => {
  const b = Buffer.alloc(2);
  b.writeUInt16LE(n);
  return b;
};
const long = (n) => {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
};
const item = (g, e, vr, value) => {
  let bytes = Buffer.isBuffer(value)
    ? value
    : typeof value === "string"
      ? Buffer.from(value)
      : word(value);
  if (bytes.length % 2) bytes = Buffer.concat([bytes, Buffer.from([vr === "UI" ? 0 : 32])]);
  const length = ["OB", "OW"].includes(vr)
    ? Buffer.concat([word(0), long(bytes.length)])
    : word(bytes.length);
  return Buffer.concat([word(g), word(e), Buffer.from(vr), length, bytes]);
};
function dicom({
  name = "Rivera^Alex",
  date = "20240817",
  dob = "19900412",
  id = "001-DEMO",
  uid = 11,
  study = 3,
  series = 1,
  center = 2048,
  width = 4096,
  shade = 0,
} = {}) {
  const sop = "1.2.840.10008.5.1.4.1.1.1.3",
    instance = `2.25.1.${uid}`;
  const header = Buffer.concat([
    item(2, 1, "OB", Buffer.from([0, 1])),
    item(2, 2, "UI", sop),
    item(2, 3, "UI", instance),
    item(2, 16, "UI", "1.2.840.10008.1.2.1"),
    item(2, 18, "UI", "2.25.8.1"),
  ]);
  const x = 320,
    y = 224,
    pixels = Buffer.alloc(2 * x * y);
  for (let j = 0; j < y; j++)
    for (let i = 0; i < x; i++) {
      const value = Math.min(
        4095,
        Math.floor(i / 32) * 420 + (j > 100 && j < 124 ? 290 : 0) + shade,
      );
      pixels.writeUInt16LE(value, 2 * (j * x + i));
    }
  return Buffer.concat([
    Buffer.alloc(128),
    Buffer.from("DICM"),
    item(2, 0, "UL", long(header.length)),
    header,
    item(8, 0x16, "UI", sop),
    item(8, 0x18, "UI", instance),
    item(8, 0x20, "DA", date),
    item(8, 0x60, "CS", "IO"),
    item(8, 0x68, "CS", "FOR PRESENTATION"),
    item(0x10, 0x10, "PN", name),
    item(0x10, 0x20, "LO", id),
    item(0x10, 0x30, "DA", dob),
    item(0x20, 13, "UI", `2.25.3.${study}`),
    item(0x20, 14, "UI", `2.25.4.${series}`),
    item(0x28, 2, "US", 1),
    item(0x28, 4, "CS", "MONOCHROME2"),
    item(0x28, 16, "US", y),
    item(0x28, 17, "US", x),
    item(0x28, 0x100, "US", 16),
    item(0x28, 0x101, "US", 12),
    item(0x28, 0x102, "US", 11),
    item(0x28, 0x103, "US", 0),
    item(0x28, 0x1050, "DS", String(center)),
    item(0x28, 0x1051, "DS", String(width)),
    item(0x28, 0x1052, "DS", "0"),
    item(0x28, 0x1053, "DS", "1"),
    item(0x2050, 0x20, "CS", "IDENTITY"),
    item(0x7fe0, 0x10, "OW", pixels),
  ]);
}
const file = (options) => ({
  name: `ramp-${options?.uid || 11}.dcm`,
  mimeType: "application/dicom",
  buffer: dicom(options),
});
async function store(api, options, label) {
  const body = { patient_id: 1, content_base64: dicom(options).toString("base64") };
  const result = await api("dicom/preview", body);
  return api("dicom/import", {
    ...body,
    label,
    service_date: result.image.image_date,
    digest: result.digest,
    confirm: true,
    request_id: "demo-dicom-upload-" + result.image.instance_uid,
  });
}
module.exports = { dicom, file, store };

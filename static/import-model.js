"use strict";
const migrationModel = (() => {
  function parse(content, limit = 500) {
    if (!Number.isInteger(limit) || limit < 1 || limit > 2000)
      throw Error("Choose a row limit from 1 to 2,000.");
    if (typeof content !== "string" || content.length > 1500000 || content.includes("\0"))
      throw Error("Use a text file of at most 1.5 MB.");
    const text = content.replace(/^\uFEFF/, "");
    const separator = text.split(/\r?\n/, 1)[0].includes("\t") ? "\t" : ",";
    let row = [],
      value = "",
      quoted = false,
      closed = false,
      line = 1;
    const lines = [];
    function cell() {
      if (value.length > 10000 || row.length >= 100)
        throw Error(`Row ${line} has a long value or more than 100 columns.`);
      row.push(value);
      value = "";
      closed = false;
    }
    function finish() {
      cell();
      if (row.some((x) => x.trim())) lines.push(row);
      row = [];
      line++;
      if (lines.length > limit + 1) throw Error("Use up to " + limit + " data rows per file.");
    }
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (quoted) {
        if (c !== '"') {
          value += c;
          continue;
        }
        if (text[i + 1] === '"') {
          value += '"';
          i++;
          continue;
        }
        quoted = false;
        closed = true;
        continue;
      }
      if (c === separator) {
        cell();
        continue;
      }
      if (c === "\n" || c === "\r") {
        if (c === "\r" && text[i + 1] === "\n") i++;
        finish();
        continue;
      }
      if (closed) throw Error(`Unexpected text after a quote in row ${line}.`);
      if (c === '"') {
        if (value) throw Error(`Unexpected quote in row ${line}.`);
        quoted = true;
        continue;
      }
      value += c;
    }
    if (quoted) throw Error(`Unfinished quoted field on row ${line}.`);
    if (closed || row.length || value) finish();
    if (lines.length < 2) throw Error("Include column headers and at least one data row.");
    const headers = lines.shift().map((x) => x.trim());
    if (
      headers.some((x) => !x) ||
      new Set(headers.map((x) => x.toLowerCase())).size !== headers.length
    )
      throw Error("Use a unique, nonempty name for every column.");
    const irregular = lines.findIndex((line) => line.length !== headers.length);
    if (irregular !== -1) throw Error(`Row ${irregular + 2} has the wrong number of columns.`);
    if (headers.at(-1) === "__enamel_literals_v1") {
      headers.pop();
      if (!headers.length) throw Error("No conversion columns found.");
      for (const [i, row] of lines.entries()) {
        const label = row.pop();
        if (!/^v1:(?:\d+(?:\|\d+)*)?$/.test(label))
          throw Error("Invalid conversion marker on row " + (i + 2) + ".");
        if (label === "v1:") continue;
        for (const index of label.slice(3).split("|").map(Number)) {
          if (!row[index]?.startsWith("'") || !/^\s*[+@=＋－＠＝-]/u.test(row[index].slice(1)))
            throw Error("Invalid literal field on row " + (i + 2) + ".");
          row[index] = row[index].slice(1);
        }
      }
    }
    return { headers, lines };
  }
  const fields = {
    external_id: "Source patient ID",
    guarantor_id: "Source guarantor ID",
    name: "Full name",
    first_name: "First name",
    last_name: "Last name",
    preferred_name: "Preferred name",
    dob: "Date of birth",
    phone: "Phone",
    home_phone: "Home phone",
    mobile_phone: "Mobile phone",
    work_phone: "Work phone",
    email: "Email",
    address: "Street",
    address2: "Address line 2",
    city: "City",
    region: "State / region",
    postal_code: "Postal code",
    language: "Language",
    contact_preference: "Contact preference",
    recall_preference: "Recall preference",
    primary_provider: "Primary provider",
    secondary_provider: "Secondary provider",
    status: "Patient status",
  };
  const aliases = {
    source_patient_id: "external_id",
    patient_number: "external_id",
    patient_id: "external_id",
    chart_number: "external_id",
    chart_no: "external_id",
    patnum: "external_id",
    guarantor: "guarantor_id",
    source_guarantor_id: "guarantor_id",
    guarantor_number: "guarantor_id",
    full_name: "name",
    fname: "first_name",
    lname: "last_name",
    first: "first_name",
    last: "last_name",
    birthdate: "dob",
    date_of_birth: "dob",
    mobile: "mobile_phone",
    cell: "mobile_phone",
    cell_phone: "mobile_phone",
    street: "address",
    address_2: "address2",
    zip: "postal_code",
    zip_code: "postal_code",
    state: "region",
    patient_status: "status",
  };
  function match(header) {
    const key = header
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_|_$/g, "");
    if (Object.hasOwn(fields, key)) return key;
    return Object.hasOwn(aliases, key) ? aliases[key] : "";
  }
  function rows(data, mapping) {
    const used = mapping.filter(Boolean);
    if (new Set(used).size !== used.length) throw Error("Map each destination only once.");
    if (
      !used.includes("external_id") ||
      !(used.includes("name") || (used.includes("first_name") && used.includes("last_name")))
    )
      throw Error("Map the source patient ID and either the full name or first and last names.");
    if (used.some((k) => !Object.hasOwn(fields, k))) throw Error("Unsupported destination.");
    return data.lines.map((line) =>
      Object.fromEntries(mapping.flatMap((key, i) => (key ? [[key, line[i].trim()]] : []))),
    );
  }
  return Object.freeze({ parse, match, fields: Object.freeze(fields), rows });
})();
if (typeof module !== "undefined") module.exports = migrationModel;

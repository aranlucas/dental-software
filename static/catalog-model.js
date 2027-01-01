"use strict";
const catalogModel = (() => {
  const fields = Object.freeze({
    code: "Procedure code",
    description: "Description",
    category: "Category",
    medical_code: "Medical mapping",
    time_pattern: "Timing pattern",
    is_hygiene: "Hygiene",
    active: "Active",
  });
  const aliases = {
    procedure_code: "code",
    proc_code: "code",
    name: "description",
    procedure_name: "description",
    proc_description: "description",
    category_name: "category",
    medical: "medical_code",
    medical_mapping: "medical_code",
    pattern: "time_pattern",
    timing: "time_pattern",
    hygiene: "is_hygiene",
    status: "active",
  };
  function match(label) {
    const key = label
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_|_$/g, "");
    return Object.hasOwn(fields, key) ? key : Object.hasOwn(aliases, key) ? aliases[key] : "";
  }
  function bool(value, key) {
    const v = value.toLowerCase();
    if (["1", "yes", "true", "y"].includes(v) || (key === "active" && v === "active")) return true;
    if (["0", "no", "false", "n"].includes(v) || (key === "active" && v === "inactive"))
      return false;
    throw Error(`Use yes or no for ${fields[key].toLowerCase()}.`);
  }
  function convert(data, columns, clear = false) {
    const mapped = columns.filter(Boolean);
    if (new Set(mapped).size !== mapped.length || mapped.some((k) => !Object.hasOwn(fields, k)))
      throw Error("Map a destination only once.");
    if (!mapped.includes("code") || mapped.length < 2)
      throw Error("Choose a procedure code column and at least one other field.");
    const rows = [],
      errors = [],
      seen = new Map();
    for (const [i, line] of data.lines.entries()) {
      const record = {};
      const code = line[columns.indexOf("code")].trim().toUpperCase();
      try {
        if (!/^[A-Z0-9.-]{1,24}$/.test(code))
          throw Error("Check the code. Use letters, numbers, dots or hyphens.");
        if (seen.has(code)) throw Error(`Code also appears in row ${seen.get(code)}.`);
        seen.set(code, i + 2);
        record.code = code;
        for (const [j, key] of columns.entries()) {
          if (!key || key === "code") continue;
          const s = line[j].trim();
          if (!s && (!clear || !["category", "medical_code", "time_pattern"].includes(key)))
            continue;
          if (key === "active" || key === "is_hygiene") record[key] = bool(s, key);
          else if (key === "time_pattern") {
            if (!/^[xX/]{0,288}$/.test(s)) throw Error("Timing accepts up to 288 X and / symbols.");
            record[key] = s.toUpperCase();
          } else if (key === "medical_code") {
            if (!/^[a-zA-Z0-9.-]{0,24}$/.test(s)) throw Error("Check the medical mapping.");
            record[key] = s.toUpperCase();
          } else record[key] = s;
        }
        rows.push(record);
      } catch (e) {
        errors.push({ line: i + 2, code, message: e.message });
      }
    }
    return { rows, errors };
  }
  const csv = (list) => [
    Object.keys(fields).concat("__enamel_literals_v1"),
    ...list.map((item) => {
      const cells = Object.keys(fields).map((k) => item[k] ?? (k === "is_hygiene" ? false : ""));
      const protectedColumns = cells.flatMap((x, i) =>
        typeof x === "string" && /^\s*[=+\-@]/.test(x) ? [i] : [],
      );
      return [...cells, "v1:" + protectedColumns.join("|")];
    }),
  ];
  function matches(item, f) {
    const q = f.q.trim().toLowerCase().split(/\s+/),
      haystack = [item.code, item.description, item.medical_code, item.category]
        .join(" ")
        .toLowerCase();
    return (
      (f.active === "any" || f.active === String(item.active)) &&
      (f.type === "any" || f.type === String(!!item.is_hygiene)) &&
      (f.category === "*" || f.category === (item.category || "")) &&
      q.every((word) => haystack.includes(word))
    );
  }
  function priceMap(v, day, provider, clinic) {
    const result = new Map();
    if (!v) return result;
    for (const f of v.fees) {
      if ((f.provider_id || 0) !== provider || (f.clinic_id || 0) !== clinic) continue;
      if (f.effective_from <= day && (!f.effective_through || f.effective_through >= day))
        result.set(f.code, f.cents);
    }
    return result;
  }
  return Object.freeze({ match, convert, csv, matches, priceMap, fields });
})();
if (typeof module !== "undefined") module.exports = catalogModel;

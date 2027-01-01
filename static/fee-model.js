"use strict";
const feeModel = (() => {
  const fields = {
    code: "Procedure code",
    dollars: "Fee in dollars",
    cents: "Fee in cents",
    effective_from: "Effective from",
    effective_through: "Effective through",
    provider: "Provider name or #ID",
    clinic: "Pricing clinic name or #ID",
  };
  const aliases = {
    procedure: "code",
    procedure_code: "code",
    ada_procedure_code: "code",
    ada_code: "code",
    proc_code: "code",
    fee: "dollars",
    price: "dollars",
    allowed_fee: "dollars",
    fee_dollars: "dollars",
    amount: "dollars",
    fee_cents: "cents",
    start: "effective_from",
    from: "effective_from",
    start_date: "effective_from",
    end: "effective_through",
    end_date: "effective_through",
    through: "effective_through",
    provider_id: "provider",
    clinic_id: "clinic",
    provider_name: "provider",
    clinic_name: "clinic",
  };
  function match(header) {
    const key = header
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_|_$/g, "");
    return Object.hasOwn(fields, key) ? key : Object.hasOwn(aliases, key) ? aliases[key] : "";
  }
  function units(value, signed = false) {
    const s = String(value).trim();
    if (!/^-?\d{1,9}(?:\.\d{1,2})?$/.test(s) || (!signed && s.startsWith("-")))
      throw Error("Use digits and up to two decimals.");
    const [whole, fraction = ""] = s.replace(/^-/, "").split(".");
    return (s[0] === "-" ? -1 : 1) * (Number(whole) * 100 + Number(fraction.padEnd(2, "0")));
  }
  function amount(item) {
    if (item.cents !== undefined) {
      if (!/^\d{1,9}$/.test(item.cents)) throw Error("Use whole cents.");
      return Number(item.cents);
    }
    const value = item.dollars.replace(/^\$\s*/, "");
    if (value.includes(",") && !/^\d{1,3}(,\d{3})+(\.\d{1,2})?$/.test(value))
      throw Error("Use commas only for thousands.");
    return units(value.replaceAll(",", ""));
  }
  function resolve(s, list, label) {
    if (!s) return null;
    const found = /^#?\d+$/.test(s)
      ? list.filter((x) => x.id === Number(s.replace("#", "")))
      : list.filter((x) => x.name.trim().toLowerCase() === s.toLowerCase());
    if (found.length !== 1) throw Error(`${label} needs an exact name or #ID.`);
    return found[0].id;
  }
  function validDay(s) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(s)) return false;
    const t = new Date(`${s}T00:00:00Z`);
    return Number.isFinite(t.getTime()) && t.toISOString().slice(0, 10) === s;
  }
  function rows(data, keys, options) {
    const mapped = keys.filter(Boolean);
    if (new Set(mapped).size !== mapped.length || mapped.some((k) => !Object.hasOwn(fields, k)))
      throw Error("Use each destination only once.");
    if (!mapped.includes("code") || mapped.includes("dollars") === mapped.includes("cents"))
      throw Error("Map a procedure code and one price column in dollars or cents.");
    const result = [],
      errors = [],
      omitted = [],
      groups = new Map();
    for (const [i, line] of data.lines.entries()) {
      const n = i + 2,
        cells = Object.fromEntries(keys.flatMap((k, j) => (k ? [[k, line[j].trim()]] : [])));
      try {
        if ((cells.cents ?? cells.dollars) === "" && options.skipBlank) {
          omitted.push({ n, code: cells.code });
          continue;
        }
        const code = cells.code.toUpperCase();
        if (!/^[A-Z0-9.-]{1,24}$/.test(code)) throw Error("Check the procedure code.");
        const cents = amount(cells);
        if (cents > 100000000) throw Error("Price exceeds $1,000,000.");
        const effective_from = cells.effective_from || options.from,
          effective_through = cells.effective_through || options.through || "";
        if (
          !validDay(effective_from) ||
          (effective_through &&
            (!validDay(effective_through) || effective_through < effective_from))
        )
          throw Error("Use valid YYYY-MM-DD dates in order.");
        const row = {
          code,
          cents,
          effective_from,
          effective_through,
          provider_id: resolve(cells.provider, options.providers, "Provider"),
          clinic_id: resolve(cells.clinic, options.clinics, "Pricing clinic"),
        };
        const id = key(row),
          others = groups.get(id) || [];
        const conflict = others.find(
          ([, f]) =>
            (!f.effective_through || f.effective_through >= effective_from) &&
            (!effective_through || effective_through >= f.effective_from),
        );
        if (conflict) throw Error(`Price period overlaps row ${conflict[0]}.`);
        groups.set(id, [...others, [n, row]]);
        result.push(row);
      } catch (e) {
        errors.push({ n, code: cells.code, message: e.message });
      }
    }
    if (!result.length && !errors.length) throw Error("There are no prices to import.");
    return { rows: result, errors, omitted };
  }
  const key = (f) => JSON.stringify([f.code, f.provider_id ?? null, f.clinic_id ?? null]);
  const dayAfter = (s, days = 1) => {
    const d = new Date(`${s}T00:00:00Z`);
    d.setUTCDate(d.getUTCDate() + days);
    return d.toISOString().slice(0, 10);
  };
  const active = (f, d) =>
    f.effective_from <= d && (!f.effective_through || f.effective_through >= d);
  function compare(before, after, day = "") {
    const groups = new Map(),
      result = [];
    for (const [i, fees] of [before, after].entries()) {
      for (const f of fees) {
        const k = key(f);
        if (!groups.has(k)) groups.set(k, [[], []]);
        groups.get(k)[i].push(f);
      }
    }
    const add = (x, y, from, through) => {
      if (!x && !y) return;
      const price = x?.cents ?? null,
        next = y?.cents ?? null;
      result.push({
        ...(x || y),
        effective_from: from,
        effective_through: through,
        price,
        next,
        diff: x && y ? next - price : null,
        change: !x
          ? "Added"
          : !y
            ? "Removed"
            : price === next
              ? "Unchanged"
              : price < next
                ? "Increased"
                : "Decreased",
      });
    };
    for (const [a, b] of groups.values()) {
      if (day) {
        add(
          a.find((f) => active(f, day)),
          b.find((f) => active(f, day)),
          day,
          day,
        );
        continue;
      }
      const cuts = [
        ...new Set(
          [...a, ...b].flatMap((f) =>
            f.effective_through && f.effective_through !== "9999-12-31"
              ? [f.effective_from, dayAfter(f.effective_through)]
              : [f.effective_from],
          ),
        ),
      ].sort();
      for (const [i, d] of cuts.entries()) {
        const x = a.find((f) => active(f, d)),
          y = b.find((f) => active(f, d));
        add(x, y, d, cuts[i + 1] ? dayAfter(cuts[i + 1], -1) : (y || x)?.effective_through || "");
      }
    }
    return result.sort(
      (a, b) =>
        a.code.localeCompare(b.code) ||
        (a.provider_id || 0) - (b.provider_id || 0) ||
        (a.clinic_id || 0) - (b.clinic_id || 0) ||
        a.effective_from.localeCompare(b.effective_from),
    );
  }
  function csv(fees) {
    return [
      [
        "code",
        "dollars",
        "effective_from",
        "effective_through",
        "provider_id",
        "clinic_id",
        "__enamel_literals_v1",
      ],
      ...fees.map((f) => [
        f.code,
        (f.cents / 100).toFixed(2),
        f.effective_from,
        f.effective_through,
        f.provider_id ? `#${f.provider_id}` : "",
        f.clinic_id ? `#${f.clinic_id}` : "",
        f.code.startsWith("-") ? "v1:0" : "v1:",
      ]),
    ];
  }
  return Object.freeze({ match, fields: Object.freeze(fields), rows, units, compare, csv });
})();
if (typeof module !== "undefined") module.exports = feeModel;

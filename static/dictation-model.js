"use strict";
const dictationModel = (() => {
  const soap = ["Subjective", "Objective", "Assessment", "Plan"];
  function append(existing, text, short = false) {
    const add = text.trim();
    if (!add) return existing;
    if (short && /[\r\n]/.test(add)) throw Error("Short answers must fit on one line.");
    return existing + (existing ? (short ? " " : "\n") : "") + add;
  }
  function validate(targets, lines) {
    if (targets.length !== lines.length) throw Error("The note fields changed.");
    const writes = [];
    for (const [i, t] of targets.entries()) {
      if (!lines[i].trim()) continue;
      if (/\p{Cc}/u.test(lines[i].replace(/[\r\n\t]/g, "")))
        throw Error("Remove unexpected control characters.");
      const value = append(t.before, lines[i], t.short);
      if (new TextEncoder().encode(value).length > t.limit)
        throw Error(`The combined text for ${t.name} exceeds the ${t.limit}-byte limit.`);
      writes.push({ index: i, value });
    }
    return writes;
  }
  function phrase(targets, lines, index, text) {
    if (typeof text !== "string" || !text.trim() || text.length > 20000 || !targets[index])
      throw Error("Check the current field and phrase length.");
    const said = text.trim(),
      key = said.toLowerCase().replace(/[.!?]$/, "");
    if (key === "stop listening" || key === "pause dictation") return { action: "pause" };
    if (key === "undo phrase") return { action: "undo" };
    if (key === "next section" || key === "previous section") {
      const dest = index + (key.startsWith("next") ? 1 : -1);
      if (!targets[dest]) throw Error("There is no further section in that direction.");
      return { action: "go", index: dest };
    }
    const navigation = /^(?:switch to|section) (.+)$/.exec(key);
    if (navigation) {
      const dest = targets.findIndex((t) => t.command.toLowerCase() === navigation[1]);
      if (dest === -1) throw Error("Unknown section. Select a destination from the list.");
      return { action: "go", index: dest };
    }
    const next = lines.slice();
    const typed = key === "new paragraph" ? "\n" : said;
    if (typed === "\n" && targets[index].short)
      throw Error("Paragraphs require a long text field.");
    const space = typed !== "\n" && next[index].length && !/\s$/.test(next[index]) ? " " : "";
    next[index] += space + typed;
    if (next[index].length > 20000)
      throw Error("Review the current entry before adding more text.");
    validate(targets, next);
    return { action: "text", lines: next, index };
  }
  // Split only explicit headings supplied by the clinician. Never infer a section
  // for text before the first heading or replace the original draft.
  function split(text) {
    if (text.length > 80000) throw Error("The labeled text is too long.");
    const fields = soap.map(() => "");
    let index = -1;
    for (const line of text.replace(/\r\n?/g, "\n").split("\n")) {
      const match = /^\s*(subjective|objective|assessment|plan)\s*:\s*(.*)$/i.exec(line);
      if (match) index = soap.findIndex((label) => label.toLowerCase() === match[1].toLowerCase());
      else if (/^\s*[a-z][a-z ]{0,30}\s*:/i.test(line))
        throw Error("Check the section heading. Use Subjective, Objective, Assessment or Plan.");
      else if (index === -1 && line.trim())
        throw Error("Begin with a full section heading such as Subjective followed by a colon.");
      if (index >= 0) {
        const part = match ? match[2] : line;
        fields[index] += (fields[index] ? "\n" : "") + part;
      }
    }
    if (!fields.some((f) => f.trim())) throw Error("Add text under at least one heading.");
    return fields.map((f) => f.trim());
  }
  return { soap, phrase, validate, split, append };
})();
if (typeof module === "object" && module.exports) module.exports = dictationModel;

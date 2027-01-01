"use strict";
// Schedule values are local wall times. Use UTC arithmetic as a uniform axis
// so DST on the display device cannot shift provider bars or overnight visits.
window.enamelCalendarModel = (() => {
  const stamp = (s) => Date.parse(`${s}Z`),
    delta = (a, b) => (stamp(a) - stamp(b)) / 60000;
  const hhmm = (min) =>
    `${String(Math.floor(min / 60)).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`;
  const shift = (s, min) => new Date(stamp(s) + min * 60000).toISOString().slice(0, 16);
  const midnight = (d) => `${d}T00:00`;
  function slice(a, d) {
    const start = Math.max(0, delta(a.start, midnight(d))),
      end = Math.min(1440, delta(a.end, midnight(d)));
    return start < end ? { a, start, end } : null;
  }
  function days(anchor, week) {
    const first = week ? -((new Date(stamp(midnight(anchor))).getUTCDay() + 6) % 7) : 0;
    return Array.from({ length: week ? 7 : 1 }, (_, i) =>
      shift(midnight(anchor), (first + i) * 1440).slice(0, 10),
    );
  }
  // Allocate separate lanes to simultaneous visits, returning to full width
  // when a connected run of overlapping intervals ends.
  function lanes(items) {
    const ordered = items
      .map((t) => ({ ...t }))
      .sort((a, b) => a.start - b.start || b.end - a.end || a.a.id - b.a.id);
    let group = [],
      until = [],
      end = -1;
    function close() {
      for (const item of group) item.total = until.length;
      group = [];
      until = [];
    }
    for (const item of ordered) {
      if (item.start >= end) close();
      let column = until.findIndex((n) => n <= item.start);
      if (column === -1) column = until.length;
      item.column = column;
      until[column] = item.end;
      end = Math.max(end, item.end);
      group.push(item);
    }
    close();
    return ordered;
  }
  function move(a, d, minute, assignment, duration = delta(a.end, a.start)) {
    if (
      !Number.isInteger(minute) ||
      minute < 0 ||
      minute >= 1440 ||
      !Number.isInteger(duration) ||
      duration < 1 ||
      duration > 1440
    )
      throw Error("Check the appointment time and length.");
    const start = shift(midnight(d), minute);
    return {
      start,
      end: shift(start, duration),
      provider: assignment.provider || a.provider,
      operatory: assignment.operatory || a.operatory,
    };
  }
  function snap(raw, step, min, max) {
    return Math.max(min, Math.min(max - step, Math.floor(raw / step) * step));
  }
  return { delta, hhmm, shift, slice, days, lanes, move, snap };
})();

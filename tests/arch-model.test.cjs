"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { createContext, runInContext } = require("node:vm");
const { join } = require("node:path");
const geometry = require("../static/arch-geometry.js");
const raster = require("../static/arch-raster.js");
const app = readFileSync(join(__dirname, "../static/app.js"), "utf8");
const context = createContext({});
runInContext(
  app.slice(app.indexOf("const permanentTeeth="), app.indexOf("function archSequence(")) +
    app.slice(app.indexOf("function projectPose("), app.indexOf("function positionTransform(")),
  context,
);
const permanent = Array.from(runInContext("permanentTeeth.map(toothInfo)", context));
const primary = Array.from(runInContext("primaryTeeth.map(toothInfo)", context));
function close(a, b) {
  assert.ok(Math.abs(a - b) < 0.00001, `${a} vs ${b}`);
}
test("all 52 standard sites have finite schematic geometry with matching surface, owner, color and normal arrays", () => {
  for (const teeth of [permanent, primary])
    for (const roots of [true, false]) {
      const g = geometry.geometry(teeth, { gap: 12, roots });
      assert.equal(g.positions.length, g.normals.length);
      assert.equal(g.normals.length, g.colors.length);
      assert.equal(g.indices.length, g.owners.length * 3);
      assert.equal(g.sites.length, g.owners.length);
      assert.equal(g.anchors.length, teeth.length);
      assert.ok(g.positions.every(Number.isFinite));
      assert.ok(g.normals.every(Number.isFinite));
      assert.ok(g.indices.every((x) => x < g.positions.length / 3));
      assert.ok(g.sites.every((x) => x < geometry.codes.length));
      assert.ok(g.owners.every((x) => x <= teeth.length));
      assert.equal(g.owners.includes(0), !roots);
      for (const [i, t] of g.anchors.entries()) {
        const item = teeth.find((x) => x.tooth === t.tooth);
        assert.equal(t.center[0] < 0, item.right);
        assert.equal(t.center[1] > 0, item.upper);
        const selected = new Set();
        for (let j = 0; j < g.owners.length; j++)
          if (g.owners[j] === i + 1) selected.add(geometry.codes[g.sites[j]]);
        if (roots) assert.ok(selected.delete(""));
        assert.deepEqual(
          [...selected].sort(),
          [...("MDL" + (item.kind === "canine" || item.kind === "incisor" ? "FI" : "BO"))].sort(),
        );
      }
    }
});
test("posterior cusps and root groups differ by arch, tooth type, and primary vs permanent series", () => {
  for (const [t, nd, nc] of [
    [permanent[7], 1, 0],
    [permanent[2], 3, 4],
    [permanent[4], 2, 2],
    [permanent[18], 2, 5],
    [primary[0], 3, 4],
    [primary[10], 2, 5],
  ]) {
    assert.equal(geometry.roots(t).length, nd);
    assert.equal(geometry.cusps(t).length, nc);
  }
});
test("pose axes agree with the recorded two dimensional projections and mesial movement mirrors at midline", () => {
  const pose = { tip_m: 24, tip_b: -14, rotate: 37, shift_o: 4, shift_b: -2, shift_m: 9 };
  const turn = geometry.localRotation(pose);
  context.pose = pose;
  for (const side of ["occlusal", "facial"]) {
    const projected = runInContext(`projectPose(pose,"${side}")`, context);
    const axis = side === "occlusal" ? 2 : 1;
    const u = turn(1, 0, 0),
      v = axis === 2 ? turn(0, 0, 1) : turn(0, 1, 0);
    [u[0], u[axis], v[0], v[axis]].forEach((n, i) => close(n, projected[i]));
  }
  for (const t of geometry.distribute(permanent).filter((t) => t.position === 0)) {
    const old = geometry.basis(t, 7)(0, 0, 0);
    const moved = geometry.basis({ ...t, pose: { shift_m: 9, shift_o: 4 } }, 7)(0, 0, 0);
    assert.ok(Math.abs(moved[0]) < Math.abs(old[0]));
    close(Math.abs(moved[1]) - Math.abs(old[1]), -1);
  }
});
test("the pick buffer follows visible crowns and roots, excludes hidden and missing anatomy, and is cleared on reuse", () => {
  const teeth = permanent.map((t) => ({
    ...t,
    hidden: t.tooth === "6",
    state: t.tooth === "8" ? "missing" : t.tooth === "10" ? "implant" : "",
  }));
  const g = geometry.geometry(teeth);
  const frame = raster.render(g, 650, 420, {});
  const prev = new Uint16Array(frame.pick);
  const point = g.anchors.find((a) => a.tooth === "9").front;
  const [x, y] = frame.project(point);
  assert.deepEqual(raster.at(g, frame, x, y), { tooth: "9", site: 6 });
  for (const key of ["6", "8"]) {
    const id = g.anchors.findIndex((a) => a.tooth === key) + 1;
    assert.ok(!frame.pick.some((code) => code >> 3 === id));
  }
  assert.equal(raster.at(g, frame, -1, 0), null);
  assert.equal(raster.at(g, frame, 650, 0), null);
  assert.equal(raster.render(g, 650, 420, { dx: 3 }, frame), frame);
  assert.ok(!frame.pick.some(Boolean));
  assert.ok(!frame.buffer.some(Boolean));
  raster.render(g, 650, 420, { selected: "8" }, frame);
  assert.deepEqual(frame.pick, prev);
  const none = geometry.geometry(
    teeth.map((t) => ({ ...t, hidden: true })),
    { roots: true },
  );
  assert.ok(!raster.render(none, 12, 11).pick.some(Boolean));
  assert.throws(() => raster.render(none, 9000, 9000), /Unsupported/);
});
test("a nearer triangle takes the same color and selected surface regardless of triangle order", () => {
  const g = {
    anchors: [{ tooth: "3" }, { tooth: "30" }],
    positions: [-8, -8, 5, 8, -8, 5, 0, 8, 5, -8, -8, -5, 8, -8, -5, 0, 8, -5],
    colors: [255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255, 0, 0, 255],
    normals: Array(6).fill([0, 0, 1]).flat(),
  };
  for (const reverse of [false, true]) {
    const m = {
      ...g,
      indices: reverse ? [3, 4, 5, 0, 1, 2] : [0, 1, 2, 3, 4, 5],
      owners: reverse ? [2, 1] : [1, 2],
      sites: reverse ? [3, 1] : [1, 3],
    };
    const f = raster.render(m, 100, 100);
    assert.deepEqual(raster.at(m, f, 50, 50), { tooth: "3", site: 1 });
    assert.ok(f.buffer[20200] > f.buffer[20202]);
    const back = raster.render(m, 100, 100, { yaw: 180 });
    assert.deepEqual(raster.at(m, back, 50, 50), { tooth: "30", site: 3 });
    assert.ok(back.buffer[20200] < back.buffer[20202]);
  }
});
test("painted enamel ends at the exact face used to identify an incisal, facial or occlusal site", () => {
  for (const [t, side, key] of [
    [permanent[7], 6, 4],
    [permanent[7], 7, 2],
    [permanent[2], 2, 2],
    [primary[2], 3, 3],
  ]) {
    const g = geometry.geometry([{ ...t, surfaces: { [key]: 0xff0000 } }], { gums: false });
    let red = 0;
    for (let i = 0; i < g.indices.length; i++) {
      const p = 3 * g.indices[i];
      const tinted = g.colors[p] !== 0 && g.colors[p + 1] === 0 && g.colors[p + 2] === 0;
      if (tinted) red++;
      assert.equal(tinted, g.sites[Math.floor(i / 3)] === side);
    }
    assert.ok(red > 0);
  }
});
test("a paired view keeps the same projection and scale for a moved tooth and its original position", () => {
  const pose = { shift_m: -12, shift_o: 8, tip_m: 22, tip_b: 14, rotate: 13 };
  const setup = (teeth) =>
    geometry.geometry(
      teeth.map((t) => ({ ...t, hidden: t.tooth !== "8" })),
      { gums: false, roots: true },
    );
  const original = setup(permanent),
    moved = setup(permanent.map((t) => (t.tooth === "8" ? { ...t, pose } : t)));
  const options = { yaw: 24, pitch: 12, zoom: 1.1 };
  options.fit = raster.bounds([original, moved], options);
  const a = raster.render(original, 300, 230, options),
    b = raster.render(moved, 300, 230, options);
  assert.equal(a.scale, b.scale);
  const center = (g) => g.anchors.find((x) => x.tooth === "8").center;
  assert.deepEqual(a.project(center(original)), b.project(center(original)));
  assert.notDeepEqual(a.project(center(original)), b.project(center(moved)));
  assert.ok(Math.abs(a.project(center(original))[0] - b.project(center(moved))[0]) > 10);
  assert.equal(raster.bounds([geometry.geometry([])], options), null);
});

import assert from "node:assert/strict";
import { test } from "node:test";
import { around, arrange, type Box, ends, guidesOf, lineBox, outline, resize, shapeKinds, snap } from "./shape.ts";

const box = (x: number, y: number, w: number, h: number, rotation = 0): Box => ({ x, y, w, h, rotation, flip_h: false, flip_v: false });
const near = (a: number, b: number) => assert.ok(Math.abs(a - b) < 1e-6, `${a} is not ${b}`);

test("outlines are finite at any size", () => {
  const more = ["donut", "can", "heart", "cloud", "leftBrace", "wedgeEllipseCallout", "wedgeRoundRectCallout", "bentConnector3", "nothing"];
  for (const k of [...shapeKinds.map((s) => s[0]), ...more]) for (const [w, h] of [[100, 50], [3, 400], [0, 0]]) assert.doesNotMatch(outline(k, w, h), /NaN|Infinity|undefined/, `${k} ${w}x${h}`);
  assert.equal(outline("rightArrow", 100, 40), "M0 10L80 10L80 0L100 20L80 40L80 30L0 30Z");
  assert.equal(outline("roundRect", 100, 40, [50_000]).match(/A(\d+)/)?.[1], "20");
});

test("resizing keeps the opposite corner still, turned or not", () => {
  assert.deepEqual(resize(box(10, 10, 100, 50), 1, 1, { x: 20, y: 10 }, false), box(10, 10, 120, 60));
  assert.deepEqual(resize(box(10, 10, 100, 50), -1, 0, { x: 20, y: 99 }, false), box(30, 10, 80, 50));
  assert.deepEqual(resize(box(0, 0, 100, 50), 1, 1, { x: 100, y: 0 }, true), box(0, 0, 200, 100));
  const [b, r] = [box(0, 0, 100, 50, 90), resize(box(0, 0, 100, 50, 90), 1, 0, { x: 0, y: 30 }, false)];
  near(r.w, 130);
  // Turned a quarter, the left side is at the top, and that is what must not move.
  near(around([r]).y, around([b]).y);
});

test("a line keeps its direction", () => {
  const b = lineBox({ x: 100, y: 10 }, { x: 20, y: 60 });
  assert.deepEqual([b.x, b.y, b.w, b.h, b.flip_h, b.flip_v], [20, 10, 80, 50, true, false]);
  assert.deepEqual(ends(b), [{ x: 100, y: 10 }, { x: 20, y: 60 }]);
});

test("snapping picks the nearest guide", () => {
  const g = guidesOf([{ x: 200, y: 0, w: 100, h: 10 }], 960, 540);
  assert.deepEqual(snap([197, 247, 297], g.x, 5), { by: 3, on: [200, 250, 300] });
  assert.deepEqual(snap([340], g.x, 5), { by: 0, on: [] });
});

test("lining up and spreading out", () => {
  const three = [box(0, 0, 10, 10), box(50, 20, 20, 10), box(90, 90, 10, 10)];
  assert.deepEqual(arrange(three, "across", 960, 540).map((b) => b.x), [0, 40, 90]);
  assert.deepEqual(arrange(three, "right", 960, 540).map((b) => b.x), [90, 80, 90]);
  assert.deepEqual(arrange([box(5, 5, 100, 40)], "center", 960, 540)[0], box(430, 5, 100, 40));
});

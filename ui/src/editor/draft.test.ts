import assert from "node:assert/strict";
import { test } from "node:test";
import { settle } from "./draft.ts";

test("changing the same cell twice leaves one edit that knows the first value", () => {
  const a = settle([], [{ op: "set_cells", sheet: "S", cells: [{ cell: "A1", value: "2", base: "1" }] }]);
  const b = settle(a, [{ op: "set_cells", sheet: "S", cells: [{ cell: "A1", value: "3", base: "2" }, { cell: "B1", value: "9" }] }]);
  assert.deepEqual(b, [{ op: "set_cells", sheet: "S", cells: [{ cell: "A1", value: "3", base: "1" }, { cell: "B1", value: "9" }] }]);
  assert.equal(settle(b, [{ op: "set_cells", sheet: "T", cells: [] }]).length, 2);
});

test("dragging a shape twice is one move, and styles add up", () => {
  const move = (x: number) => ({ op: "move_shape", slide: "a", shape: "b", x });
  assert.deepEqual(settle([move(1)], [move(2)]), [move(2)]);
  const style = (style: object) => ({ op: "style_shape", slide: "a", shape: "b", style });
  assert.deepEqual(settle([style({ fill: "x" })], [style({ line: "y" })]), [style({ fill: "x", line: "y" })]);
});

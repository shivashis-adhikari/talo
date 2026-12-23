import assert from "node:assert/strict";
import { test } from "node:test";
import { figuresOf, numberFrom, tableOf } from "./figures.ts";

test("numbers are read the way people write them", () => {
  assert.deepEqual(["1,234.5", "€12", "40%", "(300)", "−7", "1e3", " 5 "].map((t) => numberFrom(t)), [1234.5, 12, 0.4, -300, -7, 1000, 5]);
  assert.deepEqual(["", "abc", "12 apples", "1-2", "."].map((t) => numberFrom(t)), [null, null, null, null, null]);
  assert.equal(numberFrom("1.234,5", "."), 1234.5);
});
test("a table becomes a chart and back", () => {
  const f = figuresOf([["", "Sales", "", ""], ["May", "3", "", ""], ["", "", "", ""], ["June", "", "x", ""]]);
  assert.deepEqual(f, { labels: ["May", "June"], series: [{ name: "Sales", values: [3, null] }, { name: "Series 2", values: [null, null] }], wrong: [[3, 2]] });
  assert.deepEqual(tableOf({ kind: "bar", stacked: false, percent: false, title: "", legend: true, labels: ["a", "b"], series: [{ kind: "bar", name: "n", color: null, values: [1, null] }] }), [["", "n"], ["a", "1"], ["b", ""]]);
});

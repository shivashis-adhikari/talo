import assert from "node:assert/strict";
import { test } from "node:test";
import type { Step } from "../types";
import { beats, timed, unseen } from "./motion.ts";

const step = (shape: string, start: Step["start"], more: Partial<Step> = {}): Step => ({ shape, effect: "fade", start, seconds: 0.5, delay: 0, ...more });

test("animations are grouped by click and timed after each other", () => {
  const all = [step("a", "with"), step("b", "after", { delay: 0.2 }), step("c", "click"), step("a", "with", { out: true }), step("d", "click", { paragraph: 1 })];
  const g = beats(all);
  assert.deepEqual(g.map((x) => x.map((s) => s.shape)), [["a", "b"], ["c", "a"], ["d"]]);
  assert.deepEqual(timed(g[0]), { starts: [0, 700], end: 1200 });
  assert.deepEqual([...unseen(all, 0)], ["c ", "d 1"]);
  assert.deepEqual([...unseen(all, 1)], ["d 1", "a "]);
  assert.deepEqual([...unseen(all, 9)], ["a "]);
});
test("a slide whose first animation waits for a click starts with nothing playing", () => assert.deepEqual(beats([step("a", "click")])[0], []));
test("something that only leaves is there from the start", () => assert.deepEqual([...unseen([step("a", "click", { out: true })], 0)], []));

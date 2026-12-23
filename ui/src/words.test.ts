import assert from "node:assert/strict";
import { test } from "node:test";
Object.defineProperty(globalThis, "navigator", { value: { platform: "MacIntel" }, configurable: true });
const { compare, when, bytes } = await import("./words.ts");

test("comparing keeps both versions readable", () => {
  for (const [a, b] of [
    ["Revenue rose to 5,600.75 this year", "Revenue rose to 6,100.75 last year"],
    ["", "New"],
    ["Same", "Same"],
    ["one two three", "three"],
  ]) {
    const parts = compare(a, b);
    assert.equal(parts.filter((p) => p.kind !== "new").map((p) => p.text).join(""), a);
    assert.equal(parts.filter((p) => p.kind !== "gone").map((p) => p.text).join(""), b);
  }
  assert.deepEqual(compare("Total 5,600.75 now", "Total 6,100.75 now").map((p) => `${p.kind}:${p.text}`), ["same:Total ", "gone:5,600.75", "new:6,100.75", "same: now"]);
});

test("times and sizes read naturally", () => {
  const now = new Date(2026, 5, 15, 12).getTime();
  assert.equal(when(now - 1000, now), "Just now");
  assert.equal(when(now - 86_400_000, now), "Yesterday");
  assert.equal(bytes(400), "1 KB");
  assert.equal(bytes(2_500_000), "2.5 MB");
});

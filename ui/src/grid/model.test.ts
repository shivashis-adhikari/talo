import assert from "node:assert/strict";
import { test } from "node:test";
import type { Cell, Look, SheetView } from "../types.ts";
import { completions, functions, insideCall } from "./functions.ts";
import { Axis, cellName, cycle, decimals, fromTsv, MAX_COL, Model, parseRange, rangeName, references, toTsv, wantsReference } from "./model.ts";

const look: Look = { font: "Calibri", size: 11, format: "General" };
const sheet = (cells: Cell[], more: Partial<SheetView> = {}): SheetView => ({ name: "A", cells, widths: [], heights: [], default_width: 64, default_height: 20, merges: [], filter: null, rules: [], paints: [], freeze: [0, 0], gridlines: true, charts: [], images: [], lists: [], unsolved: [], ...more });
const model = (cells: Cell[], more?: Partial<SheetView>) => new Model(sheet(cells, more), [look, { ...look, wrap: true }], () => 45);
const n = (r: number, c: number, t = "1"): Cell => [r, c, 0, "n", t];

test("columns with their own width push the rest along", () => {
  const a = new Axis(64, [[4, 6, 10], [2, 2, 100]], MAX_COL);
  assert.deepEqual([1, 2, 3, 4, 5, 7, 8].map((i) => a.at(i)), [0, 64, 164, 228, 238, 258, 322]);
  for (const i of [1, 2, 3, 4, 6, 7, 500, MAX_COL]) assert.equal(a.find(a.at(i) + 1), i);
  assert.equal(new Axis(20, [[3, 3, 0]], 100).find(41), 4, "a hidden row can't be hit");
});

test("addresses go both ways", () => {
  for (const s of ["A1", "Z9", "AA10", "XFD1048576", "B2:D9", "A:C", "3:7"]) assert.equal(rangeName(parseRange(s)!), s);
  assert.equal(parseRange("XFE1"), null);
  assert.equal(parseRange("hello"), null);
  assert.equal(cellName(7, 28), "AB7");
});

test("edits change the sheet in place", () => {
  const m = model([n(1, 1), n(1, 3), n(5, 2)]);
  m.update(sheet([n(1, 2, "9"), n(1, 3, "8")]), [[5, 2]], [look]);
  assert.deepEqual([m.get(1, 1)?.[4], m.get(1, 2)?.[4], m.get(1, 3)?.[4], m.get(5, 2)], ["1", "9", "8", undefined]);
  assert.deepEqual(m.used, { r: 1, c: 3 });
});

test("jumping and finding the block around a cell", () => {
  const m = model([n(1, 1), n(2, 1), n(3, 1), n(2, 2), n(9, 1)]);
  assert.deepEqual(m.jump({ r: 1, c: 1 }, 1, 0), { r: 3, c: 1 });
  assert.deepEqual(m.jump({ r: 3, c: 1 }, 1, 0), { r: 9, c: 1 });
  assert.deepEqual(m.jump({ r: 3, c: 1 }, 0, -1), { r: 3, c: 1 });
  assert.equal(rangeName(m.region({ r: 2, c: 2 })), "A1:B3");
});

test("rows grow for wrapped text and merged cells stay whole", () => {
  const m = model([[2, 1, 1, "s", "long text"]], { merges: ["B2:C4"] });
  assert.equal(m.lines.of(2), 45);
  assert.equal(rangeName(m.whole(parseRange("A1:B2")!)), "A1:C4");
});

test("decimal places come and go in any number format", () => {
  assert.equal(decimals("General", 1), "0.0");
  assert.equal(decimals("#,##0", 1), "#,##0.0");
  assert.equal(decimals("0.00%", -1), "0.0%");
  assert.equal(decimals("0", -1), "0");
  assert.equal(decimals('"0.00 kr" #,##0.0;[Red]-#,##0.0', -1), '"0.00 kr" #,##0;[Red]-#,##0');
});

test("text from another spreadsheet arrives cell by cell", () => {
  assert.deepEqual(fromTsv('a\tb\r\n"two\nlines"\t"say ""hi"""\r\n'), [["a", "b"], ["two\nlines", 'say "hi"']]);
  assert.deepEqual(fromTsv('5" pipe\tx'), [['5" pipe', "x"]]);
  const rows = [["a\tb", 'q"q'], ["", "x\ny"]];
  assert.deepEqual(fromTsv(toTsv(rows)), rows);
});

test("references are found, and functions and text are not mistaken for them", () => {
  const f = (s: string) => references(s).map((x) => [x.sheet, rangeName(x.range)]);
  assert.deepEqual(f("=SUM(B2:B9)+$C$1*'My sheet'!A1-Months!B:B"), [[null, "B2:B9"], [null, "C1"], ["My sheet", "A1"], ["Months", "B:B"]]);
  assert.deepEqual(f('=LOG10(5)&"A1"&RATE2026'), []);
  assert.equal(wantsReference("=SUM(", 5), true);
  assert.equal(wantsReference("=A1", 3), false);
  assert.deepEqual(["B5", "$B$5", "B$5", "$B5"].map(cycle), ["$B$5", "B$5", "$B5", "B5"]);
});

test("the formula bar offers the right function", () => {
  assert.equal(completions("=SU", 3)?.list[0][0], "SUM");
  assert.deepEqual(completions("=1+SUM", 6)?.list.map((f) => f[0]), ["SUM", "SUMIF", "SUMIFS", "SUMPRODUCT"]);
  assert.equal(completions('="SU', 4), null);
  assert.equal(completions("SU", 2), null);
  assert.deepEqual([insideCall("=IF(SUM(1,2),", 13)?.f[0], insideCall("=IF(SUM(1,2),", 13)?.at, insideCall("=IF(SUM(1,", 10)?.f[0]], ["IF", 1, "SUM"]);
  assert.deepEqual(functions.map((f) => f[0]), functions.map((f) => f[0]).sort());
});

test("what is shown for now is kept apart from what the file holds", () => {
  const m = model([[1, 1, 0, "n", "1,200", "1200"]]);
  m.guess(1, 1, "5");
  m.guess(2, 1, "new");
  assert.equal(m.input(1, 1), "5");
  assert.equal(m.known(1, 1), "1200");
  assert.equal(m.known(2, 1), "");
  m.forget();
  assert.equal(m.input(1, 1), "1200");
  assert.equal(m.get(2, 1), undefined);
});

test("a filter offers each word once, however it is written", () => {
  const words = ["Status", "Open", "done", "open", "Done", ""];
  const m = model(words.map((t, i): Cell => [i + 1, 1, 0, "s", t]), { filter: { range: "A1:A6", columns: [[1, ["Open"]]] }, heights: [[3, 0], [5, 0], [6, 0]] });
  assert.deepEqual(m.choices(1), ["done", "Open", ""]);
  assert.deepEqual(m.seen({ r1: 1, c1: 1, r2: 6, c2: 1 }).map((r) => [r.r1, r.r2]), [[1, 2], [4, 4]]);
});

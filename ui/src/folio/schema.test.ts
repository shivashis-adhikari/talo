import assert from "node:assert/strict";
import { test } from "node:test";
import type { Block, DocView } from "../types.ts";

// The schema draws styles with the browser's escaping, which Node doesn't have.
Object.assign(globalThis, { CSS: { escape: (s: string) => s } });
const { baselineOf, difference, docIn, makeSchema } = await import("./schema.ts");

const para = (id: string, text: string, more: object = {}): Block => ({ type: "paragraph", id, hash: `h${id}`, style: "Normal", layout: {}, inlines: text ? [{ type: "text", text }] : [], ...more }) as Block;
const view = (blocks: Block[]) => ({ blocks }) as unknown as DocView;
const schema = makeSchema((p) => p, () => "Calibri");
const diff = (a: Block[], b: Block[]) => difference(baselineOf(docIn(schema, view(a))), docIn(schema, view(b)));
const cell = (...blocks: Block[]) => ({ span: 1, rows: 1, blocks });
const table = (...cells: ReturnType<typeof cell>[]): Block => ({ type: "table", id: "tA", hash: "hA", columns: [100], borders: null, rows: [{ header: false, cells }] });

test("nothing to save when nothing changed, whatever the paragraph holds", () => {
  const rich = para("1", "", {
    align: "center",
    list: { num: "3", level: 1 },
    inlines: [
      { type: "text", text: "One\ntwo ", bold: true },
      { type: "text", text: "three", bold: true, color: "FF0000", size: 14, link: "https://example.org/" },
      { type: "figure", id: "f1", text: "$12", italic: true },
      { type: "object", id: "o1", kind: "image", text: "", src: "word/media/a.png", width: 10, height: 20, alt: "A" },
      { type: "text", text: "gone", tracked: { kind: "delete", author: "Sam" } },
    ],
  });
  assert.deepEqual(diff([rich, table(cell(para("2", "in a cell")))], [rich, table(cell(para("2", "in a cell")))]), []);
});

test("typing replaces only the paragraph that changed", () => {
  assert.deepEqual(diff([para("1", "a"), para("2", "b")], [para("1", "a"), para("2", "bc")]), [{ op: "replace_paragraph", block: "2", base: "h2", paragraph: { style: "Normal", inlines: [{ type: "text", text: "bc" }] } }]);
});

test("splitting adds the new paragraph before it shortens the old one", () => {
  const ops = diff([para("1", "one two")], [para("1", "one "), para("9", "two")]);
  assert.deepEqual(ops.map((o) => [o.op, o.block ?? o.id, o.after]), [["insert_paragraph", "9", "1"], ["replace_paragraph", "1", undefined]]);
});

test("new paragraphs at the top and in a row follow each other", () => {
  const ops = diff([para("1", "a")], [para("7", "x"), para("8", "y"), para("1", "a")]);
  assert.deepEqual(ops.map((o) => o.after), ["start", "7"]);
});

test("removing a table does not also remove what was in it", () => {
  assert.deepEqual(diff([para("1", "a"), table(cell(para("2", "x"), para("3", "y")))], [para("1", "a")]), [{ op: "delete_block", block: "tA", base: "hA" }]);
  assert.deepEqual(diff([table(cell(para("2", "x"), para("3", "y")))], [table(cell(para("2", "x")))]), [{ op: "delete_block", block: "3", base: "h3" }]);
});

const { merge, bare } = await import("./schema.ts");
const texts = (d: import("prosemirror-model").Node) => {
  const out: string[] = [];
  d.descendants((n) => void (n.isTextblock && out.push(`${n.attrs.id}:${n.textContent}`)));
  return out;
};
const joined = (was: Block[], mine: Block[], theirs: Block[]) => {
  const { doc, lost } = merge(baselineOf(docIn(schema, view(was))), docIn(schema, view(mine)), docIn(schema, view(theirs)));
  return { texts: texts(doc), lost: lost.map((o) => o.op) };
};

test("typing that is not saved yet survives a change made elsewhere", () => {
  const was = [para("1", "a"), para("2", "b"), para("3", "c")];
  const theirs = [para("1", "A", { hash: "new" }), para("2", "b"), para("3", "c")];
  assert.deepEqual(joined(was, [para("1", "a"), para("2", "b!"), para("9", "mine"), para("3", "c")], theirs), { texts: ["1:A", "2:b!", "9:mine", "3:c"], lost: [] });
  assert.deepEqual(joined(was, [para("1", "a"), para("2", "b")], theirs), { texts: ["1:A", "2:b"], lost: [] });
});

test("two versions of one paragraph are told apart, not mixed", () => {
  assert.deepEqual(joined([para("1", "a")], [para("1", "mine")], [para("1", "theirs", { hash: "new" })]), { texts: ["1:theirs"], lost: ["replace_paragraph"] });
  assert.deepEqual(joined([para("1", "a")], [para("1", "saved")], [para("1", "saved", { hash: "new" })]), { texts: ["1:saved"], lost: [] });
});

test("fingerprints are left out of the text on screen", () => {
  const d = bare(docIn(schema, view([para("1", "a"), table(cell(para("2", "b")))])));
  d.descendants((n) => void assert.equal(n.attrs.hash ?? "", ""));
});

import assert from "node:assert/strict";
import { test } from "node:test";
import { type Command, EditorState, TextSelection } from "prosemirror-state";
import type { TextBody } from "../types.ts";
import { docOf, editsFrom, editsOf, list, mark, marksHere, plugins, schema } from "./text.ts";

const base = { align: "left", level: 0, margin: 18, indent: -18, line: 1, before: 0, after: 0, size: 20 };
const look = { text: "", size: 20, color: "1B2330", font: "Calibri" };
const body = (paragraphs: object[]): TextBody => ({ anchor: "top", inset: [0, 0, 0, 0], wrap: true, scale: 1, tight: 0, paragraphs: paragraphs.map((p) => ({ ...base, ...p })) as never });
const open = (t: TextBody) => EditorState.create({ schema, doc: docOf(t), plugins: plugins(() => false, () => {}) });
const run = (s: EditorState, c: Command) => {
  let next = s;
  c(s, (tr) => (next = s.apply(tr)));
  return next;
};
const press = (s: EditorState, key: string) => {
  let next = s;
  const view = { state: s, dispatch: (tr: never) => (next = s.apply(tr)) };
  for (const p of s.plugins) if (p.props.handleKeyDown?.call(p, view as never, { key, keyCode: 0, preventDefault() {} } as never)) break;
  return next;
};

test("text comes back as it went in", () => {
  const t = body([
    { bullet: "•", runs: [{ ...look, text: "We sold " }, { ...look, text: "$5", figure: "f1" }, { ...look, text: " today\nand more", bold: true, link: "https://example.org/" }] },
    { bullet: "1.", numbered: true, level: 1, runs: [] },
  ]);
  assert.deepEqual(editsOf(docOf(t)), editsFrom(t));
  assert.deepEqual(editsOf(docOf(t))[1], { align: "left", level: 1, bullet: true, numbered: true, runs: [] });
});

test("typing in an empty box follows the layout", () => {
  let s = open(body([{ bullet: "•", look: { ...look, bold: true }, runs: [] }]));
  s = s.apply(s.tr.setSelection(TextSelection.atEnd(s.doc)));
  s = s.apply(s.tr.insertText("Hi"));
  assert.deepEqual(editsOf(s.doc)[0], { align: "left", level: 0, bullet: true, numbered: false, runs: [{ ...look, bold: true, text: "Hi" }] });
});

test("Enter carries the look on, and twice ends a list", () => {
  let s = open(body([{ bullet: "•", runs: [{ ...look, text: "One", italic: true }] }]));
  s = s.apply(s.tr.setSelection(TextSelection.atEnd(s.doc)));
  s = press(s, "Enter");
  assert.equal(s.doc.childCount, 2);
  assert.ok(marksHere(s).some((m) => m.type.name === "italic"));
  s = press(s, "Enter");
  assert.equal(s.doc.child(1).attrs.bullet, null);
});

test("formatting and lists", () => {
  let s = open(body([{ runs: [{ ...look, text: "One" }] }, { runs: [{ ...look, text: "Two" }] }]));
  s = s.apply(s.tr.setSelection(TextSelection.create(s.doc, 1, s.doc.content.size - 1)));
  s = run(run(s, mark("bold")), mark("size", 32));
  assert.ok(editsOf(s.doc).every((p) => p.runs[0].bold && p.runs[0].size === 32));
  s = run(s, mark("bold"));
  assert.ok(editsOf(s.doc).every((p) => !p.runs[0].bold));
  s = run(s, list(true));
  assert.ok(editsOf(s.doc).every((p) => p.bullet && p.numbered));
  s = run(s, list(false));
  assert.ok(editsOf(s.doc).every((p) => p.bullet && !p.numbered));
  s = run(s, list(false));
  assert.ok(editsOf(s.doc).every((p) => !p.bullet));
});

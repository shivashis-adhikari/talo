import { chainCommands, createParagraphNear, deleteSelection, exitCode, joinBackward, joinForward, liftEmptyBlock, newlineInCode, selectNodeBackward, selectNodeForward, toggleMark } from "prosemirror-commands";
import { history, redo, undo } from "prosemirror-history";
import { keymap } from "prosemirror-keymap";
import { Fragment, Slice, type Mark, type Node, type Schema } from "prosemirror-model";
import { Plugin, Selection, TextSelection, type Command, type EditorState, type Transaction } from "prosemirror-state";
import type { DocStyle, ListLevel } from "../types";
import { levelsOf } from "./marks.ts";
import { freshId, styleMarks } from "./schema.ts";

type Attrs = Record<string, unknown>;

/** Every paragraph the selection touches. */
export function paragraphs(s: EditorState): { node: Node; pos: number }[] {
  const out: { node: Node; pos: number }[] = [];
  for (const r of s.selection.ranges)
    s.doc.nodesBetween(r.$from.pos, r.$to.pos, (node, pos) => {
      if (node.type.name === "paragraph" && !node.attrs.locked) out.push({ node, pos });
      return node.type.name !== "paragraph";
    });
  return out;
}

const each =
  (change: (n: Node, tr: Transaction, pos: number) => Attrs | null): Command =>
  (s, dispatch) => {
    const at = paragraphs(s);
    if (!at.length) return false;
    if (dispatch) {
      const tr = s.tr;
      for (const { node, pos } of at) {
        const a = change(node, tr, pos);
        if (a) tr.setNodeMarkup(pos, null, { ...node.attrs, ...a });
      }
      dispatch(tr.scrollIntoView());
    }
    return true;
  };

/** Changes the style, taking the old style's bold and italics off along with it. */
export const setStyle = (styles: Map<string, DocStyle>, id: string): Command =>
  each((n, tr, pos) => {
    const schema = n.type.schema;
    const [from, to] = [pos + 1, pos + 1 + n.content.size];
    for (const m of styleMarks(schema, styles.get(n.attrs.style))) tr.removeMark(from, to, m.type);
    for (const m of styleMarks(schema, styles.get(id))) tr.addMark(from, to, m);
    return { style: id, layout: null };
  });
export const setAlign = (align: string): Command => each(() => ({ align }));
export const setLine = (line: number): Command => each(() => ({ line }));

/** The left indent on screen now, from the paragraph itself or its style. */
const leftOf = (n: Node, styles: Map<string, DocStyle>) => (n.attrs.indent ?? n.attrs.layout?.left ?? styles.get(n.attrs.style)?.para.left ?? 0) as number;
export const indent = (by: 1 | -1, styles: Map<string, DocStyle>): Command =>
  each((n) => {
    const l = n.attrs.list;
    if (l) return l.level + by < 0 ? { list: null } : { list: { ...l, level: Math.min(8, l.level + by) } };
    const left = Math.max(0, Math.round((leftOf(n, styles) + by * 36) / 36) * 36);
    return { indent: left || (styles.get(n.attrs.style)?.para.left ? 0 : null) };
  });

const isBullet = (lists: Record<string, ListLevel[]>, l: { num: string; level: number }) => levelsOf(lists, l.num)[l.level]?.format === "bullet";
export const listKind = (n: Node | null | undefined, lists: Record<string, ListLevel[]>) => (n?.attrs.list ? (isBullet(lists, n.attrs.list) ? "bullet" : "number") : null);
export const toggleList =
  (kind: "bullet" | "number", lists: Record<string, ListLevel[]>): Command =>
  (s, dispatch) => {
    const at = paragraphs(s);
    const off = at.length > 0 && at.every((p) => listKind(p.node, lists) === kind);
    return each((n) => ({ list: off ? null : { num: kind, level: n.attrs.list?.level ?? 0 }, indent: null }))(s, dispatch);
  };

export const setMark = (name: string, attrs: Attrs | null): Command => (s, dispatch) => {
  const type = s.schema.marks[name];
  const { from, to, empty } = s.selection;
  if (dispatch) {
    if (empty) dispatch(attrs ? s.tr.addStoredMark(type.create(attrs)) : s.tr.removeStoredMark(type));
    else dispatch((attrs ? s.tr.addMark(from, to, type.create(attrs)) : s.tr.removeMark(from, to, type)).scrollIntoView());
  }
  return true;
};
export const toggle =
  (name: string, attrs?: Attrs): Command =>
  (s, d, v) =>
    toggleMark(s.schema.marks[name], attrs)(s, d, v);

export const clearFormatting = (styles: Map<string, DocStyle>): Command => (s, dispatch) => {
  if (dispatch) {
    const tr = s.tr;
    const { from, to, empty } = s.selection;
    for (const { node, pos } of paragraphs(s)) {
      const [a, b] = empty ? [pos + 1, pos + 1 + node.content.size] : [Math.max(from, pos + 1), Math.min(to, pos + 1 + node.content.size)];
      const keep = styleMarks(s.schema, styles.get(node.attrs.style));
      for (const m of Object.values(s.schema.marks)) if (m.name !== "link" && m.name !== "tracked") tr.removeMark(a, b, m);
      for (const m of keep) tr.addMark(a, b, m);
      if (empty) tr.setNodeMarkup(pos, null, { ...node.attrs, align: null, indent: null, line: null });
    }
    dispatch(tr);
  }
  return true;
};

/** Marks at the cursor, for lighting up the toolbar. */
export function marksHere(s: EditorState): readonly Mark[] {
  const { empty, $from, from, to } = s.selection;
  if (empty) return s.storedMarks ?? $from.marks();
  let found: readonly Mark[] = [];
  s.doc.nodesBetween(from, to, (n) => {
    if (n.isText && !found.length) found = n.marks;
    return !found.length;
  });
  return found;
}

const split =
  (styles: Map<string, DocStyle>): Command =>
  (s, dispatch) => {
    const { $from, $to } = s.selection;
    if ($from.parent.type.name !== "paragraph" || !$from.sameParent($to)) return false;
    const p = $from.parent;
    if (p.attrs.list && !p.content.size) return each((n) => (n.attrs.list.level ? { list: { ...n.attrs.list, level: n.attrs.list.level - 1 } } : { list: null }))(s, dispatch);
    if (dispatch) {
      const tr = s.tr.deleteSelection();
      const at = tr.selection.$from;
      const atEnd = at.parentOffset === at.parent.content.size;
      const next = atEnd ? (styles.get(p.attrs.style)?.next ?? p.attrs.style) : p.attrs.style;
      const same = next === p.attrs.style;
      // At the start of a paragraph the text keeps its address and an empty one goes above it.
      const first = at.parentOffset === 0 && p.content.size > 0 && at.depth === 1;
      const attrs = { ...p.attrs, id: freshId(), hash: "", page_break: false, style: next, layout: same ? p.attrs.layout : null, ...(!same && { align: null, indent: null, line: null }) };
      if (first) tr.insert(at.before(), p.type.create({ ...attrs, style: p.attrs.style }));
      else {
        tr.split(at.pos, 1, [{ type: p.type, attrs }]);
        const marks = s.storedMarks ?? $from.marks();
        if (same) tr.setStoredMarks(marks.filter((m) => m.type.name !== "link"));
        else tr.setStoredMarks(styleMarks(s.schema, styles.get(next)));
      }
      dispatch(tr.scrollIntoView());
    }
    return true;
  };

const back: Command = (s, dispatch) => {
  const { $cursor } = s.selection as TextSelection;
  if (!$cursor || $cursor.parentOffset > 0) return false;
  const a = $cursor.parent.attrs;
  if (!a.list && !a.indent && !a.page_break) return false;
  return each((n) => (n.attrs.page_break ? { page_break: false } : n.attrs.list ? { list: null } : { indent: null }))(s, dispatch);
};

/** Moves to the next cell, or in the last one leaves it to the caller to add a row. */
const cell =
  (dir: 1 | -1, addRow: (at: number) => void): Command =>
  (s, dispatch) => {
    const { $from } = s.selection;
    let d = $from.depth;
    while (d > 0 && $from.node(d).type.name !== "table_cell") d--;
    if (!d) return false;
    const table = $from.node(d - 2);
    const start = $from.before(d - 2) + 1;
    const cells: number[] = [];
    table.descendants((n, pos) => {
      if (n.type.name === "table_cell") cells.push(start + pos);
      return n.type.name === "table_row";
    });
    const k = cells.indexOf($from.before(d)) + dir;
    if (k < 0) return true;
    if (k >= cells.length) {
      addRow(table.childCount - 1);
      return true;
    }
    dispatch?.(s.tr.setSelection(Selection.near(s.doc.resolve(cells[k] + 1))).scrollIntoView());
    return true;
  };

const breakLine: Command = (s, dispatch) => {
  dispatch?.(s.tr.replaceSelectionWith(s.schema.nodes.hard_break.create(null, null, s.storedMarks ?? s.selection.$from.marks()), false).scrollIntoView());
  return true;
};
const tab: Command = (s, dispatch) => {
  dispatch?.(s.tr.insertText("\t").scrollIntoView());
  return true;
};

/** Starts a new page at the cursor. */
export const breakPage =
  (styles: Map<string, DocStyle>): Command =>
  (s, dispatch) => {
    if (s.selection.$from.depth !== 1) return false;
    if (dispatch) {
      let next = s;
      split(styles)(s, (tr) => (next = s.apply(tr)));
      const { $from } = next.selection;
      const steps = s.tr;
      split(styles)(s, (tr) => tr.steps.forEach((x) => steps.step(x)));
      steps.setNodeMarkup($from.before(), null, { ...$from.parent.attrs, page_break: true }).setSelection(TextSelection.create(steps.doc, $from.pos));
      dispatch(steps.scrollIntoView());
    }
    return true;
  };

export function keys(styles: () => Map<string, DocStyle>, addRow: (at: number) => void) {
  const live =
    (make: (st: Map<string, DocStyle>) => Command): Command =>
    (s, d, v) =>
      make(styles())(s, d, v);
  const listTab =
    (by: 1 | -1): Command =>
    (s, d) =>
      (s.selection.$from.parent.attrs.list || (by < 0 && s.selection.$from.parent.attrs.indent)) ? indent(by, styles())(s, d) : false;
  return keymap({
    Enter: chainCommands(newlineInCode, live(split), createParagraphNear, liftEmptyBlock),
    "Mod-Enter": live(breakPage),
    "Shift-Enter": chainCommands(exitCode, breakLine),
    Backspace: chainCommands(deleteSelection, back, joinBackward, selectNodeBackward),
    "Mod-Backspace": chainCommands(deleteSelection, back, joinBackward, selectNodeBackward),
    Delete: chainCommands(deleteSelection, joinForward, selectNodeForward),
    Tab: chainCommands(cell(1, addRow), listTab(1), tab),
    "Shift-Tab": chainCommands(cell(-1, addRow), listTab(-1), () => true),
  });
}

/** Typing `# `, `- ` or `1. ` at the start of a paragraph turns it into what people expect. */
export const shorthand = (styles: () => Map<string, DocStyle>) =>
  new Plugin({
    props: {
      handleTextInput(view, from, to, text) {
        if (text !== " " || from !== to) return false;
        const $from = view.state.doc.resolve(from);
        const p = $from.parent;
        if (p.type.name !== "paragraph" || p.attrs.list) return false;
        const typed = p.textBetween(0, $from.parentOffset);
        const heading = /^#{1,4}$/.test(typed) && styles().has(`Heading${typed.length}`);
        const kind = /^[-*]$/.test(typed) ? "bullet" : /^1[.)]$/.test(typed) ? "number" : null;
        if (!heading && !kind) return false;
        const tr = view.state.tr.delete($from.start(), from);
        if (kind) tr.setNodeMarkup($from.before(), null, { ...p.attrs, list: { num: kind, level: 0 }, indent: null });
        view.dispatch(tr);
        if (heading) setStyle(styles(), `Heading${typed.length}`)(view.state, view.dispatch);
        return true;
      },
    },
  });

/** A cell's first paragraph keeps its address whatever happens to its text, because that is how the
    library knows which cell is meant. */
function keepCells(old: Node, now: Node, set: (pos: number, node: Node, id: string) => void) {
  const before = new Map<string, Node>();
  old.forEach((b) => void (b.type.name === "table" && before.set(b.attrs.id, b)));
  now.forEach((b, offset) => {
    const was = b.type.name === "table" ? before.get(b.attrs.id) : null;
    if (!was || was === b) return;
    b.forEach((row, r, i) =>
      row.forEach((c, at, k) => {
        const old = i < was.childCount && k < was.child(i).childCount ? was.child(i).child(k).firstChild : null;
        const p = c.firstChild;
        if (!old || !p?.isTextblock || p.attrs.id === old.attrs.id) return;
        let still = false;
        c.forEach((x) => void (still ||= x.attrs.id === old.attrs.id));
        if (!still) set(offset + 1 + r + 1 + at + 1, p, old.attrs.id);
      }),
    );
  });
}

/** Set on changes that come from the library, which has already settled every address. */
export const OWN = "from the library";

/** Gives pasted and duplicated paragraphs an address of their own. */
export const addresses = () =>
  new Plugin({
    appendTransaction(trs, old, s) {
      if (!trs.some((t) => t.docChanged && !t.getMeta(OWN))) return null;
      const seen = new Set<string>();
      const tr = s.tr;
      keepCells(old.doc, s.doc, (pos, node, id) => tr.setNodeMarkup(pos, null, { ...node.attrs, id }));
      tr.doc.descendants((n, pos) => {
        if (n.type.name !== "paragraph") return n.type.name !== "text";
        if (!n.attrs.id || seen.has(n.attrs.id)) tr.setNodeMarkup(pos, null, { ...n.attrs, id: freshId(), hash: "", locked: null });
        else seen.add(n.attrs.id);
        return false;
      });
      return tr.docChanged ? tr : null;
    },
  });

/** Pasted tables are added to the file as tables of their own, so here they become plain lines. */
export function plainTables(slice: Slice, schema: Schema): Slice {
  const flat = (f: Fragment): Fragment => {
    const out: Node[] = [];
    f.forEach((n) => (["table", "table_row", "table_cell"].includes(n.type.name) ? flat(n.content).forEach((x) => out.push(x)) : n.type.name === "other" ? null : out.push(n.type.name === "paragraph" ? schema.nodes.paragraph.create({ ...n.attrs, locked: null }, n.content) : n)));
    return Fragment.from(out);
  };
  return new Slice(flat(slice.content), Math.min(1, slice.openStart), Math.min(1, slice.openEnd));
}

export const localHistory = () => history({ newGroupDelay: 600 });
export { redo as redoTyping, undo as undoTyping };

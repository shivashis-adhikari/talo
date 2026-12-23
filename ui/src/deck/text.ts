import { chainCommands, deleteSelection, joinBackward, joinForward, selectAll } from "prosemirror-commands";
import { history, redo, undo } from "prosemirror-history";
import { keymap } from "prosemirror-keymap";
import { Schema, type Mark, type Node } from "prosemirror-model";
import { Plugin, TextSelection, type Command, type EditorState } from "prosemirror-state";
import { fontStack, lineOf } from "../folio/fonts.ts";
import type { SlideParagraph, SlideRun, TextBody } from "../types.ts";

/** Styles as React wants them. `css` writes the same thing out for the editor, so that text looks
    the same whether or not it is being edited. Lengths multiply by `--k`, which shrinks text to fit. */
type Style = Record<string, string | number>;
const px = (n: number) => `calc(var(--k, 1) * ${+n.toFixed(2)}px)`;
const css = (s: Style) => Object.entries(s).map(([k, v]) => `${k.startsWith("--") ? k : k.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}:${v}`).join(";");

export function runStyle(r: Omit<SlideRun, "text">): Style {
  const lines = [(r.underline || r.link) && "underline", r.strike && "line-through"].filter(Boolean).join(" ");
  return { ...(r.font && { fontFamily: fontStack(r.font) }), ...(r.size && { fontSize: px(r.size) }), ...(r.color && { color: `#${r.color}` }), ...(r.bold && { fontWeight: 700 }), ...(r.italic && { fontStyle: "italic" }), ...(lines && { textDecoration: lines }) };
}
type Look = Pick<SlideParagraph, "align" | "level" | "margin" | "indent" | "line" | "before" | "after" | "size"> & { bullet?: string | null; bullet_color?: string | null };
export function paragraphStyle(p: Look, first: SlideRun | undefined): Style {
  const font = first?.font ?? "Calibri";
  return {
    textAlign: p.align,
    paddingTop: px(p.before),
    paddingBottom: px(p.after),
    paddingLeft: px(p.margin),
    ...(!p.bullet && p.indent && { textIndent: px(p.indent) }),
    lineHeight: `calc((${p.line} - var(--tight, 0)) * ${lineOf(font)})`,
    // An empty paragraph is as tall as the text that will go in it, and typing starts out right.
    ...(first ? runStyle({ ...first, link: undefined, underline: false, strike: false }) : { fontSize: px(p.size) }),
    ...(p.bullet && { "--hang": px(Math.max(0, -p.indent)), ...(p.bullet_color && { "--dot": `#${p.bullet_color}` }) }),
  };
}

// --------------------------------------------------------------------------------- the editor

const marks = {
  link: { attrs: { href: {} }, inclusive: false, toDOM: (m: Mark) => ["span", { class: "link", title: m.attrs.href }, 0], parseDOM: [{ tag: "a[href]", getAttrs: (el: HTMLElement) => (/^(https?|mailto):/i.test(el.getAttribute("href") ?? "") ? { href: el.getAttribute("href") } : false) }] },
  font: { attrs: { v: {} }, toDOM: (m: Mark) => ["span", { style: css(runStyle({ font: m.attrs.v })) }, 0] },
  size: { attrs: { v: {} }, toDOM: (m: Mark) => ["span", { style: css(runStyle({ size: m.attrs.v })) }, 0] },
  color: { attrs: { v: {} }, toDOM: (m: Mark) => ["span", { style: css(runStyle({ color: m.attrs.v })) }, 0] },
  bold: { toDOM: () => ["strong", 0], parseDOM: [{ tag: "strong" }, { tag: "b" }] },
  italic: { toDOM: () => ["em", 0], parseDOM: [{ tag: "em" }, { tag: "i" }] },
  underline: { toDOM: () => ["u", 0], parseDOM: [{ tag: "u" }] },
  strike: { toDOM: () => ["s", 0], parseDOM: [{ tag: "s" }, { tag: "del" }] },
};
const shown: (keyof Look)[] = ["align", "level", "margin", "indent", "line", "before", "after", "size", "bullet", "bullet_color"];
const usual: Record<string, unknown> = { align: "left", level: 0, margin: 0, indent: 0, line: 1, before: 0, after: 0, size: 18, bullet: null, bullet_color: null, numbered: false, look: null };

export const schema = new Schema({
  nodes: {
    doc: { content: "paragraph+" },
    paragraph: {
      content: "inline*",
      attrs: Object.fromEntries(Object.entries(usual).map(([k, v]) => [k, { default: v }])),
      toDOM(n) {
        const first = n.childCount ? runOf(n.child(0).marks) : (n.attrs.look ?? undefined);
        return ["p", { style: css(paragraphStyle(Object.fromEntries(shown.map((k) => [k, n.attrs[k]])) as Look, first)), ...(n.attrs.bullet && { "data-bullet": n.attrs.bullet }) }, 0];
      },
      parseDOM: [{ tag: "p, li, h1, h2, h3, h4, h5, h6, div" }],
    },
    text: { group: "inline" },
    hard_break: { group: "inline", inline: true, selectable: false, toDOM: () => ["br"], parseDOM: [{ tag: "br" }], leafText: () => "\n" },
    figure: { group: "inline", inline: true, atom: true, attrs: { id: {}, text: {} }, toDOM: (n) => ["span", { class: "figure", "data-figure": n.attrs.id }, n.attrs.text], leafText: (n) => n.attrs.text },
  },
  marks: marks as never,
});

function marksOf(r: Omit<SlideRun, "text">): Mark[] {
  const m = schema.marks;
  const out: Mark[] = [];
  if (r.link) out.push(m.link.create({ href: r.link }));
  for (const k of ["font", "size", "color"] as const) if (r[k]) out.push(m[k].create({ v: r[k] }));
  for (const k of ["bold", "italic", "underline", "strike"] as const) if (r[k]) out.push(m[k].create());
  return out;
}
export function runOf(list: readonly Mark[]): SlideRun {
  const r: SlideRun = { text: "" };
  for (const m of list) {
    const k = m.type.name as "bold";
    if (m.type.name === "link") r.link = m.attrs.href;
    else (r as Record<string, unknown>)[k] = m.attrs.v ?? true;
  }
  return r;
}

export const docOf = (t: TextBody): Node =>
  schema.nodes.doc.create(
    null,
    (t.paragraphs.length ? t.paragraphs : [{ ...usual, runs: [] } as unknown as SlideParagraph]).map((p) =>
      schema.nodes.paragraph.create(
        Object.fromEntries(Object.keys(usual).map((k) => [k, (p as Record<string, unknown>)[k] ?? usual[k]])),
        p.runs.flatMap((r): Node[] => {
          const m = marksOf(r);
          if (r.figure) return [schema.nodes.figure.create({ id: r.figure, text: r.text }, null, m)];
          return r.text.split("\n").flatMap((t, i) => [...(i ? [schema.nodes.hard_break.create(null, null, m)] : []), ...(t ? [schema.text(t, m)] : [])]);
        }),
      ),
    ),
  );

export type ParagraphEdit = { align: string; level: number; bullet: boolean; numbered?: boolean; runs: SlideRun[] };
/** The text as an edit describes it. */
export function editsOf(doc: Node): ParagraphEdit[] {
  const out: ParagraphEdit[] = [];
  doc.forEach((p) => {
    const runs: SlideRun[] = [];
    p.forEach((n) => {
      const r = { ...runOf(n.marks), text: n.isText ? (n.text ?? "") : n.type.name === "figure" ? n.attrs.text : "\n", ...(n.type.name === "figure" && { figure: n.attrs.id }) };
      const last = runs.at(-1);
      // Breaks go with the text around them, so that runs stay as few as they were.
      if (last && !last.figure && !r.figure && JSON.stringify({ ...last, text: "" }) === JSON.stringify({ ...r, text: "" })) last.text += r.text;
      else runs.push(r);
    });
    out.push({ align: p.attrs.align, level: p.attrs.level, bullet: !!p.attrs.bullet, ...(p.attrs.bullet && { numbered: p.attrs.numbered }), runs });
  });
  return out;
}
/** The text as the slide draws it. */
export function paragraphsOf(doc: Node): SlideParagraph[] {
  const runs = editsOf(doc).map((p) => p.runs);
  return runs.map((r, i) => {
    const a = doc.child(i).attrs as Record<string, unknown>;
    return { ...(Object.fromEntries(Object.entries(a).filter(([, v]) => v !== null)) as unknown as SlideParagraph), runs: r };
  });
}
/** The same for text that isn't open in the editor. `change` alters every run. */
export const editsFrom = (t: TextBody, change: (r: SlideRun) => SlideRun = (r) => r, paragraph: (p: ParagraphEdit) => ParagraphEdit = (p) => p): ParagraphEdit[] =>
  t.paragraphs.map((p) => paragraph({ align: p.align, level: p.level, bullet: !!p.bullet, ...(p.bullet && { numbered: !!p.numbered }), runs: p.runs.map(change) }));

// ----------------------------------------------------------------------------------- commands

type Attrs = Record<string, unknown>;
const each =
  (change: (n: Node) => Attrs | null): Command =>
  (s, dispatch) => {
    if (!dispatch) return true;
    const tr = s.tr;
    s.doc.nodesBetween(s.selection.from, s.selection.to, (n, pos) => {
      if (n.type.name !== "paragraph") return true;
      const a = change(n);
      if (a) tr.setNodeMarkup(pos, null, { ...n.attrs, ...a });
      return false;
    });
    dispatch(tr);
    return true;
  };
export const align = (to: string) => each(() => ({ align: to }));
const step = 27;
/** How a list paragraph is set until the library answers with what the slide's own style says. */
const listed = (level: number) => ({ margin: 18 + level * step, indent: -18 });
export const indent = (by: 1 | -1) =>
  each((n) => {
    const level = Math.min(8, Math.max(0, n.attrs.level + by));
    return level === n.attrs.level ? null : { level, margin: Math.max(0, n.attrs.margin + by * step) };
  });
export const list = (numbered: boolean): Command => (s, dispatch) => {
  let all = true;
  each((n) => ((all &&= !!n.attrs.bullet && n.attrs.numbered === numbered), null))(s, () => {});
  return each((n) => (all ? { bullet: null, numbered: false, margin: 0, indent: 0 } : { bullet: numbered ? "1." : "•", numbered, ...(!n.attrs.bullet && listed(n.attrs.level)) }))(s, dispatch);
};
/** Turns formatting on or off, or gives it a value. Works at the cursor too, for what is typed next. */
export const mark =
  (name: string, v?: string | number | boolean | null): Command =>
  (s, dispatch) => {
    const type = s.schema.marks[name];
    const { from, to, empty } = s.selection;
    const now = marksHere(s).some((m) => m.type === type);
    const on = v === undefined ? !now : v !== null && v !== false;
    const m = type.create(name === "link" ? { href: v } : typeof v === "string" || typeof v === "number" ? { v } : null);
    if (empty) dispatch?.(on ? s.tr.addStoredMark(m) : s.tr.removeStoredMark(type));
    else dispatch?.(on ? s.tr.addMark(from, to, m) : s.tr.removeMark(from, to, type));
    return true;
  };
export function marksHere(s: EditorState): readonly Mark[] {
  const { empty, $from, from, to } = s.selection;
  if (empty) return s.storedMarks ?? ($from.parent.childCount ? $from.marks() : marksOf($from.parent.attrs.look ?? {}));
  let found: readonly Mark[] | null = null;
  s.doc.nodesBetween(from, to, (n) => {
    if (n.isInline) found ??= n.marks;
    return !found;
  });
  return found ?? $from.marks();
}

const enter: Command = (s, dispatch) => {
  const p = s.selection.$from.parent;
  if (!p.content.size && p.attrs.bullet) return (p.attrs.level ? indent(-1) : each(() => ({ bullet: null, numbered: false, margin: 0, indent: 0 })))(s, dispatch);
  if (!dispatch) return true;
  const keep = marksHere(s).filter((m) => m.type.name !== "link");
  const tr = s.tr.deleteSelection();
  const look = runOf(keep);
  tr.split(tr.selection.from, 1, [{ type: p.type, attrs: { ...p.attrs, look } }]);
  dispatch(tr.setStoredMarks(keep).scrollIntoView());
  return true;
};
const back: Command = (s, dispatch) => {
  const { $from, empty } = s.selection;
  if (!empty || $from.parentOffset || !$from.parent.attrs.bullet) return false;
  return each(() => ({ bullet: null, numbered: false, margin: 0, indent: 0 }))(s, dispatch);
};
const breakLine: Command = (s, dispatch) => {
  dispatch?.(s.tr.replaceSelectionWith(schema.nodes.hard_break.create(null, null, marksHere(s) as Mark[]), false));
  return true;
};

/** Text typed where there is none yet looks like what was there, or like the layout says. */
const inherit = new Plugin({
  appendTransaction(trs, old, s) {
    const { $from, empty } = s.selection;
    if (!empty || s.storedMarks || $from.parent.childCount) return null;
    const look = $from.parent.attrs.look;
    const typed = trs.some((t) => t.docChanged) && old.selection.$from.parent.childCount > 0;
    const next = typed ? marksHere(old).filter((m) => m.type.name !== "link") : marksOf(look ?? {});
    return next.length ? s.tr.setStoredMarks(next) : null;
  },
});

export const plugins = (tab: (by: 1 | -1) => boolean, leave: () => void) => [
  keymap({
    Enter: enter,
    "Shift-Enter": breakLine,
    Backspace: chainCommands(deleteSelection, back, joinBackward),
    Delete: chainCommands(deleteSelection, joinForward),
    "Mod-a": selectAll,
    Tab: (s, d) => tab(1) || indent(1)(s, d),
    "Shift-Tab": (s, d) => tab(-1) || indent(-1)(s, d),
    Escape: () => (leave(), true),
  }),
  inherit,
  history({ newGroupDelay: 600 }),
];
export { redo as redoTyping, undo as undoTyping };
export const cursorAt = (doc: Node, end: boolean) => (end ? TextSelection.atEnd(doc) : TextSelection.create(doc, 1, doc.content.size - 1));

/** Office's own steps for shrinking text, with lines closer together from the second one on. */
export const steps = [1, 0.925, 0.85, 0.775, 0.7, 0.625, 0.55, 0.475, 0.4, 0.325, 0.25];
export const tightAt = (scale: number) => (scale >= 1 ? 0 : scale < 0.9 ? 0.2 : 0.1);
/** Shrinks text until it stays inside its box, and says by how much. */
export function fitText(flow: HTMLElement, room: number, from = 1, tight = tightAt(from)): number {
  const set = (k: number, t: number) => {
    flow.style.setProperty("--k", String(k));
    flow.style.setProperty("--tight", String(t));
  };
  set(from, tight);
  for (const k of steps) {
    if (flow.offsetHeight <= room + 1) break;
    if (k < from) set((from = k), tightAt(k));
  }
  return from;
}

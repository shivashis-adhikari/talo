import { Fragment, Schema, type DOMOutputSpec, type Mark, type Node } from "prosemirror-model";
import type { Block, DocStyle, DocView, Inline, Marks, Op, Paragraph, ParagraphBlock } from "../types.ts";
import { fontStack, layoutCss, lineOf } from "./fonts.ts";

const attrs = <T extends Record<string, unknown>>(a: T) => Object.fromEntries(Object.entries(a).map(([k, v]) => [k, { default: v }]));

/** Turns a picture's place inside the file into an address the browser can load. */
export type Media = (part: string) => string;

export const makeSchema = (media: Media, fontOf: (style: string) => string, file = "") =>
  new Schema({
    nodes: {
      doc: { content: "block+" },
      paragraph: {
        group: "block",
        content: "inline*",
        attrs: attrs({ id: "", hash: "", style: "Normal", align: null, list: null, indent: null, line: null, page_break: false, layout: null, locked: null }),
        toDOM(n) {
          const a = n.attrs;
          const style = [
            a.layout && layoutCss(a.layout, fontOf(a.style)),
            a.align && `text-align:${a.align === "both" ? "justify" : a.align}`,
            a.indent != null && `padding-left:${a.indent}pt`,
            a.line != null && `line-height:${(a.line * lineOf(fontOf(a.style))).toFixed(4)}`,
          ]
            .filter(Boolean)
            .join(";");
          return ["p", { "data-style": a.style, "data-id": a.id, ...(style && { style }), ...(a.locked && { "data-locked": "", contenteditable: "false" }) }, 0];
        },
        parseDOM: [
          { tag: "h1", attrs: { style: "Heading1" } },
          { tag: "h2", attrs: { style: "Heading2" } },
          { tag: "h3", attrs: { style: "Heading3" } },
          { tag: "h4, h5, h6", attrs: { style: "Heading4" } },
          { tag: "blockquote", attrs: { style: "Quote" } },
          { tag: "li", getAttrs: (el) => ({ list: { num: el.parentElement?.tagName === "OL" ? "number" : "bullet", level: Math.max(0, depth(el) - 1) } }) },
          {
            tag: "p",
            getAttrs: (el) => ({
              style: el.dataset.style || "Normal",
              align: ["center", "right", "justify"].includes(el.style.textAlign) ? el.style.textAlign : null,
              list: el.dataset.list ? JSON.parse(el.dataset.list) : null,
            }),
          },
          { tag: "div" },
        ],
      },
      table: {
        group: "block",
        content: "table_row+",
        isolating: true,
        attrs: attrs({ id: "", hash: "", columns: [] as number[], borders: null }),
        toDOM(n) {
          const total = n.attrs.columns.reduce((a: number, b: number) => a + b, 0) || 1;
          return [
            "table",
            { "data-id": n.attrs.id, style: `width:${total}pt;${n.attrs.borders ? `--rule:#${n.attrs.borders}` : "--rule:transparent"}` },
            ["colgroup", { contenteditable: "false" }, ...n.attrs.columns.map((w: number): DOMOutputSpec => ["col", { style: `width:${(w / total) * 100}%` }])],
            ["tbody", 0],
          ];
        },
      },
      table_row: { content: "table_cell+", attrs: attrs({ header: false }), toDOM: () => ["tr", 0] },
      table_cell: {
        content: "block+",
        isolating: true,
        attrs: attrs({ span: 1, rows: 1, fill: null, color: null, bold: false, valign: null }),
        toDOM(n) {
          const a = n.attrs;
          const style = [a.fill && `background:#${a.fill}`, a.color && `color:#${a.color}`, a.bold && "font-weight:700", a.valign && `vertical-align:${a.valign === "center" ? "middle" : a.valign}`].filter(Boolean).join(";");
          return ["td", { colspan: a.span, rowspan: a.rows, ...(style && { style }) }, 0];
        },
      },
      other: {
        group: "block",
        atom: true,
        selectable: false,
        attrs: attrs({ id: "", label: "" }),
        toDOM: (n) => ["div", { class: "kept", "data-id": n.attrs.id }, n.attrs.label],
      },
      text: { group: "inline" },
      hard_break: { group: "inline", inline: true, selectable: false, toDOM: () => ["br"], parseDOM: [{ tag: "br" }] },
      object: {
        group: "inline",
        inline: true,
        atom: true,
        attrs: attrs({ id: "", kind: "", text: "", src: null, width: null, height: null, alt: null }),
        toDOM(n) {
          const a = n.attrs;
          const size = a.width ? `width:${a.width}pt;${a.height ? `aspect-ratio:${a.width}/${a.height}` : ""}` : "";
          // Kept on the clipboard, so that cutting a picture and pasting it elsewhere in the same
          // file moves it.
          const own = { "data-object": JSON.stringify(a), "data-file": file };
          if (a.src) return ["img", { ...own, class: "picture", src: media(a.src), alt: a.alt ?? "", style: size, draggable: "false" }];
          const text = a.kind === "page_break" || a.kind === "column_break" ? "" : a.text || a.alt || "Object";
          return ["span", { ...own, class: `object ${a.kind}`, ...(a.alt && { title: a.alt }), style: a.kind === "footnote" ? "" : size }, text];
        },
        parseDOM: [{ tag: "[data-object]", getAttrs: (el) => (file && el.dataset.file === file ? JSON.parse(el.dataset.object ?? "{}") : false) }],
      },
      figure: {
        group: "inline",
        inline: true,
        atom: true,
        attrs: attrs({ id: "", text: "" }),
        toDOM: (n) => ["span", { class: "figure", "data-figure": n.attrs.id, "data-file": file }, n.attrs.text],
        leafText: (n) => n.attrs.text,
        // In another file the number arrives as ordinary text.
        parseDOM: [{ tag: "[data-figure]", getAttrs: (el) => (file && el.dataset.file === file ? { id: el.dataset.figure, text: el.textContent } : false) }],
      },
    },
    marks: {
      // The order here is the order they nest in, so a link wraps everything inside it.
      link: { attrs: { href: {} }, inclusive: false, toDOM: (m) => ["a", { href: m.attrs.href, title: m.attrs.href, rel: "noopener noreferrer" }, 0], parseDOM: [{ tag: "a[href]", getAttrs: (el) => (/^(https?|mailto):/i.test(el.getAttribute("href") ?? "") ? { href: el.getAttribute("href") } : false) }] },
      tracked: { attrs: { kind: {}, author: { default: "" } }, inclusive: false, toDOM: (m) => [m.attrs.kind.startsWith("del") ? "del" : "ins", { title: `${m.attrs.kind.startsWith("del") ? "Deleted" : "Added"} by ${m.attrs.author}` }, 0] },
      font: { attrs: { name: {} }, toDOM: (m) => ["span", { style: `font-family:${fontStack(m.attrs.name)}`, "data-font": m.attrs.name }, 0], parseDOM: [{ tag: "span[data-font]", getAttrs: (el) => ({ name: el.dataset.font }) }] },
      size: { attrs: { pt: {} }, toDOM: (m) => ["span", { style: `font-size:${m.attrs.pt}pt` }, 0], parseDOM: [{ style: "font-size", getAttrs: (v) => (/^[\d.]+pt$/.test(v) ? { pt: parseFloat(v) } : false) }] },
      color: { attrs: { hex: {} }, toDOM: (m) => ["span", { style: `color:#${m.attrs.hex}` }, 0], parseDOM: [{ style: "color", getAttrs: (v) => hex(v) }] },
      highlight: { attrs: { hex: {} }, toDOM: (m) => ["span", { style: `background-color:#${m.attrs.hex}` }, 0], parseDOM: [{ tag: "mark", attrs: { hex: "FFFF00" } }] },
      script: { attrs: { at: {} }, excludes: "script", toDOM: (m) => [m.attrs.at === "sub" ? "sub" : "sup", 0], parseDOM: [{ tag: "sub", attrs: { at: "sub" } }, { tag: "sup", attrs: { at: "super" } }] },
      bold: { toDOM: () => ["strong", 0], parseDOM: [{ tag: "strong" }, { tag: "b" }, { style: "font-weight", getAttrs: (v) => (/^(bold(er)?|[6-9]\d\d)$/.test(v) ? null : false) }] },
      italic: { toDOM: () => ["em", 0], parseDOM: [{ tag: "em" }, { tag: "i" }, { style: "font-style=italic" }] },
      underline: { toDOM: () => ["u", 0], parseDOM: [{ tag: "u" }] },
      strike: { toDOM: () => ["s", 0], parseDOM: [{ tag: "s" }, { tag: "del" }, { tag: "strike" }] },
    },
  });
export type Doc = ReturnType<typeof makeSchema>;

const depth = (el: Element | null): number => (el ? (/^(UL|OL)$/.test(el.tagName) ? 1 : 0) + depth(el.parentElement) : 0);
function hex(css: string): { hex: string } | false {
  const m = /^rgba?\((\d+), ?(\d+), ?(\d+)/.exec(css);
  const h = m ? m.slice(1, 4).map((n) => Number(n).toString(16).padStart(2, "0")).join("") : /^#([0-9a-f]{6})$/i.exec(css)?.[1];
  return h && !/^(000000|ffffff)$/i.test(h) ? { hex: h.toUpperCase() } : false;
}

// ------------------------------------------------------------------- between the file and editor

const names: [keyof Marks, string, string | null][] = [
  ["bold", "bold", null],
  ["italic", "italic", null],
  ["underline", "underline", null],
  ["strike", "strike", null],
  ["color", "color", "hex"],
  ["highlight", "highlight", "hex"],
  ["size", "size", "pt"],
  ["font", "font", "name"],
  ["script", "script", "at"],
  ["link", "link", "href"],
];

function marksIn(schema: Doc, m: Marks): Mark[] {
  return names.flatMap(([key, mark, attr]) => (m[key] ? [schema.marks[mark].create(attr ? { [attr]: m[key] } : null)] : []));
}
function marksOut(marks: readonly Mark[]): Marks {
  const out: Record<string, unknown> = {};
  for (const [key, mark, attr] of names) {
    const m = marks.find((x) => x.type.name === mark);
    if (m) out[key] = attr ? m.attrs[attr] : true;
  }
  return out as Marks;
}

function inlineIn(schema: Doc, i: Inline): Node[] {
  const n = schema.nodes;
  if (i.type === "object") return [n.object.create({ ...i })];
  const marks = marksIn(schema, i);
  if (i.type === "figure") return [n.figure.create({ id: i.id, text: i.text }, null, marks)];
  if (i.tracked) marks.push(schema.marks.tracked.create(i.tracked));
  return i.text.split("\n").flatMap((t, k) => [...(k ? [n.hard_break.create(null, null, marks)] : []), ...(t ? [schema.text(t, marks)] : [])]);
}

export function blockIn(schema: Doc, b: Block): Node {
  const n = schema.nodes;
  if (b.type === "other") return n.other.create({ id: b.id, label: b.label });
  if (b.type === "table") {
    return n.table.create(
      { id: b.id, hash: b.hash, columns: b.columns, borders: b.borders },
      b.rows.map((r) => n.table_row.create({ header: r.header }, r.cells.map((c) => n.table_cell.create({ ...c }, c.blocks.map((x) => blockIn(schema, x)))))),
    );
  }
  const layout = Object.keys(b.layout).length ? b.layout : null;
  return n.paragraph.create(
    { id: b.id, hash: b.hash, style: b.style ?? "Normal", align: b.align ?? null, list: b.list ?? null, indent: b.indent ?? null, line: b.line ?? null, page_break: !!b.page_break, layout, locked: b.locked ?? null },
    Fragment.from((b.inlines ?? []).flatMap((i) => inlineIn(schema, i))),
  );
}
export const docIn = (schema: Doc, v: DocView): Node => schema.nodes.doc.create(null, v.blocks.length ? v.blocks.map((b) => blockIn(schema, b)) : [schema.nodes.paragraph.create({ id: freshId() })]);

export function paragraphOut(p: Node): Paragraph {
  const a = p.attrs;
  const inlines: Inline[] = [];
  p.forEach((c) => {
    if (c.type.name === "object") {
      inlines.push({ type: "object", ...(c.attrs as { id: string; kind: string }) } as Inline);
      return;
    }
    const marks = marksOut(c.marks);
    if (c.type.name === "figure") {
      inlines.push({ type: "figure", id: c.attrs.id, text: c.attrs.text, ...marks });
      return;
    }
    const text = c.type.name === "hard_break" ? "\n" : (c.text ?? "");
    const t = c.marks.find((m) => m.type.name === "tracked");
    const tracked = t ? { kind: t.attrs.kind as string, author: t.attrs.author as string } : undefined;
    const last = inlines.at(-1);
    if (last?.type === "text" && JSON.stringify(marksOf(last)) === JSON.stringify(marks) && JSON.stringify(last.tracked) === JSON.stringify(tracked)) last.text += text;
    else inlines.push({ type: "text", text, ...marks, ...(tracked && { tracked }) });
  });
  return {
    style: a.style,
    ...(a.align && { align: a.align }),
    ...(a.list && { list: a.list }),
    ...(a.indent != null && { indent: a.indent }),
    ...(a.line != null && { line: a.line }),
    ...(a.page_break && { page_break: true }),
    ...(inlines.length && { inlines }),
  };
}
const marksOf = ({ type: _, text: __, tracked: ___, ...m }: Inline & { type: "text" }) => m;

/** Eight hexadecimal digits below 80000000, which is what Office allows for a paragraph's address. */
export const freshId = () => ((crypto.getRandomValues(new Uint32Array(1))[0] & 0x7fffffff) | 1).toString(16).toUpperCase().padStart(8, "0");

type Known = { hash: string; content: string | null; table: string | null };
/** What the library has: every block's fingerprint, its content, and the table it sits in. */
export type Baseline = Map<string, Known>;

/** Editor nodes never change, so what each one says only has to be written out once. */
const written = new WeakMap<Node, string>();
export function contentOf(p: Node): string {
  let c = written.get(p);
  if (c === undefined) written.set(p, (c = JSON.stringify(paragraphOut(p))));
  return c;
}

/** Visits every block together with the one before it in the same page, or table cell. */
function blocks(doc: Node, see: (b: Node, after: string | null, table: string | null) => void) {
  const walk = (parent: Node, table: string | null) => {
    let after: string | null = parent.type.name === "doc" ? "start" : null;
    parent.forEach((b) => {
      see(b, after, table);
      after = b.attrs.id;
      if (b.type.name === "table") b.forEach((row) => row.forEach((cell) => walk(cell, table ?? b.attrs.id)));
    });
  };
  walk(doc, null);
}

export function baselineOf(doc: Node): Baseline {
  const base: Baseline = new Map();
  blocks(doc, (b, _, table) => base.set(b.attrs.id, { hash: b.attrs.hash ?? "", content: b.type.name === "paragraph" ? contentOf(b) : null, table }));
  return base;
}

/** The edits that turn what the library has into what is on screen. New paragraphs go first: when a
    paragraph with a picture is split, the picture has to be found before it leaves the old one. */
export function difference(base: Baseline, doc: Node): Op[] {
  const added: Op[] = [];
  const changed: Op[] = [];
  const here = new Set<string>();
  const on = (hash: string) => (hash ? { base: hash } : {});
  blocks(doc, (b, after) => {
    const { id } = b.attrs;
    here.add(id);
    if (b.type.name !== "paragraph") return;
    const old = base.get(id);
    if (!old) added.push({ op: "insert_paragraph", after, id, paragraph: paragraphOut(b) });
    else if (old.content !== contentOf(b)) changed.push({ op: "replace_paragraph", block: id, ...on(old.hash), paragraph: paragraphOut(b) });
  });
  const removed = [...base].filter(([id, k]) => !here.has(id) && (k.table === null || here.has(k.table))).map(([id, k]): Op => ({ op: "delete_block", block: id, ...on(k.hash) }));
  return [...added, ...changed, ...removed];
}

/** The same document without fingerprints, which would make equal text look different. */
export function bare(n: Node): Node {
  if (n.isTextblock || n.isLeaf) return n.attrs.hash ? n.type.create({ ...n.attrs, hash: "" }, n.content, n.marks) : n;
  const kids: Node[] = [];
  n.forEach((c) => kids.push(bare(c)));
  return n.type.create(n.attrs.hash ? { ...n.attrs, hash: "" } : n.attrs, kids);
}

/** Puts edits that are not saved yet back into a newer version of the document. Returns the edits
    that no longer fit because someone else changed the same paragraph. */
export function merge(base: Baseline, mine: Node, fresh: Node): { doc: Node; lost: Op[] } {
  const now = baselineOf(fresh);
  const local = difference(base, mine);
  if (!local.length) return { doc: fresh, lost: [] };
  const nodes = new Map<string, Node>();
  blocks(mine, (b) => nodes.set(b.attrs.id, b));
  const keep = new Map<string, Node>();
  const gone = new Set<string>();
  const follow = new Map<string, Node[]>();
  const lost: Op[] = [];
  const same = (id: string) => now.has(id) && (now.get(id)?.hash === base.get(id)?.hash || now.get(id)?.content === base.get(id)?.content);
  for (const op of local) {
    const id = (op.block ?? op.id) as string;
    const node = nodes.get(id);
    if (op.op === "delete_block") same(id) ? gone.add(id) : now.has(id) && lost.push(op);
    else if (!node || now.get(id)?.content === contentOf(node)) continue;
    else if (now.has(id) && (op.op === "insert_paragraph" || same(id))) keep.set(id, node);
    else if (op.op === "insert_paragraph") {
      const after = op.after as string | null;
      if (after && (after === "start" || now.has(after) || nodes.has(after))) follow.set(after, [...(follow.get(after) ?? []), node]);
      else lost.push(op);
    } else lost.push(op);
  }
  const put = (out: Node[], b: Node) => {
    out.push(b);
    follow.get(b.attrs.id)?.forEach((x) => put(out, x));
  };
  const build = (n: Node): Node => {
    if (n.isTextblock || n.isLeaf) return n;
    const out: Node[] = [];
    if (n.type.name === "doc") follow.get("start")?.forEach((x) => put(out, x));
    n.forEach((c) => {
      const id = c.attrs.id as string | undefined;
      if (id && gone.has(id)) follow.get(id)?.forEach((x) => put(out, x));
      else put(out, (id && keep.get(id)) || build(c));
    });
    if (!out.length) out.push(n.child(0));
    return n.type.create(n.attrs, out);
  };
  return { doc: build(fresh), lost };
}

/** The formatting a style already gives, so that switching styles doesn't leave the old look behind. */
export const styleMarks = (schema: Doc, s: DocStyle | undefined): Mark[] => (s ? (["bold", "italic", "underline"] as const).filter((k) => s[k]).map((k) => schema.marks[k].create()) : []);

export const isParagraph = (b: Block | null | undefined): b is ParagraphBlock => b?.type === "paragraph";

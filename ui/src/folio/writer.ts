import { DOMSerializer, type Node } from "prosemirror-model";
import { EditorState, NodeSelection, Plugin, Selection, TextSelection, type Command } from "prosemirror-state";
import { EditorView, type NodeView } from "prosemirror-view";
import { media } from "../api";
import type { Spot } from "../editor/Frame";
import type { OpenFile, Typing } from "../editor/file";
import type { Block, DocView, Op } from "../types";
import { isMod } from "../words";
import { addresses, keys, localHistory, OWN, plainTables, redoTyping, shorthand, undoTyping } from "./commands";
import { extrasKey, extrasPlugin, textOf, type Extras } from "./marks";
import { pagesPlugin, type Pages } from "./pages";
import { bare, baselineOf, blockIn, contentOf, difference, docIn, makeSchema, merge, type Baseline, type Doc } from "./schema";

/** Pictures get a corner to drag. Everything else that sits in the text is drawn as the model says. */
function picture(first: Node, view: EditorView, at: () => number | undefined, live: boolean): NodeView {
  const draw = (n: Node) => DOMSerializer.renderSpec(document, n.type.spec.toDOM?.(n) ?? ["span"]).dom as HTMLElement;
  if (!first.attrs.src || !live) return { dom: draw(first) };
  let node = first;
  const dom = document.createElement("span");
  dom.className = "picture-box";
  let img = draw(node);
  const corner = document.createElement("span");
  corner.className = "corner";
  dom.append(img, corner);
  corner.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    e.stopPropagation();
    corner.setPointerCapture(e.pointerId);
    const box = img.getBoundingClientRect();
    const scale = box.width / img.offsetWidth || 1;
    const ratio = box.height / box.width || 1;
    const room = view.dom.clientWidth - parseFloat(getComputedStyle(view.dom).paddingLeft) - parseFloat(getComputedStyle(view.dom).paddingRight);
    const from = e.clientX;
    let width = img.offsetWidth;
    const move = (m: PointerEvent) => {
      if (!m.buttons) return corner.releasePointerCapture(m.pointerId);
      width = Math.round(Math.max(16, Math.min(room, box.width / scale + (m.clientX - from) / scale)));
      img.style.width = `${width}px`;
    };
    const end = () => {
      corner.removeEventListener("pointermove", move);
      const pos = at();
      const pt = Math.round(width * 7.5) / 10;
      if (pos !== undefined && Math.abs(pt - (node.attrs.width ?? 0)) > 0.5) view.dispatch(view.state.tr.setNodeMarkup(pos, null, { ...node.attrs, width: pt, height: Math.round(pt * ratio * 10) / 10 }));
    };
    corner.addEventListener("pointermove", move);
    corner.addEventListener("lostpointercapture", end, { once: true });
  });
  return {
    dom,
    update(next) {
      if (next.type !== node.type || next.attrs.src !== node.attrs.src) return false;
      node = next;
      const now = draw(node);
      img.replaceWith(now);
      img = now;
      return true;
    },
    stopEvent: (e) => e.target === corner,
    ignoreMutation: () => true,
  };
}

const quiet: Extras = { lists: {}, suggestions: [], comments: [], focus: null, found: [], current: -1, quiet: false };

type Attrs = Node["attrs"];
type Hooks = {
  pages: (p: Pages) => void;
  picture?: (f: File) => void;
  table?: (rows: string[][]) => void;
  addRow?: (after: number) => void;
  pressed?: (what: { link?: string; comment?: string; suggestion?: string; figure?: string; picture?: string }) => void;
};

/** The text of one document on screen. Typing is kept here until there is a pause, and then sent
    as edits to the paragraphs it touched. */
export class Writer implements Typing {
  readonly view: EditorView;
  readonly schema: Doc;
  private base: Baseline;
  private timer = 0;
  private since = 0;
  private refused: Node | null = null;
  private sending: Promise<void> = Promise.resolve();
  private last: { doc: Node; base: Baseline; ops: Op[] } | null = null;
  data: DocView;
  private watchers = new Set<() => void>();
  private version = 0;
  watch = (f: () => void) => {
    this.watchers.add(f);
    return () => void this.watchers.delete(f);
  };
  count = () => this.version;
  private tell() {
    this.version++;
    this.watchers.forEach((f) => f());
  }

  private file?: OpenFile<DocView>;

  constructor(host: HTMLElement, id: string, data: DocView, hooks: Hooks, file?: OpenFile<DocView>) {
    this.data = data;
    this.file = file;
    const styles = () => this.styles;
    this.schema = makeSchema(
      (part) => media(id, part, file?.stamp),
      (style) => this.styles.get(style)?.font ?? "Calibri",
      id,
    );
    const doc = docIn(this.schema, data);
    this.base = baselineOf(doc);
    this.view = new EditorView(host, {
      state: EditorState.create({
        doc: bare(doc),
        plugins: [
          pagesPlugin(() => ({ page: this.data.page, styles: this.styles, footnotes: this.data.footnotes }), hooks.pages),
          extrasPlugin({ ...quiet, lists: data.lists }),
          ...(file ? [keys(styles, (at) => hooks.addRow?.(at)), shorthand(styles), addresses(), localHistory()] : []),
          new Plugin({ view: () => ({ update: () => this.tell() }) }),
        ],
      }),
      editable: () => !!file,
      attributes: { spellcheck: "true", role: "textbox", "aria-multiline": "true", "aria-label": "Document text" },
      nodeViews: { object: (node, view, at) => picture(node, view, at, !!file) },
      transformPasted: (s) => plainTables(s, this.schema),
      // The editor would swallow these four, and they belong to the menus.
      handleDOMEvents: { keydown: (_, e) => isMod(e) && /^[bizy]$/i.test(e.key) },
      handlePaste: (_, e) => this.pasted(e, hooks),
      handleDrop: (_, e) => {
        const f = [...(e.dataTransfer?.files ?? [])].find((x) => x.type.startsWith("image/"));
        if (f) hooks.picture?.(f);
        return !!f;
      },
      handleClickOn: (_v, _p, node, pos, e) => {
        if (node.type.name === "figure" || node.type.name === "object") {
          if (node.type.name === "object" && node.attrs.src && file) {
            this.view.dispatch(this.view.state.tr.setSelection(NodeSelection.create(this.view.state.doc, pos)));
            if (e.detail === 2) hooks.pressed?.({ picture: node.attrs.id });
          }
          if (node.type.name === "figure" && e.detail === 2) hooks.pressed?.({ figure: node.attrs.id });
        }
        return false;
      },
      handleClick: (_v, _pos, e) => {
        const at = e.target as HTMLElement;
        const link = at.closest("a")?.getAttribute("href");
        if (link && (e.metaKey || e.ctrlKey || !file)) hooks.pressed?.({ link });
        const c = at.closest<HTMLElement>("[data-comment]");
        const s = at.closest<HTMLElement>("[data-suggestion]");
        if (c) hooks.pressed?.({ comment: c.dataset.comment });
        else if (s && (at.closest("ins, del") || !file)) hooks.pressed?.({ suggestion: s.dataset.suggestion });
        return false;
      },
      dispatchTransaction: (tr) => {
        this.view.updateState(this.view.state.apply(tr));
        if (tr.docChanged && !tr.getMeta(OWN)) this.typed();
      },
    });
    // Following a link needs a modifier while editing, so a plain click must not leave the page.
    this.view.dom.addEventListener("click", (e) => (e.target as HTMLElement).closest("a") && e.preventDefault());
  }

  get styles() {
    if (this.stylesOf !== this.data.styles) {
      this.stylesOf = this.data.styles;
      this.byId = new Map(this.data.styles.map((s) => [s.id, s]));
    }
    return this.byId;
  }
  private stylesOf: DocView["styles"] | null = null;
  private byId = new Map<string, DocView["styles"][number]>();

  destroy() {
    clearTimeout(this.timer);
    this.view.destroy();
  }

  // ------------------------------------------------------------------------------------ saving

  pending = (): Op[] => {
    const { doc } = this.view.state;
    if (this.last?.doc !== doc || this.last.base !== this.base) this.last = { doc, base: this.base, ops: difference(this.base, doc) };
    return this.last.ops;
  };

  private typed() {
    // The window only has to know that something is unsaved, not about every letter.
    if (this.file?.mode !== "edit") return void this.file?.changed();
    if (!this.since) queueMicrotask(() => this.file?.changed());
    const now = Date.now();
    this.since ||= now;
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.flush(), now - this.since > 4000 ? 0 : 700);
  }

  flush = (): Promise<void> => {
    clearTimeout(this.timer);
    this.sending = this.sending.then(async () => {
      this.since = 0;
      const file = this.file;
      if (!file || file.mode !== "edit" || this.view.isDestroyed) return;
      // A character that is still being composed isn't text yet.
      if (this.view.composing) return void (this.timer = window.setTimeout(() => void this.flush(), 300));
      const ops = this.pending();
      // Something the library refused is not sent again until it has been changed.
      if (!ops.length || this.refused === this.view.state.doc) return;
      const sent = new Map<string, string>();
      this.view.state.doc.descendants((n) => void (n.isTextblock && sent.set(n.attrs.id, contentOf(n))));
      const had = this.base;
      const a = await file.commit(ops);
      if (this.view.isDestroyed) return;
      // When the whole file was loaded again, reset() has already taken care of this.
      if (a?.blocks && this.base === had) this.settle(a.blocks, sent);
      else if (!a && JSON.stringify(this.pending()) === JSON.stringify(ops)) this.refused = this.view.state.doc;
    });
    return this.sending;
  };

  /** Takes over what the library made of the paragraphs that were sent, such as the number of a
      list that was just started. */
  private settle(blocks: Record<string, Block | null>, sent: Map<string, string>) {
    const base = new Map(this.base);
    const places = new Map<string, { node: Node; pos: number; table: string | null }>();
    this.view.state.doc.forEach((b, offset) => {
      if (b.isTextblock) places.set(b.attrs.id, { node: b, pos: offset, table: null });
      else if (b.type.name === "table") b.descendants((n, p) => void (n.isTextblock && places.set(n.attrs.id, { node: n, pos: offset + 1 + p, table: b.attrs.id })));
    });
    const tr = this.view.state.tr.setMeta(OWN, true).setMeta("addToHistory", false);
    for (const [id, block] of Object.entries(blocks)) {
      const old = base.get(id);
      const table = old?.table ?? places.get(id)?.table;
      // A table's fingerprint covers its cells, so it has to be asked for again.
      if (table && base.has(table)) base.set(table, { ...base.get(table)!, hash: "" });
      if (!block) {
        base.delete(id);
        continue;
      }
      if (block.type !== "paragraph") continue;
      const node = blockIn(this.schema, block);
      base.set(id, { hash: block.hash, content: contentOf(node), table: table ?? null });
      const here = places.get(id);
      if (!here) continue;
      const at = tr.mapping.map(here.pos);
      const attrs: Attrs = { ...node.attrs, hash: "" };
      if (contentOf(here.node) === sent.get(id)) {
        if (contentOf(here.node) !== contentOf(node) && !here.node.content.eq(node.content)) tr.replaceWith(at + 1, at + 1 + here.node.content.size, node.content);
        if (JSON.stringify(here.node.attrs) !== JSON.stringify(attrs)) tr.setNodeMarkup(at, null, attrs);
      } else if (JSON.stringify(here.node.attrs.list) !== JSON.stringify(attrs.list) && here.node.attrs.list && attrs.list && /^(bullet|number)$/.test(here.node.attrs.list.num)) tr.setNodeMarkup(at, null, { ...here.node.attrs, list: { ...here.node.attrs.list, num: attrs.list.num } });
    }
    this.base = base;
    if (this.file) this.data = this.file.view;
    tr.setMeta(extrasKey, { lists: this.data.lists });
    this.view.dispatch(tr);
  }

  private forgetting = false;
  /** What is on screen but not in the file is dropped the next time the file is loaded. */
  forget = () => void (this.forgetting = true);

  /** Shows the newest version of the file, keeping anything that is not saved yet. */
  reset = () => {
    if (!this.file || this.view.isDestroyed) return;
    this.data = this.file.view;
    const loaded = docIn(this.schema, this.data);
    const { doc, lost } = this.forgetting ? { doc: loaded, lost: [] } : merge(this.base, this.view.state.doc, loaded);
    this.forgetting = false;
    this.base = baselineOf(loaded);
    this.show(bare(doc));
    if (lost.length) void this.file.lost(lost);
    if (this.pending().length) this.typed();
  };

  /** Swaps in another document by replacing only what differs, so the cursor stays put. */
  private show(next: Node) {
    const { state } = this.view;
    const tr = state.tr.setMeta(OWN, true).setMeta("addToHistory", false).setMeta(extrasKey, { lists: this.data.lists });
    const start = state.doc.content.findDiffStart(next.content);
    if (start !== null) {
      const end = state.doc.content.findDiffEnd(next.content);
      if (end) {
        const overlap = Math.max(0, start - Math.min(end.a, end.b));
        try {
          tr.replace(start, end.a + overlap, next.slice(start, end.b + overlap));
        } catch {
          // Falls through to replacing everything below.
        }
      }
      if (!tr.doc.eq(next)) tr.replaceWith(0, tr.doc.content.size, next.content);
    }
    this.view.dispatch(tr);
  }

  undo = () => undoTyping(this.view.state, this.view.dispatch);
  redo = () => redoTyping(this.view.state, this.view.dispatch);

  // ----------------------------------------------------------------------------------- working

  run = (c: Command) => {
    c(this.view.state, this.view.dispatch, this.view);
    this.view.focus();
  };
  extras(x: Partial<Extras>) {
    this.view.dispatch(this.view.state.tr.setMeta(extrasKey, x).setMeta("addToHistory", false));
  }

  find(id: string): { node: Node; pos: number } | null {
    let hit: { node: Node; pos: number } | null = null;
    this.view.state.doc.descendants((node, pos) => {
      if (!hit && node.attrs.id === id && !node.isInline) hit = { node, pos };
      return !hit;
    });
    return hit;
  }

  go = (target: string) => {
    const at = this.find(target);
    if (!at) return;
    const el = this.view.nodeDOM(at.pos);
    if (at.node.isTextblock && this.file) this.view.dispatch(this.view.state.tr.setSelection(TextSelection.near(this.view.state.doc.resolve(at.pos + 1))));
    if (el instanceof HTMLElement) {
      el.scrollIntoView({ block: "center", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
      el.animate([{ backgroundColor: "#ffd76a80" }, { backgroundColor: "#ffd76a00" }], { duration: 1400, easing: "ease-out" });
    }
  };

  /** Where something new goes: after the block with the cursor, or the nearest one before it that
      the library knows about. */
  anchor(): string | null {
    let after: string | null = "start";
    const at = this.block()?.id;
    let past = false;
    this.view.state.doc.forEach((b) => {
      if (!past && this.base.has(b.attrs.id)) after = b.attrs.id;
      past ||= b.attrs.id === at;
    });
    return after;
  }

  /** The block the cursor is in, at the level of the page. */
  block(): { node: Node; pos: number; id: string } | null {
    const { $from } = this.view.state.selection;
    if (!$from.depth) {
      const node = $from.nodeAfter;
      return node ? { node, pos: $from.pos, id: node.attrs.id } : null;
    }
    const node = $from.node(1);
    return { node, pos: $from.before(1), id: node.attrs.id };
  }

  /** The cell the cursor is in: its table, row, and column counted without merged cells. */
  cell(): { table: Node; row: number; column: number } | null {
    const { $from } = this.view.state.selection;
    for (let d = $from.depth; d > 2; d--)
      if ($from.node(d).type.name === "table_cell") {
        const row = $from.node(d - 1);
        let column = 0;
        for (let i = 0; i < $from.index(d - 1); i++) column += row.child(i).attrs.span;
        return { table: $from.node(d - 2), row: $from.index(d - 2), column };
      }
    return null;
  }

  /** Puts the cursor in a cell of the table that is block `n`, or in the nearest one if that row or
      column is gone. Counted, because a table's address changes along with its first cell. */
  toCell(n: number, row: number, column: number) {
    const { doc } = this.view.state;
    const table = doc.maybeChild(n);
    if (table?.type.name !== "table") return;
    let pos = 2;
    for (let i = 0; i < n; i++) pos += doc.child(i).nodeSize;
    const r = Math.min(row, table.childCount - 1);
    for (let i = 0; i < r; i++) pos += table.child(i).nodeSize;
    const cells = table.child(r);
    for (let i = 0, c = cells.child(0).attrs.span; c <= column && i < cells.childCount - 1; c += cells.child(++i).attrs.span) pos += cells.child(i).nodeSize;
    this.view.dispatch(this.view.state.tr.setSelection(TextSelection.near(this.view.state.doc.resolve(pos + 1))).scrollIntoView());
    this.view.focus();
  }

  spot = (): Spot | null => {
    const { from, to, $from } = this.view.state.selection;
    const p = $from.parent.isTextblock ? $from.parent : null;
    if (!p) return null;
    const { text, at } = textOf(p);
    const start = $from.start();
    const end = Math.min(to, start + p.content.size);
    const a = at.findIndex((x) => x >= from - start);
    const b = at.findIndex((x) => x >= end - start);
    return { target: p.attrs.id, quote: text.slice(a, b < 0 ? undefined : b), place: text.slice(0, 80) || "Empty paragraph" };
  };

  /** Where in the text a search finds something. */
  search(query: string, exact: boolean): { from: number; to: number }[] {
    if (!query) return [];
    const out: { from: number; to: number }[] = [];
    const low = (t: string) => (exact ? t : t.toLowerCase());
    const q = low(query);
    this.view.state.doc.descendants((n, pos) => {
      if (!n.isTextblock) return true;
      const { text, at } = textOf(n);
      const t = low(text);
      for (let i = t.indexOf(q); i >= 0; i = t.indexOf(q, i + q.length)) out.push({ from: pos + 1 + at[i], to: pos + 1 + at[i + q.length - 1] + 1 });
      return false;
    });
    return out;
  }
  replace(found: { from: number; to: number }[], text: string) {
    const tr = this.view.state.tr;
    for (const f of [...found].reverse()) {
      if (this.view.state.doc.resolve(f.from).parent.attrs.locked) continue;
      const marks = this.view.state.doc.resolve(f.from + 1).marks();
      if (text) tr.replaceWith(f.from, f.to, this.schema.text(text, marks));
      else tr.delete(f.from, f.to);
    }
    this.view.dispatch(tr);
  }

  words() {
    let words = 0;
    let characters = 0;
    this.view.state.doc.descendants((n) => {
      if (!n.isTextblock) return true;
      const { text } = textOf(n);
      words += text.match(/[\p{L}\p{N}]+(?:[.,'’:/-][\p{L}\p{N}]+)*/gu)?.length ?? 0;
      characters += text.length;
      return false;
    });
    return { words, characters };
  }

  private pasted(e: ClipboardEvent, hooks: Hooks): boolean {
    const data = e.clipboardData;
    if (!data) return false;
    const picture = [...data.files].find((f) => f.type.startsWith("image/"));
    const html = data.getData("text/html");
    if (picture && !/<(p|div|h\d|li|table)\b/i.test(html)) {
      hooks.picture?.(picture);
      return true;
    }
    if (html && !html.includes("data-pm-slice")) {
      const page = new DOMParser().parseFromString(html, "text/html");
      const tables = page.querySelectorAll("table");
      // Only when the table is all there is. Mixed content is pasted as text.
      if (tables.length === 1 && page.body.textContent?.trim() === tables[0].textContent?.trim()) {
        const rows = [...tables[0].rows].map((r) => [...r.cells].map((c) => c.innerText.trim())).filter((r) => r.length);
        const wide = Math.max(0, ...rows.map((r) => r.length));
        if (rows.length && wide > 0 && (rows.length > 1 || wide > 1)) {
          hooks.table?.(rows.map((r) => [...r, ...Array<string>(wide - r.length).fill("")]));
          return true;
        }
      }
    }
    return false;
  }

  end() {
    this.view.dispatch(this.view.state.tr.setSelection(Selection.atEnd(this.view.state.doc)));
  }
}

import { type Command, EditorState, TextSelection } from "prosemirror-state";
import { Decoration, DecorationSet, EditorView } from "prosemirror-view";
import { ask } from "../api";
import type { Desk, Spot } from "../editor/Frame";
import type { OpenFile } from "../editor/file";
import type { Picture } from "../editor/parts";
import type { DeckView, Op, Saved, Shape, Slide, SlideRun, TextBody } from "../types";
import { say, sayWrong } from "../ui/kit";
import { isMod } from "../words";
import { type Arrange, arrange, around, type Box, boxOf, type Rect } from "./shape";
import { align, cursorAt, docOf, editsFrom, editsOf, fitText, indent, list, mark, marksHere, type ParagraphEdit, paragraphsOf, plugins, redoTyping, runOf, schema, undoTyping } from "./text";

/** Takes the answer to an edit, keeping the slides that didn't change so that they aren't drawn again. */
export function take(now: DeckView, a: Saved & { view?: unknown }): DeckView {
  const next = a.view as DeckView | undefined;
  if (!next) return now;
  const old = new Map(now.slides.map((s) => [s.id, s]));
  return { ...next, slides: next.slides.map((s) => (JSON.stringify(old.get(s.id)) === JSON.stringify(s) ? (old.get(s.id) as Slide) : s)) };
}
/** Boxes the layout fills in by itself. */
const automatic = (s: Shape) => ["sldNum", "ftr", "dt", "hdr"].includes(s.placeholder ?? "");
export const canType = (s: Shape | undefined) => !!s && ((s.kind === "shape" && !automatic(s)) || s.kind === "table");
const plainOf = (t: TextBody) => t.paragraphs.map((p) => p.runs.map((r) => r.text).join("")).join("\n");
export const textOf = (s: Shape) => (s.text ? plainOf(s.text) : s.table ? s.table.rows.map((r) => r.cells.map((c) => plainOf(c.text)).join("\t")).join("\n") : "");
const empty: TextBody = { anchor: "middle", inset: [7.2, 3.6, 7.2, 3.6], wrap: true, scale: 1, tight: 0, paragraphs: [] };

type Typing = {
  /** Different each time, so that every start gets an editor of its own. */
  n: number;
  shape: string;
  cell: [number, number] | null;
  /** Where the cursor goes: a place on screen, everything, or after the last letter. */
  start: { left: number; top: number } | "all" | "end";
  /** The first letters, if typing them is what opened the box. */
  first?: string;
  view: EditorView | null;
  /** The text in the file that the editor was last the same as, and the mark the file gave it. */
  known: string;
  hash: string;
};
const save = 900;
let starts = 0;

/** Which slide is open, what is selected on it, and everything that can be done with that. */
export class Stage {
  readonly file: OpenFile<DeckView>;
  desk!: Desk;
  picked: string[] = [];
  typing: Typing | null = null;
  /** Where things are while they are being dragged, before the file knows. */
  live = new Map<string, Box>();
  guides: { x: number[]; y: number[] } = { x: [], y: [] };
  /** Text that was just typed, shown until the file has it. */
  fresh = new Map<string, Shape>();
  /** Notes being typed that the file doesn't have yet. */
  note: { slide: string; text: string } | null = null;
  private noting = 0;
  /** The copy that is still being taken out of the file. */
  private copying: Promise<unknown> = Promise.resolve();
  input: HTMLTextAreaElement | null = null;
  /** Linked numbers whose spreadsheet has a newer value. */
  behind = new Map<string, string>();
  private now = "";
  /** Used when the open slide is gone. */
  private last = 0;
  private timer = 0;
  private nudging = 0;
  private readonly watchers = new Set<() => void>();
  private version = 0;

  constructor(file: OpenFile<DeckView>) {
    this.file = file;
    file.editing = { settle: () => this.settle(), undo: (redo) => this.step(redo) };
    file.watch(() => this.heard());
  }
  watch = (f: () => void) => {
    this.watchers.add(f);
    return () => void this.watchers.delete(f);
  };
  number = () => this.version;
  changed() {
    this.version++;
    this.watchers.forEach((f) => f());
  }

  get view(): DeckView {
    return (this.desk?.version?.view as DeckView | undefined) ?? this.file.view;
  }
  get locked() {
    return !!this.desk?.version;
  }
  get index() {
    const i = this.view.slides.findIndex((s) => s.id === this.now);
    return i >= 0 ? i : Math.min(this.last, this.view.slides.length - 1);
  }
  get slide(): Slide {
    return this.view.slides[this.index];
  }
  get shapes(): Shape[] {
    return this.slide.shapes.filter((s) => !s.fixed);
  }
  shape(id: string): Shape | undefined {
    return this.shapes.find((s) => s.id === id);
  }
  get chosen(): Shape[] {
    return this.picked.flatMap((id) => this.shape(id) ?? []);
  }
  box = (s: Shape): Box => this.live.get(s.id) ?? boxOf(s);

  // -------------------------------------------------------------------------------- selecting

  open(id: string) {
    if (id === this.slide.id) return;
    this.leave();
    this.now = id;
    this.last = this.index;
    this.picked = [];
    this.changed();
  }
  turn(by: number) {
    const s = this.view.slides[Math.min(this.view.slides.length - 1, Math.max(0, this.index + by))];
    if (s) this.open(s.id);
  }
  pick(ids: string[]) {
    if (this.typing && !(ids.length === 1 && ids[0] === this.typing.shape)) this.leave();
    this.picked = ids;
    this.changed();
  }
  toggle(id: string) {
    this.pick(this.picked.includes(id) ? this.picked.filter((x) => x !== id) : [...this.picked, id]);
  }
  /** To a slide, or something on it. Says whether it is still there. */
  go(target: string): boolean {
    const [slide, shape, cell] = target.split("/");
    if (!this.view.slides.some((s) => s.id === slide)) return false;
    this.open(slide);
    if (!shape) return true;
    if (!this.shape(shape)) return false;
    this.pick([shape]);
    if (cell && !this.locked) this.type(shape, "all", cell.split(",").map(Number) as [number, number]);
    return true;
  }
  spot(): Spot | null {
    const s = this.chosen[0];
    const place = `Slide ${this.index + 1}`;
    return s ? { target: `${this.slide.id}/${s.id}`, quote: textOf(s).slice(0, 300), place: `${place}, ${s.name}` } : { target: this.slide.id, quote: "", place };
  }
  focus = () => {
    if (this.typing?.view) this.typing.view.focus();
    else this.input?.focus({ preventScroll: true });
  };

  // ------------------------------------------------------------------------------------ typing

  textIn(shape: Shape | undefined, cell: [number, number] | null): TextBody | undefined {
    return cell ? shape?.table?.rows[cell[0]]?.cells[cell[1]]?.text : shape ? (shape.text ?? empty) : undefined;
  }
  /** Puts the cursor in a box or table cell. */
  type(id: string, start: Typing["start"], cell: [number, number] | null = null, first?: string) {
    const s = this.shape(id);
    if (this.locked || !s || !canType(s)) return;
    if (s.table && !cell) cell = [0, 0];
    const text = this.textIn(s, cell);
    if (!text) return;
    if (this.typing) this.leave();
    this.picked = [id];
    this.typing = { n: ++starts, shape: id, cell, start, first, view: null, known: JSON.stringify(text), hash: s.hash };
    this.changed();
  }
  /** Called once the place for the text is on screen. */
  mount(el: HTMLElement) {
    const t = this.typing;
    const text = t && this.textIn(this.shape(t.shape), t.cell);
    if (!t || !text) return;
    const doc = docOf(text);
    const view = new EditorView(
      { mount: el },
      {
        state: EditorState.create({ schema, doc, selection: cursorAt(doc, t.start !== "all" || !doc.textContent), plugins: plugins((by) => this.cell(by), () => this.leave(true)) }),
        attributes: { role: "textbox", "aria-multiline": "true", "aria-label": "Text", spellcheck: "true" },
        dispatchTransaction: (tr) => {
          view.updateState(view.state.apply(tr));
          if (tr.docChanged) this.typed();
          this.changed();
        },
        // The editor would swallow these four, and they belong to the menus.
        handleDOMEvents: { keydown: (_, e) => isMod(e) && /^[bizy]$/i.test(e.key) },
        decorations: (s) => {
          const old: Decoration[] = [];
          s.doc.descendants((n, at) => void (n.type === schema.nodes.figure && this.behind.has(n.attrs.id) && old.push(Decoration.node(at, at + n.nodeSize, { class: "behind", "data-tip": `Now ${this.behind.get(n.attrs.id)} in the spreadsheet` }))));
          return DecorationSet.create(s.doc, old);
        },
        transformPastedHTML: (html) => html.replace(/ style="[^"]*"/g, ""),
      },
    );
    t.view = view;
    if (typeof t.start === "object") {
      const at = view.posAtCoords(t.start);
      if (at) view.dispatch(view.state.tr.setSelection(cursorNear(view.state, at.pos)));
    }
    view.focus();
    // An empty box gets the look of its layout with the first change of any kind, so make one.
    view.dispatch(view.state.tr);
    if (t.first) view.dispatch(view.state.tr.insertText(t.first));
    this.changed();
    return () => view.destroy();
  }
  private typed() {
    const t = this.typing;
    const s = t && this.shape(t.shape);
    if (!t?.view || !s) return;
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.flush(), save);
    const flow = t.view.dom.parentElement;
    if (t.cell || !flow || !s.text) return;
    const [, top, , bottom] = s.text.inset;
    if (s.text.fit === "shrink") fitText(flow, s.h - top - bottom);
    if (s.text.fit === "grow") {
      const h = flow.offsetHeight + top + bottom;
      if (Math.abs(h - this.box(s).h) > 0.5) this.live.set(s.id, { ...this.box(s), h });
    }
  }
  private get unsaved() {
    const t = this.typing;
    if (!t?.view) return false;
    const text = JSON.parse(t.known) as TextBody;
    return JSON.stringify(editsOf(t.view.state.doc)) !== JSON.stringify(editsOf(docOf(text)));
  }
  /** Sends what has been typed so far. The editor stays open. */
  async flush() {
    clearTimeout(this.timer);
    const t = this.typing;
    if (!t?.view || !this.unsaved) return;
    const paragraphs = editsOf(t.view.state.doc);
    const flow = t.view.dom.parentElement;
    const slide = this.slide.id;
    const s = this.shape(t.shape);
    if (!s) return;
    const scale = s.text?.fit === "shrink" ? Number(flow?.style.getPropertyValue("--k") || 1) : 1;
    const box = this.live.get(s.id);
    const quit = () => this.typing === t && this.close();
    const answer = await this.file.commit(
      () => {
        const here = this.file.view.slides.find((x) => x.id === slide)?.shapes.find((x) => x.id === t.shape && !x.fixed);
        const same = JSON.stringify(this.textIn(here, t.cell)) === t.known;
        const ops: Op[] = [{ op: "set_shape_text", slide, shape: t.shape, base: same && here ? here.hash : t.hash, ...(t.cell && { cell: t.cell }), paragraphs, ...(scale < 1 && { scale }) }];
        if (box) ops.push({ op: "move_shape", slide, shape: t.shape, ...box });
        return ops;
      },
      { failed: quit },
    );
    if (box && this.live.get(s.id) === box) this.live.delete(s.id);
    if (!answer && this.file.mode === "edit") return void quit();
    this.learn(t, slide);
    this.changed();
  }
  /** Notes what the file holds now, and takes over list numbers and indents it worked out. */
  private learn(t: Typing, slide: string) {
    const s = this.file.view.slides.find((x) => x.id === slide)?.shapes.find((x) => x.id === t.shape && !x.fixed);
    const text = this.textIn(s, t.cell);
    if (!s || !text) return;
    t.known = JSON.stringify(text);
    t.hash = s.hash;
    if (this.typing !== t || !t.view || t.view.state.doc.childCount !== text.paragraphs.length) return;
    const tr = t.view.state.tr.setMeta("addToHistory", false);
    t.view.state.doc.forEach((p, pos, i) => {
      const now = text.paragraphs[i];
      if (!p.attrs.bullet !== !now.bullet || p.attrs.level !== now.level) return;
      const a = { bullet: now.bullet ?? null, bullet_color: now.bullet_color ?? null, margin: now.margin, indent: now.indent };
      if (Object.entries(a).some(([k, v]) => p.attrs[k] !== v)) tr.setNodeMarkup(pos, null, { ...p.attrs, ...a });
    });
    if (tr.docChanged) t.view.updateState(t.view.state.apply(tr));
  }
  /** The text was changed from outside while the cursor is in it. */
  private heard() {
    const t = this.typing;
    if (!t?.view || !this.file.idle) return;
    const text = this.textIn(this.shape(t.shape), t.cell);
    if (!text) return this.close();
    if (JSON.stringify(text) !== t.known && !this.unsaved) this.close();
  }
  private close() {
    if (!this.typing) return;
    clearTimeout(this.timer);
    this.live.delete(this.typing.shape);
    this.typing = null;
    this.changed();
  }
  /** The box as it looks with what was typed in it, if that isn't in the file yet. */
  private withTyping(): Shape | null {
    const t = this.typing;
    const s = t && this.shape(t.shape);
    const text = s && this.textIn(s, t.cell);
    if (!t?.view || !text || !this.unsaved) return null;
    const now = { ...text, paragraphs: paragraphsOf(t.view.state.doc) };
    if (!t.cell || !s.table) return { ...s, text: now };
    const [r, c] = t.cell;
    return { ...s, table: { ...s.table, rows: s.table.rows.map((row, i) => (i === r ? { ...row, cells: row.cells.map((x, j) => (j === c ? { ...x, text: now } : x)) } : row)) } };
  }
  /** Takes the cursor out of the text, saving it first. */
  leave = (keep = false) => {
    if (!this.typing) return;
    const id = this.typing.shape;
    const shown = this.withTyping();
    const sent = this.flush();
    this.typing = null;
    if (shown) {
      this.fresh.set(id, shown);
      void sent.finally(() => {
        if (this.fresh.get(id) === shown) this.fresh.delete(id);
        this.changed();
      });
    }
    if (keep) this.picked = [id];
    this.changed();
    if (keep) requestAnimationFrame(this.focus);
  };
  // ------------------------------------------------------------------------------------- notes

  setNotes(slide: string, text: string) {
    this.note = { slide, text };
    clearTimeout(this.noting);
    this.noting = window.setTimeout(() => void this.saveNotes(), save);
  }
  saveNotes = async () => {
    clearTimeout(this.noting);
    const n = this.note;
    if (!n) return;
    this.note = null;
    if (this.file.view.slides.find((s) => s.id === n.slide)?.notes !== n.text) await this.file.commit([{ op: "set_notes", ...n }]);
  };
  private async settle() {
    await this.saveNotes();
    clearTimeout(this.nudging);
    if (this.live.size && !this.typing) await this.place();
    await this.flush();
  }
  private step(redo: boolean): boolean {
    if (this.note) {
      void this.saveNotes().then(() => (redo ? this.file.redo() : this.file.undo()));
      return true;
    }
    const v = this.typing?.view;
    if (!v) return false;
    if ((redo ? redoTyping : undoTyping)(v.state, v.dispatch)) return true;
    if (this.unsaved) {
      void this.flush();
      return true;
    }
    this.close();
    return false;
  }
  /** Tab in a table: on to the next cell, with a new row after the last one. */
  private cell(by: 1 | -1): boolean {
    const t = this.typing;
    const s = t && this.shape(t.shape);
    if (!t?.cell || !s?.table) return false;
    const all = s.table.rows.flatMap((r, i) => r.cells.flatMap((c, j): [number, number][] => (c.covered ? [] : [[i, j]])));
    const k = all.findIndex(([r, c]) => r === t.cell?.[0] && c === t.cell[1]) + by;
    if (k < 0) return true;
    if (k < all.length) this.type(s.id, "all", all[k]);
    else void this.table("insert_row", s.table.rows.length).then(() => this.type(s.id, "all", [s.table?.rows.length ?? 0, 0]));
    return true;
  }
  run(c: Command) {
    const v = this.typing?.view;
    if (!v) return;
    c(v.state, v.dispatch, v);
    v.focus();
  }

  // -------------------------------------------------------------------------------- formatting

  /** How the selected text looks, for lighting up the toolbar. */
  look(): SlideRun & { align: string; bullet: boolean; numbered: boolean } {
    const v = this.typing?.view;
    if (v) {
      // With everything selected the start is outside the first paragraph.
      const { $from, from } = v.state.selection;
      const p = ($from.depth ? $from.parent : v.state.doc.resolve(from + 1).parent).attrs;
      return { ...runOf(marksHere(v.state)), align: p.align, bullet: !!p.bullet && !p.numbered, numbered: !!p.bullet && p.numbered };
    }
    const s = this.chosen.find((x) => x.text || x.table);
    const p = (s?.text ?? s?.table?.rows[0]?.cells[0]?.text)?.paragraphs.find((x) => x.runs.length || x.look);
    return { ...(p?.runs[0] ?? p?.look ?? {}), text: "", align: p?.align ?? "left", bullet: !!p?.bullet && !p.numbered, numbered: !!p?.numbered };
  }
  /** Bold, a colour, a font and so on, for the text with the cursor in it or for whole boxes. */
  format(name: "bold" | "italic" | "underline" | "strike" | "font" | "size" | "color" | "link", value?: string | number | null) {
    if (this.typing) return this.run(mark(name, value));
    const on = value === undefined ? !this.look()[name] : value;
    return this.rewrite((r) => ({ ...r, [name]: on || undefined }));
  }
  /** Links the selected text, or adds the address itself where the cursor is. `null` takes a link off. */
  link(url: string | null) {
    const v = this.typing?.view;
    if (!v || !v.state.selection.empty) return void this.format("link", url);
    const { $from, from } = v.state.selection;
    const type = schema.marks.link;
    const now = marksHere(v.state).find((m) => m.type === type)?.attrs.href;
    const tr = v.state.tr;
    let whole = false;
    $from.parent.forEach((n, at) => {
      if (!now || !n.marks.some((m) => m.type === type && m.attrs.href === now) || at > $from.parentOffset || at + n.nodeSize < $from.parentOffset) return;
      const start = $from.start() + at;
      tr.removeMark(start, start + n.nodeSize, type);
      if (url) tr.addMark(start, start + n.nodeSize, type.create({ href: url }));
      whole = true;
    });
    if (!whole && url) tr.replaceWith(from, from, schema.text(url.replace(/^mailto:/, ""), [...marksHere(v.state), type.create({ href: url })]));
    v.dispatch(tr);
    v.focus();
  }
  align(to: string) {
    return this.typing ? this.run(align(to)) : this.rewrite(undefined, (p) => ({ ...p, align: to }));
  }
  indent(by: 1 | -1) {
    return this.typing ? this.run(indent(by)) : this.rewrite(undefined, (p) => ({ ...p, level: Math.min(8, Math.max(0, p.level + by)) }));
  }
  list(numbered: boolean) {
    const now = this.look();
    const off = numbered ? now.numbered : now.bullet;
    return this.typing ? this.run(list(numbered)) : this.rewrite(undefined, (p) => ({ ...p, bullet: !off, numbered: off ? undefined : numbered }));
  }
  private rewrite(run?: (r: SlideRun) => SlideRun, paragraph?: (p: ParagraphEdit) => ParagraphEdit) {
    const slide = this.slide.id;
    const ids = this.picked;
    return this.put(() =>
      this.shapes
        .filter((s) => ids.includes(s.id) && canType(s))
        .flatMap((s): Op[] => {
          const edit = (t: TextBody, cell?: [number, number]): Op[] => (t.paragraphs.some((p) => p.runs.length) ? [{ op: "set_shape_text", slide, shape: s.id, ...(cell && { cell }), paragraphs: editsFrom(t, run, paragraph), ...(t.scale < 1 && { scale: t.scale }) }] : []);
          return s.table ? s.table.rows.flatMap((r, i) => r.cells.flatMap((c, j) => (c.covered ? [] : edit(c.text, [i, j])))) : s.text ? edit(s.text) : [];
        }),
    );
  }
  style(style: Record<string, unknown>, of: (s: Shape) => boolean = (s) => s.kind === "shape" || s.kind === "line" || s.kind === "picture") {
    const slide = this.slide.id;
    const ids = this.chosen.filter(of).map((s) => s.id);
    return this.put(ids.map((shape) => ({ op: "style_shape", slide, shape, style })));
  }

  // ----------------------------------------------------------------------------------- changing

  async put(ops: Op[] | (() => Op[])) {
    await this.flush();
    if (this.locked) return;
    await this.file.commit(ops);
    this.changed();
  }
  /** Makes edits and selects whatever they added to the slide. */
  private async add(ops: Op[] | (() => Op[])): Promise<Shape[]> {
    const slide = this.slide.id;
    this.leave();
    const had = new Set(this.shapes.map((s) => s.id));
    await this.put(ops);
    if (this.slide.id !== slide) return [];
    const made = this.shapes.filter((s) => !had.has(s.id));
    if (made.length) this.pick(made.map((s) => s.id));
    this.focus();
    return made;
  }
  /** A free spot for something this size: the middle of the slide, or a little lower if taken. */
  private spotFor(w: number, h: number): Rect {
    const { width, height } = this.view;
    const r = { x: (width - w) / 2, y: (height - h) / 2, w, h };
    while (this.shapes.some((s) => Math.abs(s.x - r.x) < 1 && Math.abs(s.y - r.y) < 1) && r.y + h < height) {
      r.x += 16;
      r.y += 16;
    }
    return r;
  }
  /** Where a table, chart or picture goes: the first empty text box of the layout, which it takes the
      place of, or else a free spot. */
  private room(w: number, h: number, fit: "all" | "inside" | "wide"): { at: Rect; first: Op[] } {
    const empty = this.shapes.find((s) => s.placeholder && !/title/i.test(s.placeholder) && !s.fixed && s.text && !textOf(s).trim() && s.w > 200 && s.h > 100);
    if (!empty) return { at: this.spotFor(w, h), first: [] };
    const b = boxOf(empty);
    const k = fit === "inside" ? Math.min(b.w / w, b.h / h) : 1;
    const [W, H] = fit === "all" ? [b.w, b.h] : fit === "wide" ? [b.w, h] : [w * k, h * k];
    return { at: { x: b.x + (b.w - W) / 2, y: fit === "wide" ? b.y : b.y + (b.h - H) / 2, w: W, h: H }, first: [{ op: "delete_shape", slide: this.slide.id, shape: empty.id }] };
  }
  async addShape(kind: string) {
    const size: [number, number] = kind === "text" ? [360, 36] : kind === "line" || kind === "arrow" ? [240, 0] : kind === "rect" || kind === "roundRect" || kind === "wedgeRectCallout" ? [220, 120] : kind === "rightArrow" || kind === "chevron" ? [200, 110] : [150, 150];
    const [made] = await this.add([{ op: "add_shape", slide: this.slide.id, kind, ...this.spotFor(...size), text: "" }]);
    if (made && kind === "text") this.type(made.id, "end");
  }
  addTable(rows: number, columns: number) {
    const w = Math.min(this.view.width - 120, columns * 160);
    const { at, first } = this.room(w, rows * 34, "wide");
    return this.add([...first, { op: "add_table", slide: this.slide.id, rows: Array.from({ length: rows }, () => Array(columns).fill("")), ...at }]).then(([t]) => t && this.type(t.id, "all", [0, 0]));
  }
  addPicture = (p: Picture) => {
    const [w, h] = [p.width * 0.75 || 480, p.height * 0.75 || 320];
    const k = Math.min(1, (this.view.width * 0.6) / w, (this.view.height * 0.6) / h);
    const { at, first } = this.room(w * k, h * k, "inside");
    return this.add([...first, { op: "add_picture", slide: this.slide.id, data: p.data, alt: p.alt, ...at }]);
  };
  addChart(c: Record<string, unknown>, instead?: Shape) {
    const slide = this.slide.id;
    const { at, first } = instead ? { at: boxOf(instead), first: [{ op: "delete_shape", slide, shape: instead.id }] } : this.room(560, 320, "all");
    return this.add([...first, { op: "add_slide_chart", slide, ...c, x: at.x, y: at.y, w: at.w, h: at.h }]);
  }
  /** A number that follows a spreadsheet, at the cursor or in a text box of its own. */
  addNumber = async (id: string, text: string) => {
    const v = this.typing?.view;
    if (v) {
      v.dispatch(v.state.tr.replaceSelectionWith(schema.nodes.figure.create({ id, text }), true).scrollIntoView());
      return this.flush();
    }
    const s = this.chosen[0];
    const slide = this.slide.id;
    const into = s?.text && this.chosen.length === 1 && canType(s) ? s : (await this.add([{ op: "add_shape", slide, kind: "text", ...this.spotFor(240, 44), text: "" }]))[0];
    if (!into?.text) return;
    const paragraphs = editsFrom(into.text);
    const end = paragraphs.at(-1) ?? { align: "left", level: 0, bullet: false, runs: [] };
    const like = end.runs.at(-1) ?? { ...(into.text.paragraphs.at(-1)?.look ?? {}), text: "" };
    end.runs = [...end.runs.filter((r) => r.text), ...(plainOf(into.text).trim() ? [{ ...like, figure: undefined, text: " " }] : []), { ...like, figure: id, text }];
    if (!paragraphs.length) paragraphs.push(end);
    await this.put([{ op: "set_shape_text", slide, shape: into.id, paragraphs }]);
  };
  table(action: string, at: number) {
    const s = this.chosen[0];
    if (!s?.table) return Promise.resolve();
    const slide = this.slide.id;
    const was = this.typing?.cell;
    this.leave(true);
    return this.put([{ op: "edit_table", block: `${slide}/${s.id}`, action, at }]).then(() => {
      if (was && !action.startsWith("delete")) this.type(s.id, "end", was);
    });
  }
  remove() {
    const slide = this.slide.id;
    const ids = this.picked;
    this.leave();
    this.picked = [];
    return this.put(ids.map((shape) => ({ op: "delete_shape", slide, shape })));
  }
  duplicate() {
    const slide = this.slide.id;
    return this.add(this.chosen.map((s) => ({ op: "duplicate_shape", slide, shape: s.id })));
  }
  order(to: "front" | "forward" | "backward" | "back") {
    const slide = this.slide.id;
    // Several things keep their own order, which depends on which of them moves first.
    const ids = this.shapes.filter((s) => this.picked.includes(s.id)).map((s) => s.id);
    if (to === "back" || to === "forward") ids.reverse();
    return this.put(ids.map((shape) => ({ op: "order_shape", slide, shape, to })));
  }
  arrange(how: Arrange) {
    const s = this.chosen;
    if (s.length < 3 && (how === "across" || how === "down")) return say("Select three or more things to space them evenly.");
    arrange(s.map(this.box), how, this.view.width, this.view.height).forEach((b, i) => this.live.set(s[i].id, b));
    void this.place();
  }
  /** Moves things by the arrow keys. They reach the file together once the keys have been still. */
  nudge(dx: number, dy: number) {
    for (const s of this.chosen) this.live.set(s.id, { ...this.box(s), x: this.box(s).x + dx, y: this.box(s).y + dy });
    this.changed();
    clearTimeout(this.nudging);
    this.nudging = window.setTimeout(() => void this.place(), 400);
  }
  /** Sends the places of everything that was moved. */
  async place() {
    clearTimeout(this.nudging);
    const slide = this.slide.id;
    const moved = [...this.live];
    this.guides = { x: [], y: [] };
    const round = (n: number) => Math.round(n * 100) / 100;
    const ops = moved.flatMap(([id, b]): Op[] => {
      const s = this.shape(id);
      return s && JSON.stringify(boxOf(s)) !== JSON.stringify(b) ? [{ op: "move_shape", slide, shape: id, ...b, x: round(b.x), y: round(b.y), w: round(b.w), h: round(b.h), rotation: round(b.rotation) }] : [];
    });
    await this.put(ops);
    // Only what was sent. Something may have been moved again in the meantime.
    for (const [id, b] of moved) if (this.live.get(id) === b) this.live.delete(id);
    this.changed();
  }
  sizeColumns(columns: number[]) {
    const [s] = this.chosen;
    return this.put([{ op: "size_table", slide: this.slide.id, shape: s.id, columns: columns.map((c) => Math.round(c * 100) / 100) }]);
  }
  turnBy(degrees: number) {
    for (const s of this.chosen) this.live.set(s.id, { ...this.box(s), rotation: (this.box(s).rotation + degrees + 360) % 360 });
    void this.place();
  }
  flip(way: "flip_h" | "flip_v") {
    for (const s of this.chosen) this.live.set(s.id, { ...this.box(s), [way]: !this.box(s)[way] });
    void this.place();
  }

  // ------------------------------------------------------------------------------------- slides

  private async slides(ops: Op[], next: (now: Slide[], had: Set<string>) => Slide | undefined) {
    this.leave();
    const had = new Set(this.view.slides.map((s) => s.id));
    await this.put(ops);
    const s = next(this.view.slides, had);
    if (s) this.open(s.id);
  }
  private readonly made = (now: Slide[], had: Set<string>) => now.find((s) => !had.has(s.id));
  addSlide(layout?: string) {
    return this.slides([{ op: "add_slide", after: this.slide.id, ...(layout && { layout }) }], this.made);
  }
  duplicateSlide() {
    return this.slides([{ op: "duplicate_slide", slide: this.slide.id }], this.made);
  }
  deleteSlide() {
    const i = this.index;
    if (this.view.slides.length === 1) return say("A presentation needs at least one slide.");
    void this.slides([{ op: "delete_slide", slide: this.slide.id }], (now) => now[Math.min(i, now.length - 1)]);
  }
  moveSlide(id: string, to: number) {
    const from = this.view.slides.findIndex((s) => s.id === id);
    if (from === to || to < 0 || to >= this.view.slides.length) return;
    void this.put([{ op: "move_slide", slide: id, to }]);
  }
  hideSlide() {
    void this.put([{ op: "hide_slide", slide: this.slide.id, hidden: !this.slide.hidden }]);
  }

  // ------------------------------------------------------------------------------- the clipboard

  copy(data: DataTransfer, cut: boolean) {
    if (!this.picked.length) return;
    const text = this.chosen.map(textOf).filter(Boolean).join("\n") || this.chosen.map((s) => s.alt || s.name).join("\n");
    data.setData("text/plain", text);
    const shapes = this.shapes.filter((s) => this.picked.includes(s.id)).map((s) => s.id);
    // Taken out of the file now, so it can still be pasted after it was cut or changed.
    const slide = this.slide.id;
    this.copying = this.file
      .settle()
      .then(() => ask("clip", { id: this.file.id, revision: this.file.revision, slide, shapes, text }))
      .then(() => (cut && !this.locked ? this.remove() : undefined))
      .catch(sayWrong);
  }
  /** Pastes what was last copied from a slide in any window, if that is what `text` came from. */
  async pasteOwn(text?: string): Promise<boolean> {
    await this.copying;
    const clips = await ask<unknown[]>("copied", { text });
    const slide = this.slide.id;
    if (clips.length) await this.add(clips.map((clip) => ({ op: "paste_shape", slide, clip })));
    return clips.length > 0;
  }
  /** Pastes what was copied. Answers with a picture if there is one, which needs a description first. */
  async paste(data: DataTransfer): Promise<File | undefined> {
    const picture = [...data.files].find((f) => f.type.startsWith("image/"));
    const text = data.getData("text/plain");
    if (!picture && (await this.pasteOwn(text))) return;
    if (picture) return picture;
    if (!text.trim()) return;
    const [made] = await this.add([{ op: "add_shape", slide: this.slide.id, kind: "text", ...this.spotFor(420, 36), text: "" }]);
    if (made) await this.put([{ op: "set_shape_text", slide: this.slide.id, shape: made.id, paragraphs: text.replace(/\r/g, "").trimEnd().split("\n").slice(0, 500).map((t) => ({ text: t })) }]);
  }
  /** Everything on the slide that the mouse can't reach on its own, one after the other. */
  cycle(by: 1 | -1) {
    const all = this.shapes;
    if (!all.length) return;
    const at = all.findIndex((s) => s.id === this.picked[0]);
    this.pick([all[(at < 0 ? (by > 0 ? 0 : all.length - 1) : at + by + all.length) % all.length].id]);
  }
  /** What a screen reader says about the slide and what is selected on it. */
  describe(): string {
    const at = `Slide ${this.index + 1} of ${this.view.slides.length}${this.slide.title ? `, ${this.slide.title}` : ""}`;
    const s = this.chosen;
    if (!s.length) return at;
    if (s.length > 1) return `${s.length} things selected`;
    const text = s[0].alt || textOf(s[0]);
    return `${s[0].name} selected${text ? `: ${text.slice(0, 200)}` : ""}`;
  }
  bounds(): Rect | null {
    return this.picked.length ? around(this.chosen.map(this.box)) : null;
  }
}
const cursorNear = (s: EditorState, pos: number) => {
  const r = s.doc.resolve(Math.min(pos, s.doc.content.size - 1));
  return TextSelection.create(s.doc, Math.max(1, r.parent.isTextblock ? r.pos : r.pos + 1));
};

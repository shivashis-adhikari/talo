import type { KeyboardEvent } from "react";
import { ask } from "../api";
import type { Desk } from "../editor/Frame";
import type { OpenFile } from "../editor/file";
import type { BookView, Op, Saved } from "../types";
import { say } from "../ui/kit";
import { count, isMod, mac } from "../words";
import { completions } from "./functions";
import { type At, between, cellName, colName, cycle, fromTsv, inside, MAX_COL, MAX_ROW, Model, parseRange, type Range, rangeName, references, sheetRef, single, toTsv, wantsReference } from "./model";
import { heightOf } from "./paint";

const models = new WeakMap<BookView, Model>();
export function modelOf(v: BookView): Model {
  let m = models.get(v);
  if (!m) models.set(v, (m = new Model(v.sheet.view, v.looks, heightOf)));
  return m;
}
/** Fits the answer to an edit into what is on screen. Mostly it holds only the cells that changed. */
export function take(now: BookView, a: Saved): BookView {
  if (!a.sheet) return now;
  const next: BookView = { tabs: a.tabs ?? now.tabs, looks: a.looks ?? now.looks, sheet: { index: a.sheet.index, view: a.sheet.view } };
  if (a.sheet.partial) {
    const m = modelOf(now);
    m.update(a.sheet.view, a.sheet.removed ?? [], next.looks);
    models.set(next, m);
  }
  return next;
}

export type Format = Partial<{ bold: boolean; italic: boolean; underline: boolean; strike: boolean; color: string; fill: string; font: string; size: number; number_format: string; align: string; valign: string; wrap: boolean; border: string; clear: boolean }>;
type Editing = { index: number; name: string; r: number; c: number; text: string; /** What the cell held when typing began, unless an earlier edit was still on its way. */ from: string | null; by: "cell" | "bar"; quick: boolean; point: { start: number; end: number; anchor: At; head: At } | null };
type Selection = { anchor: At; head: At; at: At };
const home: Selection = { anchor: { r: 1, c: 1 }, head: { r: 1, c: 1 }, at: { r: 1, c: 1 } };

/** What is selected, typed and copied in a spreadsheet window, and everything that can be done with
    it. The components around it only draw what it holds. */
export class Cells {
  readonly file: OpenFile<BookView>;
  desk!: Desk;
  sel: Selection = home;
  edit: Editing | null = null;
  chart: string | null = null;
  copied: { name: string; range: Range; /** The parts a filter left in view. */ parts: Range[]; cut: boolean; text: string } | null = null;
  /** Which completion is lit up, or -1 for none. */
  choice = -1;
  /** Completions stay away after Escape until the text changes. */
  quiet = false;
  /** Where the cursor should go once new text has been drawn. */
  want: number | null = null;
  caret = 0;
  inputs: { cell: HTMLTextAreaElement | null; bar: HTMLTextAreaElement | null } = { cell: null, bar: null };
  show: (r: Range) => void = () => {};
  page = 20;
  openList: () => void = () => {};
  openFilter: (c: number) => void = () => {};
  private readonly places = new Map<string, Selection>();
  private readonly watchers = new Set<() => void>();
  private version = 0;

  constructor(file: OpenFile<BookView>) {
    this.file = file;
    file.editing = { settle: () => this.settle(), undo: (redo) => (this.edit ? (document.execCommand(redo ? "redo" : "undo"), true) : false) };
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

  get view(): BookView {
    return (this.desk?.version?.view as BookView | undefined) ?? this.file.view;
  }
  get locked() {
    return !!this.desk?.version;
  }
  get m(): Model {
    return modelOf(this.view);
  }
  get index() {
    return this.view.sheet.index;
  }
  get name() {
    return this.view.sheet.view.name;
  }
  get range(): Range {
    return this.m.whole(between(this.sel.anchor, this.sel.head));
  }
  /** The selected cells that can have something in them. */
  get area(): Range {
    return this.m.trim(this.range);
  }
  get rows() {
    return this.range.c1 === 1 && this.range.c2 === MAX_COL;
  }
  get columns() {
    return this.range.r1 === 1 && this.range.r2 === MAX_ROW;
  }
  /** The choice offered in a cell, if there is one. */
  listAt(at: At) {
    return this.view.sheet.view.lists.find((l) => l.ranges.some((r) => inside(parseRange(r) ?? { r1: 0, c1: 0, r2: 0, c2: 0 }, at)));
  }
  get look() {
    return this.view.looks[this.m.get(this.sel.at.r, this.sel.at.c)?.[2] ?? 0] ?? this.view.looks[0];
  }

  // -------------------------------------------------------------------------------- selecting

  select(at: At, head: At = at, more: { stay?: boolean } = {}) {
    this.sel = { anchor: at, head, at };
    this.chart = null;
    if (!more.stay) this.show({ r1: head.r, r2: head.r, c1: head.c, c2: head.c });
    this.changed();
  }
  selectRange(r: Range) {
    this.sel = { anchor: { r: r.r1, c: r.c1 }, head: { r: r.r2, c: r.c2 }, at: { r: r.r1, c: r.c1 } };
    this.chart = null;
    this.show({ r1: r.r1, c1: r.c1, r2: r.r2 === MAX_ROW ? r.r1 : r.r2, c2: r.c2 === MAX_COL ? r.c1 : r.c2 });
    this.changed();
  }
  extend(head: At, more: { stay?: boolean } = {}) {
    this.sel = { ...this.sel, head };
    if (!more.stay) this.show({ r1: head.r, r2: head.r, c1: head.c, c2: head.c });
    this.changed();
  }
  selectChart(id: string | null) {
    this.chart = id;
    this.changed();
  }
  /** One step from a cell, past hidden rows and columns and out of merged ones. */
  private step(from: At, dr: number, dc: number): At {
    const { m } = this;
    const box = m.mergeAt(from.r, from.c);
    let r = (box ? (dr > 0 ? box.r2 : dr < 0 ? box.r1 : from.r) : from.r) + dr;
    let c = (box ? (dc > 0 ? box.c2 : dc < 0 ? box.c1 : from.c) : from.c) + dc;
    while (r >= 1 && r <= MAX_ROW && dr && !m.lines.of(r)) r += Math.sign(dr);
    while (c >= 1 && c <= MAX_COL && dc && !m.cols.of(c)) c += Math.sign(dc);
    r = Math.min(MAX_ROW, Math.max(1, r));
    c = Math.min(MAX_COL, Math.max(1, c));
    const into = m.mergeAt(r, c);
    return into ? { r: into.r1, c: into.c1 } : { r, c };
  }
  private move(dr: number, dc: number, extend: boolean, far: boolean) {
    const from = extend ? this.sel.head : this.sel.at;
    const to = far ? this.m.jump(from, dr, dc) : extend ? { r: Math.min(MAX_ROW, Math.max(1, from.r + dr)), c: Math.min(MAX_COL, Math.max(1, from.c + dc)) } : this.step(from, dr, dc);
    if (extend) this.extend(to);
    else this.select(to);
  }
  /** Enter and Tab: on to the next cell, staying inside a selected block. */
  next(dr: number, dc: number) {
    const { range, m } = this;
    const merged = m.mergeAt(this.sel.at.r, this.sel.at.c);
    if (single(range) || (merged && rangeName(merged) === rangeName(range))) return this.select(this.step(this.sel.at, dr, dc));
    const r = m.trim(range);
    let at = { ...this.sel.at };
    do {
      if (dr) {
        at.r += dr;
        if (at.r > r.r2) at = { r: r.r1, c: at.c >= r.c2 ? r.c1 : at.c + 1 };
        if (at.r < r.r1) at = { r: r.r2, c: at.c <= r.c1 ? r.c2 : at.c - 1 };
      } else {
        at.c += dc;
        if (at.c > r.c2) at = { c: r.c1, r: at.r >= r.r2 ? r.r1 : at.r + 1 };
        if (at.c < r.c1) at = { c: r.c2, r: at.r <= r.r1 ? r.r2 : at.r - 1 };
      }
    } while ((m.mergeAt(at.r, at.c) && !(m.mergeAt(at.r, at.c)!.r1 === at.r && m.mergeAt(at.r, at.c)!.c1 === at.c)) || !m.lines.of(at.r) || !m.cols.of(at.c));
    this.sel = { ...this.sel, at };
    this.show({ r1: at.r, r2: at.r, c1: at.c, c2: at.c });
    this.changed();
  }
  selectAll() {
    const block = this.m.region(this.sel.at);
    if (single(this.range) && !single(block)) {
      this.sel = { anchor: { r: block.r1, c: block.c1 }, head: { r: block.r2, c: block.c2 }, at: this.sel.at };
      this.changed();
    } else this.selectRange({ r1: 1, c1: 1, r2: MAX_ROW, c2: MAX_COL });
  }

  // ----------------------------------------------------------------------------------- sheets

  async openSheet(i: number) {
    if (i === this.index) return;
    // While a formula is being written, another sheet can be opened to point at its cells.
    if (this.edit && !(this.edit.text.startsWith("=") && (this.edit.point || wantsReference(this.edit.text, this.caret)))) await this.settle();
    this.places.set(this.name, this.sel);
    const { version } = this.desk;
    if (version) this.desk.setVersion({ of: version.of, view: await ask("version", { id: this.file.id, number: version.of.number, sheet: i }) });
    else {
      this.file.sheet = i;
      await this.file.refresh();
    }
    this.sel = this.places.get(this.name) ?? home;
    this.chart = null;
    requestAnimationFrame(() => this.show(this.range));
    this.focus();
    this.changed();
  }
  /** Shows a cell or range written as `Sheet!B4`. */
  async go(target: string): Promise<boolean> {
    const cut = target.lastIndexOf("!");
    const range = parseRange(target.slice(cut + 1));
    const name = cut < 0 ? this.name : target.slice(0, cut).replace(/^'|'$/g, "").replaceAll("''", "'");
    const i = this.view.tabs.findIndex((t) => t.name.toLowerCase() === name.toLowerCase());
    if (i < 0 || (!range && cut >= 0)) return false;
    if (!range) return false;
    if (this.edit) await this.settle();
    await this.openSheet(i);
    this.selectRange(range);
    this.focus();
    return true;
  }

  // ----------------------------------------------------------------------------------- typing

  focus() {
    const now = (later?: number) => {
      const el = this.edit?.by === "bar" ? this.inputs.bar : this.inputs.cell;
      // By the next drawing another field may have opened, such as the name of a sheet.
      if (later && document.activeElement !== el && document.activeElement?.matches("input, textarea, select")) return;
      if (el && document.activeElement !== el && !document.querySelector("dialog[open]")) el.focus({ preventScroll: true });
    };
    now();
    // Again after the next drawing, when a menu or dialog that was open has gone.
    requestAnimationFrame(now);
  }
  begin(by: "cell" | "bar", text?: string, quick = false) {
    if (this.locked || this.edit) return;
    this.surface();
    const { r, c } = this.sel.at;
    const at = this.m.mergeAt(r, c);
    const spot = at ? { r: at.r1, c: at.c1 } : { r, c };
    const now = text ?? this.m.input(spot.r, spot.c);
    this.edit = { index: this.index, name: this.name, ...spot, text: now, from: this.file.idle ? this.m.input(spot.r, spot.c) : null, by, quick, point: null };
    this.chart = null;
    this.quiet = false;
    this.choice = -1;
    if (by === "cell") {
      this.caret = this.want = now.length;
      this.show({ r1: spot.r, r2: spot.r, c1: spot.c, c2: spot.c });
    }
    this.focus();
    this.changed();
  }
  typed(text: string, caret: number, by: "cell" | "bar") {
    if (!this.edit) this.begin(by, text, true);
    if (!this.edit) return this.changed();
    this.edit = { ...this.edit, text, by, point: null };
    this.caret = caret;
    this.want = null;
    this.quiet = false;
    this.choice = -1;
    this.changed();
  }
  moved(caret: number) {
    if (caret === this.caret) return;
    this.caret = caret;
    if (this.edit?.point && caret !== this.edit.point.end) this.edit = { ...this.edit, point: null };
    this.changed();
  }
  private write(text: string, caret: number, point: Editing["point"] = null) {
    if (!this.edit) return;
    this.edit = { ...this.edit, text, point };
    this.caret = this.want = caret;
    this.choice = -1;
    this.changed();
  }
  cancel() {
    const e = this.edit;
    this.edit = null;
    if (e && e.index !== this.index) void this.openSheet(e.index);
    this.focus();
    this.changed();
  }
  settle = async () => {
    if (this.edit) await this.commit();
  };
  /** Puts what was typed into its cell, then moves on. */
  async commit(dr = 0, dc = 0, all = false) {
    const e = this.edit;
    if (!e) return;
    this.edit = null;
    if (e.index !== this.index) {
      this.places.set(this.name, this.sel);
      this.file.sheet = e.index;
      await this.file.refresh();
      this.sel = this.places.get(e.name) ?? { anchor: e, head: e, at: e };
    }
    const { m } = this;
    let text = closed(e.text);
    const cell = cellName(e.r, e.c);
    const list = this.listAt(e);
    if (list?.strict && text && !text.startsWith("=") && text !== m.input(e.r, e.c)) {
      const fits = list.options.find((o) => o.toLowerCase() === text.trim().toLowerCase());
      if (fits === undefined) {
        say(`“${text}” isn’t one of the choices for ${cell}, so the cell was left as it was. Choose ${list.options.slice(0, 6).join(", ")}${list.options.length > 6 ? " or another from its list" : ""}.`, { wrong: true });
        this.focus();
        return this.changed();
      }
      text = fits;
    }
    const into = all && !single(this.area) && !this.overHidden(this.area) ? rangeName(this.area) : null;
    const same = this.file.idle && text === m.input(e.r, e.c);
    if (!text.startsWith("=") && !same) m.guess(e.r, e.c, text);
    if (dr || dc) this.next(dr, dc);
    this.focus();
    this.changed();
    if (same && !into) return;
    this.copied = null;
    const make = (): Op[] => {
      const base = e.from ?? this.m.known(e.r, e.c);
      if (text === base) this.m.forget();
      const ops: Op[] = text === base ? [] : [{ op: "set_cells", sheet: e.name, cells: [{ cell, value: text, base }] }];
      // A line break only shows in a cell that wraps, so typing one turns wrapping on, as in Excel.
      if (text.includes("\n") && !base.includes("\n") && !this.view.looks[this.m.get(e.r, e.c)?.[2] ?? 0]?.wrap) ops.push({ op: "format_cells", sheet: e.name, range: cell, format: { wrap: true } });
      return into ? [...ops, { op: "copy_cells", sheet: e.name, from: cell, to: into, what: text.startsWith("=") ? "all" : "values" }] : ops;
    };
    await this.file.commit(make, {
      // A formula that can't be read stays open, so that it can be put right.
      failed: () => {
        this.sel = { anchor: { r: e.r, c: e.c }, head: { r: e.r, c: e.c }, at: { r: e.r, c: e.c } };
        this.edit = { ...e, by: "cell", quick: false, point: null };
        this.caret = this.want = e.text.length;
        this.focus();
        this.changed();
      },
    });
  }

  /** Writes a cell or range into the formula being typed. Says whether it could. */
  point(anchor: At, head: At = anchor): boolean {
    const e = this.edit;
    if (!e?.text.startsWith("=")) return false;
    const old = e.point && e.point.end === this.caret ? e.point : null;
    if (!old && !wantsReference(e.text, this.caret)) return false;
    const start = old ? old.start : this.caret;
    const end = old ? old.end : this.caret;
    const ref = (e.index === this.index ? "" : `${sheetRef(this.name)}!`) + rangeName(this.m.whole(between(anchor, head)));
    this.write(e.text.slice(0, start) + ref + e.text.slice(end), start + ref.length, { start, end: start + ref.length, anchor, head });
    return true;
  }
  complete(name: string) {
    const e = this.edit;
    if (!e) return;
    const found = completions(e.text, this.caret);
    const start = found?.start ?? this.caret;
    const after = e.text.slice(this.caret);
    const call = `${name}(`;
    this.write(e.text.slice(0, start) + call + after.replace(/^\(/, ""), start + call.length);
    this.focus();
  }
  /** Starts a formula with a function, or adds the function to the one being typed. */
  insertFunction(name: string) {
    if (!this.edit) this.begin("cell", "=");
    if (!this.edit) return;
    if (!this.edit.text.startsWith("=")) this.write("=", 1);
    this.complete(name);
  }

  key = (e: KeyboardEvent<HTMLTextAreaElement>, by: "cell" | "bar") => {
    if (e.nativeEvent.isComposing) return;
    if (this.edit) this.editKey(e, by);
    else if (by === "cell") this.moveKey(e);
  };
  private editKey(e: KeyboardEvent<HTMLTextAreaElement>, by: "cell" | "bar") {
    const edit = this.edit!;
    // The menus' shortcuts still work, apart from the ones that mean something in text.
    if (!isMod(e) || /^[abcvxyzi]$/i.test(e.key)) e.stopPropagation();
    const done = (f: () => void) => (e.preventDefault(), f());
    const found = this.quiet ? null : completions(edit.text, this.caret);
    if (found && (e.key === "ArrowDown" || e.key === "ArrowUp")) return done(() => ((this.choice = (this.choice + (e.key === "ArrowDown" ? 1 : found.list.length) + (this.choice < 0 && e.key === "ArrowUp" ? 1 : 0)) % found.list.length), this.changed()));
    if (found && (e.key === "Tab" || (e.key === "Enter" && this.choice >= 0))) return done(() => this.complete(found.list[Math.max(0, this.choice)][0]));
    if (e.key === "Escape") return done(() => (found ? ((this.quiet = true), this.changed()) : this.cancel()));
    if (e.key === "Enter") {
      if (e.altKey || (e.ctrlKey && mac)) return done(() => this.write(`${edit.text.slice(0, this.caret)}\n${edit.text.slice(this.caret)}`, this.caret + 1));
      return done(() => void this.commit(isMod(e) ? 0 : e.shiftKey ? -1 : 1, 0, isMod(e)));
    }
    if (e.key === "Tab") return done(() => void this.commit(0, e.shiftKey ? -1 : 1));
    if (e.key === "F2") return done(() => ((this.edit = { ...edit, quick: false }), this.changed()));
    if (e.key === "F4") {
      const ref = references(edit.text).find((x) => this.caret >= x.start && this.caret <= x.end);
      if (!ref) return done(() => {});
      const next = cycle(edit.text.slice(ref.start, ref.end));
      return done(() => this.write(edit.text.slice(0, ref.start) + next + edit.text.slice(ref.end), ref.start + next.length));
    }
    const by2 = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[e.key];
    if (!by2 || by === "bar") return;
    const [dr, dc] = by2;
    const p = edit.point;
    if (p || (edit.quick && wantsReference(edit.text, this.caret))) {
      const from = p ? (e.shiftKey ? p.head : p.anchor) : { r: edit.r, c: edit.c };
      const to = isMod(e) || e.ctrlKey ? this.m.jump(from, dr, dc) : this.step(from, dr, dc);
      return done(() => {
        this.point(e.shiftKey && p ? p.anchor : to, to);
        this.show({ r1: to.r, r2: to.r, c1: to.c, c2: to.c });
      });
    }
    // After typing straight into a cell the arrows move on. After F2 or a double click they move the cursor.
    if (edit.quick && !e.shiftKey && !isMod(e)) done(() => void this.commit(dr, dc));
  }
  private moveKey(e: KeyboardEvent<HTMLTextAreaElement>) {
    const done = (f: () => void) => (e.preventDefault(), e.stopPropagation(), f());
    const far = isMod(e) || e.ctrlKey;
    const arrow = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[e.key];
    if (arrow && e.altKey && e.key === "ArrowDown") return done(() => this.openList());
    if (this.chart && (e.key === "Delete" || e.key === "Backspace")) return done(() => void this.deleteChart(this.chart!));
    if (arrow) return done(() => this.move(arrow[0], arrow[1], e.shiftKey, far));
    const { at, head } = this.sel;
    const to = (r: number, c: number) => done(() => (e.shiftKey ? this.extend({ r, c }) : this.select({ r, c })));
    const from = e.shiftKey ? head : at;
    if (e.key === "Home") return to(far ? 1 : from.r, 1);
    if (e.key === "End") return to(far ? Math.max(1, this.m.used.r) : from.r, Math.max(1, this.m.used.c));
    if (e.key === "PageDown") return to(Math.min(MAX_ROW, from.r + this.page), from.c);
    if (e.key === "PageUp") return to(Math.max(1, from.r - this.page), from.c);
    if (e.key === "Tab") return done(() => this.next(0, e.shiftKey ? -1 : 1));
    if (e.key === "Enter" && !far && !e.altKey) return done(() => this.next(e.shiftKey ? -1 : 1, 0));
    if (isMod(e) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "a") return done(() => this.selectAll());
    if (e.key === "Escape")
      return done(() => {
        this.copied = null;
        this.chart = null;
        this.changed();
      });
    if (this.locked) return;
    if (e.key === "F2") return done(() => this.begin("cell"));
    if ((e.key === "Delete" || e.key === "Backspace") && !far) return done(() => void this.clear());
    if (e.key === " " && (e.ctrlKey || e.shiftKey)) return done(() => this.selectRange(e.ctrlKey ? { ...this.range, r1: 1, r2: MAX_ROW } : { ...this.range, c1: 1, c2: MAX_COL }));
  }

  // --------------------------------------------------------------------------------- changing

  /** Sends edits, after anything still being typed. */
  /** Says whether it worked. If it didn't, the reason is already on screen. */
  async put(ops: Op[] | (() => Op[]), more: { keep?: boolean } = {}): Promise<boolean> {
    let fine = true;
    await this.settle();
    if (!more.keep) this.copied = null;
    await this.file.commit(ops, { failed: () => (fine = false) });
    this.surface();
    this.focus();
    this.changed();
    return fine;
  }
  /** Moves off a row that a filter has hidden, so that nobody types into a cell they can't see. */
  private surface() {
    const hidden = new Set(this.m.filter?.hidden);
    let { r } = this.sel.at;
    while (hidden.has(r)) r++;
    if (r !== this.sel.at.r) this.select({ r, c: this.sel.at.c });
  }
  private set(cells: { r: number; c: number; value: string }[]): Op {
    return { op: "set_cells", sheet: this.name, cells: cells.map((x) => ({ cell: cellName(x.r, x.c), value: x.value, base: this.m.known(x.r, x.c) })) };
  }
  setHere(value: string) {
    const { at } = this.sel;
    return this.put(() => [this.set([{ ...at, value }])]);
  }
  format(f: Format) {
    return this.put(this.m.seen(this.range).map((r) => ({ op: "format_cells", sheet: this.name, range: rangeName(r), format: f })), { keep: true });
  }
  async clear() {
    const { area } = this;
    await this.put(() => {
      const full = this.m.seen(area).flatMap((r) => [...this.m.cells(r)]).filter((x) => x[4] || x[5]);
      return full.length ? [this.set(full.map((x) => ({ r: x[0], c: x[1], value: "" })))] : [];
    });
  }
  /** Adds or removes rows or columns where the selection is. */
  lines(axis: "rows" | "columns", action: "insert" | "delete", after = false) {
    const { range: r } = this;
    // Rows a filter hides are left out, so they go in pieces, from the bottom up.
    if (axis === "rows" && action === "delete" && this.m.filter?.hidden.length) return this.put(this.m.seen(r).reverse().map((x) => ({ op: "edit_lines", sheet: this.name, axis, action, at: x.r1, count: x.r2 - x.r1 + 1 })));
    const [a, z] = axis === "rows" ? [r.r1, this.columns ? r.r1 : r.r2] : [r.c1, this.rows ? r.c1 : r.c2];
    return this.put([{ op: "edit_lines", sheet: this.name, axis, action, at: after ? z + 1 : a, count: z - a + 1 }]);
  }
  size(axis: "rows" | "columns", from: number, to: number, size: number) {
    return this.put([{ op: "size_lines", sheet: this.name, axis, from, to, size: Math.round(size) }], { keep: true });
  }
  fitColumns(from: number, to: number, need: (c: number) => number) {
    const ops: Op[] = [];
    for (let c = from; c <= to; c++) ops.push({ op: "size_lines", sheet: this.name, axis: "columns", from: c, to: c, size: need(c) || this.m.view.default_width });
    return this.put(ops, { keep: true });
  }
  hide(axis: "rows" | "columns") {
    const { range: r } = this;
    return axis === "rows" ? this.size(axis, r.r1, r.r2, 0) : this.size(axis, r.c1, r.c2, 0);
  }
  /** The hidden rows and columns inside the selection or right beside it. */
  hidden(): Op[] {
    const { range: r, m } = this;
    const ops: Op[] = [];
    const v = m.view;
    for (const [axis, own, a, z, size] of [
      ["columns", v.widths, r.c1, r.c2, v.default_width],
      ["rows", v.heights.map(([n, h]): [number, number, number] => [n, n, h]), r.r1, r.r2, v.default_height],
    ] as const)
      for (const [from, to, s] of own) if (!s && to >= a - 1 && from <= z + 1) ops.push({ op: "size_lines", sheet: this.name, axis, from, to, size });
    return ops;
  }
  merge() {
    const on = this.m.merges.some((x) => inside(this.range, { r: x.r1, c: x.c1 }));
    const lost = on ? 0 : [...this.m.cells(this.area)].filter((x) => x[4]).length - 1;
    if (lost > 0) say(`Only the first cell’s text is kept when cells are merged. Undo brings back the other ${lost === 1 ? "one" : lost}.`);
    return this.put([{ op: "merge_cells", sheet: this.name, range: rangeName(this.range), merge: !on }]);
  }
  freeze(rows: number, columns: number) {
    return this.put([{ op: "freeze", sheet: this.name, rows, columns }], { keep: true });
  }
  /** The selection, or the table around the cursor when only one cell is selected. */
  get block(): Range {
    return single(this.range) ? this.m.region(this.sel.at) : this.area;
  }
  sort(descending: boolean, column = this.sel.at.c, range = this.block, header = this.m.headed(range)) {
    if (range.r2 - range.r1 - (header ? 1 : 0) < 1) return void say("There is nothing to sort here. Click a cell in the table first.");
    return this.put([{ op: "sort_range", sheet: this.name, range: rangeName(range), column: colName(column), descending, header }]);
  }
  /** Filling goes over whole blocks, so it would also write into rows that can't be seen. */
  private overHidden(r: Range) {
    const over = this.m.seen(r).length !== 1;
    if (over) say("A filter hides some of these rows. Show them all before filling.", { wrong: true });
    return over;
  }
  filter() {
    const { filter } = this.m;
    if (filter) return this.put([{ op: "set_filter", sheet: this.name }], { keep: true });
    const { block } = this;
    if (block.r1 === block.r2) return void say("Click a cell in the table you want to filter first.");
    return this.put([{ op: "set_filter", sheet: this.name, range: rangeName(block) }], { keep: true });
  }
  showOnly(c: number, show: string[] | null) {
    return this.put([{ op: "filter_column", sheet: this.name, column: colName(c), show }], { keep: true });
  }
  fill(to: Range) {
    const from = this.area;
    if (this.overHidden(to)) return Promise.resolve();
    return this.put([{ op: "copy_cells", sheet: this.name, from: rangeName(from), to: rangeName(to), what: "all", series: true }]).then(() => {
      this.sel = { anchor: { r: to.r1, c: to.c1 }, head: { r: to.r2, c: to.c2 }, at: this.sel.at };
      this.changed();
    });
  }
  /** Ctrl+D and Ctrl+R: the first row or column of the selection goes into the rest. */
  repeat(down: boolean) {
    const r = this.area;
    const one = down ? r.r1 === r.r2 : r.c1 === r.c2;
    if ((one && (down ? r.r1 : r.c1) === 1) || this.overHidden(r)) return;
    const from = down ? { ...r, r1: one ? r.r1 - 1 : r.r1, r2: one ? r.r1 - 1 : r.r1 } : { ...r, c1: one ? r.c1 - 1 : r.c1, c2: one ? r.c1 - 1 : r.c1 };
    return this.put([{ op: "copy_cells", sheet: this.name, from: rangeName(from), to: rangeName(one ? r : down ? { ...r, r1: r.r1 + 1 } : { ...r, c1: r.c1 + 1 }), what: "all" }]);
  }
  sum() {
    const { m } = this;
    if (single(this.range)) {
      const { r, c } = this.sel.at;
      let top = r;
      while (top > 1 && m.get(top - 1, c)?.[3] === "n") top--;
      let left = c;
      while (left > 1 && m.get(r, left - 1)?.[3] === "n") left--;
      const from = top < r ? rangeName({ r1: top, r2: r - 1, c1: c, c2: c }) : left < c ? rangeName({ r1: r, r2: r, c1: left, c2: c - 1 }) : "";
      this.begin("cell", `=SUM(${from}`);
      return;
    }
    const a = this.area;
    let empty = true;
    for (let c = a.c1; c <= a.c2; c++) empty &&= !m.get(a.r2, c)?.[4];
    const last = empty && a.r2 > a.r1 ? a.r2 - 1 : a.r2;
    const cells: { r: number; c: number; value: string }[] = [];
    for (let c = a.c1; c <= a.c2; c++) cells.push({ r: last + 1, c, value: `=SUM(${rangeName({ r1: a.r1, r2: last, c1: c, c2: c })})` });
    return this.put(() => [this.set(cells)]);
  }

  // --------------------------------------------------------------------------- copy and paste

  copy(data: DataTransfer | null, cut: boolean) {
    const r = this.area;
    if ((r.r2 - r.r1 + 1) * (r.c2 - r.c1 + 1) > 500_000) return void say("That is too much to copy at once. Select fewer cells.", { wrong: true });
    const parts = this.m.seen(r);
    if (cut && parts.length !== 1) return void say("A filter hides some of these rows. Show them all before cutting.", { wrong: true });
    const rows = parts.flatMap((p) => Array.from({ length: p.r2 - p.r1 + 1 }, (_, i) => Array.from({ length: r.c2 - r.c1 + 1 }, (_, j) => this.m.get(p.r1 + i, r.c1 + j)?.[4] ?? "")));
    const text = toTsv(rows);
    const safe = (s: string) => s.replace(/[&<>]/g, (x) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[x]!).replaceAll("\n", "<br>");
    const page = `<table>${rows.map((x) => `<tr>${x.map((t) => `<td>${safe(t)}</td>`).join("")}</tr>`).join("")}</table>`;
    if (data) {
      data.setData("text/plain", text);
      data.setData("text/html", page);
    } else void navigator.clipboard.write([new ClipboardItem({ "text/plain": new Blob([text], { type: "text/plain" }), "text/html": new Blob([page], { type: "text/html" }) })]).catch(() => say("The clipboard can’t be used right now.", { wrong: true }));
    this.copied = { name: this.name, range: r, parts, cut: cut && !this.locked, text };
    this.changed();
  }
  /** Pastes what is on the clipboard. Cells copied in this window bring their formulas and look. */
  paste(text: string, what: "all" | "values" | "formats" = "all") {
    if (this.locked) return;
    const own = this.copied;
    if (own && (own.text === text.replace(/\r\n?/g, "\n") || !text)) return this.pasteOwn(what);
    if (!text) return;
    const rows = fromTsv(text);
    const a = this.area;
    const one = rows.length === 1 && rows[0].length === 1;
    const [h, w] = one ? [a.r2 - a.r1 + 1, a.c2 - a.c1 + 1] : [rows.length, Math.max(...rows.map((x) => x.length))];
    if (h * w > 200_000 || a.r1 + h - 1 > MAX_ROW || a.c1 + w - 1 > MAX_COL) return void say("That doesn’t fit here. Paste fewer cells, or start further up or to the left.", { wrong: true });
    const cells: { r: number; c: number; value: string }[] = [];
    for (let i = 0; i < h; i++) for (let j = 0; j < w; j++) cells.push({ r: a.r1 + i, c: a.c1 + j, value: one ? rows[0][0] : (rows[i][j] ?? "") });
    return this.put(() => [this.set(cells)]).then(() => this.selectRange({ ...a, r2: a.r1 + h - 1, c2: a.c1 + w - 1 }));
  }
  async pasteOwn(what: "all" | "values" | "formats" = "all") {
    const own = this.copied;
    if (!own || this.locked) return;
    const { r1, c1 } = this.area;
    const [h, w] = [own.parts.reduce((n, p) => n + p.r2 - p.r1 + 1, 0), own.range.c2 - own.range.c1 + 1];
    const to = { r1, c1, r2: r1 + h - 1, c2: c1 + w - 1 };
    if (to.r2 > MAX_ROW || to.c2 > MAX_COL) return void say("The copied cells don’t fit here.", { wrong: true });
    if (own.parts.length > 1) {
      let r = r1;
      const ops = own.parts.map((p) => {
        const into = { r1: r, r2: r + p.r2 - p.r1, c1, c2: to.c2 };
        r = into.r2 + 1;
        return { op: "copy_cells", sheet: own.name, from: rangeName(p), to_sheet: this.name, to: rangeName(into), what };
      });
      await this.put(ops, { keep: true });
      return this.selectRange(to);
    }
    if (!own.cut) {
      const area = this.area;
      const fits = (area.r2 - area.r1 + 1) % h === 0 && (area.c2 - area.c1 + 1) % w === 0;
      await this.put([{ op: "copy_cells", sheet: own.name, from: rangeName(own.range), to_sheet: this.name, to: fits ? rangeName(area) : rangeName(to), what }], { keep: true });
      if (!fits) this.selectRange(to);
      return;
    }
    // Formulas elsewhere that point at the moved cells keep pointing at the old place.
    if (own.name !== this.name) return void say("Cut cells can only be moved within their sheet. Copy them to paste on another sheet.", { wrong: true });
    const { name } = this;
    const from = own.range;
    const apart = to.r1 > from.r2 || to.r2 < from.r1 || to.c1 > from.c2 || to.c2 < from.c1;
    const make = (): Op[] => {
      const values = new Map<string, { r: number; c: number; value: string }>();
      const add = (r: number, c: number, value: string) => values.set(cellName(r, c), { r, c, value });
      for (const x of this.m.cells(from)) add(x[0], x[1], "");
      for (let r = 0; r < h; r++) for (let c = 0; c < w; c++) add(r1 + r, c1 + c, this.m.known(from.r1 + r, from.c1 + c));
      return [
        { op: "copy_cells", sheet: name, from: rangeName(from), to: rangeName(to), what: "formats" },
        // What these cells hold now was read before the edit. Copying formats leaves it alone.
        this.set([...values.values()]),
        ...(apart ? [{ op: "format_cells", sheet: name, range: rangeName(from), format: { clear: true } }] : []),
      ];
    };
    await this.put(make);
    this.selectRange(to);
  }

  // ----------------------------------------------------------------------------------- charts

  async addChart(kind: string) {
    const r = this.block;
    if (single(r)) return void say("Select the numbers for the chart first.");
    const titled = this.m.get(r.r1, r.c2);
    const title = r.c2 - r.c1 === 1 && titled?.[3] === "s" ? titled[4] : "";
    const had = new Set(this.m.view.charts.map((c) => c.id));
    // Beside the numbers if there is room, or else to the right of everything.
    const full = [...this.m.cells({ r1: r.r1, r2: r.r1 + 15, c1: r.c2 + 1, c2: r.c2 + 9 })].some((x) => x[4]);
    const at = { r: r.r1, c: Math.min(MAX_COL - 8, (full ? this.m.used.c : r.c2) + 2) };
    await this.put([{ op: "add_chart", sheet: this.name, kind, range: rangeName(r), title, at: cellName(at.r, at.c) }]);
    const made = this.m.view.charts.find((c) => !had.has(c.id));
    if (!made) return;
    this.show({ r1: at.r, r2: at.r + 14, c1: at.c, c2: at.c + 7 });
    this.selectChart(made.id);
  }
  async deleteChart(id: string) {
    this.chart = null;
    await this.put([{ op: "delete_chart", sheet: this.name, chart: id }]);
  }

  /** What a comment on the selection is about. */
  spot() {
    const { r, c } = this.sel.at;
    const cell = cellName(r, c);
    return { target: `${this.name}!${cell}`, quote: this.m.get(r, c)?.[4].slice(0, 200) ?? "", place: `${this.name} ${cell}` };
  }
  describe() {
    const r = this.range;
    if (single(r)) return `${cellName(r.r1, r.c1)}, ${this.m.get(r.r1, r.c1)?.[4] || "empty"}`;
    return `${rangeName(r)}, ${count(r.r2 - r.r1 + 1, "row")}, ${count(r.c2 - r.c1 + 1, "column")}`;
  }
}

/** Adds the brackets that were left open at the end of a formula. */
function closed(text: string): string {
  if (!text.startsWith("=")) return text;
  const bare = text.replace(/"(?:[^"]|"")*"/g, "");
  const open = (bare.match(/\(/g)?.length ?? 0) - (bare.match(/\)/g)?.length ?? 0);
  return open > 0 && !bare.includes('"') ? text + ")".repeat(open) : text;
}

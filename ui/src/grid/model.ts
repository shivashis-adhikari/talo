import type { Cell, Look, Paint, SheetView } from "../types.ts";

export const MAX_ROW = 1_048_576;
export const MAX_COL = 16_384;
export type At = { r: number; c: number };
export type Range = { r1: number; c1: number; r2: number; c2: number };

export const colName = (n: number): string => (n > 26 ? colName(Math.floor((n - 1) / 26)) : "") + String.fromCharCode(65 + ((n - 1) % 26));
export const colNumber = (s: string) => [...s.toUpperCase()].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0);
export const cellName = (r: number, c: number) => `${colName(c)}${r}`;
export function parseCell(s: string): At | null {
  const m = /^\$?([A-Z]{1,3})\$?(\d{1,7})$/i.exec(s.trim());
  if (!m) return null;
  const at = { r: Number(m[2]), c: colNumber(m[1]) };
  return at.r >= 1 && at.r <= MAX_ROW && at.c <= MAX_COL ? at : null;
}
export function parseRange(s: string): Range | null {
  const [a, b] = s.trim().split(":");
  const x = parseCell(a);
  const y = b === undefined ? x : parseCell(b);
  if (x && y) return between(x, y);
  const cols = /^\$?([A-Z]{1,3}):\$?([A-Z]{1,3})$/i.exec(s.trim());
  if (cols) return between({ r: 1, c: colNumber(cols[1]) }, { r: MAX_ROW, c: colNumber(cols[2]) });
  const rows = /^\$?(\d{1,7}):\$?(\d{1,7})$/.exec(s.trim());
  return rows && Number(rows[1]) > 0 ? between({ r: Number(rows[1]), c: 1 }, { r: Number(rows[2]), c: MAX_COL }) : null;
}
export const between = (a: At, b: At): Range => ({ r1: Math.min(a.r, b.r), c1: Math.min(a.c, b.c), r2: Math.max(a.r, b.r), c2: Math.max(a.c, b.c) });
export function rangeName(r: Range): string {
  if (r.c1 === 1 && r.c2 === MAX_COL) return `${r.r1}:${r.r2}`;
  if (r.r1 === 1 && r.r2 === MAX_ROW) return `${colName(r.c1)}:${colName(r.c2)}`;
  const a = cellName(r.r1, r.c1);
  const b = cellName(r.r2, r.c2);
  return a === b ? a : `${a}:${b}`;
}
export const inside = (r: Range, at: At) => at.r >= r.r1 && at.r <= r.r2 && at.c >= r.c1 && at.c <= r.c2;
export const meets = (a: Range, b: Range) => a.r1 <= b.r2 && b.r1 <= a.r2 && a.c1 <= b.c2 && b.c1 <= a.c2;
export const single = (r: Range) => r.r1 === r.r2 && r.c1 === r.c2;

/** Where every row or column starts, when most have one size and some have their own. */
export class Axis {
  private readonly from: number[] = [];
  private readonly to: number[] = [];
  private readonly sizes: number[] = [];
  /** How much further along things are because of the segments up to and including this one. */
  private readonly extra: number[] = [];
  readonly size: number;
  readonly count: number;
  constructor(size: number, own: [number, number, number][], count: number) {
    this.size = size;
    this.count = count;
    let sum = 0;
    for (const [a, z, s] of [...own].sort((x, y) => x[0] - y[0])) {
      const start = Math.max(a, (this.to.at(-1) ?? 0) + 1);
      if (z < start) continue;
      sum += (z - start + 1) * (s - size);
      this.from.push(start);
      this.to.push(z);
      this.sizes.push(s);
      this.extra.push(sum);
    }
  }
  /** The last segment that starts at or before `i`. */
  private segment(i: number): number {
    let lo = 0;
    let hi = this.from.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (this.from[mid] <= i) lo = mid + 1;
      else hi = mid;
    }
    return lo - 1;
  }
  of(i: number): number {
    const k = this.segment(i);
    return k >= 0 && i <= this.to[k] ? this.sizes[k] : this.size;
  }
  /** The distance from the start to row or column `i`, counted from 1. */
  at(i: number): number {
    const k = this.segment(i - 1);
    if (k < 0) return (i - 1) * this.size;
    const over = Math.min(i - 1, this.to[k]) - this.from[k] + 1;
    return (i - 1) * this.size + (k > 0 ? this.extra[k - 1] : 0) + over * (this.sizes[k] - this.size);
  }
  /** Which row or column is `px` from the start. */
  find(px: number): number {
    let lo = 1;
    let hi = this.count;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (this.at(mid + 1) > px) hi = mid;
      else lo = mid + 1;
    }
    return lo;
  }
}

const byColumn = (row: Cell[], c: number) => {
  let lo = 0;
  let hi = row.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (row[mid][1] < c) lo = mid + 1;
    else hi = mid;
  }
  return lo;
};

type Tall = (cell: Cell, look: Look, width: number) => number;

const asTyped = (cell: Cell | undefined) => (cell ? (cell[5] ?? cell[4]) : "");

/** A sheet laid out for drawing and looking things up. Edits change it in place. */
export class Model {
  view: SheetView;
  readonly rows = new Map<number, Cell[]>();
  cols!: Axis;
  lines!: Axis;
  merges: Range[] = [];
  used: At = { r: 0, c: 0 };
  /** What the colour rules do, by row and column. */
  paints = new Map<string, Paint>();
  /** The filtered table, with the rows its filter hides. */
  filter: { range: Range; hidden: number[]; columns: Map<number, string[] | null> } | null = null;
  private readonly dressed = new Map<string, Look>();
  private readonly tall: Tall;
  private readonly guesses = new Map<string, [number, number, Cell | undefined]>();

  constructor(view: SheetView, looks: Look[], tall: Tall) {
    this.view = view;
    this.tall = tall;
    for (const cell of view.cells) this.put(cell);
    this.measure(looks);
  }
  private put(cell: Cell) {
    const row = this.rows.get(cell[0]);
    if (!row) return void this.rows.set(cell[0], [cell]);
    const k = byColumn(row, cell[1]);
    if (row[k]?.[1] === cell[1]) row[k] = cell;
    else row.splice(k, 0, cell);
  }
  private drop(r: number, c: number) {
    const row = this.rows.get(r);
    const k = row ? byColumn(row, c) : -1;
    if (row && row[k]?.[1] === c) row.splice(k, 1);
    if (row && !row.length) this.rows.delete(r);
  }
  /** Shows what was typed until the answer to the edit arrives. */
  guess(r: number, c: number, text: string) {
    const old = this.get(r, c);
    if (!this.guesses.has(cellName(r, c))) this.guesses.set(cellName(r, c), [r, c, old]);
    this.put([r, c, old?.[2] ?? 0, /^[-+]?[\d.,]+%?$/.test(text) ? "n" : "s", text]);
  }
  forget() {
    for (const [r, c, old] of this.guesses.values()) old ? this.put(old) : this.drop(r, c);
    this.guesses.clear();
  }
  /** What the file has in a cell, as it would be typed, whatever is being shown for now. */
  known(r: number, c: number): string {
    const guess = this.guesses.get(cellName(r, c));
    return guess ? asTyped(guess[2]) : this.input(r, c);
  }
  /** Takes over the cells an edit changed. */
  update(view: SheetView, removed: [number, number][], looks: Look[]) {
    this.forget();
    for (const [r, c] of removed) this.drop(r, c);
    view.cells.forEach((c) => this.put(c));
    this.view = view;
    this.measure(looks);
  }
  /** Works out sizes again, after an edit or once the fonts have loaded. */
  measure(looks: Look[]) {
    const v = this.view;
    this.cols = new Axis(v.default_width, v.widths, MAX_COL);
    this.merges = v.merges.map(parseRange).filter((r) => r !== null);
    this.paints = new Map(v.paints.map(([r, c, p]) => [`${r} ${c}`, p]));
    this.dressed.clear();
    const table = v.filter && parseRange(v.filter.range);
    this.filter = table && { range: table, columns: new Map(v.filter!.columns), hidden: v.filter!.columns.length ? v.heights.filter(([r, h]) => !h && r > table.r1 && r <= table.r2).map(([r]) => r).sort((a, b) => a - b) : [] };
    this.used = { r: 0, c: 0 };
    const own = new Set(v.heights.map(([r]) => r));
    const heights: [number, number, number][] = v.heights.map(([r, h]) => [r, r, h]);
    // Rows without a height of their own grow to fit wrapped or large text, as they do in Excel.
    const grows = looks.map((l) => !!l.wrap || l.size > 12);
    const any = grows.some(Boolean);
    let budget = 20_000;
    for (const [r, row] of this.rows) {
      this.used.r = Math.max(this.used.r, r);
      this.used.c = Math.max(this.used.c, row.at(-1)?.[1] ?? 0);
      if (!any || own.has(r)) continue;
      let need = 0;
      for (const cell of row) if (grows[cell[2]] && cell[4] && budget-- > 0 && !this.merges.some((m) => inside(m, { r, c: cell[1] }))) need = Math.max(need, this.tall(cell, looks[cell[2]], this.cols.of(cell[1])));
      if (need > v.default_height) heights.push([r, r, need]);
    }
    this.lines = new Axis(v.default_height, heights, MAX_ROW);
  }

  /** A cell's own look with the colour rules on top. */
  look(looks: Look[], plain: Look, r: number, c: number, style = 0): Look {
    const own = looks[style] ?? plain;
    const p = this.paints.get(`${r} ${c}`);
    if (!p) return own;
    const { bar, icon, ...over } = p;
    const key = `${style} ${JSON.stringify(over)}`;
    let l = this.dressed.get(key);
    if (!l) this.dressed.set(key, (l = { ...own, ...over }));
    return l;
  }
  /** The parts of a range that a filter leaves in view. Without a filter that is all of it. */
  seen(r: Range): Range[] {
    const out: Range[] = [];
    let from = r.r1;
    for (const h of this.filter?.hidden ?? []) {
      if (h < from || h > r.r2) continue;
      if (h > from) out.push({ ...r, r1: from, r2: h - 1 });
      from = h + 1;
    }
    if (from <= r.r2) out.push({ ...r, r1: from });
    return out;
  }
  /** What there is to choose from in a filtered column: every value in the rows the other columns let through. */
  choices(c: number): string[] {
    const f = this.filter;
    if (!f) return [];
    let end = f.range.r2;
    const full = (r: number) => [...this.cells({ ...f.range, r1: r, r2: r })].some((x) => x[4]);
    while (full(end + 1)) end++;
    const others = [...f.columns].filter(([k]) => k !== c);
    const hidden = new Set(f.hidden);
    const found = new Map<string, Cell | undefined>();
    for (let r = f.range.r1 + 1; r <= end; r++) {
      const ok = others.every(([k, show]) => (show ? show.some((s) => s.toLowerCase() === (this.get(r, k)?.[4].trim() ? this.get(r, k)![4] : "").toLowerCase()) : !hidden.has(r)));
      const cell = this.get(r, c);
      const text = cell?.[4].trim() ? cell[4] : "";
      // "Open" and "open" are one choice, because a filter shows both.
      if (ok && !found.has(text.toLowerCase())) found.set(text.toLowerCase(), cell);
    }
    const number = (x: Cell | undefined) => (x?.[3] === "n" ? Number(x[5] ?? x[4].replace(/[^\d.eE+-]/g, "")) : NaN);
    return [...found].sort(([a, x], [b, y]) => {
      if (!a || !b) return a ? -1 : 1;
      const [m, n] = [number(x), number(y)];
      return (x?.[3] === "n" ? 0 : 1) - (y?.[3] === "n" ? 0 : 1) || m - n || a.localeCompare(b, undefined, { numeric: true });
    }).map(([t, cell]) => (t ? cell![4] : ""));
  }

  get(r: number, c: number): Cell | undefined {
    const row = this.rows.get(r);
    const hit = row?.[byColumn(row, c)];
    return hit?.[1] === c ? hit : undefined;
  }
  /** What the formula bar shows, which is also what typing the cell again would take. */
  input(r: number, c: number): string {
    return asTyped(this.get(r, c));
  }
  mergeAt(r: number, c: number): Range | undefined {
    return this.merges.find((m) => inside(m, { r, c }));
  }
  /** Grows a range until it cuts through no merged cells. */
  whole(r: Range): Range {
    let out = r;
    for (let again = true; again; ) {
      again = false;
      for (const m of this.merges)
        if (meets(m, out) && (m.r1 < out.r1 || m.c1 < out.c1 || m.r2 > out.r2 || m.c2 > out.c2)) {
          out = { r1: Math.min(out.r1, m.r1), c1: Math.min(out.c1, m.c1), r2: Math.max(out.r2, m.r2), c2: Math.max(out.c2, m.c2) };
          again = true;
        }
    }
    return out;
  }
  /** The part of a range that has anything in it. Whole rows and columns are cut to what is used. */
  trim(r: Range): Range {
    return { ...r, r2: Math.max(r.r1, Math.min(r.r2, r.r2 === MAX_ROW ? this.used.r : r.r2)), c2: Math.max(r.c1, Math.min(r.c2, r.c2 === MAX_COL ? this.used.c : r.c2)) };
  }
  /** Every cell with something in it, row by row. */
  *cells(r: Range): Generator<Cell> {
    const inOrder = r.r2 - r.r1 > this.rows.size ? [...this.rows.keys()].filter((x) => x >= r.r1 && x <= r.r2).sort((a, b) => a - b) : null;
    const rows = inOrder ?? Array.from({ length: r.r2 - r.r1 + 1 }, (_, i) => r.r1 + i);
    for (const n of rows) for (const cell of this.rows.get(n) ?? []) if (cell[1] >= r.c1 && cell[1] <= r.c2) yield cell;
  }

  /** The end of the block of filled cells in a direction, as Ctrl and an arrow go. */
  jump(at: At, dr: number, dc: number): At {
    const full = (r: number, c: number) => !!this.get(r, c)?.[4];
    const ok = (r: number, c: number) => r >= 1 && c >= 1 && r <= MAX_ROW && c <= MAX_COL;
    let { r, c } = at;
    const [lr, lc] = [Math.max(this.used.r, r), Math.max(this.used.c, c)];
    if (!ok(r + dr, c + dc)) return at;
    if (full(r, c) && full(r + dr, c + dc)) {
      while (full(r + dr, c + dc)) (r += dr), (c += dc);
      return { r, c };
    }
    do (r += dr), (c += dc);
    while (ok(r + dr, c + dc) && !full(r, c) && r <= lr && c <= lc);
    if (full(r, c)) return { r, c };
    return { r: dr > 0 ? MAX_ROW : dr < 0 ? 1 : at.r, c: dc > 0 ? MAX_COL : dc < 0 ? 1 : at.c };
  }
  /** The block of filled cells around one, bounded by empty rows and columns. */
  region(at: At): Range {
    let r: Range = { r1: at.r, r2: at.r, c1: at.c, c2: at.c };
    const any = (x: Range) => {
      for (const cell of this.cells(x)) if (cell[4]) return true;
      return false;
    };
    for (let grew = true; grew; ) {
      grew = false;
      const wide = { r1: Math.max(1, r.r1 - 1), r2: Math.min(MAX_ROW, r.r2 + 1) };
      const tall = { c1: Math.max(1, r.c1 - 1), c2: Math.min(MAX_COL, r.c2 + 1) };
      if (r.c1 > 1 && any({ ...wide, c1: r.c1 - 1, c2: r.c1 - 1 })) (r = { ...r, c1: r.c1 - 1 }), (grew = true);
      if (r.c2 < MAX_COL && any({ ...wide, c1: r.c2 + 1, c2: r.c2 + 1 })) (r = { ...r, c2: r.c2 + 1 }), (grew = true);
      if (r.r1 > 1 && any({ ...tall, r1: r.r1 - 1, r2: r.r1 - 1 })) (r = { ...r, r1: r.r1 - 1 }), (grew = true);
      if (r.r2 < MAX_ROW && any({ ...tall, r1: r.r2 + 1, r2: r.r2 + 1 })) (r = { ...r, r2: r.r2 + 1 }), (grew = true);
    }
    return r;
  }
  /** Whether the first row of a block looks like headings for what is below it. */
  headed(r: Range): boolean {
    if (r.r1 === r.r2) return false;
    let below = false;
    for (let c = r.c1; c <= r.c2; c++) {
      if (this.get(r.r1, c)?.[3] === "n") return false;
      below ||= this.get(r.r1 + 1, c)?.[3] === "n";
    }
    return below || (this.get(r.r1, r.c1)?.[2] ?? 0) !== (this.get(r.r1 + 1, r.c1)?.[2] ?? 0);
  }
}

/** Adds or takes away a decimal place in an Excel number format. */
export function decimals(code: string, by: 1 | -1): string {
  if (code === "General" || code === "@" || !/[0#]/.test(code)) return by > 0 ? "0.0" : "0";
  // Text in quotes and colours in brackets are left alone.
  return code
    .split(/("[^"]*"|\[[^\]]*\])/)
    .map((part, i) => (i % 2 ? part : part.replace(/[#0,]*0(?:\.(0+))?/g, (m, d: string | undefined) => {
      const whole = d === undefined ? m : m.slice(0, -d.length - 1);
      const n = Math.max(0, Math.min(15, (d?.length ?? 0) + by));
      return n ? `${whole}.${"0".repeat(n)}` : whole;
    })))
    .join("");
}

/** Text copied from another spreadsheet: tabs between cells, quotes around line breaks. */
export function fromTsv(text: string): string[][] {
  const rows: string[][] = [[""]];
  const t = text.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  let quoted = false;
  for (let i = 0; i < t.length; i++) {
    const row = rows[rows.length - 1];
    const k = row.length - 1;
    const ch = t[i];
    if (quoted) {
      if (ch !== '"') row[k] += ch;
      else if (t[i + 1] === '"') (row[k] += '"'), i++;
      else quoted = false;
    } else if (ch === '"' && row[k] === "" && /^"(?:[^"]|"")*"(?=\t|\n|$)/.test(t.slice(i))) quoted = true;
    else if (ch === "\t") row.push("");
    else if (ch === "\n") rows.push([""]);
    else row[k] += ch;
  }
  return rows;
}
export const toTsv = (rows: string[][]) => rows.map((r) => r.map((c) => (/[\t\n"]/.test(c) ? `"${c.replaceAll('"', '""')}"` : c)).join("\t")).join("\n");

/** The references in a formula, and where they are written. */
export function references(formula: string): { start: number; end: number; sheet: string | null; range: Range }[] {
  if (!formula.startsWith("=")) return [];
  const out: { start: number; end: number; sheet: string | null; range: Range }[] = [];
  const re = /"(?:[^"]|"")*"|(?:('(?:[^']|'')+'|[\p{L}_][\p{L}\p{N}_.]*)!)?(\$?[A-Za-z]{1,3}\$?\d{1,7}(?::\$?[A-Za-z]{1,3}\$?\d{1,7})?|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3})(?![\p{L}\p{N}_(.!])/gu;
  for (const m of formula.matchAll(re)) {
    if (!m[2] || /[\p{L}\p{N}_.]/u.test(formula[m.index - 1] ?? "")) continue;
    const range = parseRange(m[2]);
    if (range) out.push({ start: m.index, end: m.index + m[0].length, sheet: m[1]?.replace(/^'|'$/g, "").replaceAll("''", "'") ?? null, range });
  }
  return out;
}
/** Whether a click on a cell should write its address where the cursor is. */
export const wantsReference = (text: string, caret: number) => text.startsWith("=") && /[=(,;+\-*/^&<>:]\s*$/.test(text.slice(0, caret));
export const sheetRef = (name: string) => (/^[A-Za-z_][\w.]*$/.test(name) && !parseCell(name) ? name : `'${name.replaceAll("'", "''")}'`);
/** F4: B5, $B$5, B$5, $B5 and round again. */
export function cycle(ref: string): string {
  const next = (one: string) => {
    const m = /^(\$?)([A-Za-z]{1,3})(\$?)(\d+)$/.exec(one);
    if (!m) return one;
    const [, a, col, b, row] = m;
    return a && b ? `${col}$${row}` : b ? `$${col}${row}` : a ? `${col}${row}` : `$${col}$${row}`;
  };
  const at = ref.lastIndexOf("!") + 1;
  return ref.slice(0, at) + ref.slice(at).split(":").map(next).join(":");
}

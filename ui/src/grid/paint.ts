import { fontStack, lineOf } from "../folio/fonts";
import type { Cell, Look, Paint } from "../types";
import { type At, colName, inside, MAX_COL, MAX_ROW, meets, type Model, type Range, single } from "./model";

export const HEAD = 24;
const PAD = 4;
const px = (pt: number) => (pt * 96) / 72;
export const plainLook: Look = { font: "Calibri", size: 11, format: "General" };

const pen = document.createElement("canvas").getContext("2d")!;
const fonts = new Map<Look, string>();
export function fontOf(l: Look): string {
  let f = fonts.get(l);
  if (!f) fonts.set(l, (f = `${l.italic ? "italic " : ""}${l.bold ? "700" : "400"} ${px(l.size)}px ${fontStack(l.font)}`));
  return f;
}
const lineHeight = (l: Look) => Math.round(px(l.size) * lineOf(l.font));

// Text is measured once. The memory is dropped when it grows large.
let widths = new Map<string, number>();
function widthOf(text: string, font: string): number {
  const key = `${font}\n${text}`;
  let w = widths.get(key);
  if (w === undefined) {
    if (widths.size > 60_000) widths = new Map();
    pen.font = font;
    widths.set(key, (w = pen.measureText(text).width));
  }
  return w;
}
/** Fonts arrive after the first drawing, and everything measured before that is off. */
export const forgetWidths = () => void (widths = new Map());

function wrapped(text: string, font: string, width: number): string[] {
  const out: string[] = [];
  for (const part of text.split("\n")) {
    let line = "";
    for (let word of part.split(/(?<=\s)/)) {
      if (line && widthOf(line + word.trimEnd(), font) > width) {
        out.push(line.trimEnd());
        line = "";
      }
      // A single word wider than the cell is cut where it has to be.
      while (!line && word.length > 1 && widthOf(word.trimEnd(), font) > width) {
        let n = word.length - 1;
        while (n > 1 && widthOf(word.slice(0, n), font) > width) n--;
        out.push(word.slice(0, n));
        word = word.slice(n);
      }
      line += word;
    }
    out.push(line.trimEnd());
  }
  return out;
}
const lines = (c: Cell, l: Look, width: number) => (l.wrap && c[3] !== "n" ? wrapped(c[4], fontOf(l), Math.max(8, width - PAD * 2)) : [c[4]]);
export const heightOf = (c: Cell, l: Look, width: number) => lines(c, l, width).length * lineHeight(l) + 3;
/** The width a column needs to show everything in it. */
export function widthNeeded(m: Model, looks: Look[], c: number): number {
  let w = 0;
  for (const cell of m.cells({ r1: 1, r2: MAX_ROW, c1: c, c2: c })) {
    const l = looks[cell[2]] ?? plainLook;
    if (cell[4] && !m.mergeAt(cell[0], c)) w = Math.max(w, Math.max(...cell[4].split("\n").map((t) => widthOf(t, fontOf(l)))) + PAD * 2 + 3 + (l.indent ?? 0) * 9);
  }
  return Math.min(600, Math.ceil(w));
}

/** A number that is too long for its cell loses decimals first, and then shows as marks. */
function fitted(c: Cell, l: Look, font: string, room: number): string {
  if (widthOf(c[4], font) <= room) return c[4];
  if (l.format === "General" && /^-?\d+\.\d+$/.test(c[4])) {
    const n = Number(c[4]);
    for (let d = c[4].length; d >= 0; d--) {
      const t = n.toFixed(Math.min(d, 15));
      if (t.length < c[4].length && widthOf(t, font) <= room) return t;
    }
  }
  return "#".repeat(Math.max(1, Math.floor(room / widthOf("#", font))));
}

/** Where things are on screen, for drawing and for finding out what was clicked. */
export class Geometry {
  readonly headW: number;
  readonly fr: number;
  readonly fc: number;
  /** The right and lower edge of the rows and columns that stay put. */
  readonly fx: number;
  readonly fy: number;
  readonly m: Model;
  readonly sx: number;
  readonly sy: number;
  readonly w: number;
  readonly h: number;
  constructor(m: Model, sx: number, sy: number, w: number, h: number) {
    this.m = m;
    this.sx = sx;
    this.sy = sy;
    this.w = w;
    this.h = h;
    [this.fr, this.fc] = m.view.freeze;
    this.headW = headWidth(m, sy, h);
    this.fx = this.headW + m.cols.at(this.fc + 1);
    this.fy = HEAD + m.lines.at(this.fr + 1);
  }
  x = (c: number) => this.headW + this.m.cols.at(c) - (c > this.fc ? this.sx : 0);
  y = (r: number) => HEAD + this.m.lines.at(r) - (r > this.fr ? this.sy : 0);
  col = (x: number) => this.m.cols.find(Math.max(0, x - this.headW + (x >= this.fx ? this.sx : 0)));
  row = (y: number) => this.m.lines.find(Math.max(0, y - HEAD + (y >= this.fy ? this.sy : 0)));
  /** A cell with the cells merged into it. */
  box(r: Range) {
    const x = this.x(r.c1);
    const y = this.y(r.r1);
    return { x, y, w: this.m.cols.at(r.c2 + 1) - this.m.cols.at(r.c1), h: this.m.lines.at(r.r2 + 1) - this.m.lines.at(r.r1) };
  }
}
export const headWidth = (m: Model, sy: number, h: number) => Math.max(40, String(m.lines.find(sy + h)).length * 8 + 16);

/** The picture an icon rule puts in a cell, in a box of 10 by 10: a path, a turn and a colour. */
export function iconOf([set, level, count]: [string, number, number]): { path: string; turn: number; color: string } {
  const share = count > 1 ? level / (count - 1) : 1;
  const color = /Gray|Rating|Quarters|Boxes|Black/.test(set) ? ["#A3ACB8", "#616C7B", "#2E3846"][Math.round(share * 2)] : share <= 0 ? "#C0281C" : share >= 1 ? "#0F7A57" : "#D99A1C";
  return /Arrow|Triangle/.test(set) ? { path: "M5 .8 9 5H6.4v4.2H3.6V5H1Z", turn: 180 * (1 - share), color } : { path: "M5 .6a4.4 4.4 0 1 0 0 8.8a4.4 4.4 0 1 0 0-8.8Z", turn: 0, color };
}

/** The button on the heading of a filtered column. */
export const buttonOf = (b: { x: number; y: number; w: number; h: number }) => ({ x: b.x + b.w - 19, y: b.y + b.h - 18, size: 16 });

export type Mark = { suggested?: boolean; focus?: boolean; comment?: boolean; linked?: boolean; unsolved?: boolean };
export type Scene = {
  g: Geometry;
  looks: Look[];
  range: Range;
  at: At;
  /** False while a chart is selected instead. */
  active: boolean;
  marks: Map<string, Mark>;
  copied: Range | null;
  fill: Range | null;
  points: { range: Range; color: string }[];
  editing: At | null;
  color: Record<"head" | "line" | "ink" | "accent" | "accentInk" | "soft" | "good" | "care", string>;
};
export const key = (r: number, c: number) => `${r} ${c}`;
export const pointColors = ["#1F5FAE", "#C0281C", "#7C4FB0", "#0F7A57", "#B5860C", "#A8345E"];

export function paint(ctx: CanvasRenderingContext2D, s: Scene) {
  const { g } = s;
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, g.w, g.h);
  const panes = [
    { x: g.fx, y: g.fy, w: g.w - g.fx, h: g.h - g.fy, r: g.row(g.fy), c: g.col(g.fx) },
    ...(g.fr ? [{ x: g.fx, y: HEAD, w: g.w - g.fx, h: g.fy - HEAD, r: 1, c: g.col(g.fx) }] : []),
    ...(g.fc ? [{ x: g.headW, y: g.fy, w: g.fx - g.headW, h: g.h - g.fy, r: g.row(g.fy), c: 1 }] : []),
    ...(g.fr && g.fc ? [{ x: g.headW, y: HEAD, w: g.fx - g.headW, h: g.fy - HEAD, r: 1, c: 1 }] : []),
  ];
  for (const p of panes) {
    if (p.w <= 0 || p.h <= 0) continue;
    ctx.save();
    ctx.beginPath();
    ctx.rect(p.x, p.y, p.w, p.h);
    ctx.clip();
    pane(ctx, s, p);
    ctx.restore();
  }
  if (g.fr) line(ctx, "#9aa4b1", 0, g.fy - 1, g.w, 1);
  if (g.fc) line(ctx, "#9aa4b1", g.fx - 1, 0, 1, g.h);
  heads(ctx, s);
}
const line = (ctx: CanvasRenderingContext2D, color: string, x: number, y: number, w: number, h: number) => {
  ctx.fillStyle = color;
  ctx.fillRect(x, y, w, h);
};

function pane(ctx: CanvasRenderingContext2D, s: Scene, p: { x: number; y: number; w: number; h: number; r: number; c: number }) {
  const { g, looks } = s;
  const { m } = g;
  const right = p.x + p.w;
  const low = p.y + p.h;
  const cols: { c: number; x: number; w: number }[] = [];
  for (let c = p.c, x = g.x(c); x < right && c <= MAX_COL; c++) {
    const w = m.cols.of(c);
    if (w) cols.push({ c, x, w });
    x += w;
  }
  const rows: { r: number; y: number; h: number }[] = [];
  for (let r = p.r, y = g.y(r); y < low && r <= MAX_ROW; r++) {
    const h = m.lines.of(r);
    if (h) rows.push({ r, y, h });
    y += h;
  }
  if (!cols.length || !rows.length) return;
  const seen: Range = { r1: rows[0].r, r2: rows.at(-1)!.r, c1: cols[0].c, c2: cols.at(-1)!.c };
  const merges = m.merges.filter((x) => meets(x, seen));
  const covered = (r: number, c: number) => merges.find((x) => inside(x, { r, c }));

  if (m.view.gridlines) {
    ctx.fillStyle = "#e2e6eb";
    for (const { x, w } of cols) ctx.fillRect(x + w - 1, p.y, 1, p.h);
    for (const { y, h } of rows) ctx.fillRect(p.x, y + h - 1, p.w, 1);
  }
  /** Bars and icons lie on the cell's colour and under its text. */
  const gauge = (p: Paint | undefined, x: number, y: number, w: number, h: number) => {
    if (p?.bar?.[0]) {
      ctx.globalAlpha = 0.75;
      line(ctx, `#${p.bar[1]}`, x + 1, y + 2, Math.max(1, (w - 4) * p.bar[0]), h - 5);
      ctx.globalAlpha = 1;
    }
    if (p?.icon && w > 18) {
      const i = iconOf(p.icon);
      ctx.save();
      ctx.translate(x + 9, y + h / 2);
      ctx.rotate((i.turn * Math.PI) / 180);
      ctx.scale(1.1, 1.1);
      ctx.translate(-5, -5);
      ctx.fillStyle = i.color;
      ctx.fill(new Path2D(i.path));
      ctx.restore();
    }
  };
  // Rules can colour cells that have nothing in them.
  if (m.paints.size)
    for (const { r, y, h } of rows)
      for (const { c, x, w } of cols) {
        const p = m.paints.get(key(r, c));
        if (!p || m.get(r, c) || covered(r, c)) continue;
        if (p.fill) line(ctx, `#${p.fill}`, x - 1, y - 1, w + 1, h + 1);
        gauge(p, x, y, w, h);
      }
  const borders: (() => void)[] = [];
  const edges = (l: Look, x: number, y: number, w: number, h: number) => {
    if (!l.borders) return;
    const [top, side, bottom, left] = l.borders;
    borders.push(() => {
      if (top) line(ctx, `#${top[1]}`, x - 1, y - 1, w + 1, Math.max(1, top[0]));
      if (bottom) line(ctx, `#${bottom[1]}`, x - 1, y + h - Math.max(1, bottom[0]), w + 1, Math.max(1, bottom[0]));
      if (left) line(ctx, `#${left[1]}`, x - 1, y - 1, Math.max(1, left[0]), h + 1);
      if (side) line(ctx, `#${side[1]}`, x + w - Math.max(1, side[0]), y - 1, Math.max(1, side[0]), h + 1);
    });
  };
  const texts: (() => void)[] = [];
  for (const { r, y, h } of rows) {
    const row = m.rows.get(r);
    if (!row) continue;
    for (let i = 0; i < row.length; i++) {
      const cell = row[i];
      const c = cell[1];
      if (c < seen.c1 - 40) continue;
      if (c > seen.c2 + 40) break;
      const l = m.look(looks, plainLook, r, c, cell[2]);
      if (covered(r, c)) continue;
      const w = m.cols.of(c);
      if (!w) continue;
      // Measured along this pane, so that a scrolled column's text can't show up beside the frozen ones.
      const x = cols[0].x + m.cols.at(c) - m.cols.at(cols[0].c);
      const here = c >= seen.c1 && c <= seen.c2;
      if (here && l.fill) line(ctx, `#${l.fill}`, x - 1, y - 1, w + 1, h + 1);
      if (here) gauge(m.paints.get(key(r, c)), x, y, w, h);
      if (here) edges(l, x, y, w, h);
      if (!cell[4] || (s.editing?.r === r && s.editing.c === c)) continue;
      if (!here && (l.wrap || cell[3] !== "s")) continue;
      texts.push(() => {
        // Text runs on over empty cells beside it. Numbers never do.
        let [from, to] = [x, x + w];
        if (cell[3] === "s" && !l.wrap && widthOf(cell[4], fontOf(l)) > w - PAD * 2) {
          const free = (n: Cell | undefined) => !n?.[4];
          if (l.align !== "right") for (let k = c + 1, j = i + 1; k <= c + 40 && k <= MAX_COL; k++) {
            if (row[j]?.[1] === k && !free(row[j++])) break;
            if (covered(r, k)) break;
            to += m.cols.of(k);
          }
          if (l.align === "right" || l.align === "center") for (let k = c - 1, j = i - 1; k >= 1 && k >= c - 40; k--) {
            if (row[j]?.[1] === k && !free(row[j--])) break;
            if (covered(r, k)) break;
            from -= m.cols.of(k);
          }
        }
        write(ctx, cell, l, x, y, w, h, from, to);
      });
    }
  }
  for (const x of merges) {
    const b = g.box(x);
    const cell = m.get(x.r1, x.c1);
    const l = m.look(looks, plainLook, x.r1, x.c1, cell?.[2]);
    line(ctx, l.fill ? `#${l.fill}` : "#fff", b.x, b.y, b.w - 1, b.h - 1);
    edges(l, b.x, b.y, b.w, b.h);
    if (cell?.[4] && !(s.editing && inside(x, s.editing))) texts.push(() => write(ctx, cell, l, b.x, b.y, b.w, b.h, b.x, b.x + b.w));
  }
  borders.forEach((f) => f());
  texts.forEach((f) => f());
  for (const { r, y, h } of rows)
    for (const { c, x, w } of cols) {
      const k = s.marks.get(key(r, c));
      if (k) mark(ctx, s, k, x, y, w, h);
      if (m.filter && r === m.filter.range.r1 && c >= m.filter.range.c1 && c <= m.filter.range.c2 && w > 24) filterButton(ctx, s, buttonOf({ x, y, w, h }), m.filter.columns.has(c));
    }

  if (s.active) {
    const b = g.box(s.range);
    const one = g.box(m.mergeAt(s.at.r, s.at.c) ?? { r1: s.at.r, r2: s.at.r, c1: s.at.c, c2: s.at.c });
    if (!single(s.range)) {
      ctx.save();
      ctx.globalAlpha = 0.11;
      ctx.fillStyle = s.color.accent;
      ctx.beginPath();
      ctx.rect(b.x, b.y, b.w, b.h);
      ctx.rect(one.x, one.y, one.w, one.h);
      ctx.fill("evenodd");
      ctx.restore();
    }
    frame(ctx, g, s.range, s.color.accent, 2);
    if (!s.editing) {
      line(ctx, "#fff", b.x + b.w - 5, b.y + b.h - 5, 8, 8);
      line(ctx, s.color.accent, b.x + b.w - 4, b.y + b.h - 4, 6, 6);
    }
  }
  if (s.fill) frame(ctx, g, s.fill, s.color.accent, 1, [4, 3]);
  if (s.copied) frame(ctx, g, s.copied, s.color.accent, 2, [5, 4]);
  for (const x of s.points) {
    const b = g.box(x.range);
    ctx.globalAlpha = 0.08;
    line(ctx, x.color, b.x, b.y, b.w, b.h);
    ctx.globalAlpha = 1;
    frame(ctx, g, x.range, x.color, 2);
  }
}

function filterButton(ctx: CanvasRenderingContext2D, s: Scene, b: { x: number; y: number; size: number }, on: boolean) {
  ctx.fillStyle = on ? s.color.accent : "#fff";
  ctx.strokeStyle = on ? s.color.accent : "#9aa4b1";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.roundRect(b.x + 0.5, b.y + 0.5, b.size - 1, b.size - 1, 3);
  ctx.fill();
  ctx.stroke();
  // Three shorter and shorter lines once the column hides something, or else an arrow.
  ctx.fillStyle = on ? "#fff" : "#3b4552";
  if (on) for (const [i, w] of [8, 5, 2].entries()) ctx.fillRect(b.x + (b.size - w) / 2, b.y + 4 + i * 3, w, 1.5);
  else {
    ctx.beginPath();
    ctx.moveTo(b.x + 4.5, b.y + 6.5);
    ctx.lineTo(b.x + 11.5, b.y + 6.5);
    ctx.lineTo(b.x + 8, b.y + 10.5);
    ctx.fill();
  }
}

function frame(ctx: CanvasRenderingContext2D, g: Geometry, r: Range, color: string, width: number, dash: number[] = []) {
  const b = g.box(r);
  // Beside the headers the line moves just inside, or they would cover it.
  const [dx, dy] = [r.c1 === 1 ? 2 : 0, r.r1 === 1 ? 2 : 0];
  const o = width === 1 ? 0.5 : 0;
  ctx.strokeStyle = color;
  ctx.lineWidth = width;
  ctx.setLineDash(dash);
  ctx.strokeRect(b.x - 1 + o + dx, b.y - 1 + o + dy, b.w - dx, b.h - dy);
  ctx.setLineDash([]);
}

function mark(ctx: CanvasRenderingContext2D, s: Scene, k: Mark, x: number, y: number, w: number, h: number) {
  if (k.suggested) {
    ctx.globalAlpha = k.focus ? 0.26 : 0.13;
    line(ctx, s.color.good, x, y, w - 1, h - 1);
    ctx.globalAlpha = 1;
  }
  if (k.linked) line(ctx, s.color.good, x + 3, y + h - 4, w - 7, 1.5);
  const corner = (color: string, left: boolean) => {
    ctx.fillStyle = color;
    ctx.beginPath();
    const a = left ? x : x + w - 1;
    ctx.moveTo(a, y);
    ctx.lineTo(a + (left ? 7 : -7), y);
    ctx.lineTo(a, y + 7);
    ctx.fill();
  };
  if (k.comment) corner("#1E56D8", false);
  if (k.unsolved) corner(s.color.care, true);
}

function write(ctx: CanvasRenderingContext2D, cell: Cell, l: Look, x: number, y: number, w: number, h: number, from: number, to: number) {
  const font = fontOf(l);
  const align = l.align ?? (cell[3] === "n" ? "right" : cell[3] === "s" ? "left" : "center");
  const inset = PAD + (l.indent ?? 0) * 9;
  const all = cell[3] === "n" ? [fitted(cell, l, font, w - 3)] : lines(cell, l, w);
  const each = lineHeight(l);
  const block = each * all.length;
  const top = l.valign === "top" ? y + 1 : l.valign === "middle" ? y + (h - block) / 2 : y + h - block - 1;
  ctx.save();
  if (all.length > 1 || block > h || from !== x || to !== x + w || widthOf(all[0], font) > w - 2) {
    ctx.beginPath();
    ctx.rect(from, y, to - from - 1, h - 1);
    ctx.clip();
  }
  ctx.font = font;
  ctx.fillStyle = l.color ? `#${l.color}` : "#14181d";
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = align as CanvasTextAlign;
  const at = align === "right" ? x + w - inset : align === "center" ? x + w / 2 : x + inset;
  const size = px(l.size);
  all.forEach((t, i) => {
    const base = top + i * each + each * 0.5 + size * 0.34;
    ctx.fillText(t, at, base);
    if (!l.underline && !l.strike) return;
    const wide = widthOf(t, font);
    const start = align === "right" ? at - wide : align === "center" ? at - wide / 2 : at;
    if (l.underline) ctx.fillRect(start, base + size * 0.11, wide, Math.max(1, size / 15));
    if (l.strike) ctx.fillRect(start, base - size * 0.28, wide, Math.max(1, size / 15));
  });
  ctx.restore();
}

function heads(ctx: CanvasRenderingContext2D, s: Scene) {
  const { g, color, range } = s;
  const { m } = g;
  ctx.font = `400 12.5px "Source Sans 3 Variable", sans-serif`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  const wholeCols = range.r1 === 1 && range.r2 === MAX_ROW;
  const wholeRows = range.c1 === 1 && range.c2 === MAX_COL;
  const across = (from: number, left: number, right: number) => {
    ctx.save();
    ctx.beginPath();
    ctx.rect(left, 0, right - left, HEAD);
    ctx.clip();
    line(ctx, color.head, left, 0, right - left, HEAD);
    for (let c = from, x = g.x(c); x < right && c <= MAX_COL; c++) {
      const w = m.cols.of(c);
      const on = s.active && c >= range.c1 && c <= range.c2;
      if (on && w) line(ctx, wholeCols ? color.accent : color.soft, x, 0, w, HEAD);
      if (w) line(ctx, color.line, x + w - 1, 0, 1, HEAD);
      ctx.fillStyle = on ? (wholeCols ? "#fff" : color.accentInk) : color.ink;
      if (w > 12) ctx.fillText(colName(c), x + w / 2, HEAD / 2 + 1);
      x += w;
    }
    ctx.restore();
  };
  const down = (from: number, top: number, bottom: number) => {
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, top, g.headW, bottom - top);
    ctx.clip();
    line(ctx, color.head, 0, top, g.headW, bottom - top);
    for (let r = from, y = g.y(r); y < bottom && r <= MAX_ROW; r++) {
      const h = m.lines.of(r);
      const on = s.active && r >= range.r1 && r <= range.r2;
      if (on && h) line(ctx, wholeRows ? color.accent : color.soft, 0, y, g.headW, h);
      if (h) line(ctx, color.line, 0, y + h - 1, g.headW, 1);
      ctx.fillStyle = on ? (wholeRows ? "#fff" : color.accentInk) : color.ink;
      if (h > 9) ctx.fillText(String(r), g.headW / 2, y + h / 2 + 1);
      y += h;
    }
    ctx.restore();
  };
  across(g.col(g.fx), g.fx, g.w);
  if (g.fc) across(1, g.headW, g.fx);
  down(g.row(g.fy), g.fy, g.h);
  if (g.fr) down(1, HEAD, g.fy);
  line(ctx, color.head, 0, 0, g.headW, HEAD);
  line(ctx, color.line, 0, HEAD - 1, g.w, 1);
  line(ctx, color.line, g.headW - 1, 0, 1, g.h);
  ctx.fillStyle = color.line;
  ctx.beginPath();
  ctx.moveTo(g.headW - 5, HEAD - 15);
  ctx.lineTo(g.headW - 5, HEAD - 5);
  ctx.lineTo(g.headW - 15, HEAD - 5);
  ctx.fill();
}

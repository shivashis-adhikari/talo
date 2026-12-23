import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type PointerEvent as Point } from "react";
import { media } from "../api";
import { ChartDrawing } from "../chart";
import { fontStack } from "../folio/fonts";
import type { Anchor } from "../types";
import { Icon, PointMenu, type Item } from "../ui/kit";
import type { Cells } from "./cells";
import { FilterPanel } from "./Rules";
import { type At, cellName, inside, MAX_COL, MAX_ROW, type Model, type Range, references } from "./model";
import { buttonOf, fontOf, forgetWidths, Geometry, HEAD, headWidth, type Mark, paint, plainLook, pointColors, widthNeeded } from "./paint";

export const useCells = (c: Cells) => useSyncExternalStore(c.watch, c.number);

/** The place and size of a picture or chart, before zooming. */
export function boxOf(m: Model, a: Anchor) {
  const x = (at: [number, number, number, number]) => m.cols.at(at[0]) + at[1];
  const y = (at: [number, number, number, number]) => m.lines.at(at[2]) + at[3];
  const left = x(a.from);
  const top = y(a.from);
  const [width, height] = a.size ?? (a.to ? [x(a.to) - left, y(a.to) - top] : [480, 288]);
  return { left, top, width: Math.max(20, width), height: Math.max(20, height) };
}

type Hit = { kind: "corner" } | { kind: "filter"; at: number } | { kind: "col"; at: number; edge: boolean } | { kind: "row"; at: number; edge: boolean } | { kind: "fill" } | { kind: "cell"; at: At };
type Drag = { kind: "cells" | "cols" | "rows" | "fill" | "point"; from: At } | { kind: "size"; axis: "columns" | "rows"; at: number; start: number; now: number };

export function Sheet({ cells, zoom, marks, menu }: { cells: Cells; zoom: number; marks: Map<string, Mark>; menu: () => Item[] }) {
  useCells(cells);
  const z = zoom / 100;
  const { m, view, locked } = cells;
  const sheet = view.sheet.view;
  const area = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const room = useRef<HTMLDivElement>(null);
  const over = useRef<HTMLDivElement>(null);
  const under = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLButtonElement>(null);
  const grow = useRef({ r: 60, c: 16 });
  const drag = useRef<Drag | null>(null);
  const [fill, setFill] = useState<Range | null>(null);
  const [guide, setGuide] = useState<{ axis: "columns" | "rows"; at: number; size: number } | null>(null);
  const [point, setPoint] = useState<{ x: number; y: number; items: Item[] } | null>(null);
  const { edit } = cells;
  const range = cells.range;
  const rule = cells.listAt(cells.sel.at);
  const [filter, setFilter] = useState<{ c: number; x: number; y: number } | null>(null);

  const geometry = useCallback(() => {
    const el = area.current!;
    return new Geometry(cells.m, el.scrollLeft / z, el.scrollTop / z, el.clientWidth / z, el.clientHeight / z);
  }, [cells, z]);

  /** Draws the sheet and puts everything that floats above it where it belongs. */
  const draw = useCallback(() => {
    const el = area.current;
    const c = canvas.current;
    if (!el || !c || !el.clientWidth) return;
    const model = cells.m;
    const g = geometry();
    const dpr = devicePixelRatio || 1;
    const [w, h] = [el.clientWidth, el.clientHeight];
    if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) {
      c.width = Math.round(w * dpr);
      c.height = Math.round(h * dpr);
      c.style.width = `${w}px`;
      c.style.height = `${h}px`;
    }
    // There is always a little more sheet than what is used or on screen.
    const [r, col] = [Math.max(model.used.r + 50, g.row(g.h) + 40, grow.current.r), Math.max(model.used.c + 6, g.col(g.w) + 4, grow.current.c)];
    room.current!.style.width = `${(g.headW + model.cols.at(Math.min(MAX_COL, col) + 1)) * z}px`;
    room.current!.style.height = `${(HEAD + model.lines.at(Math.min(MAX_ROW, r) + 1)) * z}px`;
    cells.page = Math.max(1, g.row(g.h) - g.row(g.fy) - 1);

    const css = getComputedStyle(el);
    const v = (n: string) => css.getPropertyValue(n).trim();
    const e = cells.edit;
    const here = cells.view.sheet.view.name;
    const points = e ? references(e.text).flatMap((x, i) => ((x.sheet ?? e.name) === here ? [{ range: x.range, color: pointColors[i % pointColors.length] }] : [])) : [];
    const ctx = c.getContext("2d")!;
    ctx.setTransform(dpr * z, 0, 0, dpr * z, 0, 0);
    paint(ctx, {
      g,
      looks: cells.view.looks,
      range: cells.range,
      at: cells.sel.at,
      active: !cells.chart,
      marks,
      copied: cells.copied?.name === here ? cells.copied.range : null,
      fill,
      points,
      editing: e && e.name === here ? e : null,
      color: { head: v("--side"), line: v("--line"), ink: v("--ink-2"), accent: v("--accent"), accentInk: v("--accent-ink"), soft: v("--accent-soft"), good: "#0F7A57", care: "#C96A10" },
    });

    for (const [box, x, y] of [[over.current, g.fx, g.fy], [under.current, g.headW, HEAD]] as const) {
      if (!box) continue;
      // The clip needs a size of its own to count from.
      Object.assign(box.style, { width: `${w}px`, height: `${h}px`, clipPath: `inset(${y * z}px 0 0 ${x * z}px)` });
      (box.firstElementChild as HTMLElement).style.transform = `scale(${z}) translate(${g.headW - g.sx}px, ${HEAD - g.sy}px)`;
    }
    const at = e && e.name === here ? e : cells.sel.at;
    const box = g.box(model.mergeAt(at.r, at.c) ?? { r1: at.r, r2: at.r, c1: at.c, c2: at.c });
    const input = cells.inputs.cell;
    if (input) {
      const l = cells.view.looks[model.get(at.r, at.c)?.[2] ?? 0] ?? plainLook;
      const visible = !!e && e.name === here;
      const size = (l.size * 96) / 72;
      const lines = visible ? e.text.split("\n") : [""];
      const wide = Math.max(...lines.map((t) => widthOfText(t, fontOf(l)))) + 14;
      const width = l.wrap ? box.w + 1 : Math.min(Math.max(box.w + 1, wide), Math.max(box.w + 1, g.w - box.x - 8));
      const rows = lines.reduce((n, t) => n + Math.max(1, Math.ceil((widthOfText(t, fontOf(l)) + 8) / width)), 0);
      Object.assign(input.style, {
        left: `${(box.x - 1) * z}px`,
        top: `${(box.y - 1) * z}px`,
        width: `${width * z}px`,
        height: `${Math.max(box.h + 1, rows * size * 1.25 + 5) * z}px`,
        font: `${l.italic ? "italic " : ""}${l.bold ? 700 : 400} ${size * z}px/1.25 ${fontStack(l.font)}`,
        color: l.color ? `#${l.color}` : "#14181d",
        background: l.fill ? `#${l.fill}` : "#fff",
        textAlign: visible && !e.text.startsWith("=") ? (l.align ?? "left") : "left",
        opacity: visible ? "1" : "0",
        pointerEvents: visible ? "auto" : "none",
      });
    }
    if (list.current) {
      const hide = box.x + box.w < g.fx || box.y < g.fy - 1;
      Object.assign(list.current.style, { left: `${(box.x + box.w) * z}px`, top: `${(box.y + box.h / 2) * z - 11}px`, visibility: hide ? "hidden" : "visible" });
    }
  }, [cells, z, marks, fill, geometry]);

  useLayoutEffect(draw);
  const latest = useRef(draw);
  latest.current = draw;
  useEffect(() => {
    const el = area.current!;
    let frame = 0;
    const later = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => latest.current());
    };
    el.addEventListener("scroll", later, { passive: true });
    const size = new ResizeObserver(later);
    size.observe(el);
    const theme = new MutationObserver(later);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    cells.focus();
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener("scroll", later);
      size.disconnect();
      theme.disconnect();
    };
  }, [cells]);
  // Text is measured with the real fonts as soon as they are there.
  const fonts = [...new Set(view.looks.map(fontOf))].join("|");
  useEffect(() => {
    let gone = false;
    void Promise.all(fonts.split("|").map((f) => document.fonts.load(f).catch(() => null))).then(() => {
      if (gone) return;
      forgetWidths();
      cells.m.measure(cells.view.looks);
      latest.current();
    });
    return () => void (gone = true);
  }, [cells, fonts]);

  useEffect(() => {
    cells.show = (r) => {
      const el = area.current;
      if (!el) return;
      const model = cells.m;
      const headW = headWidth(model, el.scrollTop / z, el.clientHeight / z);
      const [fr, fc] = model.view.freeze;
      const near = (from: number, to: number, now: number, room: number) => (from < now ? from : to > now + room ? Math.min(from, to - room) : now);
      const x = near(model.cols.at(r.c1), model.cols.at(r.c2 + 1) + 12, el.scrollLeft / z + model.cols.at(fc + 1), el.clientWidth / z - headW - model.cols.at(fc + 1)) - model.cols.at(fc + 1);
      const y = near(model.lines.at(r.r1), model.lines.at(r.r2 + 1) + 6, el.scrollTop / z + model.lines.at(fr + 1), el.clientHeight / z - HEAD - model.lines.at(fr + 1)) - model.lines.at(fr + 1);
      // The scrollable area may have to grow before it can be scrolled that far.
      grow.current = { r: Math.max(60, Math.min(MAX_ROW, r.r2) + 40), c: Math.max(16, Math.min(MAX_COL, r.c2) + 6) };
      latest.current();
      if (r.c1 > fc) el.scrollLeft = x * z;
      if (r.r1 > fr) el.scrollTop = y * z;
    };
    cells.openFilter = (c) => {
      const f = cells.m.filter;
      if (!f || !area.current) return;
      cells.select({ r: f.range.r1, c });
      const g = geometry();
      const b = area.current.getBoundingClientRect();
      const box = g.box({ r1: f.range.r1, r2: f.range.r1, c1: c, c2: c });
      setFilter({ c, x: b.left + (box.x + box.w) * z - 240, y: b.top + (box.y + box.h) * z + 2 });
    };
    cells.openList = () => {
      const { at } = cells.sel;
      const f = cells.m.filter?.range;
      if (f && at.r === f.r1 && at.c >= f.c1 && at.c <= f.c2) cells.openFilter(at.c);
      else list.current?.click();
    };
  }, [cells, z, geometry]);

  // ----------------------------------------------------------------------------------- pointer

  const where = (e: { clientX: number; clientY: number }) => {
    const b = area.current!.getBoundingClientRect();
    return { x: (e.clientX - b.left) / z, y: (e.clientY - b.top) / z };
  };
  const hit = (x: number, y: number): Hit => {
    const g = geometry();
    if (x < g.headW && y < HEAD) return { kind: "corner" };
    const near = 4 / z;
    if (y < HEAD) {
      const c = g.col(x);
      if (!locked && x - g.x(c) < near && c > 1 && x > g.headW + near) return { kind: "col", at: lastShown(m.cols, c - 1), edge: true };
      return { kind: "col", at: c, edge: !locked && g.x(c) + m.cols.of(c) - x < near };
    }
    if (x < g.headW) {
      const r = g.row(y);
      if (!locked && y - g.y(r) < near && r > 1 && y > HEAD + near) return { kind: "row", at: lastShown(m.lines, r - 1), edge: true };
      return { kind: "row", at: r, edge: !locked && g.y(r) + m.lines.of(r) - y < near };
    }
    const b = g.box(range);
    const at = 7 / z;
    if (!locked && !edit && !cells.chart && range.r2 < MAX_ROW && range.c2 < MAX_COL && Math.abs(x - b.x - b.w) < at && Math.abs(y - b.y - b.h) < at && x > g.fx - at && y > g.fy - at) return { kind: "fill" };
    const cell = { r: g.row(y), c: g.col(x) };
    const f = m.filter?.range;
    if (f && !locked && !edit && cell.r === f.r1 && cell.c >= f.c1 && cell.c <= f.c2 && m.cols.of(cell.c) > 24) {
      const k = buttonOf(g.box({ r1: cell.r, r2: cell.r, c1: cell.c, c2: cell.c }));
      if (x >= k.x && x < k.x + k.size && y >= k.y && y < k.y + k.size) return { kind: "filter", at: cell.c };
    }
    const into = m.mergeAt(cell.r, cell.c);
    return { kind: "cell", at: into ? { r: into.r1, c: into.c1 } : cell };
  };

  const down = (e: Point) => {
    if (!(e.target as Element).closest(".surface")) return;
    const el = area.current!;
    const { x, y } = where(e);
    // The scroll bars belong to this element too.
    if (x * z > el.clientWidth || y * z > el.clientHeight) return;
    cells.focus();
    const h = hit(x, y);
    if (e.button === 2) {
      if (h.kind === "cell" && !inside(cells.range, h.at)) cells.select(h.at, h.at, { stay: true });
      if (h.kind === "col" && !(cells.columns && h.at >= range.c1 && h.at <= range.c2)) cells.select({ r: 1, c: h.at }, { r: MAX_ROW, c: h.at }, { stay: true });
      if (h.kind === "row" && !(cells.rows && h.at >= range.r1 && h.at <= range.r2)) cells.select({ r: h.at, c: 1 }, { r: h.at, c: MAX_COL }, { stay: true });
      return;
    }
    if (e.button !== 0) return;
    // A panel opened while the button is still down would close again as soon as it is let go.
    if (h.kind === "filter") return el.addEventListener("click", () => cells.openFilter(h.at), { once: true });
    el.setPointerCapture(e.pointerId);
    if ((h.kind === "col" || h.kind === "row") && h.edge) {
      drag.current = { kind: "size", axis: h.kind === "col" ? "columns" : "rows", at: h.at, start: h.kind === "col" ? x : y, now: (h.kind === "col" ? m.cols : m.lines).of(h.at) };
      return;
    }
    if (h.kind === "fill") return void (drag.current = { kind: "fill", from: { r: range.r1, c: range.c1 } });
    const [from, to]: [At, At] = h.kind === "corner" ? [{ r: 1, c: 1 }, { r: MAX_ROW, c: MAX_COL }] : h.kind === "col" ? [{ r: 1, c: h.at }, { r: MAX_ROW, c: h.at }] : h.kind === "row" ? [{ r: h.at, c: 1 }, { r: h.at, c: MAX_COL }] : [h.at, h.at];
    if (cells.edit && cells.point(from, to)) return void (drag.current = { kind: "point", from });
    if (cells.edit) void cells.commit();
    if (e.shiftKey) cells.extend(to, { stay: true });
    else cells.select(from, to, { stay: true });
    if (h.kind !== "corner") drag.current = { kind: h.kind === "col" ? "cols" : h.kind === "row" ? "rows" : "cells", from: e.shiftKey ? cells.sel.anchor : from };
  };

  const follow = useRef<{ x: number; y: number } | null>(null);
  const reach = (x: number, y: number) => {
    const d = drag.current;
    if (!d || d.kind === "size") return;
    const g = geometry();
    const at = { r: g.row(Math.min(g.h - 1, Math.max(HEAD, y))), c: g.col(Math.min(g.w - 1, Math.max(g.headW, x))) };
    if (d.kind === "cells") cells.extend(at, { stay: true });
    if (d.kind === "cols") cells.extend({ r: MAX_ROW, c: at.c }, { stay: true });
    if (d.kind === "rows") cells.extend({ r: at.r, c: MAX_COL }, { stay: true });
    if (d.kind === "point") cells.point(d.from, at);
    if (d.kind === "fill") {
      const r = cells.area;
      const [dr, dc] = [at.r > r.r2 ? at.r - r.r2 : at.r < r.r1 ? at.r - r.r1 : 0, at.c > r.c2 ? at.c - r.c2 : at.c < r.c1 ? at.c - r.c1 : 0];
      const next = Math.abs(dr) >= Math.abs(dc) ? { ...r, r1: Math.min(r.r1, r.r1 + dr), r2: Math.max(r.r2, r.r2 + dr) } : { ...r, c1: Math.min(r.c1, r.c1 + dc), c2: Math.max(r.c2, r.c2 + dc) };
      setFill(dr || dc ? next : null);
    }
  };
  // Dragging past an edge keeps scrolling for as long as the pointer is out there.
  useEffect(() => {
    const timer = setInterval(() => {
      const p = follow.current;
      const el = area.current;
      const d = drag.current;
      if (!p || !el || !d || d.kind === "size") return;
      const g = geometry();
      const by = (v: number, low: number, high: number) => (v < low ? Math.max(-60, v - low) : v > high ? Math.min(60, v - high) : 0);
      const [dx, dy] = [d.kind === "rows" ? 0 : by(p.x, g.headW, g.w - 4), d.kind === "cols" ? 0 : by(p.y, HEAD, g.h - 4)];
      if (!dx && !dy) return;
      el.scrollBy(dx * 0.6, dy * 0.6);
      reachNow.current(p.x, p.y);
    }, 30);
    return () => clearInterval(timer);
  }, [geometry]);
  const reachNow = useRef(reach);
  reachNow.current = reach;

  const move = (e: Point) => {
    const { x, y } = where(e);
    // The button was let go where this window didn't hear about it, such as over another app.
    if (drag.current && !e.buttons) up();
    const d = drag.current;
    if (d?.kind === "size") {
      const size = Math.max(0, Math.round(d.now + (d.axis === "columns" ? x : y) - d.start));
      return setGuide({ axis: d.axis, at: d.at, size });
    }
    if (d) {
      follow.current = { x, y };
      return reach(x, y);
    }
    if (!(e.target as Element).closest(".surface")) return;
    const h = hit(x, y);
    area.current!.style.cursor = h.kind === "col" && h.edge ? "col-resize" : h.kind === "row" && h.edge ? "row-resize" : h.kind === "fill" ? "crosshair" : h.kind === "filter" ? "pointer" : h.kind === "cell" ? "cell" : "default";
  };
  const up = () => {
    const d = drag.current;
    drag.current = null;
    follow.current = null;
    if (d?.kind === "size" && guide) {
      // Dragging the edge of one of several selected columns gives all of them that width.
      const whole = d.axis === "columns" ? cells.columns && d.at >= range.c1 && d.at <= range.c2 : cells.rows && d.at >= range.r1 && d.at <= range.r2;
      const [a, b] = whole ? (d.axis === "columns" ? [range.c1, range.c2] : [range.r1, range.r2]) : [d.at, d.at];
      if (guide.size !== d.now) void cells.size(d.axis, a, b, guide.size);
    }
    if (d?.kind === "fill" && fill) void cells.fill(fill);
    setGuide(null);
    setFill(null);
    cells.focus();
  };
  const twice = (e: React.MouseEvent) => {
    if (!(e.target as Element).closest(".surface")) return;
    const { x, y } = where(e);
    const h = hit(x, y);
    if (h.kind === "col" && h.edge) {
      const [a, b] = cells.columns && h.at >= range.c1 && h.at <= range.c2 ? [range.c1, Math.min(range.c2, m.used.c)] : [h.at, h.at];
      void cells.fitColumns(a, b, (c) => widthNeeded(m, view.looks, c));
    } else if (h.kind === "fill") {
      // As far down as the column beside it goes.
      const r = cells.area;
      const end = Math.max(...[r.c1 - 1, r.c2 + 1].map((c) => (c >= 1 && m.get(r.r2 + 1, c)?.[4] ? m.jump({ r: r.r2, c }, 1, 0).r : 0)));
      if (end > r.r2) void cells.fill({ ...r, r2: end });
    } else if (h.kind === "cell") cells.begin("cell");
  };

  const g = area.current && guide ? geometry() : null;
  const objects = [...sheet.charts.map((c) => ({ id: c.id, anchor: c.anchor, chart: c.chart, src: "" })), ...sheet.images.map((i, n) => ({ id: `picture ${n}`, anchor: i.anchor, chart: null, src: i.src }))];
  const [fr, fc] = sheet.freeze;
  const layer = (top: boolean) => (
    <div className="objects" ref={top ? under : over}>
      <div>
        {objects
          .filter((o) => (o.anchor.from[2] <= fr || o.anchor.from[0] <= fc) === top)
          .map((o) => (
            <Floating key={o.id} cells={cells} id={o.id} anchor={o.anchor} zoom={z} still={!o.chart}>
              {(w, h) => (o.chart ? <ChartDrawing chart={o.chart} width={w} height={h} /> : <img src={media(cells.file.id, o.src, cells.file.stamp)} alt="" width={w} height={h} draggable={false} />)}
            </Floating>
          ))}
      </div>
    </div>
  );
  const value = edit ? edit.text : m.input(cells.sel.at.r, cells.sel.at.c) || " ";
  return (
    <div
      className="sheet-area"
      ref={area}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onDoubleClick={twice}
      onMouseDown={(e) => (e.target as Element).closest(".surface") && e.preventDefault()}
      onContextMenu={(e) => {
        e.preventDefault();
        if ((e.target as Element).closest(".surface")) setPoint({ x: e.clientX, y: e.clientY, items: menu() });
      }}
    >
      <div className="sheet-view">
        <canvas className="surface" ref={canvas} aria-hidden />
        {layer(false)}
        {layer(true)}
        <CellInput cells={cells} value={value} />
        {rule && !edit && !locked && !cells.chart && (
          <button
            ref={list}
            type="button"
            className="list-button"
            aria-label="Choose from the list"
            onClick={(e) => {
              const b = e.currentTarget.getBoundingClientRect();
              const now = m.get(cells.sel.at.r, cells.sel.at.c)?.[4] ?? "";
              setPoint({ x: b.left - 60, y: b.bottom + 4, items: rule.options.map((o) => ({ label: o, on: o === now, run: () => void cells.setHere(o) })) });
            }}
          >
            <Icon name="down" size={14} />
          </button>
        )}
        {guide && g && <i className={`guide ${guide.axis}`} style={guide.axis === "columns" ? { left: (g.x(guide.at) + guide.size) * z } : { top: (g.y(guide.at) + guide.size) * z }} data-size={guide.size} />}
      </div>
      <div ref={room} className="sheet-room" />
      {filter && <FilterPanel cells={cells} at={filter} onClose={() => (setFilter(null), cells.focus())} />}
      <PointMenu
        at={point}
        items={point?.items ?? []}
        onClose={() => {
          setPoint(null);
          cells.focus();
        }}
      />
    </div>
  );
}
const lastShown = (axis: { of: (i: number) => number }, i: number) => {
  while (i > 1 && !axis.of(i)) i--;
  return i;
};
const pen = document.createElement("canvas").getContext("2d")!;
const widthOfText = (t: string, font: string) => ((pen.font = font), pen.measureText(t).width);

/** Takes the keyboard for the whole sheet. It lies unseen on the selected cell, holding what is in
    it, and turns into the editor as soon as something is typed. */
function CellInput({ cells, value }: { cells: Cells; value: string }) {
  const ref = useRef<HTMLTextAreaElement>(null);
  const { edit } = cells;
  useLayoutEffect(() => {
    cells.inputs.cell = ref.current;
  }, [cells]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || document.activeElement !== el) return;
    if (!edit) el.select();
    else if (cells.want !== null) {
      el.setSelectionRange(cells.want, cells.want);
      cells.want = null;
    }
  });
  const clip = (e: React.ClipboardEvent, cut: boolean) => {
    if (edit) return;
    e.preventDefault();
    cells.copy(e.clipboardData, cut);
  };
  return (
    <textarea
      ref={ref}
      className="cell-input"
      data-on={edit ? "" : undefined}
      value={value}
      readOnly={cells.locked}
      spellCheck={false}
      autoComplete="off"
      aria-label={cells.describe()}
      onChange={(e) => {
        // Return pressed somewhere that then handed the keyboard back here must not replace the cell.
        if (!edit && (e.nativeEvent as InputEvent).inputType === "insertLineBreak") return cells.changed();
        cells.typed(e.target.value, e.target.selectionStart, "cell");
      }}
      onSelect={(e) => edit && cells.moved(e.currentTarget.selectionStart)}
      onFocus={(e) => !edit && e.currentTarget.select()}
      onKeyDown={(e) => cells.key(e, "cell")}
      onCopy={(e) => clip(e, false)}
      onCut={(e) => clip(e, true)}
      onPaste={(e) => {
        if (edit) return;
        e.preventDefault();
        void cells.paste(e.clipboardData.getData("text/plain"));
      }}
    />
  );
}

/** A chart or picture above the cells. Charts can be moved, resized and deleted. */
function Floating({ cells, id, anchor, zoom, still, children }: { cells: Cells; id: string; anchor: Anchor; zoom: number; still: boolean; children: (w: number, h: number) => React.ReactNode }) {
  const { m, locked } = cells;
  const at = boxOf(m, anchor);
  const [by, setBy] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const from = useRef<{ x: number; y: number; kind: "move" | "size" } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const on = cells.chart === id;
  const now = { left: at.left + (by?.x ?? 0), top: at.top + (by?.y ?? 0), width: Math.max(80, at.width + (by?.w ?? 0)), height: Math.max(60, at.height + (by?.h ?? 0)) };
  const start = (e: Point, kind: "move" | "size") => {
    e.stopPropagation();
    if (still) return;
    if (cells.edit) void cells.commit();
    cells.selectChart(id);
    cells.focus();
    if (locked || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    from.current = { x: e.clientX, y: e.clientY, kind };
  };
  const move = (e: Point) => {
    const f = from.current;
    if (!f) return;
    if (!e.buttons) return end();
    const [x, y] = [(e.clientX - f.x) / zoom, (e.clientY - f.y) / zoom];
    if (Math.abs(x) + Math.abs(y) > 3 || by) setBy(f.kind === "move" ? { x: Math.max(-at.left, x), y: Math.max(-at.top, y), w: 0, h: 0 } : { x: 0, y: 0, w: x, h: y });
  };
  const end = () => {
    if (from.current && by) {
      // Charts line up with the nearest cell, which is also how they are kept in the file.
      const c = m.cols.find(now.left);
      const r = m.lines.find(now.top);
      const near = (axis: { at: (i: number) => number }, i: number, px: number) => (px - axis.at(i) > axis.at(i + 1) - px ? i + 1 : i);
      const op = { op: "move_chart", sheet: cells.name, chart: id, at: cellName(near(m.lines, r, now.top), near(m.cols, c, now.left)), width: Math.round(now.width), height: Math.round(now.height) };
      void cells.put([op], { keep: true }).then(() => {
        cells.selectChart(id);
        setBy(null);
      });
    }
    from.current = null;
  };
  return (
    <div
      className="floating"
      data-on={on ? "" : undefined}
      data-still={still ? "" : undefined}
      style={now}
      onPointerDown={(e) => start(e, "move")}
      onPointerMove={move}
      onPointerUp={end}
      onDoubleClick={(e) => e.stopPropagation()}
      onMouseDown={(e) => !still && e.preventDefault()}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        if (!still && !locked) setMenu({ x: e.clientX, y: e.clientY });
      }}
    >
      {children(now.width, now.height)}
      {on && !locked && <i className="corner" onPointerDown={(e) => start(e, "size")} onPointerMove={move} onPointerUp={end} />}
      <PointMenu at={menu} onClose={() => setMenu(null)} items={[{ label: "Delete Chart", icon: "bin", danger: true, run: () => void cells.deleteChart(id) }]} />
    </div>
  );
}

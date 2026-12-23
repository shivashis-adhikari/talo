import type { Shape } from "../types.ts";

// ------------------------------------------------------------------------------------- outlines

const polygon = (points: [number, number][]) => `M${points.map(([x, y]) => `${+x.toFixed(2)} ${+y.toFixed(2)}`).join("L")}Z`;
const star = (n: number, w: number, h: number, inner: number) =>
  polygon(
    Array.from({ length: n * 2 }, (_, i) => {
      const a = (Math.PI * i) / n - Math.PI / 2;
      const r = i % 2 ? inner : 1;
      return [w / 2 + (Math.cos(a) * r * w) / 2, h / 2 + (Math.sin(a) * r * h) / 2];
    }),
  );
/** A rectangle whose corners are rounded by the given amounts, clockwise from the top left. */
const rounded = (w: number, h: number, [a, b, c, d]: number[]) =>
  `M${a} 0H${w - b}${b ? `A${b} ${b} 0 0 1 ${w} ${b}` : ""}V${h - c}${c ? `A${c} ${c} 0 0 1 ${w - c} ${h}` : ""}H${d}${d ? `A${d} ${d} 0 0 1 0 ${h - d}` : ""}V${a}${a ? `A${a} ${a} 0 0 1 ${a} 0` : ""}Z`;
const oval = (x: number, y: number, rx: number, ry: number, turn = 1) => `M${x - rx} ${y}A${rx} ${ry} 0 1 ${turn} ${x + rx} ${y}A${rx} ${ry} 0 1 ${turn} ${x - rx} ${y}Z`;

/** The outline Office draws for a named shape, as SVG path data. `a` gives its proportions.
    A name TALO doesn't know becomes a rectangle, which is what most of them roughly are. */
export function outline(name: string, w: number, h: number, a: number[] = []): string {
  const s = Math.min(w, h);
  const at = (i: number, usual: number) => (a[i] ?? usual) / 100_000;
  switch (name) {
    case "ellipse":
    case "flowChartConnector":
      return oval(w / 2, h / 2, w / 2, h / 2);
    case "roundRect":
    case "flowChartAlternateProcess":
      return rounded(w, h, Array(4).fill(s * Math.min(0.5, at(0, 16_667))));
    case "flowChartTerminator":
      return rounded(w, h, Array(4).fill(s / 2));
    case "round1Rect":
      return rounded(w, h, [0, s * at(0, 16_667), 0, 0]);
    case "round2SameRect":
      return rounded(w, h, [s * at(0, 16_667), s * at(0, 16_667), s * at(1, 0), s * at(1, 0)]);
    case "round2DiagRect":
      return rounded(w, h, [s * at(0, 16_667), s * at(1, 0), s * at(0, 16_667), s * at(1, 0)]);
    case "snip1Rect": {
      const c = s * at(0, 16_667);
      return polygon([[0, 0], [w - c, 0], [w, c], [w, h], [0, h]]);
    }
    case "snip2SameRect": {
      const c = s * at(0, 16_667);
      return polygon([[c, 0], [w - c, 0], [w, c], [w, h], [0, h], [0, c]]);
    }
    case "triangle":
    case "flowChartExtract":
      return polygon([[w * at(0, 50_000), 0], [w, h], [0, h]]);
    case "rtTriangle":
      return polygon([[0, 0], [w, h], [0, h]]);
    case "flowChartMerge":
      return polygon([[0, 0], [w, 0], [w / 2, h]]);
    case "diamond":
    case "flowChartDecision":
      return polygon([[w / 2, 0], [w, h / 2], [w / 2, h], [0, h / 2]]);
    case "parallelogram": {
      const c = s * at(0, 25_000);
      return polygon([[c, 0], [w, 0], [w - c, h], [0, h]]);
    }
    case "flowChartInputOutput":
      return polygon([[w / 5, 0], [w, 0], [(w * 4) / 5, h], [0, h]]);
    case "trapezoid": {
      const c = s * at(0, 25_000);
      return polygon([[c, 0], [w - c, 0], [w, h], [0, h]]);
    }
    case "flowChartManualOperation":
      return polygon([[0, 0], [w, 0], [(w * 4) / 5, h], [w / 5, h]]);
    case "pentagon":
      return polygon([[w / 2, 0], [w, h * 0.382], [w * 0.809, h], [w * 0.191, h], [0, h * 0.382]]);
    case "hexagon": {
      const c = s * at(0, 25_000);
      return polygon([[c, 0], [w - c, 0], [w, h / 2], [w - c, h], [c, h], [0, h / 2]]);
    }
    case "flowChartPreparation":
      return polygon([[w / 5, 0], [(w * 4) / 5, 0], [w, h / 2], [(w * 4) / 5, h], [w / 5, h], [0, h / 2]]);
    case "octagon": {
      const c = s * at(0, 29_289);
      return polygon([[c, 0], [w - c, 0], [w, c], [w, h - c], [w - c, h], [c, h], [0, h - c], [0, c]]);
    }
    case "homePlate": {
      const c = s * at(0, 50_000);
      return polygon([[0, 0], [w - c, 0], [w, h / 2], [w - c, h], [0, h]]);
    }
    case "chevron": {
      const c = s * at(0, 50_000);
      return polygon([[0, 0], [w - c, 0], [w, h / 2], [w - c, h], [0, h], [c, h / 2]]);
    }
    case "plus":
    case "mathPlus": {
      const c = s * at(0, 25_000);
      return polygon([[c, 0], [w - c, 0], [w - c, c], [w, c], [w, h - c], [w - c, h - c], [w - c, h], [c, h], [c, h - c], [0, h - c], [0, c], [c, c]]);
    }
    case "rightArrow":
    case "leftArrow": {
      const [t, c] = [(h * (1 - at(0, 50_000))) / 2, s * at(1, 50_000)];
      const p: [number, number][] = [[0, t], [w - c, t], [w - c, 0], [w, h / 2], [w - c, h], [w - c, h - t], [0, h - t]];
      return polygon(name === "rightArrow" ? p : p.map(([x, y]) => [w - x, y]));
    }
    case "upArrow":
    case "downArrow": {
      const [t, c] = [(w * (1 - at(0, 50_000))) / 2, s * at(1, 50_000)];
      const p: [number, number][] = [[t, 0], [t, h - c], [0, h - c], [w / 2, h], [w, h - c], [w - t, h - c], [w - t, 0]];
      return polygon(name === "downArrow" ? p : p.map(([x, y]) => [x, h - y]));
    }
    case "leftRightArrow": {
      const [t, c] = [(h * (1 - at(0, 50_000))) / 2, s * at(1, 50_000)];
      return polygon([[0, h / 2], [c, 0], [c, t], [w - c, t], [w - c, 0], [w, h / 2], [w - c, h], [w - c, h - t], [c, h - t], [c, h]]);
    }
    case "upDownArrow": {
      const [t, c] = [(w * (1 - at(0, 50_000))) / 2, s * at(1, 50_000)];
      return polygon([[w / 2, 0], [w, c], [w - t, c], [w - t, h - c], [w, h - c], [w / 2, h], [0, h - c], [t, h - c], [t, c], [0, c]]);
    }
    case "star4":
      return star(4, w, h, 2 * at(0, 12_500));
    case "star5":
      return star(5, w, h, 2 * at(0, 19_098));
    case "star6":
      return star(6, w, h, 2 * at(0, 28_868));
    case "star8":
      return star(8, w, h, 2 * at(0, 37_500));
    case "star12":
      return star(12, w, h, 2 * at(0, 37_500));
    case "wedgeRectCallout":
    case "wedgeRoundRectCallout":
    case "wedgeEllipseCallout": {
      const tip: [number, number] = [w / 2 + w * at(0, -20_833), h / 2 + h * at(1, 62_500)];
      if (name === "wedgeEllipseCallout") {
        const to = Math.atan2((tip[1] - h / 2) / (h || 1), (tip[0] - w / 2) / (w || 1));
        const on = (t: number) => `${w / 2 + (Math.cos(t) * w) / 2} ${h / 2 + (Math.sin(t) * h) / 2}`;
        return `M${on(to + 0.19)}A${w / 2} ${h / 2} 0 1 1 ${on(to - 0.19)}L${tip.join(" ")}Z`;
      }
      const [dx, dy] = [tip[0] - w / 2, tip[1] - h / 2];
      const across = Math.abs(dy / h) >= Math.abs(dx / w);
      // The pointer leaves the side it points away from, on the half nearest to it.
      const from = (n: number, toward: number) => (toward < 0 ? [n / 6, (n * 5) / 12] : [(n * 7) / 12, (n * 5) / 6]);
      const r = name === "wedgeRoundRectCallout" ? s * at(2, 16_667) : 0;
      const turn = (x: number, y: number) => (r ? `A${r} ${r} 0 0 1 ${x} ${y}` : "");
      const side = (n: number, toward: number, on: boolean, put: (v: number) => string, back: boolean) => {
        if (!on) return "";
        const [p, q] = from(n, toward);
        return `L${put(back ? q : p)}L${tip.join(" ")}L${put(back ? p : q)}`;
      };
      return `M${r} 0${side(w, dx, across && dy < 0, (v) => `${v} 0`, false)}H${w - r}${turn(w, r)}${side(h, dy, !across && dx > 0, (v) => `${w} ${v}`, false)}V${h - r}${turn(w - r, h)}${side(w, dx, across && dy >= 0, (v) => `${v} ${h}`, true)}H${r}${turn(0, h - r)}${side(h, dy, !across && dx <= 0, (v) => `0 ${v}`, true)}V${r}${turn(r, 0)}Z`;
    }
    case "donut": {
      const t = s * at(0, 25_000);
      return oval(w / 2, h / 2, w / 2, h / 2) + oval(w / 2, h / 2, w / 2 - t, h / 2 - t, 0);
    }
    case "frame": {
      const t = s * at(0, 12_500);
      return `M0 0H${w}V${h}H0ZM${t} ${t}V${h - t}H${w - t}V${t}Z`;
    }
    case "can":
    case "flowChartMagneticDisk": {
      const y = (s * at(0, 25_000)) / 2;
      return `M0 ${y}A${w / 2} ${y} 0 0 1 ${w} ${y}V${h - y}A${w / 2} ${y} 0 0 1 0 ${h - y}ZM0 ${y}A${w / 2} ${y} 0 0 0 ${w} ${y}`;
    }
    case "heart":
      return `M${w / 2} ${h / 4}C${w * 0.7} ${-h / 3} ${w * 1.45} ${h / 4} ${w / 2} ${h}C${-w * 0.45} ${h / 4} ${w * 0.3} ${-h / 3} ${w / 2} ${h / 4}Z`;
    case "teardrop":
      return `M0 ${h / 2}A${w / 2} ${h / 2} 0 0 1 ${w / 2} 0H${w}V${h / 2}A${w / 2} ${h / 2} 0 1 1 0 ${h / 2}Z`;
    case "flowChartDocument":
      return `M0 0H${w}V${h * 0.8}C${w / 2} ${h * 0.8} ${w / 2} ${h * 1.12} 0 ${h * 0.935}Z`;
    case "cloud":
    case "cloudCallout": {
      const p = (x: number, y: number) => `${(w * x) / 100} ${(h * y) / 100}`;
      const arc = (r: number, x: number, y: number) => `A${(w * r) / 100} ${(h * r) / 100} 0 0 1 ${p(x, y)}`;
      return `M${p(9, 35)}${arc(16, 33, 14)}${arc(14, 53, 9)}${arc(13, 74, 8)}${arc(14, 89, 27)}${arc(17, 91, 58)}${arc(17, 75, 80)}${arc(16, 50, 87)}${arc(19, 21, 84)}${arc(14, 6, 62)}${arc(14, 9, 35)}Z`;
    }
    case "leftBracket":
      return `M${w} 0A${w} ${s * at(0, 8_333)} 0 0 0 0 ${s * at(0, 8_333)}V${h - s * at(0, 8_333)}A${w} ${s * at(0, 8_333)} 0 0 0 ${w} ${h}`;
    case "rightBracket":
      return `M0 0A${w} ${s * at(0, 8_333)} 0 0 1 ${w} ${s * at(0, 8_333)}V${h - s * at(0, 8_333)}A${w} ${s * at(0, 8_333)} 0 0 1 0 ${h}`;
    case "leftBrace":
    case "rightBrace": {
      const [r, m] = [s * at(0, 8_333), h * at(1, 50_000)];
      const x = (v: number) => (name === "leftBrace" ? w - v : v);
      const t = name === "leftBrace" ? 0 : 1;
      return `M${x(0)} 0A${w / 2} ${r} 0 0 ${t} ${w / 2} ${r}V${m - r}A${w / 2} ${r} 0 0 ${1 - t} ${x(w)} ${m}A${w / 2} ${r} 0 0 ${1 - t} ${w / 2} ${m + r}V${h - r}A${w / 2} ${r} 0 0 ${t} ${x(0)} ${h}`;
    }
    case "line":
    case "straightConnector1":
      return `M0 0L${w} ${h}`;
    case "bentConnector2":
      return `M0 0H${w}V${h}`;
    case "bentConnector3":
      return `M0 0H${w * at(0, 50_000)}V${h}H${w}`;
    case "curvedConnector2":
      return `M0 0C${w / 2} 0 ${w} ${h / 2} ${w} ${h}`;
    case "curvedConnector3": {
      const m = w * at(0, 50_000);
      return `M0 0C${m / 2} 0 ${m} ${h / 4} ${m} ${h / 2}S${(w + m) / 2} ${h} ${w} ${h}`;
    }
    default:
      return `M0 0H${w}V${h}H0Z`;
  }
}
/** Shapes that are only a line, so they never have a fill. */
export const openShape = (name: string) => /Connector|^line$|Bracket$|Brace$|^arc$/.test(name) && name !== "flowChartConnector";
/** Which way a line is heading at its start and its end, in degrees, for drawing arrowheads. */
export function headings(name: string, w: number, h: number): [number, number] {
  if (/^(bent|curved)Connector2$/.test(name)) return [180, 90];
  if (/^(bent|curved)Connector/.test(name)) return [180, 0];
  const a = (Math.atan2(h, w) * 180) / Math.PI;
  return [a + 180, a];
}

/** The shapes in the Shape menu, by the names Office gives them. */
export const shapeKinds = [
  ["rect", "Rectangle", "square"],
  ["roundRect", "Rounded Rectangle", "roundRect"],
  ["ellipse", "Oval", "circle"],
  ["triangle", "Triangle", "triangle"],
  ["diamond", "Diamond", "diamond"],
  ["hexagon", "Hexagon", "hexagon"],
  ["star5", "Star", "star"],
  ["rightArrow", "Block Arrow", "arrow"],
  ["chevron", "Chevron", "right"],
  ["wedgeRectCallout", "Speech Bubble", "callout"],
] as const;

// ---------------------------------------------------------------------------- moving and resizing

export type Box = { x: number; y: number; w: number; h: number; rotation: number; flip_h: boolean; flip_v: boolean };
export type Point = { x: number; y: number };
export const boxOf = (s: Shape): Box => ({ x: s.x, y: s.y, w: s.w, h: s.h, rotation: s.rotation, flip_h: !!s.flip_h, flip_v: !!s.flip_v });

const spin = ({ x, y }: Point, degrees: number): Point => {
  const a = (degrees * Math.PI) / 180;
  return { x: x * Math.cos(a) - y * Math.sin(a), y: x * Math.sin(a) + y * Math.cos(a) };
};
const middle = (b: Box): Point => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });
export const angle = (b: Box, p: Point) => (Math.atan2(p.y - middle(b).y, p.x - middle(b).x) * 180) / Math.PI + 90;

export type Rect = { x: number; y: number; w: number; h: number };
/** The upright rectangle around everything given, turned shapes included. */
export function around(boxes: Box[]): Rect {
  const points = boxes.flatMap((b) => {
    const c = middle(b);
    return [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([i, j]) => {
      const p = spin({ x: (i * b.w) / 2, y: (j * b.h) / 2 }, b.rotation);
      return { x: c.x + p.x, y: c.y + p.y };
    });
  });
  const [xs, ys] = [points.map((p) => p.x), points.map((p) => p.y)];
  const [x, y] = [Math.min(...xs), Math.min(...ys)];
  return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
}

/** Pulls one side or corner of a box. The opposite one stays where it is, whichever way the box is
    turned. `hx` and `hy` say which: -1 is left or top, 1 is right or bottom, 0 is neither. */
export function resize(b: Box, hx: number, hy: number, by: Point, keep: boolean): Box {
  const d = spin(by, -b.rotation);
  let w = Math.max(4, b.w + hx * d.x);
  let h = Math.max(4, b.h + hy * d.y);
  if (keep && b.w && b.h) {
    const k = hx && hy ? Math.max(w / b.w, h / b.h) : hx ? w / b.w : h / b.h;
    [w, h] = [Math.max(4, b.w * k), Math.max(4, b.h * k)];
  }
  if (!hx && !keep) w = b.w;
  if (!hy && !keep) h = b.h;
  const c = middle(b);
  const move = spin({ x: (hx * (w - b.w)) / 2, y: (hy * (h - b.h)) / 2 }, b.rotation);
  return { ...b, w, h, x: c.x + move.x - w / 2, y: c.y + move.y - h / 2 };
}

/** Both ends of a line, start first. */
export function ends(b: Box): [Point, Point] {
  const c = middle(b);
  const at = (i: number, j: number) => {
    const p = spin({ x: ((b.flip_h ? -i : i) * b.w) / 2, y: ((b.flip_v ? -j : j) * b.h) / 2 }, b.rotation);
    return { x: c.x + p.x, y: c.y + p.y };
  };
  return [at(-1, -1), at(1, 1)];
}
export const lineBox = (a: Point, b: Point): Box => ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y), rotation: 0, flip_h: a.x > b.x, flip_v: a.y > b.y });

export type Guides = { x: number[]; y: number[] };
/** The edges and middles that other things on the slide offer to line up with. */
export function guidesOf(others: Rect[], width: number, height: number): Guides {
  return { x: [0, width / 2, width, ...others.flatMap((o) => [o.x, o.x + o.w / 2, o.x + o.w])], y: [0, height / 2, height, ...others.flatMap((o) => [o.y, o.y + o.h / 2, o.y + o.h])] };
}
/** How far to nudge so that one of `mine` meets the nearest guide, and which guides are then met. */
export function snap(mine: number[], guides: number[], near: number): { by: number; on: number[] } {
  let by: number | null = null;
  for (const m of mine) for (const g of guides) if (Math.abs(g - m) <= near && (by === null || Math.abs(g - m) < Math.abs(by))) by = g - m;
  if (by === null) return { by: 0, on: [] };
  const d = by;
  return { by: d, on: [...new Set(guides.filter((g) => mine.some((m) => Math.abs(m + d - g) < 0.01)))] };
}

export type Arrange = "left" | "center" | "right" | "top" | "middle" | "bottom" | "across" | "down";
/** Where each box goes. One box lines up with the slide, several line up with each other. */
export function arrange(boxes: Box[], how: Arrange, width: number, height: number): Box[] {
  const rects = boxes.map((b) => around([b]));
  if (how === "across" || how === "down") {
    const [p, n] = how === "across" ? (["x", "w"] as const) : (["y", "h"] as const);
    const order = rects.map((_, i) => i).sort((a, b) => rects[a][p] + rects[a][n] / 2 - rects[b][p] - rects[b][n] / 2);
    const all = around(boxes);
    const gap = (all[n] - rects.reduce((t, r) => t + r[n], 0)) / (boxes.length - 1);
    const out = [...boxes];
    let next = all[p];
    for (const i of order) {
      out[i] = { ...boxes[i], [p]: boxes[i][p] + next - rects[i][p] };
      next += rects[i][n] + gap;
    }
    return out;
  }
  const all = boxes.length > 1 ? around(boxes) : { x: 0, y: 0, w: width, h: height };
  return boxes.map((b, i) => {
    const r = rects[i];
    const dx = { left: all.x - r.x, center: all.x + all.w / 2 - r.x - r.w / 2, right: all.x + all.w - r.x - r.w }[how as "left"] ?? 0;
    const dy = { top: all.y - r.y, middle: all.y + all.h / 2 - r.y - r.h / 2, bottom: all.y + all.h - r.y - r.h }[how as "top"] ?? 0;
    return { ...b, x: b.x + dx, y: b.y + dy };
  });
}

import { createContext, memo, type ReactNode, useContext, useLayoutEffect, useRef } from "react";
import { media } from "../api";
import { ChartDrawing } from "../chart";
import { fontStack, onFont } from "../folio/fonts";
import type { DeckView, Fill, Shape, Slide, SlideParagraph, SlideRun, SlideTable, TextBody } from "../types";
import { type Box, boxOf, headings, openShape, outline } from "./shape";
import { fitText, paragraphStyle, runStyle, tightAt } from "./text";

/** Everything a slide needs to know besides what is on it. */
export type Around = {
  file: string;
  stamp: number;
  colors: string[];
  font: string;
  /** Linked numbers whose spreadsheet has a newer value, and that value. */
  behind?: Map<string, string>;
  find?: { q: string; exact: boolean; at: string | null };
  /** Being edited, so empty boxes say what goes in them. */
  prompts?: boolean;
};
export const Around = createContext<Around>({ file: "", stamp: 0, colors: [], font: "Calibri" });
export const aroundOf = (view: DeckView, file: string, stamp: number): Around => ({ file, stamp, colors: view.colors.slice(4, 10), font: view.fonts[0] ?? "Calibri" });

const tint = (c: string, alpha = 1) => `#${c}${alpha < 1 ? Math.round(alpha * 255).toString(16).padStart(2, "0") : ""}`;
export function background(f: Fill, a: Around): React.CSSProperties {
  if (f.image) return { backgroundImage: `url("${media(a.file, f.image, a.stamp)}")`, backgroundSize: "100% 100%" };
  if (f.gradient) return { background: `linear-gradient(${f.gradient[0] + 90}deg, ${f.gradient[1].map(([at, c, alpha]) => `${tint(c, alpha)} ${+(at * 100).toFixed(1)}%`).join(", ")})` };
  return f.color ? { background: tint(f.color, f.alpha) } : {};
}

/** Where `q` is in a text. */
export function hits(text: string, q: string, exact: boolean): number[] {
  const out: number[] = [];
  if (!q) return out;
  const [t, w] = exact ? [text, q] : [text.toLowerCase(), q.toLowerCase()];
  for (let i = t.indexOf(w); i >= 0; i = t.indexOf(w, i + w.length)) out.push(i);
  return out;
}

const Run = ({ r, a }: { r: SlideRun; a: Around }) => {
  const now = r.figure ? a.behind?.get(r.figure) : undefined;
  return (
    <span className={r.figure ? `figure${now ? " behind" : ""}` : r.link ? "link" : undefined} data-figure={r.figure} data-href={r.link} data-tip={now ? `Now ${now} in the spreadsheet` : undefined} style={runStyle(r)}>
      {r.text}
    </span>
  );
};
function Runs({ runs, a, place }: { runs: SlideRun[]; a: Around; place: string }) {
  const text = runs.map((r) => r.text).join("");
  const found = a.find ? hits(text, a.find.q, a.find.exact) : [];
  if (!found.length || !a.find) return runs.map((r, i) => <Run key={i} r={r} a={a} />);
  const n = a.find.q.length;
  const out: ReactNode[] = [];
  let at = 0;
  for (const [i, r] of runs.entries()) {
    const [from, to] = [at, at + r.text.length];
    const cuts = [...new Set([from, to, ...found.flatMap((f) => [f, f + n])])].filter((c) => c >= from && c <= to).sort((x, y) => x - y);
    for (let k = 0; k + 1 < cuts.length; k++) {
      const hit = found.findIndex((f) => f <= cuts[k] && f + n >= cuts[k + 1]);
      const piece = <Run key={`${i} ${k}`} r={{ ...r, text: r.text.slice(cuts[k] - from, cuts[k + 1] - from) }} a={a} />;
      out.push(hit < 0 ? piece : <mark key={`${i} ${k}`} className={a.find.at === `${place}:${hit}` ? "found current" : "found"}>{piece}</mark>);
    }
    at = to;
  }
  return out;
}

/** The paragraphs of a text, without the box around them. */
export function Flow({ text, prompt, place }: { text: TextBody; prompt?: string; place: string }) {
  const a = useContext(Around);
  const show = prompt && a.prompts ? prompt : null;
  return text.paragraphs.map((p: SlideParagraph, i) => (
    <p key={i} style={paragraphStyle({ ...p, bullet: p.runs.length || (show && !i) ? p.bullet : null }, p.runs[0] ?? p.look) as React.CSSProperties} data-bullet={p.runs.length || (show && !i) ? p.bullet : undefined}>
      {p.runs.length ? <Runs runs={p.runs} a={a} place={`${place}/${i}`} /> : show && !i ? <span className="prompt">{show}</span> : <br />}
    </p>
  ));
}

const edge = { top: "flex-start", middle: "center", bottom: "flex-end" } as Record<string, string>;
export const insets = (t: TextBody) => t.inset.map((n) => `${n}px`);
/** The box text sits in. What is inside it is drawn by `Flow`, or by the editor while typing. */
export function Body({ text, w, h, children }: { text: TextBody; w: number; h: number; children: ReactNode }) {
  const flow = useRef<HTMLDivElement>(null);
  const [l, t, r, b] = text.inset;
  const room = h - t - b;
  useLayoutEffect(() => {
    const el = flow.current;
    if (!el) return;
    const fit = () => (text.fit === "shrink" ? fitText(el, room, text.scale, text.tight) : fitText(el, Number.POSITIVE_INFINITY, text.scale, text.tight || (text.scale < 1 ? 0 : tightAt(1))));
    fit();
    return onFont(fit);
  }, [text, room, w]);
  return (
    <div className="body" style={{ padding: `${t}px ${r}px ${b}px ${l}px`, justifyContent: edge[text.anchor] ?? "flex-start" }}>
      <div ref={flow} className="flow" style={text.wrap ? undefined : { whiteSpace: "pre", alignSelf: "center" }}>
        {children}
      </div>
    </div>
  );
}

const Table = ({ table, place, editing, children }: { table: SlideTable; place: string; editing: [number, number] | null; children: ReactNode }) => {
  const a = useContext(Around);
  return (
    <table style={{ width: table.columns.reduce((x, y) => x + y, 0) }}>
      <colgroup>
        {table.columns.map((c, i) => (
          <col key={i} style={{ width: c }} />
        ))}
      </colgroup>
      <tbody>
        {table.rows.map((row, r) => (
          <tr key={r} style={{ height: row.height }}>
            {row.cells.map((c, i) =>
              c.covered ? null : (
                <td key={i} data-cell={`${r},${i}`} colSpan={c.span} rowSpan={c.rows} style={{ ...background(c.fill, a), borderColor: c.line ? `#${c.line}` : "transparent", padding: `${c.text.inset[1]}px ${c.text.inset[2]}px ${c.text.inset[3]}px ${c.text.inset[0]}px`, verticalAlign: c.text.anchor }}>
                  <div className="flow">{editing?.[0] === r && editing[1] === i ? children : <Flow text={c.text} place={`${place}/${r},${i}`} />}</div>
                </td>
              ),
            )}
          </tr>
        ))}
      </tbody>
    </table>
  );
};

function Outline({ s, w, h }: { s: Shape; w: number; h: number }) {
  const a = useContext(Around);
  const line = s.line;
  const open = openShape(s.geometry);
  const filled = !open && s.kind !== "line" && (s.fill.color || s.fill.gradient || s.fill.image);
  if (!line && !filled) return null;
  const d = s.path ? s.path[2] : outline(s.geometry, w, h, s.adjust);
  const flip = s.flip_h || s.flip_v ? { transform: `scale(${s.flip_h ? -1 : 1}, ${s.flip_v ? -1 : 1})` } : undefined;
  const stroke = line && { stroke: `#${line.color}`, strokeWidth: line.width, ...(line.dash && { strokeDasharray: `${line.width * 4} ${line.width * 3}` }) };
  if (s.path)
    return (
      <svg className="ink" width={w} height={h} viewBox={`0 0 ${s.path[0] || 1} ${s.path[1] || 1}`} preserveAspectRatio="none" style={flip} aria-hidden>
        <path d={d} fill={filled ? tint(s.fill.color ?? s.fill.gradient?.[1][0]?.[1] ?? "D9DEE5", s.fill.alpha) : "none"} vectorEffect="non-scaling-stroke" {...stroke} />
      </svg>
    );
  const [from, to] = headings(s.geometry, w, h);
  const size = line ? Math.max(5, line.width * 3.2) : 0;
  const tip = (x: number, y: number, turn: number) => <path d={`M0 0L${-size} ${-size / 2}L${-size} ${size / 2}Z`} transform={`translate(${x} ${y}) rotate(${turn})`} fill={`#${line?.color}`} />;
  return (
    <>
      {filled && <div className="ink" style={{ ...background(s.fill, a), ...flip, ...(s.geometry !== "rect" && w > 0 && h > 0 && { clipPath: `path(evenodd, "${d}")` }) }} />}
      {line && (
        <svg className="ink" width={w} height={h} style={flip} aria-hidden>
          {s.kind === "line" && <path className="hit" d={d} />}
          <path d={d} fill="none" {...stroke} />
          {line.head && tip(0, 0, from)}
          {line.tail && tip(w, h, to)}
        </svg>
      )}
    </>
  );
}

type ShapeProps = { s: Shape; slide: string; box?: Box; /** Typed into right now, in this table cell if it is a table. */ typing?: [number, number] | true | null; editor?: ReactNode };
export const ShapeView = memo(function ShapeView({ s, slide, box = boxOf(s), typing, editor }: ShapeProps) {
  const a = useContext(Around);
  const { x, y, w, h, rotation } = box;
  const place = `${slide}/${s.id}`;
  const turned = { ...s, flip_h: box.flip_h, flip_v: box.flip_v };
  return (
    <div className={`shape ${s.kind}`} data-shape={s.fixed ? undefined : s.id} style={{ left: x, top: y, width: w, height: h, ...(rotation && { transform: `rotate(${rotation}deg)` }) }} role={s.kind === "picture" ? "img" : undefined} aria-label={s.kind === "picture" ? s.alt || "Picture without a description" : undefined}>
      {s.kind !== "picture" && <Outline s={turned} w={w} h={h} />}
      {s.kind === "picture" && <Picture s={turned} w={w} h={h} />}
      {s.kind === "other" && <div className="unknown">{s.name || "Object"}</div>}
      {s.chart && <ChartDrawing chart={s.chart} width={Math.max(40, w)} height={Math.max(40, h)} colors={a.colors} font={fontStack(a.font)} size={Math.max(9, Math.min(14, h / 20))} still />}
      {s.table && <Table table={s.table} place={place} editing={Array.isArray(typing) ? typing : null}>{editor}</Table>}
      {s.text && (typing || s.text.paragraphs.some((p) => p.runs.length) || (s.prompt && a.prompts)) && (
        <Body text={s.text} w={w} h={h}>
          {typing ? editor : <Flow text={s.text} prompt={s.prompt} place={place} />}
        </Body>
      )}
    </div>
  );
});

function Picture({ s, w, h }: { s: Shape; w: number; h: number }) {
  const a = useContext(Around);
  const [l, t, r, b] = s.crop ?? [0, 0, 0, 0];
  const [cw, ch] = [Math.max(0.01, 1 - l - r), Math.max(0.01, 1 - t - b)];
  const flip = s.flip_h || s.flip_v ? { transform: `scale(${s.flip_h ? -1 : 1}, ${s.flip_v ? -1 : 1})` } : undefined;
  return (
    <>
      <div className="ink" style={{ overflow: "hidden", ...flip, ...(s.geometry !== "rect" && w > 0 && h > 0 && { clipPath: `path("${outline(s.geometry, w, h, s.adjust)}")` }) }}>
        {s.image ? <img src={media(a.file, s.image, a.stamp)} alt="" draggable={false} style={{ position: "absolute", width: w / cw, height: h / ch, left: (-l * w) / cw, top: (-t * h) / ch }} /> : <div className="unknown">Picture stored outside this file</div>}
      </div>
      {s.line && (
        <svg className="ink" width={w} height={h} style={flip} aria-hidden>
          <path d={outline(s.geometry, w, h, s.adjust)} fill="none" stroke={`#${s.line.color}`} strokeWidth={s.line.width} />
        </svg>
      )}
    </>
  );
}

/** A slide as it will be shown, drawn at its own size in points and then scaled to `width`. */
export const SlidePicture = memo(function SlidePicture({ slide, size, width }: { slide: Slide; size: [number, number]; width: number }) {
  const a = useContext(Around);
  const k = width / size[0];
  return (
    <div className="slide-picture" style={{ width, height: size[1] * k }}>
      <div className="slide" style={{ width: size[0], height: size[1], transform: `scale(${k})`, ...background(slide.background, a) }}>
        {slide.shapes.map((s, i) => (
          <ShapeView key={`${s.fixed ? "f" : ""}${s.id} ${i}`} s={s} slide={slide.id} />
        ))}
      </div>
    </div>
  );
});

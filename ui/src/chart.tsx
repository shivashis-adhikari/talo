import { useId, useState } from "react";
import type { Chart, Series } from "./types";

/** Order checked for colour blindness. The engine writes the same colours into new files. */
export const palette = ["1F5FAE", "DE7326", "7C4FB0", "17A08A", "A8345E", "B5860C"];
const ink = "#3b4654";
const faint = "#dfe3e8";

const pen = document.createElement("canvas").getContext("2d");
export function textWidth(text: string, font: string): number {
  if (!pen) return text.length * 7;
  pen.font = font;
  return pen.measureText(text).width;
}

/** Round numbers for an axis that covers `low` to `high`. */
export function ticks(low: number, high: number, about: number): number[] {
  if (!(high > low)) high = low + 1;
  const rough = (high - low) / Math.max(1, about);
  const size = 10 ** Math.floor(Math.log10(rough));
  const step = size * ([1, 2, 2.5, 5, 10].find((m) => size * m >= rough) ?? 10);
  const first = Math.floor(low / step + 1e-9);
  const last = Math.ceil(high / step - 1e-9);
  return Array.from({ length: last - first + 1 }, (_, i) => Number(((first + i) * step).toPrecision(12)));
}

const plain = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 });
const short = new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 });
const share = new Intl.NumberFormat(undefined, { style: "percent", maximumFractionDigits: 0 });
const fit = (text: string, width: number, font: string) => {
  if (textWidth(text, font) <= width) return text;
  let s = text;
  while (s.length > 1 && textWidth(`${s}…`, font) > width) s = s.slice(0, -1);
  return s.length > 1 ? `${s.trimEnd()}…` : "";
};

type Props = { chart: Chart; width: number; height: number; colors?: string[]; font?: string; size?: number; still?: boolean };

export function ChartDrawing({ chart, width, height, colors = palette, font = "Carlito, Calibri, sans-serif", size = 12, still }: Props) {
  const [hover, setHover] = useState<{ i: number; x: number; y: number } | null>(null);
  const clip = useId();
  const f = `${size}px ${font}`;
  const color = (s: Series, i: number) => `#${s.color ?? colors[i % colors.length]}`;
  const round = chart.kind === "pie" || chart.kind === "doughnut";
  const series = chart.series.filter((s) => s.values.some((v) => v !== null));
  const count = Math.max(chart.labels.length, ...series.map((s) => s.values.length), 0);
  const label = (i: number) => chart.labels[i] ?? String(i + 1);
  const top = chart.title ? size * 2.5 : size * 0.8;
  const keys = round ? Array.from({ length: count }, (_, i) => ({ name: label(i), color: `#${colors[i % colors.length]}` })) : series.map((s, i) => ({ name: s.name || `Series ${i + 1}`, color: color(s, i) }));
  const showKeys = chart.legend && (round || series.length > 1);

  // Legend entries wrap onto as many lines as they need.
  const rows: { name: string; color: string; x: number }[][] = [[]];
  if (showKeys) {
    let x = 0;
    for (const k of keys) {
      const name = fit(k.name, width * 0.4, f);
      const w = textWidth(name, f) + size * 2.6;
      if (x + w > width - size * 2 && rows[rows.length - 1].length) {
        rows.push([]);
        x = 0;
      }
      rows[rows.length - 1].push({ name, color: k.color, x });
      x += w;
    }
  }
  const bottom = showKeys ? rows.length * size * 1.5 + size * 0.8 : size * 0.6;

  let body = null;
  let tip: { title: string; lines: { name: string; color: string; value: string }[] } | null = null;

  if (!series.length || chart.kind === "other") {
    body = (
      <text x={width / 2} y={height / 2} textAnchor="middle" fontSize={size} fill={ink}>
        {chart.kind === "other" ? "TALO can’t draw this chart type. It stays as it is in the file." : "No numbers to show yet"}
      </text>
    );
  } else if (round) {
    const values = series[0].values.map((v) => Math.max(0, v ?? 0));
    const total = values.reduce((a, b) => a + b, 0) || 1;
    const r = Math.max(4, Math.min(width - size * 2, height - top - bottom) / 2 - 2);
    const cx = width / 2;
    const cy = top + (height - top - bottom) / 2;
    const inner = chart.kind === "doughnut" ? r * 0.58 : 0;
    let from = -Math.PI / 2;
    body = values.map((v, i) => {
      const to = from + (v / total) * Math.PI * 2;
      const mid = (from + to) / 2;
      const d = values.filter((x) => x > 0).length === 1 && v > 0 ? circle(cx, cy, r, inner) : wedge(cx, cy, r, inner, from, to);
      const at = inner ? (r + inner) / 2 : r * 0.66;
      const text = share.format(v / total);
      const room = (to - from) * at > textWidth(text, f) + 6 && v > 0;
      from = to;
      return v > 0 ? (
        <g key={i} onPointerMove={still ? undefined : (e) => setHover({ i, ...where(e) })}>
          <path d={d} fill={`#${colors[i % colors.length]}`} stroke="#fff" strokeWidth={1.5} strokeLinejoin="round" opacity={hover && hover.i !== i ? 0.72 : 1} />
          {room && (
            <text x={cx + Math.cos(mid) * at} y={cy + Math.sin(mid) * at + size * 0.35} textAnchor="middle" fontSize={size} fontWeight={600} fill={light(colors[i % colors.length]) ? "#1a222d" : "#fff"}>
              {text}
            </text>
          )}
        </g>
      ) : null;
    });
    if (hover) tip = { title: label(hover.i), lines: [{ name: share.format(values[hover.i] / total), color: `#${colors[hover.i % colors.length]}`, value: plain.format(values[hover.i]) }] };
  } else {
    const flat = chart.kind === "bar";
    const stacked = chart.stacked || chart.percent;
    const sums = Array.from({ length: count }, (_, i) => series.reduce((n, s) => n + Math.abs(s.values[i] ?? 0), 0) || 1);
    const value = (s: Series, i: number) => (s.values[i] == null ? null : chart.percent ? (s.values[i] as number) / sums[i] : (s.values[i] as number));
    let low = 0;
    let high = 0;
    for (let i = 0; i < count; i++) {
      let up = 0;
      let down = 0;
      for (const s of series) {
        const v = value(s, i) ?? 0;
        if (stacked) v >= 0 ? (up += v) : (down += v);
        else {
          up = Math.max(up, v);
          down = Math.min(down, v);
        }
      }
      high = Math.max(high, up);
      low = Math.min(low, down);
    }
    // A line that never comes near zero is easier to read on its own range.
    const lines = series.every((s) => s.kind === "line" || s.kind === "scatter");
    if (lines && !stacked) {
      const all = series.flatMap((s) => s.values.filter((v): v is number => v !== null));
      const [a, b] = [Math.min(...all), Math.max(...all)];
      if (a > 0 && a > (b - a) * 1.5) low = a - (b - a) * 0.1;
    }
    const scale = chart.percent ? [0, 0.25, 0.5, 0.75, 1] : ticks(low, high, flat ? Math.max(2, width / 90) : Math.max(2, (height - top - bottom) / 44));
    const lo = scale[0];
    const hi = scale[scale.length - 1];
    const big = Math.max(Math.abs(lo), Math.abs(hi)) >= 10_000;
    const say = (v: number) => (chart.percent ? share.format(v) : big ? short.format(v) : plain.format(v));
    const names = Array.from({ length: count }, (_, i) => label(i));
    const left = size * 1.2 + (flat ? Math.min(width * 0.32, Math.max(...names.map((n) => textWidth(n, f)))) : Math.max(...scale.map((t) => textWidth(say(t), f))));
    const box = { x: left, y: top, w: Math.max(10, width - left - size * 1.2), h: Math.max(10, height - top - bottom - size * 1.7) };
    const pos = (v: number) => (flat ? box.x + ((v - lo) / (hi - lo)) * box.w : box.y + box.h - ((v - lo) / (hi - lo)) * box.h);
    const band = (flat ? box.h : box.w) / Math.max(1, count);
    const mid = (i: number) => (flat ? box.y : box.x) + band * (i + 0.5);
    const bars = series.map((s, k) => ({ s, k })).filter(({ s }) => s.kind !== "line" && s.kind !== "area" && s.kind !== "scatter");
    const slots = stacked ? 1 : Math.max(1, bars.length);
    const thick = Math.max(2, Math.min(24, (band * 0.72 - (slots - 1) * 2) / slots));
    const group = slots * thick + (slots - 1) * 2;
    const base = pos(Math.max(lo, Math.min(hi, 0)));
    const every = flat ? 1 : Math.max(1, Math.ceil(Math.max(...names.map((n) => Math.min(textWidth(n, f), 90))) / Math.max(1, band - 6)));
    const ups = new Array<number>(count).fill(0);
    const downs = new Array<number>(count).fill(0);
    const areas: { d: string; line: string; color: string; k: number; dots: [number, number][] }[] = [];

    body = (
      <>
        {scale.map((t) =>
          flat ? (
            <g key={t}>
              <line x1={pos(t)} x2={pos(t)} y1={box.y} y2={box.y + box.h} stroke={t === 0 ? "#a9b1bc" : faint} />
              <text x={pos(t)} y={box.y + box.h + size * 1.3} textAnchor="middle" fontSize={size} fill={ink}>
                {say(t)}
              </text>
            </g>
          ) : (
            <g key={t}>
              <line x1={box.x} x2={box.x + box.w} y1={pos(t)} y2={pos(t)} stroke={t === 0 ? "#a9b1bc" : faint} />
              <text x={box.x - size * 0.6} y={pos(t) + size * 0.35} textAnchor="end" fontSize={size} fill={ink}>
                {say(t)}
              </text>
            </g>
          ),
        )}
        {names.map((n, i) =>
          flat ? (
            <text key={i} x={box.x - size * 0.6} y={mid(i) + size * 0.35} textAnchor="end" fontSize={size} fill={ink}>
              {fit(n, width * 0.32, f)}
            </text>
          ) : i % every === 0 ? (
            <text key={i} x={mid(i)} y={box.y + box.h + size * 1.35} textAnchor="middle" fontSize={size} fill={ink}>
              {fit(n, band * every - 4, f)}
            </text>
          ) : null,
        )}
        {hover && !bars.length && <line x1={mid(hover.i)} x2={mid(hover.i)} y1={box.y} y2={box.y + box.h} stroke="#a9b1bc" />}
        {bars.map(({ s, k }, slot) =>
          Array.from({ length: count }, (_, i) => {
            const v = value(s, i);
            if (v === null || v === 0) return null;
            let from = base;
            let to = pos(v);
            if (stacked) {
              const at = v >= 0 ? ups : downs;
              from = pos(at[i]);
              at[i] += v;
              to = pos(at[i]);
            }
            const across = mid(i) - group / 2 + (stacked ? 0 : slot * (thick + 2));
            const w = stacked ? group : thick;
            const gap = stacked && Math.abs(to - from) > 3 ? 1 : 0;
            return <path key={`${k}-${i}`} d={bar(flat, across, w, from, to, gap)} fill={color(s, k)} opacity={hover && hover.i !== i ? 0.55 : 1} />;
          }),
        )}
        {series.map((s, k) => {
          if (s.kind !== "line" && s.kind !== "area" && s.kind !== "scatter") return null;
          const dots: [number, number][] = [];
          const floor: [number, number][] = [];
          for (let i = 0; i < count; i++) {
            const v = value(s, i);
            if (v === null) continue;
            if (s.kind === "area" && stacked) {
              floor.push([mid(i), pos(ups[i])]);
              ups[i] += v;
              dots.push([mid(i), pos(ups[i])]);
            } else {
              floor.push([mid(i), base]);
              dots.push([mid(i), pos(v)]);
            }
          }
          const line = dots.map(([x, y], n) => `${n ? "L" : "M"}${x} ${y}`).join("");
          const d = s.kind === "area" ? `${line}${floor.reverse().map(([x, y]) => `L${x} ${y}`).join("")}Z` : "";
          areas.push({ d, line, color: color(s, k), k, dots });
          return null;
        })}
        <g clipPath={`url(#${clip})`}>
          {areas.map((a) => (
            <g key={a.k}>
              {a.d && <path d={a.d} fill={a.color} opacity={stacked ? 0.75 : 0.12} />}
              {series[a.k].kind !== "scatter" && <path d={a.line} fill="none" stroke={a.color} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />}
              {(series[a.k].kind === "scatter" || (count <= 14 && series[a.k].kind === "line") || hover) &&
                a.dots.map(([x, y], n) => (series[a.k].kind === "scatter" || count <= 14 || hover?.i === n ? <circle key={n} cx={x} cy={y} r={hover?.i === n ? 5 : 4} fill={a.color} stroke="#fff" strokeWidth={2} /> : null))}
            </g>
          ))}
        </g>
        <clipPath id={clip}>
          <rect x={box.x - 6} y={box.y - 6} width={box.w + 12} height={box.h + 12} />
        </clipPath>
        {!still && (
          <rect
            x={box.x}
            y={box.y}
            width={box.w}
            height={box.h}
            fill="transparent"
            onPointerMove={(e) => {
              const p = where(e);
              const i = Math.floor(((flat ? p.y - box.y : p.x - box.x) / band) as number);
              setHover(i >= 0 && i < count ? { i, ...p } : null);
            }}
          />
        )}
      </>
    );
    if (hover) tip = { title: label(hover.i), lines: series.map((s, k) => ({ name: s.name || `Series ${k + 1}`, color: color(s, k), value: s.values[hover.i] == null ? "–" : plain.format(s.values[hover.i] as number) })) };
  }

  const summary = `${chart.title || "Chart"}: ${round ? "" : series.map((s) => s.name).filter(Boolean).join(", ")}`;
  return (
    <div className="chart" style={{ width, height, fontFamily: font }} onPointerLeave={() => setHover(null)}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={summary} fontFamily={font}>
        {chart.title && (
          <text x={width / 2} y={size * 1.7} textAnchor="middle" fontSize={size * 1.2} fontWeight={700} fill="#1a222d">
            {fit(chart.title, width - size * 2, `700 ${size * 1.2}px ${font}`)}
          </text>
        )}
        {body}
        {showKeys &&
          rows.map((row, r) => {
            const last = row[row.length - 1];
            const full = last ? last.x + textWidth(last.name, f) + size * 1.4 : 0;
            return (
              <g key={r} transform={`translate(${Math.max(size, (width - full) / 2)} ${height - bottom + size * 1.5 * (r + 1) - size * 0.2})`}>
                {row.map((k, i) => (
                  <g key={i} transform={`translate(${k.x} 0)`}>
                    <rect width={size * 0.8} height={size * 0.8} y={-size * 0.75} rx={2} fill={k.color} />
                    <text x={size * 1.2} fontSize={size} fill={ink}>
                      {k.name}
                    </text>
                  </g>
                ))}
              </g>
            );
          })}
      </svg>
      {tip && hover && (
        <div className="chart-tip" style={{ left: hover.x, top: hover.y, transform: `translate(${hover.x > width / 2 ? "calc(-100% - 12px)" : "12px"}, ${hover.y > height / 2 ? "calc(-100% - 8px)" : "8px"})` }}>
          <strong>{tip.title}</strong>
          {tip.lines.map((l, i) => (
            <span key={i}>
              <i style={{ background: l.color }} />
              {l.name}
              <b>{l.value}</b>
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

/** Pointer position in the drawing's own units, however far it is zoomed. */
function where(e: React.PointerEvent<SVGElement>) {
  const svg = e.currentTarget.ownerSVGElement as SVGSVGElement;
  const box = svg.getBoundingClientRect();
  return { x: ((e.clientX - box.left) / box.width) * svg.viewBox.baseVal.width, y: ((e.clientY - box.top) / box.height) * svg.viewBox.baseVal.height };
}
const light = (hex: string) => {
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16));
  return r * 0.299 + g * 0.587 + b * 0.114 > 165;
};
const wedge = (cx: number, cy: number, r: number, inner: number, a: number, b: number) => {
  const p = (radius: number, t: number) => `${cx + Math.cos(t) * radius} ${cy + Math.sin(t) * radius}`;
  const large = b - a > Math.PI ? 1 : 0;
  return inner ? `M${p(r, a)}A${r} ${r} 0 ${large} 1 ${p(r, b)}L${p(inner, b)}A${inner} ${inner} 0 ${large} 0 ${p(inner, a)}Z` : `M${cx} ${cy}L${p(r, a)}A${r} ${r} 0 ${large} 1 ${p(r, b)}Z`;
};
const circle = (cx: number, cy: number, r: number, inner: number) => {
  const ring = (q: number, sweep: number) => `M${cx - q} ${cy}a${q} ${q} 0 1 ${sweep} ${q * 2} 0a${q} ${q} 0 1 ${sweep} ${-q * 2} 0`;
  return inner ? `${ring(r, 1)}${ring(inner, 0)}` : ring(r, 1);
};
/** A bar with its far end rounded and its near end flat on the axis. */
function bar(flat: boolean, across: number, w: number, from: number, to: number, gap: number) {
  const dir = Math.sign(to - from) || 1;
  const end = to - dir * gap;
  const q = Math.min(4, w / 2, Math.abs(end - from));
  const p = flat ? (a: number, l: number) => `${l} ${a}` : (a: number, l: number) => `${a} ${l}`;
  return `M${p(across, from)}L${p(across, end - dir * q)}Q${p(across, end)} ${p(across + q, end)}L${p(across + w - q, end)}Q${p(across + w, end)} ${p(across + w, end - dir * q)}L${p(across + w, from)}Z`;
}

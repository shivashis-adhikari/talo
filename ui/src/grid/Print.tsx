import type { CSSProperties } from "react";
import { media } from "../api";
import { ChartDrawing } from "../chart";
import type { OpenFile } from "../editor/file";
import { fontStack } from "../folio/fonts";
import type { BookView, Edge, Look } from "../types";
import type { Model } from "./model";
import { iconOf, key as at, plainLook } from "./paint";
import { boxOf } from "./Sheet";

const most = 5000;
const side = (e: Edge) => (e ? `${Math.max(1, e[0])}px solid #${e[1]}` : undefined);

/** The sheet as a plain table, which only shows on paper. The system breaks it into pages. A wide
    sheet is drawn smaller. CSS zoom can't do that: Safari's engine keeps zoomed text at 9 pixels. */
export function PrintSheet({ m, looks, file, scale }: { m: Model; looks: Look[]; file: Pick<OpenFile<BookView>, "id" | "stamp">; scale?: number }) {
  const boxes = [...m.view.charts.map((c) => ({ key: c.id, box: boxOf(m, c.anchor), chart: c.chart, src: "" })), ...m.view.images.map((i, n) => ({ key: `p${n}`, box: boxOf(m, i.anchor), chart: null, src: i.src }))];
  const right = Math.max(0, ...boxes.map((b) => b.box.left + b.box.width));
  const low = Math.max(0, ...boxes.map((b) => b.box.top + b.box.height));
  const cols = Math.max(m.used.c, right ? m.cols.find(right) : 0, 1);
  const rows = Math.min(most, Math.max(m.used.r, low ? m.lines.find(low) : 0, 1));
  const k = scale ?? Math.min(1, 700 / m.cols.at(cols + 1));
  const width = m.cols.at(cols + 1) * k;
  const shown = Array.from({ length: cols }, (_, i) => i + 1).filter((c) => m.cols.of(c));
  const repeat = Math.min(m.view.freeze[0], 10, rows - 1);
  const row = (r: number) => (
    <tr key={r} style={{ height: m.lines.of(r) * k }}>
      {shown.map((c) => {
        const box = m.mergeAt(r, c);
        if (box && (box.r1 !== r || box.c1 !== c)) return null;
        const cell = m.get(r, c);
        const l = m.look(looks, plainLook, r, c, cell?.[2]);
        const { bar, icon } = m.paints.get(at(r, c)) ?? {};
        const sign = icon && iconOf(icon);
        const css: CSSProperties = {
          font: `${l.italic ? "italic " : ""}${l.bold ? 700 : 400} ${l.size * k}pt/1.2 ${fontStack(l.font)}`,
          textAlign: (l.align ?? (cell?.[3] === "n" ? "right" : cell?.[3] === "s" ? "left" : "center")) as "left",
          verticalAlign: l.valign ?? "bottom",
          whiteSpace: l.wrap ? "pre-wrap" : "pre",
          color: l.color ? `#${l.color}` : undefined,
          backgroundColor: l.fill ? `#${l.fill}` : undefined,
          backgroundImage: bar?.[0] ? `linear-gradient(to right, #${bar[1]}bf ${bar[0] * 100}%, transparent 0)` : undefined,
          textDecoration: [l.underline && "underline", l.strike && "line-through"].filter(Boolean).join(" ") || undefined,
          padding: `0 ${4 * k}px 0 ${(4 + (l.indent ?? 0) * 9) * k}px`,
          borderTop: side(l.borders?.[0] ?? null),
          borderRight: side(l.borders?.[1] ?? null),
          borderBottom: side(l.borders?.[2] ?? null),
          borderLeft: side(l.borders?.[3] ?? null),
        };
        return (
          <td key={c} style={css} colSpan={box ? shown.filter((x) => x >= box.c1 && x <= box.c2).length : undefined} rowSpan={box ? Math.min(rows, box.r2) - box.r1 + 1 : undefined}>
            {sign && (
              <svg viewBox="0 0 10 10" width={11 * k} height={11 * k} style={{ float: "left", marginTop: 3 * k }}>
                <path d={sign.path} fill={sign.color} transform={`rotate(${sign.turn} 5 5)`} />
              </svg>
            )}
            {cell?.[4]}
          </td>
        );
      })}
    </tr>
  );
  const visible = Array.from({ length: rows }, (_, i) => i + 1).filter((r) => m.lines.of(r));
  return (
    <div className="print-sheet" style={{ width }}>
      <table style={{ width }}>
        <colgroup>
          {shown.map((c) => (
            <col key={c} style={{ width: m.cols.of(c) * k }} />
          ))}
        </colgroup>
        {repeat > 0 && <thead>{visible.filter((r) => r <= repeat).map(row)}</thead>}
        <tbody>{visible.filter((r) => r > repeat).map(row)}</tbody>
      </table>
      {boxes.map((b) => (
        <div key={b.key} style={{ position: "absolute", left: b.box.left * k, top: b.box.top * k, transform: `scale(${k})`, transformOrigin: "0 0" }}>
          {b.chart ? <ChartDrawing chart={b.chart} width={b.box.width} height={b.box.height} still /> : <img src={media(file.id, b.src, file.stamp)} alt="" width={b.box.width} height={b.box.height} />}
        </div>
      ))}
      {m.used.r > most && <p>Only the first {most.toLocaleString()} rows are printed.</p>}
    </div>
  );
}

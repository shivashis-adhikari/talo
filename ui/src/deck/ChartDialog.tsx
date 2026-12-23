import { useMemo, useRef, useState } from "react";
import { ChartDrawing } from "../chart";
import { fromTsv } from "../grid/model";
import type { Chart } from "../types";
import { Button, Dialog, Field, Pick } from "../ui/kit";
import { figuresOf, tableOf, thousands } from "./figures";

export const chartKinds: [string, string][] = [["column", "Columns"], ["bar", "Bars"], ["line", "Lines"], ["area", "Areas"], ["pie", "Pie"]];
const starting = [["", "This year", "Last year"], ["Spring", "12", "9"], ["Summer", "18", "14"], ["Autumn", "15", "16"], ["Winter", "11", "10"]];
/** One empty row and column after the last filled one, for adding more. */
const padded = (rows: string[][]) => {
  const width = Math.max(2, ...rows.map((r) => r.findLastIndex((x) => x !== "") + 1)) + 1;
  const height = Math.max(2, rows.findLastIndex((r) => r.some((x) => x !== "")) + 1) + 1;
  return Array.from({ length: height }, (_, r) => Array.from({ length: width }, (_, c) => rows[r]?.[c] ?? ""));
};

/** The figures behind a chart on a slide. */
export function ChartDialog({ first, colors, onSave, onClose }: { first?: Chart; colors: string[]; onSave: (c: Record<string, unknown>) => Promise<unknown>; onClose: () => void }) {
  const [kind, setKind] = useState(first ? (chartKinds.some(([k]) => k === first.kind) ? first.kind : first.kind === "doughnut" ? "pie" : "column") : "column");
  const [title, setTitle] = useState(first?.title ?? "");
  const [rows, setRows] = useState(() => padded(first ? tableOf(first) : starting));
  const table = useRef<HTMLTableElement>(null);
  const f = useMemo(() => figuresOf(rows, thousands), [rows]);
  const chart = useMemo((): Chart => ({ kind, stacked: false, percent: false, title: title.trim(), legend: true, labels: f.labels, series: (kind === "pie" ? f.series.slice(0, 1) : f.series).map((s) => ({ ...s, kind, color: null })) }), [kind, title, f]);
  const filled = f.series.some((s) => s.values.some((v) => v !== null));
  const problem = f.wrong.length ? "Some of the figures aren’t numbers. They are marked in red." : !filled ? "Type at least one number." : null;
  const put = (r: number, c: number, cells: string[][]) =>
    setRows((now) => {
      const next = now.map((x) => [...x]);
      cells.forEach((line, i) =>
        line.forEach((v, j) => {
          while (next.length <= r + i) next.push([]);
          while (next[r + i].length <= c + j) next[r + i].push("");
          next[r + i][c + j] = v;
        }),
      );
      return padded(next);
    });
  const step = (r: number, c: number) => table.current?.querySelector<HTMLInputElement>(`[data-at="${r},${c}"]`)?.focus();
  return (
    <Dialog title={first ? "Change chart data" : "Insert chart"} wide onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (problem) return;
          onClose();
          void onSave({ kind, title: chart.title, labels: chart.labels, series: chart.series.map((s) => ({ name: s.name, values: s.values })) });
        }}
      >
        <div className="body chart-data">
          <div className="row">
            <div className="field">
              <span className="label">Kind</span>
              <Pick label="Kind" value={kind} options={chartKinds} onChange={setKind} />
            </div>
            <Field className="grow" label="Title" value={title} maxLength={200} placeholder="Optional" onChange={(e) => setTitle(e.target.value)} />
          </div>
          <div className="mini-sheet">
            <table ref={table}>
              <tbody>
                {rows.map((row, r) => (
                  <tr key={r}>
                    {row.map((v, c) =>
                      r || c ? (
                        <td key={c}>
                          <input
                            data-at={`${r},${c}`}
                            aria-label={r ? (c ? `${rows[0][c] || `Series ${c}`}, ${row[0] || `row ${r}`}` : `Label ${r}`) : `Name of series ${c}`}
                            aria-invalid={f.wrong.some(([a, b]) => a === r && b === c) || undefined}
                            className={r && c ? "n" : "name"}
                            placeholder={!r && c === row.length - 1 ? "New series" : r === rows.length - 1 && !c ? "New label" : undefined}
                            value={v}
                            onChange={(e) => put(r, c, [[e.target.value]])}
                            onFocus={(e) => e.target.select()}
                            onPaste={(e) => {
                              const cells = fromTsv(e.clipboardData.getData("text/plain"));
                              if (cells.length < 2 && (cells[0]?.length ?? 0) < 2) return;
                              e.preventDefault();
                              put(r, c, cells);
                            }}
                            onKeyDown={(e) => {
                              const to = { ArrowUp: r - 1, ArrowDown: r + 1, Enter: r + 1 }[e.key];
                              if (to === undefined) return;
                              e.preventDefault();
                              step(to, c);
                            }}
                          />
                        </td>
                      ) : (
                        <td key={c} />
                      ),
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="preview">
            <ChartDrawing chart={chart} width={560} height={210} colors={colors} still />
          </div>
          <p className={problem ? "wrong" : "hint"} role="status">
            {problem ?? (kind === "pie" && f.series.length > 1 ? "A pie shows one series, so only the first one is used." : first ? "The chart is drawn again from these figures. Formatting it got in another program isn’t kept." : "You can paste cells from a spreadsheet.")}
          </p>
        </div>
        <footer>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit" disabled={!!problem}>
            {first ? "Save" : "Insert"}
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

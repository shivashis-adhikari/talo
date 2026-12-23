import type { Chart } from "../types.ts";

/** Reads a number the way people type or paste it: 1,234.5, €12, 40%, (300). Null if it isn't one. */
export function numberFrom(text: string, comma = ","): number | null {
  let t = text.trim().replace(/[\s\u00a0\u202f'’]|\p{Sc}/gu, "");
  const minus = /^\(.*\)$/.test(t);
  if (minus) t = t.slice(1, -1);
  const percent = t.endsWith("%");
  if (percent) t = t.slice(0, -1);
  t = t.replaceAll(comma, "").replace("−", "-");
  if (comma === ".") t = t.replace(",", ".");
  if (!/^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(t)) return null;
  return (Number(t) * (minus ? -1 : 1)) / (percent ? 100 : 1);
}
/** What separates thousands here, so that 1.234,5 is read right in countries that write it so. */
export const thousands = new Intl.NumberFormat(undefined, { useGrouping: "always" as never }).formatToParts(12345.6).find((p) => p.type === "group")?.value === "." ? "." : ",";

/** A chart's figures as a table: series names across the top, labels down the side. */
export function tableOf(c: Chart): string[][] {
  const n = Math.max(c.labels.length, ...c.series.map((s) => s.values.length));
  return [["", ...c.series.map((s) => s.name)], ...Array.from({ length: n }, (_, i) => [c.labels[i] ?? "", ...c.series.map((s) => (s.values[i] == null ? "" : String(s.values[i])))])];
}
export type Figures = { labels: string[]; series: { name: string; values: (number | null)[] }[]; wrong: [number, number][] };
/** The other way round. Empty rows and columns are left out, and `wrong` lists what isn't a number. */
export function figuresOf(rows: string[][], comma = ","): Figures {
  const width = Math.max(0, ...rows.map((r) => r.length));
  const at = (r: number, c: number) => rows[r]?.[c]?.trim() ?? "";
  const range = (n: number) => Array.from({ length: Math.max(0, n - 1) }, (_, i) => i + 1);
  const columns = range(width).filter((c) => rows.some((_, r) => at(r, c)));
  const lines = range(rows.length).filter((r) => rows[r].some((x) => x.trim()));
  const wrong: [number, number][] = [];
  const series = columns.map((c, i) => ({
    name: at(0, c) || `Series ${i + 1}`,
    values: lines.map((r) => {
      const n = numberFrom(at(r, c), comma);
      if (n === null && at(r, c)) wrong.push([r, c]);
      return n;
    }),
  }));
  return { labels: lines.map((r) => at(r, 0)), series, wrong };
}

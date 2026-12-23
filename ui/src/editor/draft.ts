import type { Op } from "../types.ts";

type CellIn = { cell: string; value: string; base?: string };
const place = (o: Op) => (["set_shape_text", "move_shape", "style_shape", "set_notes"].includes(o.op) ? JSON.stringify([o.op, o.slide, o.shape, o.cell]) : null);

/** Adds edits to an unsent suggestion. Changing the same thing twice leaves one edit, which still
    says what was there before the first. */
export function settle(draft: Op[], ops: Op[]): Op[] {
  const out = [...draft];
  for (const op of ops) {
    const last = out.at(-1);
    if (op.op === "set_cells" && last?.op === "set_cells" && last.sheet === op.sheet) {
      const cells = new Map((last.cells as CellIn[]).map((c) => [c.cell, c]));
      for (const c of op.cells as CellIn[]) {
        const had = cells.get(c.cell);
        cells.set(c.cell, had ? { ...c, base: had.base } : c);
      }
      out[out.length - 1] = { ...last, cells: [...cells.values()] };
      continue;
    }
    const at = place(op);
    if (last && at && place(last) === at) out[out.length - 1] = { ...op, ...(last.base !== undefined && { base: last.base }), ...(op.op === "style_shape" && { style: { ...(last.style as object), ...(op.style as object) } }) };
    else out.push(op);
  }
  return out;
}

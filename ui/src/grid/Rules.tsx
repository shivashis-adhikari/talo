import { useLayoutEffect, useMemo, useRef, useState, type FormEvent } from "react";
import type { ColorRule, Paint } from "../types";
import { Button, Check, Dialog, Field, Icon, Pick, Tool } from "../ui/kit";
import type { Cells } from "./cells";
import { colName, parseRange, rangeName } from "./model";
import { useCells } from "./Sheet";

const most = 500;

/** What a filtered column has in it, to tick and untick. */
export function FilterPanel({ cells, at, onClose }: { cells: Cells; at: { c: number; x: number; y: number }; onClose: () => void }) {
  const { m } = cells;
  const box = useRef<HTMLFormElement>(null);
  const all = useMemo(() => m.choices(at.c), [m, at.c]);
  const now = m.filter?.columns.get(at.c);
  const [on, setOn] = useState(() => new Set(now ? all.filter((t) => now.some((s) => s.toLowerCase() === t.toLowerCase())) : all));
  const [search, setSearch] = useState("");
  useLayoutEffect(() => {
    const el = box.current!;
    el.showPopover();
    const size = el.getBoundingClientRect();
    el.style.left = `${Math.max(8, Math.min(at.x, innerWidth - size.width - 8))}px`;
    el.style.top = `${Math.max(8, Math.min(at.y, innerHeight - size.height - 8))}px`;
    el.querySelector("input")?.focus();
  }, [at]);
  const found = all.filter((t) => t.toLowerCase().includes(search.trim().toLowerCase()));
  const ticked = found.filter((t) => on.has(t));
  const title = m.get(m.filter!.range.r1, at.c)?.[4] || `Column ${colName(at.c)}`;
  const close = () => box.current?.hidePopover();
  const set = (list: string[], yes: boolean) => {
    const next = new Set(on);
    for (const t of list) yes ? next.add(t) : next.delete(t);
    setOn(next);
  };
  const apply = (e: FormEvent) => {
    e.preventDefault();
    // What was searched for is what is meant, as in Excel.
    const show = search.trim() ? ticked : all.filter((t) => on.has(t));
    if (!show.length) return;
    close();
    void cells.showOnly(at.c, show.length === all.length ? null : show);
  };
  const stop = (e: React.SyntheticEvent) => e.stopPropagation();
  return (
    <form ref={box} popover="auto" className="flyout filter-panel" aria-label={`Filter ${title}`} onSubmit={apply} onToggle={(e) => (e.nativeEvent as ToggleEvent).newState === "closed" && onClose()} onPointerDown={stop} onMouseDown={stop} onDoubleClick={stop} onContextMenu={stop} onKeyDown={(e) => e.key !== "Escape" && stop(e)}>
      <div className="row tight">
        <Button look="quiet" icon="sortUp" onClick={() => (close(), void cells.sort(false, at.c, m.filter!.range, true))}>
          A to Z
        </Button>
        <Button look="quiet" icon="sortDown" onClick={() => (close(), void cells.sort(true, at.c, m.filter!.range, true))}>
          Z to A
        </Button>
      </div>
      <input type="search" value={search} placeholder={`Search ${title}`} aria-label={`Search ${title}`} onChange={(e) => setSearch(e.target.value)} />
      <div className="choices" role="group" aria-label="What to show">
        {found.length > 1 && (
          <Check
            label={search.trim() ? "All that match" : "All"}
            checked={ticked.length === found.length}
            some={ticked.length > 0 && ticked.length < found.length}
            onChange={(e) => set(found, e.target.checked)}
          />
        )}
        {found.slice(0, most).map((t) => (
          <Check key={t} label={t || <em>Empty cells</em>} checked={on.has(t)} onChange={(e) => set([t], e.target.checked)} />
        ))}
        {!found.length && <p className="hint">Nothing here matches that.</p>}
        {found.length > most && <p className="hint">The first {most} of {found.length.toLocaleString()} are listed. Search to find the others.</p>}
      </div>
      <footer>
        <Button look="quiet" disabled={!m.filter?.columns.has(at.c)} onClick={() => (close(), void cells.showOnly(at.c, null))}>
          Clear
        </Button>
        <Button look="primary" type="submit" disabled={!ticked.length}>
          Show
        </Button>
      </footer>
    </form>
  );
}

export function ListDialog({ cells, onClose }: { cells: Cells; onClose: () => void }) {
  const [old] = useState(() => cells.listAt(cells.sel.at));
  const [range, setRange] = useState(() => old?.ranges.join(" ") ?? rangeName(cells.range));
  const [kind, setKind] = useState<"here" | "cells">(old?.from ? "cells" : "here");
  const [words, setWords] = useState(old && !old.from ? old.options.join("\n") : "");
  const [from, setFrom] = useState(old?.from?.replaceAll("$", "") ?? "");
  const [strict, setStrict] = useState(old?.strict ?? true);
  const ranges = range.trim().split(/\s+/);
  const ok = ranges.every(parseRange);
  const send = async (more: { options?: string[]; from?: string }) => {
    if (await cells.put(ranges.map((r) => ({ op: "set_list", sheet: cells.name, range: r, open: !strict, ...more })), { keep: true })) onClose();
  };
  return (
    <Dialog title="Drop-down list" onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (ok) void send(kind === "here" ? { options: words.split("\n") } : { from });
        }}
      >
        <div className="body">
          <Field label="Cells that get the list" value={range} spellCheck={false} error={ok ? undefined : "Write a range such as B2:B20."} onChange={(e) => setRange(e.target.value)} />
          <div className="field">
            <span className="label">Choices</span>
            <Pick label="Choices" value={kind} options={[["here", "Written here"], ["cells", "Taken from cells"]]} onChange={setKind} />
          </div>
          {kind === "here" ? (
            <div className="field">
              <label htmlFor="choices">One on each line</label>
              <textarea id="choices" rows={5} required value={words} onChange={(e) => setWords(e.target.value)} />
            </div>
          ) : (
            <Field label="Cells with the choices" required value={from} spellCheck={false} placeholder="Lists!A2:A20" hint="New words in those cells turn up in the list by themselves." onChange={(e) => setFrom(e.target.value)} />
          )}
          <Check label="Only allow what is in the list" checked={strict} onChange={(e) => setStrict(e.target.checked)} />
        </div>
        <footer>
          {old && (
            <Button className="start" onClick={() => void send({})}>
              Remove list
            </Button>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit">
            {old ? "Save" : "Add list"}
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

const kinds: [string, string, string?][] = [
  ["greater", "Greater than"],
  ["less", "Less than"],
  ["between", "Between"],
  ["equal", "Equal to"],
  ["contains", "Contains the text"],
  ["starts", "Starts with"],
  ["empty", "Empty"],
  ["filled", "Not empty"],
  ["duplicate", "Appears more than once"],
  ["unique", "Appears only once"],
  ["top", "Among the highest"],
  ["bottom", "Among the lowest"],
  ["above_average", "Above average"],
  ["below_average", "Below average"],
  ["error", "Has an error"],
  ["formula", "A formula is true"],
  ["scale", "Colour scale"],
  ["bars", "Bars"],
];
const looks: { name: string; look: Paint }[] = [
  { name: "Red", look: { fill: "FFC7CE", color: "9C0006" } },
  { name: "Yellow", look: { fill: "FFEB9C", color: "7F5200" } },
  { name: "Green", look: { fill: "C6EFCE", color: "006100" } },
  { name: "Blue", look: { fill: "DCE8FC", color: "174682" } },
  { name: "Bold", look: { bold: true } },
];
const scales = [
  ["F8A5A0", "FCE9A9", "9BD3AE"],
  ["9BD3AE", "FCE9A9", "F8A5A0"],
  ["FFFFFF", "7CC2A0"],
  ["FFFFFF", "7FAEF0"],
  ["FFFFFF", "F39A92"],
];
const bars = ["7FB8A4", "8FB4EC", "F2B873", "EE9A94", "B9A0DB"];
const example: Record<string, string> = { greater: "100", less: "0", between: "10", equal: "Done", contains: "late", starts: "A", top: "10", bottom: "10", formula: '=$C2="Open"' };

const spread = (c: string[]) => ({ background: `linear-gradient(to right, ${c.map((x) => `#${x}`).join(", ")})` });
const worn = (p: Paint) => ({ background: p.fill ? `#${p.fill}` : "#fff", color: p.color ? `#${p.color}` : "#14181d", fontWeight: p.bold ? 700 : 400, fontStyle: p.italic ? "italic" : undefined, textDecoration: p.strike ? "line-through" : p.underline ? "underline" : undefined });
function inWords(r: ColorRule): string {
  const [a, b] = r.values;
  if (!r.when) return r.look.icon ? "Icons" : "A rule made in another app";
  const own: Record<string, string> = { between: `Between ${a} and ${b}`, not_between: `Not between ${a} and ${b}`, not_equal: `Not equal to ${a}`, at_least: `${a} or more`, at_most: `${a} or less`, not_contains: `Doesn’t contain “${a}”`, ends: `Ends with “${a}”`, contains: `Contains “${a}”`, starts: `Starts with “${a}”`, top: `Highest ${a}`, bottom: `Lowest ${a}`, formula: a };
  return own[r.when] ?? `${kinds.find((k) => k[0] === r.when)?.[1] ?? r.when}${a ? ` ${a}` : ""}`;
}

export function RulesDialog({ cells, onClose }: { cells: Cells; onClose: () => void }) {
  useCells(cells);
  const { rules } = cells.view.sheet.view;
  const [range, setRange] = useState(() => rangeName(cells.block));
  const [when, setWhen] = useState("greater");
  const [a, setA] = useState("");
  const [b, setB] = useState("");
  const [pick, setPick] = useState(0);
  const ok = !!parseRange(range);
  const value = !["empty", "filled", "error", "duplicate", "unique", "above_average", "below_average", "scale", "bars"].includes(when);
  const samples = when === "scale" ? scales.map((c, i) => ({ name: `Colours ${i + 1}`, style: spread(c) })) : when === "bars" ? bars.map((c, i) => ({ name: `Colour ${i + 1}`, style: { background: `linear-gradient(to right, #${c} 65%, #fff 0)` } })) : looks.map((l) => ({ name: l.name, style: worn(l.look) }));
  const look = when === "scale" ? { colors: scales[pick] } : when === "bars" ? { colors: [bars[pick]] } : looks[pick].look;
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!ok) return;
    void cells.put([{ op: "add_rule", sheet: cells.name, range: range.trim(), rule: { when, values: value ? [a, ...(when === "between" ? [b] : [])] : [], ...look } }], { keep: true });
  };
  return (
    <Dialog title="Colour rules" onClose={onClose} wide>
      <form onSubmit={add}>
        <div className="body rules">
          {rules.length > 0 && (
            <ul>
              {rules.map((r) => (
                <li key={r.id}>
                  <span className="sample" style={r.when === "scale" ? spread(r.colors ?? []) : r.when === "bars" ? { background: `linear-gradient(to right, #${r.colors?.[0]} 65%, #fff 0)` } : worn(r.look)}>
                    {r.colors?.length ? "" : "Aa"}
                  </span>
                  <span className="what">
                    {inWords(r)}
                    <small>{r.ranges.join(", ")}</small>
                  </span>
                  <Tool icon="bin" label={`Delete “${inWords(r)}”`} onClick={() => void cells.put([{ op: "delete_rules", sheet: cells.name, rule: r.id }], { keep: true })} />
                </li>
              ))}
            </ul>
          )}
          <h3>New rule</h3>
          <Field label="Cells" value={range} spellCheck={false} error={ok ? undefined : "Write a range such as B2:B20."} onChange={(e) => setRange(e.target.value)} />
          <div className="field">
            <span className="label">Colour a cell when it is</span>
            <Pick label="Colour a cell when it is" value={when} options={kinds.map(([k, l]) => [k, l])} onChange={(k) => (setWhen(k), setPick(0))} />
          </div>
          {value && (
            <div className="pair">
              <Field label={when === "between" ? "From" : when === "top" || when === "bottom" ? "How many, or a share such as 10%" : when === "formula" ? "Formula for the first cell" : "Value"} required value={a} placeholder={example[when]} spellCheck={false} onChange={(e) => setA(e.target.value)} />
              {when === "between" && <Field label="To" required value={b} placeholder="20" spellCheck={false} onChange={(e) => setB(e.target.value)} />}
            </div>
          )}
          <div className="field">
            <span className="label">Look</span>
            <div className="samples" role="radiogroup" aria-label="Look">
              {samples.map((s, i) => (
                <button key={s.name} type="button" role="radio" aria-checked={pick === i} aria-label={s.name} className="sample" style={s.style} onClick={() => setPick(i)}>
                  {when === "scale" || when === "bars" ? "" : s.name}
                  {pick === i && <Icon name="check" size={16} />}
                </button>
              ))}
            </div>
          </div>
        </div>
        <footer>
          <Button onClick={onClose}>Close</Button>
          <Button look="primary" type="submit">
            Add rule
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

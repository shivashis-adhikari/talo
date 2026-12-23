import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Drop, Icon, say, useClose } from "../ui/kit";
import type { Cells } from "./cells";
import { completions, functions, insideCall } from "./functions";
import { cellName, rangeName } from "./model";
import { useCells } from "./Sheet";

/** The address of the selection, and the formula or text in the selected cell. */
export function FormulaBar({ cells }: { cells: Cells }) {
  useCells(cells);
  const { edit, locked, m, sel } = cells;
  const ref = useRef<HTMLTextAreaElement>(null);
  const value = edit ? edit.text : m.input(sel.at.r, sel.at.c);
  useLayoutEffect(() => {
    cells.inputs.bar = ref.current;
  }, [cells]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "";
    el.style.height = `${Math.min(140, Math.max(28, el.scrollHeight))}px`;
    if (edit && cells.want !== null && document.activeElement === el) {
      el.setSelectionRange(cells.want, cells.want);
      cells.want = null;
    }
  });
  return (
    <div className="formula">
      <NameBox cells={cells} />
      <Drop panel="flyout" trigger={(open) => <button type="button" className="tool" aria-label="Insert a function" data-tip="Insert a function" aria-expanded={open} disabled={locked} onMouseDown={(e) => e.preventDefault()}><Icon name="formula" /></button>}>
        <FunctionList cells={cells} />
      </Drop>
      <textarea
        ref={ref}
        rows={1}
        value={value}
        readOnly={locked}
        spellCheck={false}
        autoComplete="off"
        aria-label="Cell contents"
        onFocus={() => {
          if (edit) cells.edit = { ...edit, by: "bar", quick: false };
          else cells.begin("bar");
          cells.changed();
        }}
        onChange={(e) => cells.typed(e.target.value, e.target.selectionStart, "bar")}
        onSelect={(e) => cells.moved(e.currentTarget.selectionStart)}
        onKeyDown={(e) => cells.key(e, "bar")}
      />
      {edit && <Hints cells={cells} />}
    </div>
  );
}

function NameBox({ cells }: { cells: Cells }) {
  const [text, setText] = useState<string | null>(null);
  const r = cells.range;
  const now = cells.chart ? "Chart" : cells.edit ? cellName(cells.edit.r, cells.edit.c) : rangeName(r);
  return (
    <input
      className="name-box"
      aria-label="Go to a cell"
      data-tip="Go to a cell"
      value={text ?? now}
      spellCheck={false}
      onFocus={(e) => {
        setText(now);
        const el = e.currentTarget;
        el.select();
        // The click that got here puts the cursor in the text, so it is selected once more.
        requestAnimationFrame(() => el.value === now && el.select());
      }}
      onBlur={() => setText(null)}
      onChange={(e) => setText(e.target.value)}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") cells.focus();
        if (e.key !== "Enter") return;
        e.preventDefault();
        const to = text ?? "";
        setText(null);
        void cells.go(to).then((ok) => {
          if (!ok) say(`There is no cell “${to}”. Type an address such as B12 or A1:D20.`);
          cells.focus();
        });
      }}
    />
  );
}

function FunctionList({ cells }: { cells: Cells }) {
  const [q, setQ] = useState("");
  const close = useClose();
  const find = q.trim().toLowerCase();
  const list = functions.filter(([n, , what]) => !find || n.toLowerCase().includes(find) || what.toLowerCase().includes(find));
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => ref.current?.focus(), []);
  const pick = (n: string) => {
    close();
    cells.insertFunction(n);
  };
  return (
    <div className="function-list">
      <input ref={ref} value={q} placeholder="Search functions, such as “average”" aria-label="Search functions" onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => (e.stopPropagation(), e.key === "Enter" && list[0] && pick(list[0][0]), e.key === "Escape" && close())} />
      <div>
        {list.map(([n, , what]) => (
          <button key={n} type="button" onClick={() => pick(n)}>
            <b>{n}</b>
            <span>{what}</span>
          </button>
        ))}
        {!list.length && <p className="hint pad">No function matches. If you know its name, type it into the cell.</p>}
      </div>
    </div>
  );
}

/** Completions while typing a function name, and what a function expects once inside its brackets. */
function Hints({ cells }: { cells: Cells }) {
  const edit = cells.edit!;
  const box = useRef<HTMLDivElement>(null);
  const found = cells.quiet ? null : completions(edit.text, cells.caret);
  const call = found ? null : insideCall(edit.text, cells.caret);
  useLayoutEffect(() => {
    const el = box.current;
    const at = (edit.by === "bar" ? cells.inputs.bar : cells.inputs.cell)?.getBoundingClientRect();
    if (!el || !at) return;
    const size = el.getBoundingClientRect();
    el.style.left = `${Math.max(8, Math.min(at.left, innerWidth - size.width - 8))}px`;
    el.style.top = `${at.bottom + 4 + size.height > innerHeight - 40 && at.top - size.height > 90 ? at.top - size.height - 4 : at.bottom + 4}px`;
  });
  if (!found && !call) return null;
  if (call) {
    const parts = call.f[1].split(", ").filter(Boolean);
    // The last value repeats when a function takes any number of them.
    const at = parts.includes("…") ? Math.min(call.at, parts.length - 1) : call.at;
    return (
      <div ref={box} className="hints call">
        <code>
          {call.f[0]}(
          {parts.map((p, i) => (
            <span key={i}>
              {i > 0 && ", "}
              {i === at ? <b>{p}</b> : p}
            </span>
          ))}
          )
        </code>
        <small>{call.f[2]}</small>
      </div>
    );
  }
  return (
    <div ref={box} className="hints" role="listbox" aria-label="Functions">
      {found!.list.map(([n, , what], i) => (
        <button key={n} type="button" role="option" aria-selected={i === cells.choice} onMouseDown={(e) => e.preventDefault()} onClick={() => cells.complete(n)}>
          <b>{n}</b>
          <span>{what}</span>
        </button>
      ))}
    </div>
  );
}

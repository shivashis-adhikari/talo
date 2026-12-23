import { useEffect, useMemo, useRef, useState } from "react";
import { app, ask, useAsk } from "../api";
import { Frame, Opening, useDesk } from "../editor/Frame";
import { OpenFile, useOpenFile } from "../editor/file";
import { Choice, ColorTool, FindBar, FontPick, keepFocus, SizePick, useZoom, Zoom } from "../editor/parts";
import { paste } from "../editor/menus";
import type { BookView, Numbers, Tab } from "../types";
import { Button, Check, Dialog, Drop, Field, Items, Pick, PointMenu, say, sayWrong, Tool, type Item } from "../ui/kit";
import { count, keys } from "../words";
import { FormulaBar } from "./Bar";
import { Cells, take, type Format } from "./cells";
import { cellName, colName, decimals, MAX_COL, parseCell, type Range, rangeName, single } from "./model";
import { key, widthNeeded, type Mark } from "./paint";
import { PrintSheet } from "./Print";
import { ListDialog, RulesDialog } from "./Rules";
import { Sheet, useCells } from "./Sheet";

export function Grid({ id }: { id: string }) {
  const [file] = useState(() => new OpenFile<BookView>(id, take));
  useOpenFile(file);
  return file.ready ? <Editor file={file} /> : <Opening error={file.failed} />;
}

const region = (() => {
  try {
    return new Intl.Locale(navigator.language).maximize().region ?? "US";
  } catch {
    return "US";
  }
})();
const euro = "AT BE CY DE EE ES FI FR GR HR IE IT LT LU LV MT NL PT SI SK".split(" ");
const money: Record<string, string> = { US: '"$"#,##0.00', GB: '"£"#,##0.00', IN: '"₹"#,##0.00', JP: '"¥"#,##0', CN: '"¥"#,##0.00', SE: '#,##0.00 "kr"', NO: '"kr" #,##0.00', DK: '#,##0.00 "kr"', CH: '"CHF" #,##0.00' };
const currency = money[region] ?? (euro.includes(region) ? '#,##0.00 "€"' : money.US);
const formats: { label: string; code: string; hint: string }[] = [
  { label: "Automatic", code: "General", hint: "As it was typed" },
  { label: "Number", code: "#,##0.00", hint: "1,234.50" },
  { label: "Currency", code: currency, hint: "With two decimals" },
  { label: "Percent", code: "0.0%", hint: "12.5%" },
  { label: "Scientific", code: "0.00E+00", hint: "1.23E+03" },
  { label: "Date", code: region === "US" ? "mmm d, yyyy" : "d mmm yyyy", hint: region === "US" ? "Mar 5, 2026" : "5 Mar 2026" },
  { label: "Short date", code: "yyyy-mm-dd", hint: "2026-03-05" },
  { label: "Time", code: "h:mm AM/PM", hint: "2:30 PM" },
  { label: "Duration", code: "[h]:mm", hint: "26:15" },
  { label: "Text", code: "@", hint: "Nothing is worked out" },
];
const formatName = (code: string) => formats.find((f) => f.code === code)?.label ?? (/[ymdhs]/i.test(code.replace(/"[^"]*"|\[[^\]]*\]/g, "")) ? "Date or time" : code.includes("%") ? "Percent" : /[$£€¥₹]/.test(code) ? "Currency" : /[0#]/.test(code) ? "Number" : "Own format");
const charts = [
  { label: "Columns", kind: "column", icon: "column" },
  { label: "Bars", kind: "bar", icon: "bar" },
  { label: "Lines", kind: "line", icon: "lineChart" },
  { label: "Areas", kind: "area", icon: "areaChart" },
  { label: "Pie", kind: "pie", icon: "pie" },
] as const;

type Asking = "sort" | "format" | "rules" | "list" | null;

function Editor({ file }: { file: OpenFile<BookView> }) {
  const desk = useDesk(file.id);
  const [cells] = useState(() => new Cells(file));
  cells.desk = desk;
  useCells(cells);
  const [zoom, setZoom] = useZoom("grid");
  const [asking, setAsking] = useState<Asking>(null);
  const [finding, setFinding] = useState(false);
  const [printing, setPrinting] = useState<BookView | null>(null);
  const { view, m, locked, name, range } = cells;
  const v = view.sheet.view;
  const l = cells.look;
  const [fr, fc] = v.freeze;
  // Another window can take the open sheet away. The library then shows the first one.
  if (file.idle && !desk.version && file.sheet !== file.view.sheet.index) file.sheet = file.view.sheet.index;

  const numbers = useAsk<Numbers>("numbers", { file: file.id }, ["links"]);
  const marks = useMemo(() => {
    const out = new Map<string, Mark>();
    if (locked) return out;
    const put = (target: string, mark: Mark) => {
      const cut = target.lastIndexOf("!");
      if (cut < 0 || target.slice(0, cut) !== name) return;
      const at = parseCell(target.slice(cut + 1));
      if (at) out.set(key(at.r, at.c), { ...out.get(key(at.r, at.c)), ...mark });
    };
    for (const n of numbers.data?.links ?? []) if (n.source?.id === file.id && n.cell) put(`${n.sheet}!${n.cell}`, { linked: true });
    for (const c of desk.comments.data ?? []) if (!c.parent && !c.resolved) put(c.target, { comment: true });
    for (const s of desk.suggestions) for (const i of s.items) if (i.state === "open") for (const d of i.diff) put(d.target, { suggested: true, focus: desk.focus === s.id });
    for (const d of file.mode === "suggest" ? file.draftChanges : []) put(d.target, { suggested: true });
    for (const c of v.unsolved) put(`${name}!${c}`, { unsolved: true });
    return out;
  }, [name, locked, numbers.data, desk.comments.data, desk.suggestions, desk.focus, file.draftChanges, file.mode, file.id, v.unsolved]);

  const off = locked;
  const inMerge = m.merges.some((x) => x.r1 >= range.r1 && x.r2 <= range.r2 && x.c1 >= range.c1 && x.c2 <= range.c2);
  const rowsN = range.r2 - range.r1 + 1;
  const seenN = m.seen(range).reduce((n, r) => n + r.r2 - r.r1 + 1, 0);
  const colsN = range.c2 - range.c1 + 1;
  const fit = () => void cells.fitColumns(range.c1, Math.min(range.c2, Math.max(range.c1, m.used.c)), (c) => widthNeeded(m, view.looks, c));
  const hidden = cells.hidden();
  const toggle = (k: "bold" | "italic" | "underline" | "strike" | "wrap") => () => void cells.format({ [k]: !l[k] });
  const align = (a: string) => () => void cells.format({ align: l.align === a ? "" : a });

  const text: Item[] = [
    { label: "Bold", icon: "bold", shortcut: "mod+b", off, run: toggle("bold") },
    { label: "Italic", icon: "italic", shortcut: "mod+i", off, run: toggle("italic") },
    { label: "Underline", icon: "underline", shortcut: "mod+u", off, run: toggle("underline") },
    { label: "Strikethrough", icon: "strike", shortcut: "mod+shift+x", off, run: toggle("strike") },
  ];
  const alignment: Item[] = [
    { label: "Align Left", icon: "alignLeft", shortcut: "mod+shift+l", on: l.align === "left", off, run: align("left") },
    { label: "Align Centre", icon: "alignCenter", shortcut: "mod+shift+e", on: l.align === "center", off, run: align("center") },
    { label: "Align Right", icon: "alignRight", shortcut: "mod+shift+r", on: l.align === "right", off, run: align("right") },
    "line",
    { label: "Top", icon: "alignTop", on: l.valign === "top", off, run: () => void cells.format({ valign: "top" }) },
    { label: "Middle", icon: "alignMiddle", on: l.valign === "middle", off, run: () => void cells.format({ valign: "middle" }) },
    { label: "Bottom", icon: "alignBottom", on: !l.valign || l.valign === "bottom", off, run: () => void cells.format({ valign: "bottom" }) },
  ];
  const borders: Item[] = [
    { label: "All Borders", icon: "borders", off, run: () => void cells.format({ border: "all" }) },
    { label: "Outside Borders", icon: "borderOutside", off, run: () => void cells.format({ border: "outside" }) },
    { label: "Top Border", icon: "borderTop", off, run: () => void cells.format({ border: "top" }) },
    { label: "Bottom Border", icon: "borderBottom", off, run: () => void cells.format({ border: "bottom" }) },
    { label: "No Borders", icon: "borderNone", off, run: () => void cells.format({ border: "none" }) },
  ];
  const numberItems: Item[] = [
    ...formats.map((f): Item => ({ label: f.label, hint: f.hint, on: l.format === f.code, off, run: () => void cells.format({ number_format: f.code }) })),
    "line",
    { label: "Own Format…", off, run: () => setAsking("format") },
  ];
  const chartItems: Item[] = charts.map((c): Item => ({ label: c.label, icon: c.icon, off, run: () => void cells.addChart(c.kind) }));
  const insertLines: Item[] = [
    { label: rowsN > 1 && !cells.columns ? `${rowsN} Rows Above` : "Row Above", icon: "insertRow", off: off || cells.columns, run: () => void cells.lines("rows", "insert") },
    { label: rowsN > 1 && !cells.columns ? `${rowsN} Rows Below` : "Row Below", off: off || cells.columns, run: () => void cells.lines("rows", "insert", true) },
    { label: colsN > 1 && !cells.rows ? `${colsN} Columns Left` : "Column Left", icon: "insertColumn", off: off || cells.rows, run: () => void cells.lines("columns", "insert") },
    { label: colsN > 1 && !cells.rows ? `${colsN} Columns Right` : "Column Right", off: off || cells.rows, run: () => void cells.lines("columns", "insert", true) },
  ];
  const deleteLines: Item[] = [
    { label: seenN > 1 && !cells.columns ? `Delete ${seenN} Rows` : "Delete Row", icon: "deleteRow", off: off || cells.columns, run: () => void cells.lines("rows", "delete") },
    { label: colsN > 1 && !cells.rows ? `Delete ${colsN} Columns` : "Delete Column", icon: "deleteColumn", off: off || cells.rows, run: () => void cells.lines("columns", "delete") },
  ];
  const pasting: Item[] = [
    { label: "Paste Values Only", shortcut: "mod+shift+v", off: off || !cells.copied, run: () => void cells.pasteOwn("values") },
    { label: "Paste Formatting Only", shortcut: "mod+alt+v", off: off || !cells.copied, run: () => void cells.pasteOwn("formats") },
  ];
  const clearing: Item[] = [
    { label: "Clear Contents", off, run: () => void cells.clear() },
    { label: "Clear Formatting", icon: "clearFormat", shortcut: "mod+\\", off, run: () => void cells.format({ clear: true }) },
  ];
  const lines: Item[] = [
    { label: "Fit Columns to Text", icon: "fit", off, run: fit },
    { label: colsN > 1 ? "Hide Columns" : "Hide Column", icon: "hide", off: off || cells.rows, run: () => void cells.hide("columns") },
    { label: rowsN > 1 ? "Hide Rows" : "Hide Row", off: off || cells.columns, run: () => void cells.hide("rows") },
    { label: "Show Hidden", icon: "eye", off: off || !hidden.length, run: () => void cells.put(hidden, { keep: true }) },
  ];
  const filtering: Item[] = [
    { label: "Filter", icon: "filter", on: !!m.filter, off, run: () => void cells.filter() },
    { label: "Show All Rows Again", icon: "filterOff", off: off || !m.filter?.columns.size, run: () => void cells.put([...m.filter!.columns.keys()].map((c) => ({ op: "filter_column", sheet: name, column: colName(c), show: null })), { keep: true }) },
  ];
  const menus = [
    { label: "Insert", items: [...insertLines, "line", ...charts.map((c): Item => ({ label: `${c.label.replace(/s$/, "")} Chart`, icon: c.icon, off, run: () => void cells.addChart(c.kind) })), "line", { label: "Sum", icon: "sum", shortcut: "alt+=", off, run: () => void cells.sum() }, { label: "Today’s Date", icon: "clock", shortcut: "mod+;", off, run: () => void cells.setHere(new Date().toLocaleDateString("sv-SE")) }, { label: "New Sheet", icon: "sheet", shortcut: "shift+F11", off, run: () => void addSheet(cells) }] as Item[] },
    { label: "Format", items: [...text, "line", { label: "Merge Cells", icon: "merge", on: inMerge, off: off || (single(range) && !inMerge), run: () => void cells.merge() }, { label: "Wrap Text", icon: "wrap", on: !!l.wrap, off, run: toggle("wrap") }, ...alignment.slice(0, 3), "line", ...lines, "line", { label: "Colour Rules…", icon: "rules", off, run: () => setAsking("rules") }, { label: "Own Number Format…", icon: "number", off, run: () => setAsking("format") }, clearing[1]] as Item[] },
    {
      label: "Data",
      items: [
        { label: "Sort A to Z", icon: "sortUp", off, run: () => void cells.sort(false) },
        { label: "Sort Z to A", icon: "sortDown", off, run: () => void cells.sort(true) },
        { label: "Sort…", off, run: () => setAsking("sort") },
        "line",
        ...filtering,
        { label: "Drop-Down List…", icon: "choices", off, run: () => setAsking("list") },
        "line",
        { label: "Fill Down", icon: "down", shortcut: "mod+d", off, run: () => void cells.repeat(true) },
        { label: "Fill Right", icon: "right", shortcut: "mod+r", off, run: () => void cells.repeat(false) },
        "line",
        ...deleteLines,
      ] as Item[],
    },
  ];
  const viewItems: Item[] = [
    { label: "Freeze Top Row", icon: "freeze", on: fr === 1 && !fc, off, run: () => void cells.freeze(fr === 1 && !fc ? 0 : 1, 0) },
    { label: "Freeze First Column", on: fc === 1 && !fr, off, run: () => void cells.freeze(0, fc === 1 && !fr ? 0 : 1) },
    { label: "Freeze up to Here", hint: `Keeps what is above and left of ${cellName(range.r1, range.c1)} in view`, off: off || (range.r1 === 1 && range.c1 === 1), run: () => void cells.freeze(range.r1 - 1, range.c1 - 1) },
    { label: "Unfreeze", off: off || (!fr && !fc), run: () => void cells.freeze(0, 0) },
    "line",
    { label: "Zoom In", icon: "zoom", shortcut: "mod+=", run: () => setZoom(Math.min(300, zoom + 10)) },
    { label: "Zoom Out", shortcut: "mod+-", run: () => setZoom(zoom - 10) },
    { label: "Actual Size", shortcut: "mod+0", run: () => setZoom(100) },
  ];
  const context = (): Item[] => {
    const at = cells.sel.at;
    const mark = marks.get(key(at.r, at.c));
    return [
      { label: "Cut", icon: "cut", shortcut: "mod+x", off, run: () => cells.copy(null, true) },
      { label: "Copy", icon: "copy", shortcut: "mod+c", run: () => cells.copy(null, false) },
      { label: "Paste", icon: "paste", shortcut: "mod+v", off, run: () => void (cells.copied ? cells.pasteOwn() : paste()) },
      ...pasting.filter(() => !!cells.copied),
      "line",
      ...(cells.columns ? insertLines.slice(2) : cells.rows ? insertLines.slice(0, 2) : [insertLines[0], insertLines[2]]).map((x): Item => (typeof x === "object" && x ? { ...x, label: `Insert ${x.label}` } : x)),
      ...(cells.columns ? [deleteLines[1]] : cells.rows ? [deleteLines[0]] : deleteLines),
      clearing[0],
      "line",
      ...(cells.columns ? [lines[0], lines[1]] : cells.rows ? [lines[2]] : [{ label: "Sort A to Z", icon: "sortUp", off, run: () => void cells.sort(false) } as Item, { label: "Sort Z to A", icon: "sortDown", off, run: () => void cells.sort(true) } as Item]),
      hidden.length > 0 && lines[3],
      "line",
      { label: "Comment", icon: "addComment", off, run: () => desk.write(cells.spot()) },
      mark?.linked && { label: "Where This Number Is Used", icon: "link", run: () => desk.show("numbers") },
      mark?.suggested && { label: "Show Suggestions", icon: "changes", run: () => desk.show("suggestions") },
    ];
  };

  const print = () => {
    if (!m.used.r && !v.charts.length) return say("This sheet is empty, so there is nothing to print.");
    setPrinting(view);
  };
  useEffect(() => {
    if (!printing) return;
    const done = () => setPrinting(null);
    addEventListener("afterprint", done);
    // Two frames, so that the table is laid out before the print dialog reads it.
    requestAnimationFrame(() => requestAnimationFrame(() => void app("print", { size: null, wide: false }).catch((e) => (sayWrong(e), done()))));
    return () => removeEventListener("afterprint", done);
  }, [printing]);

  return (
    <Frame
      file={file}
      desk={desk}
      menus={menus}
      edit={[...pasting, "line", ...clearing]}
      view={viewItems}
      go={(t) => void cells.go(t).then((ok) => !ok && say("That cell isn’t there any more."))}
      spot={() => cells.spot()}
      find={locked ? undefined : () => setFinding(true)}
      print={print}
      exports={[
        { label: "Excel Workbook", format: "", ending: "xlsx", hint: "A copy, wherever you like" },
        { label: "CSV", format: "csv", ending: "csv", hint: "Only this sheet, without formatting" },
      ]}
      shortcuts={[
        ["Edit the cell", "F2"],
        ["New line in a cell", "alt+enter"],
        ["Fill the whole selection with what you type", "mod+enter"],
        ["Fix a reference while typing a formula", "F4"],
        ["Jump to the end of the data", `${keys("mod")} and an arrow`],
        ["Select a column", "ctrl and Space"],
        ["Select a row", "shift and Space"],
        ["Choose from a list or a filter", `${keys("alt")} and the down arrow`],
      ]}
      toolbar={
        <>
          <Tool icon="undo" label="Undo" shortcut="mod+z" disabled={!file.undoable} onClick={() => void file.undo()} {...keepFocus} />
          <Tool icon="redo" label="Redo" shortcut="mod+shift+z" disabled={!file.redoable} onClick={() => void file.redo()} {...keepFocus} />
          <i />
          <Choice label="Number format" value={formatName(l.format)} width={112}>
            <Items items={numberItems} />
          </Choice>
          <Tool icon="currency" label="Currency" on={l.format === currency} onClick={() => void cells.format({ number_format: currency })} {...keepFocus} />
          <Tool icon="percent" label="Percent" on={l.format.includes("%")} onClick={() => void cells.format({ number_format: l.format.includes("%") ? "General" : "0%" })} {...keepFocus} />
          <Tool icon="lessDecimals" label="Fewer decimals" onClick={() => void cells.format({ number_format: decimals(l.format, -1) })} {...keepFocus} />
          <Tool icon="moreDecimals" label="More decimals" onClick={() => void cells.format({ number_format: decimals(l.format, 1) })} {...keepFocus} />
          <i />
          <FontPick value={l.font} onPick={(font) => void cells.format({ font })} />
          <SizePick value={l.size} onPick={(size) => void cells.format({ size })} />
          <i />
          {(["bold", "italic", "underline", "strike"] as const).map((k, n) => (
            <Tool key={k} icon={k} label={["Bold", "Italic", "Underline", "Strikethrough"][n]} shortcut={["mod+b", "mod+i", "mod+u", "mod+shift+x"][n]} on={!!l[k]} onClick={toggle(k)} {...keepFocus} />
          ))}
          <ColorTool icon="textColor" label="Text colour" none="Automatic" value={l.color} onPick={(h) => void cells.format({ color: h ?? "" })} />
          <ColorTool icon="fill" label="Fill colour" none="No fill" value={l.fill} onPick={(h) => void cells.format({ fill: h ?? "" })} />
          <Drop trigger={(open) => <Tool icon="borders" label="Borders" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
            <Items items={borders} />
          </Drop>
          <i />
          <Drop trigger={(open) => <Tool icon={l.align === "center" ? "alignCenter" : l.align === "right" ? "alignRight" : "alignLeft"} label="Alignment" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
            <Items items={alignment} />
          </Drop>
          <Tool icon="wrap" label="Wrap text" on={!!l.wrap} onClick={toggle("wrap")} {...keepFocus} />
          <Tool icon="merge" label="Merge cells" on={inMerge} disabled={single(range) && !inMerge} onClick={() => void cells.merge()} {...keepFocus} />
          <i />
          <Tool icon="sum" label="Sum" shortcut="alt+=" onClick={() => void cells.sum()} {...keepFocus} />
          <Drop trigger={(open) => <Tool icon="chart" label="Chart" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
            <Items items={chartItems} />
          </Drop>
          <Drop trigger={(open) => <Tool icon="sortUp" label="Sort" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
            <Items items={menus[2].items.slice(0, 3)} />
          </Drop>
          <Tool icon="filter" label="Filter" on={!!m.filter} onClick={() => void cells.filter()} {...keepFocus} />
        </>
      }
      status={
        <>
          <Tabs cells={cells} />
          <span className="space" />
          {!!m.filter?.hidden.length && <span className="totals">{count(m.filter.range.r2 - m.filter.range.r1 - m.filter.hidden.length, "row")} of {(m.filter.range.r2 - m.filter.range.r1).toLocaleString()} shown</span>}
          {v.unsolved.length > 0 && !locked && (
            <button type="button" className="care" data-tip="Their last saved results are shown" onClick={() => void cells.go(`${name}!${v.unsolved[0]}`)}>
              {count(v.unsolved.length, "formula")} can’t be worked out here
            </button>
          )}
          <Totals cells={cells} />
          <Zoom value={zoom} onPick={(n) => setZoom(Math.min(300, n))} />
        </>
      }
    >
      <div className="book">
        <FormulaBar cells={cells} />
        <Sheet cells={cells} zoom={zoom} marks={marks} menu={context} />
      </div>
      <span className="unseen" role="status" aria-live="polite">{cells.edit ? "" : cells.describe()}</span>
      {finding && !locked && <Find cells={cells} onClose={() => (setFinding(false), cells.focus())} />}
      {printing && <PrintSheet m={m} looks={view.looks} file={file} />}
      {asking === "rules" && <RulesDialog cells={cells} onClose={() => setAsking(null)} />}
      {asking === "list" && <ListDialog cells={cells} onClose={() => setAsking(null)} />}
      {asking === "sort" && <SortDialog cells={cells} onClose={() => setAsking(null)} />}
      {asking === "format" && <FormatDialog first={l.format} onSave={(f) => void cells.format(f)} onClose={() => setAsking(null)} />}
    </Frame>
  );
}

const newName = (tabs: Tab[]) => {
  const taken = new Set(tabs.map((t) => t.name.toLowerCase()));
  let n = tabs.length + 1;
  while (taken.has(`sheet${n}`)) n++;
  return `Sheet${n}`;
};
async function addSheet(cells: Cells) {
  const name = newName(cells.view.tabs);
  await cells.put([{ op: "add_sheet", name }]);
  const i = cells.view.tabs.findIndex((t) => t.name === name);
  if (i >= 0) await cells.openSheet(i);
}

function Tabs({ cells }: { cells: Cells }) {
  useCells(cells);
  const { tabs, sheet } = cells.view;
  const [naming, setNaming] = useState<number | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; i: number } | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const held = useRef<number | null>(null);
  const shown = tabs.flatMap((t, i) => (t.hidden ? [] : [i]));
  const { locked } = cells;
  const strip = useRef<HTMLDivElement>(null);
  useEffect(() => void strip.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest", inline: "nearest" }), [sheet.index]);
  const move = async (i: number, to: number) => {
    const { name } = tabs[i];
    await cells.put([{ op: "move_sheet", sheet: name, to }]);
    await cells.openSheet(cells.view.tabs.findIndex((t) => t.name === name));
  };
  /** What is being typed in a cell goes first, because it belongs to the sheet's old name. */
  const rename = (i: number) => {
    if (!locked) void cells.settle().then(() => cells.openSheet(i)).then(() => setNaming(i)).catch(sayWrong);
  };
  const remove = async (i: number) => {
    const { name } = tabs[i];
    const before = cells.file.revision;
    await cells.put([{ op: "delete_sheet", sheet: name }]);
    if (cells.file.mode === "edit" && cells.file.revision !== before) say(`“${name}” was deleted.`, { action: { label: "Undo", run: () => void cells.file.undo() } });
  };
  return (
    <div className="sheets">
      <div role="tablist" aria-label="Sheets" ref={strip}>
        {shown.map((i, n) => {
          const t = tabs[i];
          return naming === i ? (
            <TabName key={i} name={t.name} onDone={(name) => (setNaming(null), cells.focus(), name && name !== t.name && void cells.put([{ op: "rename_sheet", sheet: t.name, name }], { keep: true }))} />
          ) : (
            <button
              key={i}
              type="button"
              role="tab"
              aria-selected={i === sheet.index}
              tabIndex={i === sheet.index ? 0 : -1}
              data-over={over === i ? "" : undefined}
              style={t.color ? { borderBottomColor: `#${t.color}` } : undefined}
              onMouseDown={(e) => cells.edit && e.preventDefault()}
              onClick={() => void cells.openSheet(i).catch(sayWrong)}
              onDoubleClick={() => rename(i)}
              onContextMenu={(e) => {
                e.preventDefault();
                if (!locked) setMenu({ x: e.clientX, y: e.clientY, i });
              }}
              onKeyDown={(e) => {
                const to = { ArrowLeft: shown[n - 1], ArrowRight: shown[n + 1] }[e.key];
                if (to !== undefined) void cells.openSheet(to).then(() => requestAnimationFrame(() => strip.current?.querySelector<HTMLElement>("[aria-selected=true]")?.focus()));
              }}
              draggable={!locked && shown.length > 1}
              onDragStart={(e) => {
                held.current = i;
                e.dataTransfer.effectAllowed = "move";
                e.dataTransfer.setData("text/plain", t.name);
              }}
              onDragOver={(e) => held.current !== null && (e.preventDefault(), setOver(i))}
              onDragLeave={() => setOver(null)}
              onDrop={() => {
                const from = held.current;
                held.current = null;
                setOver(null);
                if (from !== null && from !== i) void move(from, i);
              }}
              onDragEnd={() => ((held.current = null), setOver(null))}
            >
              {t.name}
            </button>
          );
        })}
      </div>
      {!locked && <Tool icon="add" label="New sheet" onClick={() => void addSheet(cells)} />}
      <PointMenu
        at={menu}
        onClose={() => setMenu(null)}
        items={
          menu
            ? [
                { label: "Rename", icon: "edit", run: () => rename(menu.i) },
                { label: "Move Left", icon: "left", off: shown.indexOf(menu.i) === 0, run: () => void move(menu.i, shown[shown.indexOf(menu.i) - 1]) },
                { label: "Move Right", icon: "right", off: shown.indexOf(menu.i) === shown.length - 1, run: () => void move(menu.i, shown[shown.indexOf(menu.i) + 1]) },
                "line",
                { label: "Delete", icon: "bin", danger: true, off: shown.length < 2, run: () => void remove(menu.i) },
              ]
            : []
        }
      />
    </div>
  );
}
function TabName({ name, onDone }: { name: string; onDone: (name: string | null) => void }) {
  const [text, setText] = useState(name);
  const ref = useRef<HTMLInputElement>(null);
  const over = useRef(false);
  useEffect(() => {
    const t = setTimeout(() => (ref.current?.focus(), ref.current?.select()), 0);
    return () => clearTimeout(t);
  }, []);
  const end = (n: string | null) => {
    if (over.current) return;
    over.current = true;
    onDone(n);
  };
  return <input ref={ref} aria-label="Sheet name" value={text} maxLength={31} size={Math.max(4, text.length)} onChange={(e) => setText(e.target.value)} onBlur={() => end(text.trim())} onKeyDown={(e) => (e.stopPropagation(), e.key === "Enter" && (e.preventDefault(), end(text.trim())), e.key === "Escape" && end(null))} />;
}

type Sum = { filled: number; numbers: number; sum: string; average: string; low: string; high: string };
/** What the selected cells add up to. */
function Totals({ cells }: { cells: Cells }) {
  useCells(cells);
  const { range, index, file, locked } = cells;
  const [t, setT] = useState<Sum | null>(null);
  const wanted = single(range) || cells.chart || locked ? "" : rangeName(range);
  const { revision, draft, mode } = file;
  useEffect(() => {
    if (!wanted) return setT(null);
    let gone = false;
    const timer = setTimeout(() => {
      ask<Sum>("totals", { id: file.id, sheet: index, range: wanted, ops: mode === "suggest" ? draft : null }).then(
        (x) => !gone && setT(x),
        () => !gone && setT(null),
      );
    }, 90);
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, [wanted, index, revision, draft, mode, file.id]);
  if (!wanted || !t?.filled) return null;
  return (
    <span className="totals">
      {t.numbers > 0 && (
        <>
          <span>Average <b>{t.average}</b></span>
          <span className="more">Smallest <b>{t.low}</b></span>
          <span className="more">Largest <b>{t.high}</b></span>
        </>
      )}
      <span>Count <b>{t.filled.toLocaleString()}</b></span>
      {t.numbers > 0 && <span>Sum <b>{t.sum}</b></span>}
    </span>
  );
}

function Find({ cells, onClose }: { cells: Cells; onClose: () => void }) {
  useCells(cells);
  const found = useRef<{ r: number; c: number }[]>([]);
  const [last, setLast] = useState({ q: "", exact: false });
  const swap = (s: string, by: string) => s.replace(new RegExp(last.q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), last.exact ? "gu" : "giu"), () => by);
  const change = (list: { r: number; c: number }[], by: string) => {
    const edits = list.flatMap(({ r, c }) => {
      const base = cells.m.input(r, c);
      const value = swap(base, by);
      // A number can be found by the way it is shown, such as 10,150 where 10150 was typed.
      if (value === base && !base.startsWith("=")) return [{ cell: cellName(r, c), base, value: swap(cells.m.get(r, c)?.[4] ?? "", by) }];
      return value === base ? [] : [{ cell: cellName(r, c), base, value }];
    });
    if (edits.length) void cells.put([{ op: "set_cells", sheet: cells.name, cells: edits }]);
    return edits.length;
  };
  return (
    <FindBar
      version={cells.view}
      on={{
        search: (q, exact) => {
          setLast((x) => (x.q === q && x.exact === exact ? x : { q, exact }));
          const has = (s: string) => (exact ? s.includes(q) : s.toLowerCase().includes(q.toLowerCase()));
          found.current = q ? [...cells.m.cells({ r1: 1, c1: 1, r2: 1_048_576, c2: MAX_COL })].filter((x) => has(x[4]) || (x[5] && has(x[5]))).map((x) => ({ r: x[0], c: x[1] })) : [];
          return found.current.length;
        },
        show: (i) => found.current[i] && cells.select(found.current[i]),
        replace: (i, by) => {
          const at = found.current[i];
          if (at && !change([at], by)) say("That is the result of a formula, so it can’t be replaced here.");
        },
        replaceAll: (by) => change(found.current, by),
        close: onClose,
      }}
    />
  );
}

function SortDialog({ cells, onClose }: { cells: Cells; onClose: () => void }) {
  const [range] = useState<Range>(() => cells.block);
  const [header, setHeader] = useState(() => cells.m.headed(range));
  const at = Math.min(range.c2, Math.max(range.c1, cells.sel.at.c));
  const [column, setColumn] = useState(String(at));
  const [order, setOrder] = useState<"up" | "down">("up");
  const columns = Array.from({ length: Math.min(200, range.c2 - range.c1 + 1) }, (_, i): [string, string] => {
    const c = range.c1 + i;
    const title = header ? cells.m.get(range.r1, c)?.[4] : "";
    return [String(c), title ? `${title} (${colName(c)})` : `Column ${colName(c)}`];
  });
  return (
    <Dialog title="Sort" onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          onClose();
          void cells.sort(order === "down", Number(column), range, header);
        }}
      >
        <div className="body">
          <p className="hint">Whole rows of {rangeName(range)} move together.</p>
          <div className="field">
            <span className="label">Sort by</span>
            <Pick label="Sort by" value={column} options={columns} onChange={setColumn} />
          </div>
          <div className="field">
            <span className="label">Order</span>
            <Pick label="Order" value={order} options={[["up", "A to Z, smallest first"], ["down", "Z to A, largest first"]]} onChange={setOrder} />
          </div>
          <Check label="The first row holds headings" checked={header} onChange={(e) => setHeader(e.target.checked)} />
        </div>
        <footer>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit">
            Sort
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

function FormatDialog({ first, onSave, onClose }: { first: string; onSave: (f: Format) => void; onClose: () => void }) {
  const [code, setCode] = useState(first === "General" ? "#,##0.00" : first);
  return (
    <Dialog title="Number format" onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!code.trim()) return;
          onSave({ number_format: code.trim() });
          onClose();
        }}
      >
        <div className="body">
          <Field label="Format" value={code} maxLength={200} spellCheck={false} hint="The same codes as in Excel." onChange={(e) => setCode(e.target.value)} />
          <ul className="codes">
            {[
              ["0.000", "Three decimals"],
              ['#,##0 "kg"', "A unit after the number"],
              ["dddd d mmmm", "Weekday, day and month"],
              ["[Red]-#,##0;#,##0", "Colours, and a second form for other numbers"],
            ].map(([c, what]) => (
              <li key={c}>
                <button type="button" onClick={() => setCode(c)}>
                  <code>{c}</code>
                  <span>{what}</span>
                </button>
              </li>
            ))}
          </ul>
        </div>
        <footer>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit">
            Apply
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

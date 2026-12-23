import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { Node } from "prosemirror-model";
import { NodeSelection } from "prosemirror-state";
import { app } from "../api";
import { ColorTool, Choice, FindBar, FontPick, keepFocus, LinkDialog, NumberDialog, PictureDialog, SizePick, TableSize, useZoom, Zoom, type Picture } from "../editor/parts";
import { OpenFile, useOpenFile } from "../editor/file";
import { follow, Frame, Opening, useDesk } from "../editor/Frame";
import type { DocView, Op, Page } from "../types";
import { Button, Check, Dialog, Drop, Field, Icon, Items, Pick, say, sayWrong, Tool, useClose, type Item } from "../ui/kit";
import { count, keys } from "../words";
import { breakPage, clearFormatting, indent, listKind, marksHere, setAlign, setLine, setMark, setStyle, toggle, toggleList } from "./commands";
import { fontStack } from "./fonts";
import { textOf } from "./marks";
import { pageAt } from "./pages";
import { Paper } from "./Paper";
import { freshId } from "./schema";
import type { Writer } from "./writer";

type Answer = { view?: unknown; page?: Page; lists?: DocView["lists"] };
const take = (now: DocView, a: Answer): DocView => (a.view as DocView | undefined) ?? { ...now, page: a.page ?? now.page, lists: a.lists ?? now.lists };

export function Folio({ id }: { id: string }) {
  const [file] = useState(() => new OpenFile<DocView>(id, take));
  useOpenFile(file);
  return file.ready ? <Editor file={file} /> : <Opening error={file.failed} />;
}

type Asking = "picture" | "number" | "link" | "page" | "header" | "alt" | null;

function Editor({ file }: { file: OpenFile<DocView> }) {
  const desk = useDesk(file.id);
  const [w, setWriter] = useState<Writer | null>(null);
  const old = useRef<Writer | null>(null);
  const [zoom, setZoom] = useZoom("folio");
  const [pages, setPages] = useState(1);
  const [asking, setAsking] = useState<Asking>(null);
  const [dropped, setDropped] = useState<File>();
  const [finding, setFinding] = useState(false);
  const [outline, setOutline] = useState(() => localStorage.getItem("outline") === "on");
  const now = useWriter(w, (x) => `${!!x.cell()} ${x.view.state.selection instanceof NodeSelection && !!x.view.state.selection.node.attrs.src}`, "false false");
  const [inTable, onPicture] = now.split(" ").map((x) => x === "true");
  const shown = desk.version;

  useEffect(() => w?.extras({ suggestions: desk.suggestions, comments: desk.comments.data ?? [], focus: desk.focus }), [w, desk.suggestions, desk.comments.data, desk.focus]);

  /** Edits that aren't typing. What was typed goes first, so that both fit together. */
  const put = useCallback(
    async (op: Op) => {
      await w?.flush();
      return file.commit([op], { whole: true, suggest: file.mode === "suggest" });
    },
    [file, w],
  );
  const table = async (action: string, by = 0, first = false) => {
    const c = w?.cell();
    if (!w || !c) return;
    const row = action.endsWith("row");
    const n = w.view.state.selection.$from.index(0);
    await put({ op: "edit_table", block: c.table.attrs.id, action, at: (row ? c.row : c.column) + by });
    w.toCell(n, row ? c.row + by : c.row, row ? (first ? 0 : c.column) : c.column + by);
  };
  const newTable = async (rows: string[][]) => {
    if (!w) return;
    const after = w.anchor();
    await put({ op: "insert_table", after, id: freshId(), rows });
    const ids = w.view.state.doc.children.map((b) => b.attrs.id);
    w.toCell(ids.indexOf(after) + 1, 0, 0);
  };
  /** Writes the table of contents, and once more if the headings moved to other pages because of it. */
  const contents = async () => {
    if (!w) return;
    const after = w.anchor();
    let last = "";
    for (let i = 0; i < 3; i++) {
      // The page numbers have to be right now, not a moment later.
      w.view.dom.dispatchEvent(new Event("paginate"));
      const lines = headings(w).flatMap((h) => (h.level < 3 ? [{ text: h.text, level: h.level + 1, page: h.page }] : []));
      if (!lines.length) return say("Give the headings in your document a heading style first. They become the contents.");
      if (JSON.stringify(lines) === last) return;
      last = JSON.stringify(lines);
      if (!(await put({ op: "contents", after, lines })) || !file.view.contents) return;
      await new Promise((done) => setTimeout(done, 100));
    }
  };
  const addPicture = async (p: Picture) => {
    if (w) await put({ op: "insert_image", after: w.anchor(), id: freshId(), data: p.data, alt: p.alt });
  };
  const addNumber = async (id: string, text: string) => {
    if (!w) return;
    const { tr } = w.view.state;
    w.view.dispatch(tr.replaceSelectionWith(w.schema.nodes.figure.create({ id, text }), true).scrollIntoView());
    w.view.focus();
    await w.flush();
  };
  const run = (c: Parameters<Writer["run"]>[0]) => () => w?.run(c);
  const styles = w?.styles ?? new Map();
  const lists = file.view.lists;
  const hasStyle = (id: string) => styles.has(id);
  const off = !!shown || !w;

  const text: Item[] = [
    { label: "Bold", icon: "bold", shortcut: "mod+b", off, run: run(toggle("bold")) },
    { label: "Italic", icon: "italic", shortcut: "mod+i", off, run: run(toggle("italic")) },
    { label: "Underline", icon: "underline", shortcut: "mod+u", off, run: run(toggle("underline")) },
    { label: "Strikethrough", icon: "strike", shortcut: "mod+shift+x", off, run: run(toggle("strike")) },
    { label: "Superscript", icon: "superscript", off, run: run(toggle("script", { at: "super" })) },
    { label: "Subscript", icon: "subscript", off, run: run(toggle("script", { at: "sub" })) },
    { label: "Clear Formatting", icon: "clearFormat", shortcut: "mod+\\", off, run: run(clearFormatting(styles)) },
  ];
  const paragraph: Item[] = [
    { label: "Normal Text", shortcut: "mod+alt+0", off, run: run(setStyle(styles, "Normal")) },
    ...[1, 2, 3].map((n): Item => hasStyle(`Heading${n}`) && { label: `Heading ${n}`, shortcut: `mod+alt+${n}`, off, run: run(setStyle(styles, `Heading${n}`)) }),
    "line",
    { label: "Align Left", icon: "alignLeft", shortcut: "mod+shift+l", off, run: run(setAlign("left")) },
    { label: "Align Centre", icon: "alignCenter", shortcut: "mod+shift+e", off, run: run(setAlign("center")) },
    { label: "Align Right", icon: "alignRight", shortcut: "mod+shift+r", off, run: run(setAlign("right")) },
    { label: "Justify", icon: "alignJustify", shortcut: "mod+shift+j", off, run: run(setAlign("both")) },
    "line",
    { label: "Bulleted List", icon: "bullets", shortcut: "mod+shift+8", off, run: run(toggleList("bullet", lists)) },
    { label: "Numbered List", icon: "numbers", shortcut: "mod+shift+7", off, run: run(toggleList("number", lists)) },
    { label: "Increase Indent", icon: "indent", shortcut: "mod+]", off, run: run(indent(1, styles)) },
    { label: "Decrease Indent", icon: "outdent", shortcut: "mod+[", off, run: run(indent(-1, styles)) },
  ];
  const tableItems: Item[] = [
    { label: "Insert Row Above", icon: "insertRow", off: !inTable, run: () => void table("insert_row") },
    { label: "Insert Row Below", icon: "insertRow", off: !inTable, run: () => void table("insert_row", 1) },
    { label: "Insert Column Left", icon: "insertColumn", off: !inTable, run: () => void table("insert_column") },
    { label: "Insert Column Right", icon: "insertColumn", off: !inTable, run: () => void table("insert_column", 1) },
    "line",
    { label: "Delete Row", icon: "deleteRow", off: !inTable, run: () => void table("delete_row") },
    { label: "Delete Column", icon: "deleteColumn", off: !inTable, run: () => void table("delete_column") },
    {
      label: "Delete Table",
      icon: "bin",
      off: !inTable,
      run: () => {
        const c = w?.cell();
        if (c) void put({ op: "delete_block", block: c.table.attrs.id });
      },
    },
  ];
  const menus = [
    {
      label: "Insert",
      items: [
        { label: "Picture…", icon: "image", off, run: () => setAsking("picture") },
        { label: "Table", icon: "table", off, run: () => void newTable(Array.from({ length: 3 }, () => ["", "", ""])) },
        { label: "Linked Number…", icon: "number", shortcut: "mod+shift+k", off, run: () => setAsking("number") },
        { label: "Link…", icon: "link", shortcut: "mod+k", off, run: () => setAsking("link") },
        "line",
        { label: file.view.contents ? "Update Table of Contents" : "Table of Contents", icon: "contents", off, run: () => void contents() },
        !!file.view.contents && { label: "Remove Table of Contents", icon: "bin", off, run: () => void put({ op: "contents", lines: [] }) },
        { label: "Page Break", icon: "pageBreak", shortcut: "mod+enter", off: off || inTable, run: run(breakPage(styles)) },
        { label: "Header and Footer…", icon: "layout", off, run: () => setAsking("header") },
      ] as Item[],
    },
    { label: "Format", items: [...text, "line", ...paragraph, "line", { label: "Picture Description…", icon: "image", off: !onPicture, run: () => setAsking("alt") }, { label: "Page Setup…", icon: "pageSetup", off, run: () => setAsking("page") }] as Item[] },
    { label: "Table", items: tableItems },
  ];
  const view: Item[] = [
    {
      label: "Outline",
      icon: "menu",
      on: outline,
      run: () => {
        localStorage.setItem("outline", outline ? "off" : "on");
        setOutline(!outline);
      },
    },
    "line",
    { label: "Zoom In", icon: "zoom", shortcut: "mod+=", run: () => setZoom(zoom + 10) },
    { label: "Zoom Out", shortcut: "mod+-", run: () => setZoom(zoom - 10) },
    { label: "Actual Size", shortcut: "mod+0", run: () => setZoom(100) },
  ];
  const area = useRef<HTMLDivElement>(null);
  const fit = () => area.current && setZoom(((area.current.clientWidth - 64) / (file.view.page.width * (96 / 72))) * 100);

  const hooks = {
    picture: (f: File) => {
      setDropped(f);
      setAsking("picture");
    },
    table: newTable,
    addRow: (at: number) => table("insert_row", at - (w?.cell()?.row ?? at) + 1, true),
    pressed: (x: { link?: string; comment?: string; suggestion?: string; figure?: string; picture?: string }) => {
      if (x.link) follow(x.link);
      if (x.comment) (desk.show("comments"), desk.setFocus(x.comment));
      if (x.suggestion) (desk.show("suggestions"), desk.setFocus(x.suggestion));
      if (x.figure) desk.show("numbers");
      if (x.picture) setAsking("alt");
    },
  };
  const link = () => String(w ? (marksHere(w.view.state).find((m) => m.type.name === "link")?.attrs.href ?? "") : "");

  return (
    <Frame
      file={file}
      desk={desk}
      menus={menus}
      view={view}
      go={(t) => (shown ? old.current : w)?.go(t)}
      spot={() => w?.spot() ?? null}
      find={shown ? undefined : () => setFinding(true)}
      print={() => void app("print", { size: [file.view.page.width, file.view.page.height], wide: false }).catch(sayWrong)}
      exports={[
        { label: "Word Document", format: "", ending: "docx", hint: "A copy, wherever you like" },
        { label: "Markdown", format: "md", ending: "md" },
        { label: "Plain Text", format: "txt", ending: "txt" },
      ]}
      shortcuts={[
        ["Next cell, or a new row at the end of a table", "Tab"],
        ["New line in the same paragraph", "shift+enter"],
        ["Heading", "# and a space"],
        ["Bulleted list", "- and a space"],
        ["Numbered list", "1. and a space"],
        ["Follow a link", `${keys("mod")} and click`],
      ]}
      tracked={w && !shown && <Tracked w={w} put={put} />}
      toolbar={w && <Toolbar w={w} file={file} inTable={inTable} tableItems={tableItems} ask={setAsking} newTable={(r, c) => void newTable(Array.from({ length: r }, () => Array<string>(c).fill("")))} />}
      status={
        <>
          <span>{count(pages, "page")}</span>
          {w && !shown && <Words w={w} />}
          <span className="space" />
          <Zoom value={zoom} onPick={setZoom} fit={fit} />
        </>
      }
    >
      {outline && w && !shown && <Outline w={w} onClose={() => setOutline(false)} />}
      <div className="desk" data-scroll ref={area}>
        <Paper id={file.id} data={file.view} file={file} zoom={zoom} hooks={hooks} onWriter={setWriter} onPages={setPages} hidden={!!shown} />
        {shown && <Paper key={shown.of.number} id={file.id} data={shown.view as DocView} zoom={zoom} hooks={{ pressed: (x) => x.link && follow(x.link) }} onWriter={(x) => (old.current = x)} />}
      </div>
      {finding && w && !shown && <Find w={w} onClose={() => setFinding(false)} />}
      {asking === "picture" && <PictureDialog first={dropped} onInsert={addPicture} onClose={() => (setAsking(null), setDropped(undefined))} />}
      {asking === "number" && <NumberDialog file={file.file} onInsert={addNumber} onClose={() => setAsking(null)} />}
      {asking === "link" && w && (
        <LinkDialog
          first={link()}
          onClose={() => setAsking(null)}
          onSave={(url) => {
            const s = w.view.state;
            const { from, to, empty, $from } = s.selection;
            const type = w.schema.marks.link;
            if (!empty) return w.run(setMark("link", url ? { href: url } : null));
            // With nothing selected, an existing link is changed as a whole and a new one brings its own text.
            const at = around($from.parent, $from.parentOffset, link());
            if (at) {
              const tr = s.tr.removeMark($from.start() + at[0], $from.start() + at[1], type);
              if (url) tr.addMark($from.start() + at[0], $from.start() + at[1], type.create({ href: url }));
              w.view.dispatch(tr);
            } else if (url) w.view.dispatch(s.tr.replaceWith(from, to, w.schema.text(url.replace(/^mailto:/, ""), [type.create({ href: url })])));
            w.view.focus();
          }}
        />
      )}
      {asking === "page" && <PageSetup page={file.view.page} onSave={(p) => put({ op: "page_setup", ...p })} onClose={() => setAsking(null)} />}
      {asking === "header" && <HeaderFooter page={file.view.page} onSave={(h) => put({ op: "header_footer", ...h })} onClose={() => setAsking(null)} />}
      {asking === "alt" && w && <Describe w={w} onClose={() => setAsking(null)} />}
    </Frame>
  );
}

/** Draws again when `read` gives something new after the text or the selection changed. */
function useWriter<T extends string | number>(w: Writer | null, read: (w: Writer) => T, none: T): T {
  return useSyncExternalStore(w?.watch ?? never, () => (w && !w.view.isDestroyed ? read(w) : none));
}
const never = () => () => {};

/** The stretch of text that carries the link at `offset`. */
function around(p: Node, offset: number, href: string): [number, number] | null {
  if (!href) return null;
  let hit: [number, number] | null = null;
  p.forEach((c, at) => {
    if (!c.marks.some((m) => m.type.name === "link" && m.attrs.href === href)) return;
    if (hit && hit[1] === at) hit[1] = at + c.nodeSize;
    else if (!hit || hit[1] < offset) hit = [at, at + c.nodeSize];
  });
  return hit;
}

function Toolbar({ w, file, inTable, tableItems, ask, newTable }: { w: Writer; file: OpenFile<DocView>; inTable: boolean; tableItems: Item[]; ask: (a: Asking) => void; newTable: (r: number, c: number) => void }) {
  useWriter(w, (x) => x.count(), 0);
  const s = w.view.state;
  const p = s.selection.$from.parent.isTextblock ? s.selection.$from.parent : null;
  const style = w.styles.get(p?.attrs.style ?? "Normal");
  const marks = marksHere(s);
  const mark = (name: string) => marks.find((m) => m.type.name === name);
  const listed = file.view.styles.filter((x) => x.listed);
  const lists = file.view.lists;
  const kind = listKind(p, lists);
  const align = p?.attrs.align ?? p?.attrs.layout?.align ?? style?.para.align ?? "left";
  const run = (c: Parameters<Writer["run"]>[0]) => () => w.run(c);
  const used = useMemo(() => [...new Set(file.view.styles.map((x) => x.font))], [file.view.styles]);
  const colors = useMemo(() => [...new Set(file.view.styles.flatMap((x) => (x.color && /^[0-9A-F]{6}$/i.test(x.color) ? [x.color] : [])))], [file.view.styles]);
  return (
    <>
      <Tool icon="undo" label="Undo" shortcut="mod+z" disabled={!file.undoable} onClick={() => void file.undo()} />
      <Tool icon="redo" label="Redo" shortcut="mod+shift+z" disabled={!file.redoable} onClick={() => void file.redo()} />
      <i />
      <Choice label="Paragraph style" value={style?.name ?? "Normal"} width={132}>
        <StyleList styles={listed} now={style?.id} onPick={(id) => w.run(setStyle(w.styles, id))} />
      </Choice>
      <FontPick value={mark("font")?.attrs.name ?? style?.font ?? ""} more={used} onPick={(f) => w.run(setMark("font", { name: f }))} />
      <SizePick value={mark("size")?.attrs.pt ?? style?.size ?? 11} onPick={(n) => w.run(setMark("size", { pt: n }))} />
      <i />
      <Tool icon="bold" label="Bold" shortcut="mod+b" on={!!mark("bold")} onClick={run(toggle("bold"))} {...keepFocus} />
      <Tool icon="italic" label="Italic" shortcut="mod+i" on={!!mark("italic")} onClick={run(toggle("italic"))} {...keepFocus} />
      <Tool icon="underline" label="Underline" shortcut="mod+u" on={!!mark("underline")} onClick={run(toggle("underline"))} {...keepFocus} />
      <Tool icon="strike" label="Strikethrough" shortcut="mod+shift+x" on={!!mark("strike")} onClick={run(toggle("strike"))} {...keepFocus} />
      <ColorTool icon="textColor" label="Text colour" none="Automatic" value={mark("color")?.attrs.hex ?? style?.color} extra={colors} onPick={(h) => w.run(setMark("color", h ? { hex: h } : null))} />
      <ColorTool icon="highlight" label="Highlight" none="No highlight" value={mark("highlight")?.attrs.hex} onPick={(h) => w.run(setMark("highlight", h ? { hex: h } : null))} />
      <i />
      <Drop trigger={(open) => <Tool icon={({ center: "alignCenter", right: "alignRight", both: "alignJustify", justify: "alignJustify" } as const)[align as "center"] ?? "alignLeft"} label="Alignment" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
        <Items
          items={[
            { label: "Left", icon: "alignLeft", shortcut: "mod+shift+l", run: run(setAlign("left")) },
            { label: "Centre", icon: "alignCenter", shortcut: "mod+shift+e", run: run(setAlign("center")) },
            { label: "Right", icon: "alignRight", shortcut: "mod+shift+r", run: run(setAlign("right")) },
            { label: "Justified", icon: "alignJustify", shortcut: "mod+shift+j", run: run(setAlign("both")) },
          ]}
        />
      </Drop>
      <Drop trigger={(open) => <Tool icon="lineSpacing" label="Line spacing" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
        <Items items={[1, 1.15, 1.5, 2].map((n) => ({ label: n === 1 ? "Single" : n === 2 ? "Double" : String(n), on: (p?.attrs.line ?? p?.attrs.layout?.line ?? style?.para.line ?? 1) === n, run: run(setLine(n)) }))} />
      </Drop>
      <Tool icon="bullets" label="Bulleted list" shortcut="mod+shift+8" on={kind === "bullet"} onClick={run(toggleList("bullet", lists))} {...keepFocus} />
      <Tool icon="numbers" label="Numbered list" shortcut="mod+shift+7" on={kind === "number"} onClick={run(toggleList("number", lists))} {...keepFocus} />
      <Tool icon="outdent" label="Decrease indent" shortcut="mod+[" onClick={run(indent(-1, w.styles))} {...keepFocus} />
      <Tool icon="indent" label="Increase indent" shortcut="mod+]" onClick={run(indent(1, w.styles))} {...keepFocus} />
      <i />
      <Tool icon="link" label="Link" shortcut="mod+k" on={!!mark("link")} onClick={() => ask("link")} {...keepFocus} />
      <Tool icon="image" label="Picture" onClick={() => ask("picture")} {...keepFocus} />
      <Drop panel={inTable ? "menu" : "flyout"} trigger={(open) => <Tool icon="table" label="Table" on={inTable} aria-expanded={open} aria-haspopup="true" {...keepFocus} />}>
        {inTable ? <Items items={tableItems} /> : <TableSize onPick={newTable} />}
      </Drop>
      <button type="button" className="tool wide" data-tip="Insert a number that follows a spreadsheet" data-keys={keys("mod+shift+k")} onClick={() => ask("number")} {...keepFocus}>
        <Icon name="number" /> Linked number
      </button>
      <i />
      <Tool icon="clearFormat" label="Clear formatting" shortcut="mod+\" onClick={run(clearFormatting(w.styles))} {...keepFocus} />
    </>
  );
}

function StyleList({ styles, now, onPick }: { styles: DocView["styles"]; now?: string; onPick: (id: string) => void }) {
  const close = useClose();
  return styles.map((s) => (
    <button
      key={s.id}
      type="button"
      role="menuitemradio"
      aria-checked={s.id === now}
      onClick={() => {
        close();
        onPick(s.id);
      }}
    >
      <span className="lead">{s.id === now && <Icon name="check" />}</span>
      <span className="what" style={{ fontFamily: fontStack(s.font), fontSize: Math.min(24, Math.max(14, s.size * 1.2)), fontWeight: s.bold ? 700 : 400, fontStyle: s.italic ? "italic" : undefined, lineHeight: 1.35 }}>
        {s.name}
      </span>
    </button>
  ));
}

function Words({ w }: { w: Writer }) {
  const [n, setN] = useState(() => w.words());
  useEffect(() => {
    let timer = 0;
    const later = () => {
      clearTimeout(timer);
      timer = window.setTimeout(() => !w.view.isDestroyed && setN(w.words()), 400);
    };
    const stop = w.watch(later);
    return () => {
      clearTimeout(timer);
      stop();
    };
  }, [w]);
  return <span data-tip={`${count(n.characters, "character")}, about ${count(Math.max(1, Math.round(n.words / 230)), "minute")} to read`}>{count(n.words, "word")}</span>;
}

const headings = (w: Writer) => {
  const list: { id: string; text: string; level: number; page: number }[] = [];
  w.view.state.doc.forEach((b, pos) => {
    const level = b.isTextblock ? w.styles.get(b.attrs.style)?.outline : null;
    const text = level == null ? "" : textOf(b).text.replace(/\s+/g, " ").trim();
    if (level != null && text) list.push({ id: b.attrs.id, text, level, page: pageAt(w.view, pos) });
  });
  return list;
};
function Outline({ w, onClose }: { w: Writer; onClose: () => void }) {
  useWriter(w, (x) => x.count(), 0);
  const list = headings(w);
  const low = Math.min(...list.map((x) => x.level));
  return (
    <nav className="outline" aria-label="Outline">
      <header>
        <h2>Outline</h2>
        <Tool icon="close" label="Close" onClick={onClose} />
      </header>
      {list.length ? (
        list.map((x) => (
          <button key={x.id} type="button" style={{ paddingLeft: 12 + (x.level - low) * 14 }} onClick={() => w.go(x.id)}>
            {x.text}
          </button>
        ))
      ) : (
        <p className="hint pad">Headings show up here, so you can jump between the parts of a long document.</p>
      )}
    </nav>
  );
}

function Find({ w, onClose }: { w: Writer; onClose: () => void }) {
  const found = useRef<{ from: number; to: number }[]>([]);
  const version = useWriter(w, (x) => x.view.state.doc.content.size, 0);
  const show = (i: number) => {
    const f = found.current[i];
    w.extras({ found: found.current, current: i });
    if (!f) return;
    const { node } = w.view.domAtPos(f.from);
    (node instanceof Element ? node : node.parentElement)?.scrollIntoView({ block: "center" });
  };
  return (
    <FindBar
      version={version}
      on={{
        search: (q, exact) => {
          found.current = w.search(q, exact);
          w.extras({ found: found.current, current: 0 });
          return found.current.length;
        },
        show,
        replace: (i, by) => found.current[i] && w.replace([found.current[i]], by),
        replaceAll: (by) => {
          const n = found.current.length;
          w.replace(found.current, by);
          return n;
        },
        close: () => {
          onClose();
          w.view.focus();
        },
      }}
    />
  );
}

/** Tracked changes that came with the file, from Word. */
function Tracked({ w, put }: { w: Writer; put: (op: Op) => Promise<unknown> }) {
  useWriter(w, (x) => x.count(), 0);
  const list: { id: string; node: Node }[] = [];
  w.view.state.doc.descendants((n) => {
    if (!n.isTextblock) return true;
    let has = false;
    n.forEach((c) => void (has ||= c.marks.some((m) => m.type.name === "tracked")));
    if (has) list.push({ id: n.attrs.id, node: n });
    return false;
  });
  if (!list.length) return null;
  const decide = async (ids: string[], accept: boolean) => {
    for (const id of ids) await put({ op: "resolve_tracked", block: id, accept });
    if (ids.length > 1) say(accept ? "All tracked changes are now part of the text." : "All tracked changes were taken out.");
  };
  return (
    <section className="numbers">
      <h3>Tracked changes from Word</h3>
      <ul>
        {list.slice(0, 50).map(({ id, node }) => (
          <li key={id}>
            <button type="button" className="quote" onClick={() => w.go(id)}>
              {node.content.content.map((c, i) => {
                const m = c.marks.find((x) => x.type.name === "tracked");
                return m ? String(m.attrs.kind).startsWith("del") ? <del key={i}>{c.text}</del> : <ins key={i}>{c.text}</ins> : <span key={i}>{c.text ?? c.attrs.text ?? ""}</span>;
              })}
            </button>
            <div className="row">
              <Button onClick={() => void decide([id], true)}>Accept</Button>
              <Button onClick={() => void decide([id], false)}>Reject</Button>
            </div>
          </li>
        ))}
      </ul>
      {list.length > 1 && (
        <div className="row">
          <Button look="primary" onClick={() => void decide(list.map((x) => x.id), true)}>
            Accept all {list.length}
          </Button>
          <Button onClick={() => void decide(list.map((x) => x.id), false)}>Reject all</Button>
        </div>
      )}
    </section>
  );
}

const papers: [string, string, number, number][] = [
  ["a4", "A4 (210 × 297 mm)", 595.3, 841.9],
  ["letter", "Letter (8.5 × 11 in)", 612, 792],
  ["legal", "Legal (8.5 × 14 in)", 612, 1008],
  ["a5", "A5 (148 × 210 mm)", 419.55, 595.3],
  ["a3", "A3 (297 × 420 mm)", 841.9, 1190.55],
];
const inches = /-(US|CA|LR|MM)$/i.test(navigator.language);
const unit = inches ? { name: "in", pt: 72 } : { name: "cm", pt: 28.3465 };

function PageSetup({ page, onSave, onClose }: { page: Page; onSave: (p: Record<string, number>) => Promise<unknown>; onClose: () => void }) {
  const near = (a: number, b: number) => Math.abs(a - b) < 2;
  const size = papers.find(([, , w, h]) => (near(w, page.width) && near(h, page.height)) || (near(h, page.width) && near(w, page.height)))?.[0] ?? "own";
  const [paper, setPaper] = useState(size);
  const [wide, setWide] = useState(page.width > page.height ? "wide" : "tall");
  const [m, setM] = useState(() => Object.fromEntries((["top", "bottom", "left", "right"] as const).map((k) => [k, String(Math.round((page[k] / unit.pt) * 100) / 100)])));
  const [error, setError] = useState<string | null>(null);
  const save = async () => {
    const p = papers.find((x) => x[0] === paper);
    const [a, b] = p ? [p[2], p[3]] : [Math.min(page.width, page.height), Math.max(page.width, page.height)];
    const [width, height] = wide === "wide" ? [b, a] : [a, b];
    const at = Object.fromEntries(Object.entries(m).map(([k, v]) => [k, Math.round(parseFloat(v.replace(",", ".")) * unit.pt * 20) / 20]));
    if (Object.values(at).some((v) => !(v >= 0)) || at.left + at.right > width - 72 || at.top + at.bottom > height - 72) return setError("These margins leave no room for text on the page.");
    onClose();
    await onSave({ width, height, ...at });
  };
  return (
    <Dialog title="Page setup" onClose={onClose}>
      <div className="body">
        <div className="field">
          <span className="label">Paper</span>
          <Pick label="Paper" value={paper} options={[...papers.map(([k, n]): [string, string] => [k, n]), ...(size === "own" ? [["own", "The size it has now"] as [string, string]] : [])]} onChange={setPaper} />
        </div>
        <div className="field">
          <span className="label">Orientation</span>
          <Pick label="Orientation" value={wide} options={[["tall", "Portrait"], ["wide", "Landscape"]]} onChange={setWide} />
        </div>
        <fieldset>
          <legend className="label">Margins ({unit.name})</legend>
          <div className="four">
            {(["top", "bottom", "left", "right"] as const).map((k) => (
              <Field key={k} label={k[0].toUpperCase() + k.slice(1)} inputMode="decimal" value={m[k]} onChange={(e) => (setM({ ...m, [k]: e.target.value }), setError(null))} />
            ))}
          </div>
        </fieldset>
        {error && <p className="wrong">{error}</p>}
      </div>
      <footer>
        <Button onClick={onClose}>Cancel</Button>
        <Button look="primary" onClick={() => void save()}>
          Save
        </Button>
      </footer>
    </Dialog>
  );
}

function HeaderFooter({ page, onSave, onClose }: { page: Page; onSave: (h: Record<string, unknown>) => Promise<unknown>; onClose: () => void }) {
  const [header, setHeader] = useState(page.header);
  const [footer, setFooter] = useState(page.footer);
  const [numbers, setNumbers] = useState(page.page_numbers);
  if (!page.header_editable)
    return (
      <Dialog title="Header and footer" onClose={onClose}>
        <div className="body">
          <p>The header or footer in this document has a picture, a table or a field in it. TALO keeps it exactly as it is, but can’t change it yet.</p>
        </div>
        <footer>
          <Button look="primary" onClick={onClose}>
            Done
          </Button>
        </footer>
      </Dialog>
    );
  return (
    <Dialog title="Header and footer" onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          onClose();
          void onSave({ header, footer, page_numbers: numbers });
        }}
      >
        <div className="body">
          <Field label="Header" value={header} maxLength={300} placeholder="Shown at the top of every page" onChange={(e) => setHeader(e.target.value)} />
          <Field label="Footer" value={footer} maxLength={300} placeholder="Shown at the bottom of every page" onChange={(e) => setFooter(e.target.value)} />
          <Check label="Show page numbers" checked={numbers} onChange={(e) => setNumbers(e.target.checked)} />
        </div>
        <footer>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit">
            Save
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

function Describe({ w, onClose }: { w: Writer; onClose: () => void }) {
  const s = w.view.state.selection;
  const node = s instanceof NodeSelection ? s.node : null;
  const [alt, setAlt] = useState(String(node?.attrs.alt ?? ""));
  return (
    <Dialog title="Picture description" onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (node) w.view.dispatch(w.view.state.tr.setNodeMarkup(s.from, null, { ...node.attrs, alt: alt.trim() }));
          onClose();
        }}
      >
        <div className="body">
          <Field label="What the picture shows" value={alt} maxLength={400} hint="Read aloud to people who can’t see the picture." onChange={(e) => setAlt(e.target.value)} />
        </div>
        <footer>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit">
            Save
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

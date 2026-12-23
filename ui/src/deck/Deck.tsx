import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { app, useAsk } from "../api";
import { Frame, Opening, useDesk } from "../editor/Frame";
import { OpenFile, useOpenFile } from "../editor/file";
import { ColorTool, FindBar, FontPick, keepFocus, LinkDialog, NumberDialog, type Picture, PictureDialog, SizePick, TableSize, useZoom, Zoom } from "../editor/parts";
import { paste } from "../editor/menus";
import type { DeckView, Numbers, Op, Shape, SlideRun, TextBody } from "../types";
import { Button, Dialog, Drop, Field, Icon, Items, PointMenu, say, sayWrong, Tool, type Item } from "../ui/kit";
import { keys } from "../words";
import { ChartDialog } from "./ChartDialog";
import { MotionPanel } from "./MotionPanel";
import { Present, type Way } from "./Present";
import { shapeKinds } from "./shape";
import { Around, aroundOf, hits, SlidePicture } from "./Slide";
import { canType, Stage, take } from "./stage";
import { type Mark, Surface, useStage } from "./Surface";
import { editsFrom } from "./text";
import { ThemePick } from "./Themes";

export function Deck({ id }: { id: string }) {
  const [file] = useState(() => new OpenFile<DeckView>(id, take));
  useOpenFile(file);
  return file.ready ? <Editor file={file} /> : <Opening error={file.failed} />;
}

type Asking = "picture" | "number" | "link" | "chart" | "alt" | "theme" | null;
const none: NonNullable<Around["find"]> = { q: "", exact: false, at: null };

function Editor({ file }: { file: OpenFile<DeckView> }) {
  const desk = useDesk(file.id);
  const [stage] = useState(() => new Stage(file));
  stage.desk = desk;
  useStage(stage);
  const [zoom, setZoom] = useZoom("deck", 0);
  const [shown, setShown] = useState(100);
  const [asking, setAsking] = useState<Asking>(null);
  const [dropped, setDropped] = useState<File>();
  const [notes, setNotes] = useState(() => localStorage.getItem("notes") !== "off");
  const [finding, setFinding] = useState(none);
  const [searching, setSearching] = useState(false);
  const [show, setShow] = useState<{ first: number; way: Way } | null>(null);
  const [moving, setMoving] = useState(false);
  const [printing, setPrinting] = useState<"slides" | "notes" | null>(null);
  const { view, slide, locked, chosen, typing } = stage;
  const one = chosen.length === 1 ? chosen[0] : null;
  const look = stage.look();
  const off = locked;
  const texty = chosen.some(canType);
  const styled = chosen.filter((s) => s.kind === "shape" || s.kind === "line" || s.kind === "picture");

  const numbers = useAsk<Numbers>("numbers", { file: file.id }, ["links", "file"]);
  const behind = useMemo(() => new Map((numbers.data?.links ?? []).flatMap((l): [string, string][] => (l.file.id === file.id && l.state === "changed" && l.next ? [[l.id, l.next]] : []))), [numbers.data, file.id]);
  const around = useMemo((): Around => ({ ...aroundOf(view, file.id, file.stamp), behind: locked ? undefined : behind }), [view, file.id, file.stamp, behind, locked]);
  stage.behind = behind;
  const lit = useMemo(() => (searching ? { ...around, find: finding } : around), [around, searching, finding]);
  const marks = useMemo(() => {
    const out = new Map<string, Mark>();
    if (locked) return out;
    const put = (target: string, m: Mark) => {
      const [s, shape] = target.split("/");
      if (s === slide.id && shape) out.set(shape, { ...out.get(shape), ...m });
    };
    for (const c of desk.comments.data ?? []) if (!c.parent && !c.resolved) put(c.target, { comment: c.id, ...(desk.focus === c.id && { focus: true }) });
    for (const s of desk.suggestions) for (const i of s.items) if (i.state === "open") for (const d of i.diff) put(d.target, { suggestion: s.id, ...(desk.focus === s.id && { focus: true }) });
    for (const d of file.mode === "suggest" ? file.draftChanges : []) put(d.target, { draft: true });
    return out;
  }, [slide.id, locked, desk.comments.data, desk.suggestions, desk.focus, file.draftChanges, file.mode]);
  const waiting = useMemo(() => new Set([...(desk.comments.data ?? []).filter((c) => !c.parent && !c.resolved).map((c) => c.target.split("/")[0]), ...desk.suggestions.flatMap((s) => s.items.flatMap((i) => (i.state === "open" ? i.diff.map((d) => d.target.split("/")[0]) : [])))]), [desk.comments.data, desk.suggestions]);

  const mark = (name: "bold" | "italic" | "underline" | "strike") => () => void stage.format(name);
  const cell = typing?.cell ?? null;
  const table = !!one?.table;
  const text: Item[] = [
    { label: "Bold", icon: "bold", shortcut: "mod+b", off: off || !texty, run: mark("bold") },
    { label: "Italic", icon: "italic", shortcut: "mod+i", off: off || !texty, run: mark("italic") },
    { label: "Underline", icon: "underline", shortcut: "mod+u", off: off || !texty, run: mark("underline") },
    { label: "Strikethrough", icon: "strike", shortcut: "mod+shift+x", off: off || !texty, run: mark("strike") },
  ];
  const lines: Item[] = [
    { label: "Align Left", icon: "alignLeft", shortcut: "mod+shift+l", on: look.align === "left", off: off || !texty, run: () => void stage.align("left") },
    { label: "Align Centre", icon: "alignCenter", shortcut: "mod+shift+e", on: look.align === "center", off: off || !texty, run: () => void stage.align("center") },
    { label: "Align Right", icon: "alignRight", shortcut: "mod+shift+r", on: look.align === "right", off: off || !texty, run: () => void stage.align("right") },
    { label: "Justify", icon: "alignJustify", shortcut: "mod+shift+j", on: look.align === "justify", off: off || !texty, run: () => void stage.align("justify") },
  ];
  const anchored = (s: Shape) => s.kind === "shape" && !!s.text;
  const anchor: Item[] = (["top", "middle", "bottom"] as const).map((a, i) => ({ label: `Text at the ${["Top", "Middle", "Bottom"][i]}`, icon: (["alignTop", "alignMiddle", "alignBottom"] as const)[i], on: one?.text?.anchor === a, off: off || !chosen.some(anchored), run: () => void stage.style({ anchor: a }, anchored) }));
  const lists: Item[] = [
    { label: "Bulleted List", icon: "bullets", shortcut: "mod+shift+8", on: look.bullet, off: off || !texty, run: () => void stage.list(false) },
    { label: "Numbered List", icon: "numbers", shortcut: "mod+shift+7", on: look.numbered, off: off || !texty, run: () => void stage.list(true) },
    { label: "Increase Indent", icon: "indent", shortcut: "mod+]", off: off || !texty, run: () => void stage.indent(1) },
    { label: "Decrease Indent", icon: "outdent", shortcut: "mod+[", off: off || !texty, run: () => void stage.indent(-1) },
  ];
  const some = chosen.length > 0;
  const order: Item[] = [
    { label: "Bring to Front", icon: "toFront", shortcut: "mod+shift+]", off: off || !some, run: () => void stage.order("front") },
    { label: "Bring Forward", icon: "forward", off: off || !some, run: () => void stage.order("forward") },
    { label: "Send Backward", icon: "backward", off: off || !some, run: () => void stage.order("backward") },
    { label: "Send to Back", icon: "toBack", shortcut: "mod+shift+[", off: off || !some, run: () => void stage.order("back") },
  ];
  const place: Item[] = [
    { label: "Align Left Edges", icon: "alignLeft", off: off || !some, run: () => stage.arrange("left") },
    { label: "Align Centres", icon: "alignCenter", off: off || !some, run: () => stage.arrange("center") },
    { label: "Align Right Edges", icon: "alignRight", off: off || !some, run: () => stage.arrange("right") },
    "line",
    { label: "Align Tops", icon: "alignTop", off: off || !some, run: () => stage.arrange("top") },
    { label: "Align Middles", icon: "alignMiddle", off: off || !some, run: () => stage.arrange("middle") },
    { label: "Align Bottoms", icon: "alignBottom", off: off || !some, run: () => stage.arrange("bottom") },
    "line",
    { label: "Space Out Across", off: off || chosen.length < 3, run: () => stage.arrange("across") },
    { label: "Space Out Down", off: off || chosen.length < 3, run: () => stage.arrange("down") },
  ];
  const turns = off || !styled.length;
  const turn: Item[] = [
    { label: "Turn Right 90°", icon: "redo", off: turns, run: () => stage.turnBy(90) },
    { label: "Turn Left 90°", icon: "undo", off: turns, run: () => stage.turnBy(-90) },
    { label: "Flip Left to Right", icon: "swap", off: turns, run: () => stage.flip("flip_h") },
    { label: "Flip Top to Bottom", off: turns, run: () => stage.flip("flip_v") },
  ];
  const tableItems: Item[] = [
    { label: "Insert Row Above", icon: "insertRow", off: off || !table, run: () => void stage.table("insert_row", cell?.[0] ?? 0) },
    { label: "Insert Row Below", icon: "insertRow", off: off || !table, run: () => void stage.table("insert_row", (cell?.[0] ?? (one?.table?.rows.length ?? 1) - 1) + 1) },
    { label: "Insert Column Left", icon: "insertColumn", off: off || !table, run: () => void stage.table("insert_column", cell?.[1] ?? 0) },
    { label: "Insert Column Right", icon: "insertColumn", off: off || !table, run: () => void stage.table("insert_column", (cell?.[1] ?? (one?.table?.columns.length ?? 1) - 1) + 1) },
    "line",
    { label: "Delete Row", icon: "deleteRow", off: off || !cell || (one?.table?.rows.length ?? 0) < 2, run: () => cell && void stage.table("delete_row", cell[0]) },
    { label: "Delete Column", icon: "deleteColumn", off: off || !cell || (one?.table?.columns.length ?? 0) < 2, run: () => cell && void stage.table("delete_column", cell[1]) },
  ];
  const shapeItems: Item[] = [
    ...shapeKinds.map(([kind, label, icon]): Item => ({ label, icon, off, run: () => void stage.addShape(kind) })),
    "line",
    { label: "Line", icon: "line", off, run: () => void stage.addShape("line") },
    { label: "Arrow", icon: "arrow", off, run: () => void stage.addShape("arrow") },
  ];
  const layouts: Item[] = view.layouts.map((l) => ({ label: l.name, icon: "layout", off, run: () => void stage.addSlide(l.id) }));
  const slideItems: Item[] = [
    { label: "New Slide", icon: "addSlide", shortcut: "mod+enter", off, run: () => void stage.addSlide() },
    { label: "Duplicate Slide", icon: "copy", off, run: () => void stage.duplicateSlide() },
    { label: slide.hidden ? "Show in the Slide Show" : "Hide in the Slide Show", icon: slide.hidden ? "eye" : "hide", off, run: () => stage.hideSlide() },
    { label: "Move Slide Up", icon: "up", off: off || !stage.index, run: () => stage.moveSlide(slide.id, stage.index - 1) },
    { label: "Move Slide Down", icon: "down", off: off || stage.index === view.slides.length - 1, run: () => stage.moveSlide(slide.id, stage.index + 1) },
    { label: "Delete Slide", icon: "bin", danger: true, off: off || view.slides.length < 2, run: () => stage.deleteSlide() },
  ];
  const duplicate: Item = { label: "Duplicate", icon: "copy", shortcut: "mod+d", off, run: () => void (some ? stage.duplicate() : stage.duplicateSlide()) };
  const link: Item = { label: "Link…", icon: "link", shortcut: "mod+k", off: off || !texty, run: () => setAsking("link") };
  const alt: Item = { label: "Description…", icon: "eye", hint: "Read aloud to people who can’t see it", off: off || !one, run: () => setAsking("alt") };
  const present = (first: number, way: Way = "here") => void file.settle().then(() => (stage.leave(), setShow({ first, way })));
  const motion: Item = { label: "Transitions and Animations", icon: "motion", on: moving, off: locked, run: () => setMoving(!moving) };

  const menus = [
    {
      label: "Insert",
      items: [
        slideItems[0],
        "line",
        { label: "Text Box", icon: "textbox", off, run: () => void stage.addShape("text") },
        { label: "Picture…", icon: "image", off, run: () => setAsking("picture") },
        { label: "Table", icon: "table", off, run: () => void stage.addTable(3, 3) },
        { label: "Chart…", icon: "chart", off, run: () => (stage.pick([]), setAsking("chart")) },
        { label: "Linked Number…", icon: "number", shortcut: "mod+shift+k", off, run: () => setAsking("number") },
        link,
        "line",
        ...shapeItems,
      ] as Item[],
    },
    { label: "Format", items: [...text, "line", ...lines, "line", ...anchor, "line", ...lists, "line", alt] as Item[] },
    { label: "Arrange", items: [...order, "line", ...place, "line", ...turn] as Item[] },
    { label: "Table", items: tableItems },
    { label: "Slide", items: [...slideItems.slice(0, 2), ...slideItems.slice(2, 5), "line", ...layouts.map((l) => l && l !== "line" && { ...l, label: `New “${l.label}” Slide` }), "line", { label: "Theme…", icon: "theme", hint: "Colours and fonts of every slide", off, run: () => setAsking("theme") }, motion, "line", slideItems[5]] as Item[] },
  ];
  const setNotesShown = () => {
    localStorage.setItem("notes", notes ? "off" : "on");
    setNotes(!notes);
  };
  const viewItems: Item[] = [
    { label: "Present", icon: "play", shortcut: "F5", run: () => present(stage.index) },
    { label: "Present from the First Slide", shortcut: "shift+F5", run: () => present(0) },
    { label: "Present on Another Screen", icon: "screen", hint: "Notes and the next slide stay here", run: () => present(stage.index, "screen") },
    { label: "Practise with Notes", icon: "notes", run: () => present(stage.index, "practise") },
    "line",
    { label: "Notes", on: notes, run: setNotesShown },
    { label: "Zoom In", icon: "zoom", shortcut: "mod+=", run: () => setZoom(shown + 10) },
    { label: "Zoom Out", shortcut: "mod+-", run: () => setZoom(shown - 10) },
    { label: "Fit to Window", icon: "fit", shortcut: "mod+0", run: () => setZoom(0) },
  ];
  const chart = one?.chart && !off ? one : undefined;
  // Done by the browser, which tells the slide or the text being typed what to copy.
  const taking: Item[] = [
    { label: "Cut", icon: "cut", shortcut: "mod+x", off: off || !some, run: () => document.execCommand("cut") },
    { label: "Copy", icon: "copy", shortcut: "mod+c", off: !some, run: () => document.execCommand("copy") },
    { label: "Paste", icon: "paste", shortcut: "mod+v", off, run: () => void stage.pasteOwn().then((done) => (done ? undefined : paste()), sayWrong) },
  ];
  const context = (): Item[] => [
    ...(some ? taking : taking.slice(2)),
    some && duplicate,
    "line",
    chart && { label: "Change Data…", icon: "edit", run: () => setAsking("chart") },
    ...(table ? tableItems.slice(0, 4) : []),
    some && order[0],
    some && order[3],
    one && !one.table && alt,
    ...(!some ? slideItems.slice(0, 3) : []),
    "line",
    { label: "Comment", icon: "addComment", off, run: () => desk.write(stage.spot()) },
    !!one && !!marks.get(one.id)?.suggestion && { label: "Show Suggestions", icon: "changes", run: () => desk.show("suggestions") },
    some && { label: "Delete", icon: "bin", danger: true, off, run: () => void stage.remove() },
  ];

  const picture = (f?: File) => {
    setDropped(f);
    setAsking("picture");
  };
  useEffect(() => {
    if (!printing) return;
    const done = () => setPrinting(null);
    addEventListener("afterprint", done);
    // Two frames, so that every slide is drawn before the print dialog reads the page.
    requestAnimationFrame(() => requestAnimationFrame(() => void app("print", { size: null, wide: printing === "slides" }).catch((e) => (sayWrong(e), done()))));
    return () => removeEventListener("afterprint", done);
  }, [printing]);
  const print = (what: "slides" | "notes") => void file.settle().then(() => setPrinting(what));
  const colors = useMemo(() => view.colors.filter((c) => /^[0-9A-F]{6}$/i.test(c)).map((c) => c.toUpperCase()), [view.colors]);
  const first = styled[0];
  const href = look.link ?? "";

  return (
    <Around.Provider value={around}>
      <Frame
        file={file}
        desk={desk}
        menus={menus}
        edit={[duplicate, { label: "Delete", icon: "bin", off: off || !some, run: () => void stage.remove() }]}
        view={viewItems}
        extra={
          <span className="present-button">
            <Button look="primary" icon="play" onClick={() => present(stage.index)}>
              Present
            </Button>
            <Drop align="end" trigger={(open) => <button type="button" className="button primary" aria-label="More ways to present" aria-haspopup="menu" aria-expanded={open}><Icon name="down" size={16} /></button>}>
              <Items items={viewItems.slice(0, 4)} />
            </Drop>
          </span>
        }
        go={(t) => !stage.go(t) && say("That isn’t in the presentation any more.")}
        spot={() => stage.spot()}
        find={locked ? undefined : () => (stage.leave(), setSearching(true))}
        print={() => print("slides")}
        prints={[{ label: "Print with Notes…", run: () => print("notes") }]}
        exports={[
          { label: "PowerPoint Presentation", format: "", ending: "pptx", hint: "A copy, wherever you like" },
          { label: "Plain Text", format: "txt", ending: "txt", hint: "Every slide’s text and notes" },
        ]}
        shortcuts={[
          ["Type in the selected box", "enter"],
          ["Leave the text, then the selection", "Esc"],
          ["Select the next thing on the slide", "Tab"],
          ["Move by one point, or ten with Shift", "Arrows"],
          ["Next cell of a table", "Tab"],
          ["Move without snapping", `${keys("mod")} while dragging`],
          ["In a show: go to a slide", "Its number and Enter"],
          ["In a show: black screen", "B"],
        ]}
        toolbar={
          <>
            <Tool icon="undo" label="Undo" shortcut="mod+z" disabled={!file.undoable} onClick={() => void file.undo()} {...keepFocus} />
            <Tool icon="redo" label="Redo" shortcut="mod+shift+z" disabled={!file.redoable} onClick={() => void file.redo()} {...keepFocus} />
            <i />
            <button type="button" className="tool wide" data-tip="New slide" data-keys={keys("mod+enter")} onClick={() => void stage.addSlide()} {...keepFocus}>
              <Icon name="addSlide" /> New slide
            </button>
            <Drop trigger={(open) => <Tool icon="down" className="thin" label="New slide with a layout" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
              <Items items={layouts} />
            </Drop>
            <Drop panel="flyout" trigger={(open) => <Tool icon="theme" label="Theme" aria-expanded={open} aria-haspopup="true" {...keepFocus} />}>
              <ThemePick stage={stage} />
            </Drop>
            <Tool icon="motion" label="Transitions and animations" on={moving} onClick={() => setMoving(!moving)} {...keepFocus} />
            <i />
            <Tool icon="textbox" label="Text box" onClick={() => void stage.addShape("text")} {...keepFocus} />
            <Drop trigger={(open) => <Tool icon="shapes" label="Shapes" aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
              <Items items={shapeItems} />
            </Drop>
            <Tool icon="image" label="Picture" onClick={() => picture()} {...keepFocus} />
            <Drop panel={table ? "menu" : "flyout"} trigger={(open) => <Tool icon="table" label="Table" on={table} aria-expanded={open} aria-haspopup="true" {...keepFocus} />}>
              {table ? <Items items={tableItems} /> : <TableSize onPick={(r, c) => void stage.addTable(r, c)} />}
            </Drop>
            <Tool icon="chart" label={chart ? "Change chart data" : "Chart"} on={!!chart} onClick={() => setAsking("chart")} {...keepFocus} />
            <button type="button" className="tool wide" data-tip="Insert a number that follows a spreadsheet" data-keys={keys("mod+shift+k")} onClick={() => setAsking("number")} {...keepFocus}>
              <Icon name="number" /> Linked number
            </button>
            <i />
            <FontPick off={!texty} value={texty ? (look.font ?? view.fonts[0] ?? "") : ""} more={view.fonts} onPick={(f) => void stage.format("font", f)} />
            <SizePick off={!texty} value={Math.round((look.size ?? 18) * 10) / 10} onPick={(n) => void stage.format("size", n)} />
            {(["bold", "italic", "underline"] as const).map((k, n) => (
              <Tool key={k} icon={k} label={["Bold", "Italic", "Underline"][n]} shortcut={["mod+b", "mod+i", "mod+u"][n]} on={texty && !!look[k]} disabled={!texty} onClick={mark(k)} {...keepFocus} />
            ))}
            <ColorTool off={!texty} icon="textColor" label="Text colour" none="Automatic" value={look.color} extra={colors} onPick={(h) => void stage.format("color", h)} />
            <Tool icon="link" label="Link" shortcut="mod+k" on={!!href} disabled={!texty} onClick={() => setAsking("link")} {...keepFocus} />
            <Drop trigger={(open) => <Tool icon={({ center: "alignCenter", right: "alignRight", justify: "alignJustify" } as const)[look.align as "center"] ?? "alignLeft"} label="Text alignment" disabled={!texty} aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
              <Items items={[...lines, "line", ...anchor]} />
            </Drop>
            <Tool icon="bullets" label="Bulleted list" shortcut="mod+shift+8" on={texty && look.bullet} disabled={!texty} onClick={() => void stage.list(false)} {...keepFocus} />
            <Tool icon="numbers" label="Numbered list" shortcut="mod+shift+7" on={texty && look.numbered} disabled={!texty} onClick={() => void stage.list(true)} {...keepFocus} />
            <i />
            <ColorTool off={!styled.some((s) => s.kind === "shape")} icon="fill" label="Fill colour" none="No fill" value={first?.fill.color} extra={colors} onPick={(h) => void stage.style({ fill: h ?? "none" }, (s) => s.kind === "shape")} />
            <ColorTool off={!styled.length} icon="borderOutside" label="Outline colour" none="No outline" value={first?.line?.color} extra={colors} onPick={(h) => void stage.style(h ? { line: h, ...(!first?.line && { line_width: 1.5 }) } : { line: "none" })} />
            <Drop trigger={(open) => <Tool icon="lineWidth" label="Outline width" disabled={!styled.length} aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
              <Items items={[0.5, 1, 1.5, 2.25, 3, 4.5, 6].map((n) => ({ label: `${n} pt`, on: first?.line?.width === n, run: () => void stage.style({ line_width: n, ...(!first?.line && { line: view.colors[1] ?? "000000" }) }) }))} />
            </Drop>
            <Drop align="end" trigger={(open) => <Tool icon="toFront" label="Arrange" disabled={!some} aria-expanded={open} aria-haspopup="menu" {...keepFocus} />}>
              <Items items={[...order, "line", ...place, "line", ...turn]} />
            </Drop>
          </>
        }
        status={
          <>
            <span>
              Slide {stage.index + 1} of {view.slides.length}
              {slide.hidden && ", hidden"}
            </span>
            <span className="space" />
            <button type="button" className="toggle" aria-pressed={notes} onClick={setNotesShown}>
              <Icon name="notes" size={16} /> Notes
            </button>
            <Zoom value={shown} onPick={setZoom} fit={() => setZoom(0)} />
          </>
        }
      >
        <SlideList stage={stage} items={slideItems} waiting={waiting} />
        <div className="stage">
          <Surface stage={stage} zoom={zoom} onFit={setShown} around={lit} marks={marks} menu={context} onPicture={picture} />
          {notes && <Notes key={slide.id} stage={stage} find={searching ? finding : undefined} />}
        </div>
        {moving && !locked && <MotionPanel stage={stage} onClose={() => (setMoving(false), stage.focus())} />}
        <span className="unseen" role="status" aria-live="polite">{typing ? "" : stage.describe()}</span>
        {searching && !locked && <Find stage={stage} set={setFinding} showNotes={() => !notes && setNotesShown()} onClose={() => (setSearching(false), stage.focus())} />}
        {asking === "picture" && <PictureDialog first={dropped} onInsert={(p: Picture) => stage.addPicture(p)} onClose={() => (setAsking(null), setDropped(undefined))} />}
        {asking === "number" && <NumberDialog file={file.file} onInsert={stage.addNumber} onClose={() => setAsking(null)} />}
        {asking === "link" && <LinkDialog first={href} onSave={(u) => stage.link(u)} onClose={() => setAsking(null)} />}
        {asking === "chart" && <ChartDialog first={chart?.chart} colors={around.colors} onSave={(c) => stage.addChart(c, chart)} onClose={() => setAsking(null)} />}
        {asking === "theme" && (
          <Dialog title="Theme" onClose={() => setAsking(null)} className="theme-dialog">
            <div className="body">
              <ThemePick stage={stage} />
            </div>
          </Dialog>
        )}
        {asking === "alt" && one && <Describe s={one} onSave={(t) => void stage.style({ alt: t }, () => true)} onClose={() => setAsking(null)} />}
        {show && <Present file={file.id} view={view} around={around} first={show.first} way={show.way} onClose={(s) => (setShow(null), stage.open(s))} />}
        {printing && <PrintSlides view={view} notes={printing === "notes"} />}
      </Frame>
    </Around.Provider>
  );
}

/** Small pictures of every slide. Drag them, or use the keyboard, to put them in another order. */
function SlideList({ stage, items, waiting }: { stage: Stage; items: Item[]; waiting: Set<string> }) {
  useStage(stage);
  const { view, index, locked } = stage;
  const list = useRef<HTMLDivElement>(null);
  const held = useRef<string | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const size = useMemo((): [number, number] => [view.width, view.height], [view.width, view.height]);
  useEffect(() => void list.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" }), [index]);
  const focus = () => requestAnimationFrame(() => list.current?.querySelector<HTMLElement>("[aria-selected=true]")?.focus());
  const key = (e: KeyboardEvent) => {
    const by = { ArrowUp: -1, ArrowDown: 1, Home: -1e6, End: 1e6 }[e.key];
    if (e.metaKey || e.ctrlKey) return;
    if (by && e.altKey && !locked) stage.moveSlide(stage.slide.id, index + by);
    else if (by) stage.turn(by);
    else if (e.key === "Enter" && !locked) void stage.addSlide().then(focus);
    else if ((e.key === "Delete" || e.key === "Backspace") && !locked) stage.deleteSlide();
    else return;
    e.preventDefault();
    focus();
  };
  return (
    <div className="slide-list" role="listbox" aria-label="Slides" ref={list} onKeyDown={key}>
      {view.slides.map((s, i) => (
        <div
          key={s.id}
          role="option"
          aria-selected={i === index}
          aria-label={`Slide ${i + 1}${s.title ? `, ${s.title}` : ""}${s.hidden ? ", hidden in the slide show" : ""}${waiting.has(s.id) ? ", with comments or suggestions" : ""}`}
          tabIndex={i === index ? 0 : -1}
          data-over={over === i ? "" : undefined}
          className={s.hidden ? "hidden" : undefined}
          onClick={() => stage.open(s.id)}
          onContextMenu={(e) => {
            e.preventDefault();
            stage.open(s.id);
            setMenu({ x: e.clientX, y: e.clientY });
          }}
          draggable={!locked && view.slides.length > 1}
          onDragStart={(e) => {
            held.current = s.id;
            e.dataTransfer.effectAllowed = "move";
            e.dataTransfer.setData("text/plain", s.title);
          }}
          onDragOver={(e) => held.current && (e.preventDefault(), setOver(i))}
          onDragLeave={() => setOver(null)}
          onDrop={(e) => {
            e.preventDefault();
            if (held.current) stage.moveSlide(held.current, i);
            held.current = null;
            setOver(null);
          }}
          onDragEnd={() => ((held.current = null), setOver(null))}
        >
          <span className="no">
            {i + 1}
            {s.hidden && <Icon name="hide" size={16} />}
            {waiting.has(s.id) && <Icon name="comment" size={16} />}
          </span>
          <SlidePicture slide={s} size={size} width={168} />
        </div>
      ))}
      <PointMenu at={menu} items={items} onClose={() => setMenu(null)} />
    </div>
  );
}

function Notes({ stage, find }: { stage: Stage; find?: typeof none }) {
  const { slide, locked } = stage;
  const [text, setText] = useState(slide.notes);
  const mine = useRef(false);
  // Someone else's change shows up here unless this field is being typed in.
  useEffect(() => {
    if (!mine.current) setText(slide.notes);
  }, [slide.notes]);
  // A text field can't mark words in colour, so the marks are on a copy of the text behind it.
  const copy = useRef<HTMLDivElement>(null);
  const found = find ? hits(text, find.q, find.exact) : [];
  const n = find?.q.length ?? 0;
  useEffect(() => void (find?.at?.startsWith("notes:") && copy.current?.querySelector(".current")?.scrollIntoView({ block: "nearest" })), [find?.at]);
  return (
    <div className="slide-notes">
      {found.length > 0 && (
        <div className="copy" ref={copy} aria-hidden>
          {found.map((at, i) => (
            <span key={at}>
              {text.slice(i ? found[i - 1] + n : 0, at)}
              <mark className={find?.at === `notes:${i}` ? "found current" : "found"}>{text.slice(at, at + n)}</mark>
            </span>
          ))}
          {text.slice(found[found.length - 1] + n)}
        </div>
      )}
      <textarea
        onScroll={(e) => copy.current && (copy.current.scrollTop = e.currentTarget.scrollTop)}
        aria-label="Notes for this slide"
        placeholder="Notes for yourself. The audience doesn’t see them."
        value={text}
        readOnly={locked}
        maxLength={50_000}
        onFocus={() => stage.pick([])}
        onChange={(e) => {
          mine.current = true;
          setText(e.target.value);
          stage.setNotes(slide.id, e.target.value);
        }}
        onBlur={() => {
          mine.current = false;
          void stage.saveNotes();
        }}
      />
    </div>
  );
}

function Describe({ s, onSave, onClose }: { s: Shape; onSave: (t: string) => void; onClose: () => void }) {
  const [text, setText] = useState(s.alt);
  return (
    <Dialog title="Description" onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          onClose();
          if (text.trim() !== s.alt) onSave(text.trim());
        }}
      >
        <div className="body">
          <Field label="What it shows" value={text} maxLength={400} hint="Read aloud to people who can’t see it." onChange={(e) => setText(e.target.value)} />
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

type Hit = { slide: string; shape: string | null; cell: [number, number] | null; paragraph: number; n: number; start: number };
/** Every place where the text is found: in boxes, tables and notes. */
function search(view: DeckView, q: string, exact: boolean): Hit[] {
  const out: Hit[] = [];
  const inside = (t: TextBody, at: Omit<Hit, "paragraph" | "n" | "start">) => t.paragraphs.forEach((p, i) => hits(p.runs.map((r) => r.text).join(""), q, exact).forEach((start, n) => out.push({ ...at, paragraph: i, n, start })));
  for (const s of view.slides) {
    for (const x of s.shapes) {
      if (x.fixed || !canType(x)) continue;
      if (x.text) inside(x.text, { slide: s.id, shape: x.id, cell: null });
      x.table?.rows.forEach((r, i) => r.cells.forEach((c, j) => !c.covered && inside(c.text, { slide: s.id, shape: x.id, cell: [i, j] })));
    }
    hits(s.notes, q, exact).forEach((start, n) => out.push({ slide: s.id, shape: null, cell: null, paragraph: 0, n, start }));
  }
  return out;
}
/** Swaps a stretch of characters, which may run over several pieces of text. */
function swap(runs: SlideRun[], start: number, length: number, by: string): SlideRun[] {
  let at = 0;
  let put = false;
  return runs
    .map((r) => {
      const [a, b] = [Math.max(0, start - at), Math.min(r.text.length, start + length - at)];
      at += r.text.length;
      if (a >= b) return r;
      const text = r.text.slice(0, a) + (put ? "" : by) + r.text.slice(b);
      put = true;
      // A number that was typed over no longer follows its spreadsheet.
      return { ...r, text, figure: undefined };
    })
    .filter((r) => r.text || r.figure);
}

function Find({ stage, set, showNotes, onClose }: { stage: Stage; set: (f: typeof none) => void; showNotes: () => void; onClose: () => void }) {
  useStage(stage);
  const found = useRef<Hit[]>([]);
  const last = useRef({ q: "", exact: false });
  const show = (i: number) => {
    const h = found.current[i];
    if (!h) return;
    stage.open(h.slide);
    stage.pick(h.shape ? [h.shape] : []);
    if (!h.shape) showNotes();
    set({ ...last.current, at: h.shape ? `${h.slide}/${h.shape}${h.cell ? `/${h.cell}` : ""}/${h.paragraph}:${h.n}` : `notes:${h.n}` });
  };
  /** From the last match back, so that the places before it stay where they are. */
  const change = (list: Hit[], by: string): Op[] => {
    const ops: Op[] = [];
    const groups = Map.groupBy(list, (h) => `${h.slide}/${h.shape}/${h.cell}`);
    for (const g of groups.values()) {
      const { slide, shape, cell } = g[0];
      const s = stage.view.slides.find((x) => x.id === slide);
      if (!s) continue;
      if (!shape) {
        const notes = [...g].sort((a, b) => b.start - a.start).reduce((t, h) => t.slice(0, h.start) + by + t.slice(h.start + last.current.q.length), s.notes);
        ops.push({ op: "set_notes", slide, text: notes });
        continue;
      }
      const x = s.shapes.find((y) => y.id === shape && !y.fixed);
      const t = cell ? x?.table?.rows[cell[0]]?.cells[cell[1]]?.text : x?.text;
      if (!t) continue;
      const paragraphs = editsFrom(t);
      for (const h of [...g].sort((a, b) => b.start - a.start)) paragraphs[h.paragraph].runs = swap(paragraphs[h.paragraph].runs, h.start, last.current.q.length, by);
      ops.push({ op: "set_shape_text", slide, shape, ...(cell && { cell }), paragraphs, ...(t.scale < 1 && { scale: t.scale }) });
    }
    return ops;
  };
  return (
    <FindBar
      version={stage.view}
      on={{
        search: (q, exact) => {
          last.current = { q, exact };
          set({ q, exact, at: null });
          found.current = q ? search(stage.view, q, exact) : [];
          return found.current.length;
        },
        show,
        replace: (i, by) => found.current[i] && void stage.put(change([found.current[i]], by)),
        replaceAll: (by) => {
          const n = found.current.length;
          void stage.put(change(found.current, by));
          return n;
        },
        close: onClose,
      }}
    />
  );
}

/** Every slide on paper: one to a page on its side, or two if the person turns the paper upright. */
function PrintSlides({ view, notes }: { view: DeckView; notes: boolean }) {
  return (
    <div className={`print-slides${notes ? " with-notes" : ""}`} style={{ "--w": `${view.width}px`, "--ratio": view.width / view.height, "--fit": Math.min(1, view.width / view.height / 1.5) } as React.CSSProperties}>
      {view.slides.map((s, i) =>
        s.hidden ? null : (
          <section key={s.id}>
            <SlidePicture slide={s} size={[view.width, view.height]} width={view.width} />
            {notes && (
              <>
                <p>{s.notes}</p>
                <small>{i + 1}</small>
              </>
            )}
          </section>
        ),
      )}
    </div>
  );
}

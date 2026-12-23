import { type PointerEvent as Point, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { follow } from "../editor/Frame";
import { type Item, PointMenu, sayWrong, Tool } from "../ui/kit";
import { isMod } from "../words";
import { Around, background, ShapeView } from "./Slide";
import { angle, around, type Box, boxOf, ends, type Guides, guidesOf, lineBox, resize, snap } from "./shape";
import { canType, textOf, type Stage } from "./stage";

export const useStage = (s: Stage) => useSyncExternalStore(s.watch, s.number);
/** What is waiting on an object: a suggestion, a comment, or a change that isn't sent yet. */
export type Mark = { suggestion?: string; comment?: string; draft?: boolean; focus?: boolean };

type At = { x: number; y: number };
type Grab = { from: At; screen: At; moved: boolean } & (
  | { kind: "move"; id: string; boxes: Map<string, Box>; guides: Guides; again: boolean; target: Element }
  | { kind: "size"; id: string; hx: number; hy: number; box: Box; guides: Guides; picture: boolean }
  | { kind: "turn"; id: string; box: Box }
  | { kind: "end"; id: string; end: 0 | 1; other: At; guides: Guides }
  | { kind: "column"; id: string; n: number; columns: number[] }
  | { kind: "area"; had: string[]; /** What a click without dragging selects. */ over?: string; target: Element }
);
const handles: [number, number][] = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];
const cursors = ["ns-resize", "nesw-resize", "ew-resize", "nwse-resize"];
const cursorOf = (hx: number, hy: number, turn: number) => cursors[Math.round(((Math.atan2(hx, -hy) * 180) / Math.PI + turn + 360) / 45) % 4];
const straight = (name: string) => name === "line" || name === "straightConnector1";
const near = 6;

/** The open slide, with everything that can be done to it by hand. `zoom` 0 fits it to the window. */
export function Surface({ stage, zoom, onFit, around: a, marks, menu, onPicture }: { stage: Stage; zoom: number; onFit: (z: number) => void; around: Around; marks: Map<string, Mark>; menu: () => Item[]; onPicture: (f: File) => void }) {
  useStage(stage);
  const { view, slide, locked, typing } = stage;
  const area = useRef<HTMLDivElement>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState<[number, number]>([0, 0]);
  useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    const read = () => setRoom([el.offsetWidth, el.offsetHeight]);
    read();
    const o = new ResizeObserver(read);
    o.observe(el);
    return () => o.disconnect();
  }, []);
  const fit = Math.max(0.1, Math.min((room[0] - 56) / view.width, (room[1] - 48) / view.height));
  const k = zoom ? (zoom / 100) * (96 / 72) : fit;
  useEffect(() => onFit(Math.round(((k * 72) / 96) * 100)), [k, onFit]);

  const grab = useRef<Grab | null>(null);
  const [marquee, setMarquee] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const [point, setPoint] = useState<{ x: number; y: number } | null>(null);
  const [columns, setColumns] = useState<number[] | null>(null);
  const place = (e: { clientX: number; clientY: number }): At => {
    const r = sheet.current?.getBoundingClientRect() ?? { left: 0, top: 0 };
    return { x: (e.clientX - r.left) / k, y: (e.clientY - r.top) / k };
  };
  const guides = (skip: string[]) => guidesOf(stage.shapes.filter((s) => !skip.includes(s.id)).map((s) => around([boxOf(s)])), view.width, view.height);

  const down = (e: Point<HTMLDivElement>) => {
    const target = e.target as Element;
    if (target.closest(".flag")) return;
    const id = target.closest<HTMLElement>("[data-shape]")?.dataset.shape;
    const own = target.closest<HTMLElement>("[data-handle]")?.dataset.handle;
    if (target.closest(".typing") && e.button === 0 && !own) {
      const link = isMod(e) && target.closest(".link")?.getAttribute("title");
      if (link) follow(link);
      if (target.closest(".figure")) stage.desk.show("numbers");
      return;
    }
    const from = place(e);
    const base = { from, screen: { x: e.clientX, y: e.clientY }, moved: false };
    if (e.button === 2) {
      if (id && !stage.picked.includes(id)) stage.pick([id]);
      else if (!id && !own) stage.pick([]);
      return;
    }
    if (e.button !== 0) return;
    const one = stage.chosen[0];
    if (own && one && !locked) {
      const box = stage.box(one);
      const others = guides([one.id]);
      if (own === "turn") grab.current = { ...base, kind: "turn", id: one.id, box };
      else if (own === "edge") grab.current = { ...base, kind: "move", id: one.id, boxes: new Map([[one.id, box]]), guides: others, again: false, target };
      else if (own.startsWith("end")) grab.current = { ...base, kind: "end", id: one.id, end: own === "end0" ? 0 : 1, other: ends(box)[own === "end0" ? 1 : 0], guides: others };
      else if (own.startsWith("column")) grab.current = { ...base, kind: "column", id: one.id, n: Number(own.slice(6)), columns: one.table?.columns ?? [] };
      else {
        const [hx, hy] = own.split(",").map(Number);
        grab.current = { ...base, kind: "size", id: one.id, hx, hy, box: one.table ? { ...box, h: Math.max(tall, box.h) } : box, guides: others, picture: one.kind === "picture" };
      }
      if (own !== "edge") stage.leave(true);
    } else if (id) {
      const again = stage.picked.length === 1 && stage.picked[0] === id;
      if (e.shiftKey || isMod(e)) {
        stage.toggle(id);
        stage.focus();
        return;
      }
      if (typing?.shape === id && !typing.cell) return stage.focus();
      const s = stage.shape(id);
      const fresh = !stage.picked.includes(id);
      if (fresh) stage.pick([id]);
      // The empty part of a box nobody can see: dragging there draws a frame around things.
      const unseen = s?.kind === "shape" && !s.line && !s.fill.color && !s.fill.gradient && !s.fill.image && !target.closest(".flow p > *");
      if (fresh && unseen) {
        grab.current = { ...base, kind: "area", had: [], over: id, target };
        stage.focus();
        e.currentTarget.setPointerCapture(e.pointerId);
        return;
      }
      const boxes = new Map(stage.chosen.map((s) => [s.id, stage.box(s)]));
      grab.current = { ...base, kind: "move", id, boxes, guides: guides([...boxes.keys()]), again, target };
    } else {
      grab.current = { ...base, kind: "area", had: e.shiftKey ? stage.picked : [], target };
      if (!e.shiftKey) stage.pick([]);
    }
    if (!stage.typing) stage.focus();
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const move = (e: Point<HTMLDivElement>) => {
    const g = grab.current;
    if (!g) return;
    // The button was let go where this window didn't hear about it, such as over another app.
    if (!e.buttons) return g.moved ? up(e) : void (grab.current = null);
    if (!g.moved && Math.hypot(e.clientX - g.screen.x, e.clientY - g.screen.y) < 4) return;
    g.moved = true;
    const p = place(e);
    let by = { x: p.x - g.from.x, y: p.y - g.from.y };
    const free = isMod(e);
    if (g.kind === "area") {
      const box = { x: Math.min(p.x, g.from.x), y: Math.min(p.y, g.from.y), w: Math.abs(by.x), h: Math.abs(by.y) };
      setMarquee(box);
      const inside = stage.shapes.filter((s) => {
        const r = around([boxOf(s)]);
        return r.x >= box.x && r.y >= box.y && r.x + r.w <= box.x + box.w && r.y + r.h <= box.y + box.h;
      });
      return stage.pick([...new Set([...g.had, ...inside.map((s) => s.id)])]);
    }
    if (locked) return;
    if (g.kind === "column") {
      const next = [...g.columns];
      const last = g.n === next.length - 1;
      // Two neighbours share the room between them. Only the last edge makes the table wider.
      const d = Math.max(12 - next[g.n], last ? by.x : Math.min(by.x, next[g.n + 1] - 12));
      next[g.n] += d;
      if (!last) next[g.n + 1] -= d;
      return setColumns(next);
    }
    let on: Guides = { x: [], y: [] };
    if (g.kind === "move") {
      if (stage.typing) stage.leave(true);
      if (e.shiftKey) by = Math.abs(by.x) > Math.abs(by.y) ? { x: by.x, y: 0 } : { x: 0, y: by.y };
      const r = around([...g.boxes.values()]);
      if (!free) {
        const [sx, sy] = [snap([r.x + by.x, r.x + r.w / 2 + by.x, r.x + r.w + by.x], g.guides.x, near / k), snap([r.y + by.y, r.y + r.h / 2 + by.y, r.y + r.h + by.y], g.guides.y, near / k)];
        if (!e.shiftKey || by.x) (by.x += sx.by), (on.x = sx.on);
        if (!e.shiftKey || by.y) (by.y += sy.by), (on.y = sy.on);
      }
      for (const [id, b] of g.boxes) stage.live.set(id, { ...b, x: b.x + by.x, y: b.y + by.y });
    } else if (g.kind === "turn") {
      let a = angle(g.box, p);
      const step = e.shiftKey ? 15 : 45;
      const close = Math.round(a / step) * step;
      if (e.shiftKey || (!free && Math.abs(a - close) < 3)) a = close;
      stage.live.set(g.id, { ...g.box, rotation: (a + 360) % 360 });
    } else if (g.kind === "end") {
      let to = p;
      if (e.shiftKey) {
        const [dx, dy] = [p.x - g.other.x, p.y - g.other.y];
        const [n, turn] = [Math.hypot(dx, dy), (Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * Math.PI) / 4];
        to = { x: g.other.x + Math.cos(turn) * n, y: g.other.y + Math.sin(turn) * n };
      } else if (!free) {
        const [sx, sy] = [snap([p.x], [...g.guides.x, g.other.x], near / k), snap([p.y], [...g.guides.y, g.other.y], near / k)];
        to = { x: p.x + sx.by, y: p.y + sy.by };
        on = { x: sx.on, y: sy.on };
      }
      stage.live.set(g.id, g.end ? lineBox(g.other, to) : lineBox(to, g.other));
    } else {
      const keep = (g.picture && !!g.hx && !!g.hy) !== e.shiftKey;
      if (!free && !g.box.rotation && !keep) {
        const edge = { x: g.hx > 0 ? g.box.x + g.box.w : g.box.x, y: g.hy > 0 ? g.box.y + g.box.h : g.box.y };
        const [sx, sy] = [g.hx ? snap([edge.x + by.x], g.guides.x, near / k) : { by: 0, on: [] }, g.hy ? snap([edge.y + by.y], g.guides.y, near / k) : { by: 0, on: [] }];
        by = { x: by.x + sx.by, y: by.y + sy.by };
        on = { x: sx.on, y: sy.on };
      }
      stage.live.set(g.id, resize(g.box, g.hx, g.hy, by, keep));
    }
    stage.guides = on;
    stage.changed();
  };

  const up = (e: Point<HTMLDivElement>) => {
    const g = grab.current;
    grab.current = null;
    setMarquee(null);
    if (!g) return;
    if (g.kind === "column") {
      if (columns) void stage.sizeColumns(columns).finally(() => setColumns(null));
      return;
    }
    if (g.moved) {
      if (g.kind !== "area" && !locked) void stage.place();
      return;
    }
    if (locked || (g.kind !== "move" && g.kind !== "area")) return;
    const id = g.kind === "move" ? g.id : g.over;
    const s = id && stage.shape(id);
    if (!s) return;
    if (g.kind === "move" && g.boxes.size > 1) return stage.pick([id]);
    const cell = g.target.closest<HTMLElement>("[data-cell]")?.dataset.cell?.split(",").map(Number) as [number, number] | undefined;
    const blank = !!s.prompt && !textOf(s);
    const again = g.kind === "move" && g.again;
    if (g.target.closest(".figure") && again) stage.desk.show("numbers");
    if (canType(s) && (again || blank) && !g.target.closest("[data-handle]")) stage.type(id, { left: e.clientX, top: e.clientY }, cell ?? null);
  };

  const keys = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return;
    const some = stage.picked.length > 0;
    const arrow = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    const done = () => e.preventDefault();
    if (isMod(e)) {
      if (e.key.toLowerCase() === "a" && !e.shiftKey && !e.altKey) (stage.pick(stage.shapes.map((s) => s.id)), done());
      return;
    }
    if (arrow && some && !locked) (stage.nudge(arrow[0] * (e.shiftKey ? 10 : 1), arrow[1] * (e.shiftKey ? 10 : 1)), done());
    else if (arrow) (stage.turn(arrow[0] + arrow[1]), done());
    else if (e.key === "PageUp" || e.key === "PageDown") (stage.turn(e.key === "PageUp" ? -1 : 1), done());
    else if (e.key === "Home" || e.key === "End") (stage.turn(e.key === "Home" ? -1e6 : 1e6), done());
    else if (e.key === "Tab") (stage.cycle(e.shiftKey ? -1 : 1), done());
    // While a menu is open, Escape only closes that.
    else if (e.key === "Escape") document.querySelector("[popover=auto]:popover-open") || (stage.pick([]), done());
    else if ((e.key === "Backspace" || e.key === "Delete") && some && !locked) (void stage.remove(), done());
    else if ((e.key === "Enter" || e.key === "F2") && some) (stage.type(stage.picked[0], "end"), done());
  };
  /** Letters typed while a box is selected open it and go after its text. */
  const letters = (el: HTMLTextAreaElement) => {
    const text = el.value;
    el.value = "";
    if (text && stage.picked.length === 1) stage.type(stage.picked[0], "end", null, text);
  };

  const chosen = stage.chosen;
  const one = chosen.length === 1 ? chosen[0] : null;
  const look = useMemo(() => ({ ...a, prompts: !locked }), [a, locked]);
  const [w, h] = [view.width * k, view.height * k];
  // Rows grow with their text, so a table can be taller than the file says.
  const [tall, setTall] = useState(0);
  useLayoutEffect(() => {
    setTall(one?.table ? (sheet.current?.querySelector<HTMLElement>(`[data-shape="${CSS.escape(one.id)}"] table`)?.offsetHeight ?? 0) : 0);
  });
  const frame = (b: Box) => ({ left: b.x * k, top: b.y * k, width: b.w * k, height: b.h * k, transform: b.rotation ? `rotate(${b.rotation}deg)` : undefined });
  return (
    <div
      className="slide-area"
      data-fit={zoom ? undefined : ""}
      ref={area}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={() => {
        grab.current = null;
        stage.live.clear();
        stage.guides = { x: [], y: [] };
        setMarquee(null);
        setColumns(null);
        stage.changed();
      }}
      onMouseDown={(e) => !(e.target as Element).closest(".typing") && e.preventDefault()}
      onContextMenu={(e) => {
        if (stage.typing && (e.target as Element).closest(".typing")) return;
        e.preventDefault();
        setPoint({ x: e.clientX, y: e.clientY });
      }}
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault();
        const f = [...e.dataTransfer.files].find((x) => x.type.startsWith("image/"));
        if (f && !locked) onPicture(f);
      }}
    >
      <textarea
        className="slide-input"
        ref={(el) => {
          stage.input = el;
        }}
        aria-label={stage.describe()}
        onInput={(e) => !(e.nativeEvent as InputEvent).isComposing && letters(e.currentTarget)}
        onCompositionEnd={(e) => letters(e.currentTarget)}
        onKeyDown={keys}
        onCopy={(e) => (e.preventDefault(), stage.copy(e.clipboardData, false))}
        onCut={(e) => (e.preventDefault(), stage.copy(e.clipboardData, !locked))}
        onPaste={(e) => {
          e.preventDefault();
          if (!locked) void stage.paste(e.clipboardData).then((f) => f && onPicture(f), sayWrong);
        }}
      />
      <div className="slide-sheet" ref={sheet} style={{ width: w, height: h }}>
        <Around.Provider value={look}>
          <div className="slide" key={slide.id} style={{ width: view.width, height: view.height, transform: `scale(${k})`, ...background(slide.background, a) }}>
            {slide.shapes.map((s, i) => {
              const on = !s.fixed && typing?.shape === s.id ? typing : null;
              let shown = s.fixed ? s : (stage.fresh.get(s.id) ?? s);
              if (columns && one?.id === s.id && shown.table) shown = { ...shown, table: { ...shown.table, columns } };
              return <ShapeView key={`${s.fixed ? "f" : ""}${s.id} ${i}`} s={shown} slide={slide.id} box={s.fixed ? undefined : stage.live.get(s.id)} typing={on && (on.cell ?? true)} editor={on && <Editor key={on.n} stage={stage} />} />;
            })}
          </div>
        </Around.Provider>
        <div className="over">
          {stage.shapes.map((s) => {
            const m = marks.get(s.id);
            if (!m) return null;
            const b = around([stage.box(s)]);
            return (
              <div key={s.id} className={`flagged${m.focus ? " focus" : ""}${m.suggestion || m.draft ? " suggested" : ""}`} style={{ left: b.x * k, top: b.y * k, width: b.w * k, height: b.h * k }}>
                {(m.comment || m.suggestion) && (
                  <span className="flag">
                    {m.suggestion && <Tool icon="changes" label="Show the suggestion" onClick={() => (stage.desk.show("suggestions"), stage.desk.setFocus(m.suggestion ?? null))} />}
                    {m.comment && <Tool icon="comment" label="Show the comment" onClick={() => (stage.desk.show("comments"), stage.desk.setFocus(m.comment ?? null))} />}
                  </span>
                )}
              </div>
            );
          })}
          {chosen.map((s) => {
            const b = one?.table && !stage.live.has(s.id) ? { ...stage.box(s), h: Math.max(tall, s.h) } : stage.box(s);
            const line = s.kind === "line" && straight(s.geometry);
            const [bw, bh] = [b.w * k, b.h * k];
            if (line && one && !locked)
              return ends(b).map((p, i) => <i key={i} className="handle round" data-handle={`end${i}`} style={{ left: p.x * k, top: p.y * k, cursor: "move" }} />);
            let x = 0;
            return (
              <div key={s.id} className={`frame${typing?.shape === s.id ? " on" : ""}`} style={frame(b)}>
                {one && !locked && typing?.shape === s.id && ["top", "right", "bottom", "left"].map((e) => <b key={e} data-handle="edge" data-side={e} />)}
                {one && !locked && !typing && s.table && !b.rotation && (columns ?? s.table.columns).map((c, n) => ((x += c * k), (<u key={n} data-handle={`column${n}`} style={{ left: x }} />)))}
                {one &&
                  !locked &&
                  handles.map(([hx, hy]) => {
                    // Handles in the middle of a side need room for themselves.
                    if ((!hx && bw < 34) || (!hy && bh < 34)) return null;
                    return <i key={`${hx}${hy}`} className="handle" data-handle={`${hx},${hy}`} style={{ left: `${(hx + 1) * 50}%`, top: `${(hy + 1) * 50}%`, cursor: cursorOf(hx, hy, b.rotation) }} />;
                  })}
                {one && !locked && !s.table && !s.chart && <i className="handle round turn" data-handle="turn" />}
              </div>
            );
          })}
          {stage.guides.x.map((x) => (
            <s key={`x${x}`} className="snap" style={{ left: x * k, top: 0, bottom: 0 }} />
          ))}
          {stage.guides.y.map((y) => (
            <s key={`y${y}`} className="snap" style={{ top: y * k, left: 0, right: 0 }} />
          ))}
          {marquee && <div className="marquee" style={{ left: marquee.x * k, top: marquee.y * k, width: marquee.w * k, height: marquee.h * k }} />}
        </div>
      </div>
      <PointMenu at={point} items={point ? menu() : []} onClose={() => setPoint(null)} />
    </div>
  );
}

/** Where the cursor is. The text lives in the editor from here until it closes. */
function Editor({ stage }: { stage: Stage }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => (ref.current ? stage.mount(ref.current) : undefined), [stage]);
  return <div ref={ref} className="typing" />;
}

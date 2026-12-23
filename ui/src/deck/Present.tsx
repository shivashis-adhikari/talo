import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { app, type Cue, cue, hearCues, native } from "../api";
import { follow } from "../editor/Frame";
import { setFullScreen } from "../editor/menus";
import { OpenFile, useOpenFile } from "../editor/file";
import type { DeckView, Slide } from "../types";
import { Button, Icon, sayWrong, Tool } from "../ui/kit";
import { count } from "../words";
import { arrive, beats, pose, timed } from "./motion";
import { Around, aroundOf, SlidePicture } from "./Slide";
import { take } from "./stage";

const clock = (s: number) => `${s >= 3600 ? `${Math.floor(s / 3600)}:` : ""}${String(Math.floor(s / 60) % 60).padStart(s >= 3600 ? 2 : 1, "0")}:${String(s % 60).padStart(2, "0")}`;

function useWindow(): [number, number] {
  const [size, set] = useState<[number, number]>([innerWidth, innerHeight]);
  useEffect(() => {
    const read = () => set([innerWidth, innerHeight]);
    addEventListener("resize", read);
    return () => removeEventListener("resize", read);
  }, []);
  return size;
}

/** One slide of a show, with its animations up to `beat`. A new slide arrives the way it says it does. */
function Moving({ slide, beat, forward, size, width }: { slide: Slide; beat: number; forward: boolean; size: [number, number]; width: number }) {
  const [pair, setPair] = useState<{ now: Slide; old: Slide | null }>({ now: slide, old: null });
  if (pair.now !== slide) setPair({ now: slide, old: pair.now.id === slide.id ? pair.old : forward ? pair.now : null });
  const now = useRef<HTMLDivElement>(null);
  const old = useRef<HTMLDivElement>(null);
  const seen = useRef({ id: "", beat: -1 });
  const { transition } = slide;
  useLayoutEffect(() => {
    if (old.current && pair.old) pose(old.current, pair.old, beats(pair.old.steps).length, size, false);
    const was = seen.current;
    seen.current = { id: slide.id, beat };
    const fresh = was.id !== slide.id;
    const go = () => now.current && pose(now.current, slide, beat, size, forward && (fresh || beat === was.beat + 1));
    if (!fresh || !now.current || !old.current || !transition) return void go();
    // What starts with the slide waits until the slide has arrived.
    pose(now.current, slide, beat, size, false);
    let on = true;
    void arrive(now.current, old.current, transition).then(() => {
      if (!on) return;
      setPair((p) => ({ ...p, old: null }));
      go();
    });
    return () => void (on = false);
  }, [slide.id, beat, width]);
  return (
    <div className="moving" style={{ width, height: (size[1] / size[0]) * width }}>
      {pair.old && (
        <div ref={old} key={pair.old.id}>
          <SlidePicture slide={pair.old} size={size} width={width} />
        </div>
      )}
      <div ref={now} key={slide.id}>
        <SlidePicture slide={slide} size={size} width={width} />
      </div>
    </div>
  );
}

export type Way = "here" | "practise" | "screen";

/** The slides, one at a time. To practise, or when the slides are on another screen, this window has
    the notes, the next slide and a clock. */
export function Present({ file, view, around, first, way, onClose }: { file: string; view: DeckView; around: Around; first: number; way: Way; onClose: (slide: string) => void }) {
  // The slide the show starts from is always in it, even if it is hidden.
  const list = useMemo(() => view.slides.map((s, i) => ({ s, n: i + 1 })).filter((x, i) => !x.s.hidden || i === first), [view, first]);
  const [{ at, beat, forward }, setAt] = useState(() => ({ at: list.findIndex((x) => x.n === first + 1), beat: 0, forward: true }));
  const [black, setBlack] = useState(false);
  const [quiet, setQuiet] = useState(false);
  const [seconds, setSeconds] = useState(0);
  const [running, setRunning] = useState(true);
  const root = useRef<HTMLDivElement>(null);
  const typed = useRef("");
  const [w, h] = useWindow();
  const here = way === "here";
  const over = at >= list.length;
  const now = list[Math.min(at, list.length - 1)];
  const next = list[at + 1];
  const clicks = beats(now.s.steps).length - 1;
  const last = way === "practise" ? list.length - 1 : list.length;
  const jump = (i: number) => setAt({ at: i, beat: 0, forward: false });
  const step = (by: number) => {
    setBlack(false);
    setAt((p) => {
      const all = beats(list[Math.min(p.at, list.length - 1)].s.steps).length - 1;
      if (by > 0) {
        if (p.at < list.length && p.beat < all) return { ...p, beat: p.beat + 1, forward: true };
        return p.at >= last ? p : { at: p.at + 1, beat: p.at + 1 < list.length ? 0 : all, forward: true };
      }
      if (p.at < list.length && p.beat > 0) return { ...p, beat: p.beat - 1, forward: false };
      const i = Math.max(0, p.at - 1);
      return i === p.at ? p : { at: i, beat: beats(list[i].s.steps).length - 1, forward: false };
    });
  };
  const close = () => onClose(now.s.id);
  const press = (k: string) => {
    if (["ArrowRight", "ArrowDown", "PageDown", " ", "n"].includes(k) || (k === "Enter" && !typed.current)) step(1);
    else if (["ArrowLeft", "ArrowUp", "PageUp", "Backspace", "p"].includes(k)) step(-1);
    else if (k === "Home") jump(0);
    else if (k === "End") jump(list.length - 1);
    else if (k === "Escape") close();
    else if (k === "b" || k === "." || k === "B") setBlack((x) => !x);
    else if (k === "Enter") {
      const i = list.findIndex((x) => x.n === Number(typed.current));
      if (i >= 0) jump(i);
      setBlack(false);
    } else if (k === "Tab") return false;
    typed.current = /^\d$/.test(k) ? typed.current + k : "";
    return true;
  };
  const click = () => {
    if (over) close();
    // A slide that moves on by itself can say that clicks do nothing.
    else if (beat < clicks || now.s.transition?.click !== false) step(1);
  };
  const live = useRef({ step, close, press, click });
  live.current = { step, close, press, click };

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    root.current?.focus();
    if (here) void setFullScreen(true)?.catch(() => {});
    const left = () => !document.fullscreenElement && live.current.close();
    if (here) document.addEventListener("fullscreenchange", left);
    return () => {
      document.removeEventListener("fullscreenchange", left);
      if (here) void setFullScreen(false)?.catch(() => {});
      before?.focus();
    };
  }, [here]);

  // The window on the other screen only shows what it is told to.
  const told: Cue = { file, say: "now", slide: now.s.id, beat, forward, black, over };
  const tell = useRef(told);
  tell.current = told;
  useEffect(() => {
    if (way === "screen") cue(tell.current);
  }, [way, now.s.id, beat, forward, black, over]);
  useEffect(() => {
    if (way !== "screen") return;
    const stop = hearCues((c) => {
      if (c.file !== file) return;
      if (c.say === "ready") cue(tell.current);
      else if (c.say === "click") live.current.click();
      else if (c.say === "key") live.current.press(c.key);
    });
    const shown = native ? app("open_show", { id: file }) : Promise.resolve(void window.open(`?file=${file}&show=1`, "show", "width=960,height=560"));
    shown.catch((e) => (sayWrong(e), live.current.close()));
    return () => {
      stop();
      cue({ file, say: "end" });
      if (native) void app("close_show", { id: file }).catch(() => {});
    };
  }, [way, file]);

  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => clearInterval(t);
  }, [running]);
  // Some slides move on by themselves, once what is on them has played.
  useEffect(() => {
    const after = now.s.transition?.after;
    if (after === undefined || over || !forward || black) return;
    const played = timed(beats(now.s.steps)[beat] ?? []).end;
    const t = setTimeout(() => live.current.step(1), Math.max(beat ? 0 : after * 1000, played + (now.s.transition?.seconds ?? 0) * 1000));
    return () => clearTimeout(t);
  }, [now.s, beat, over, forward, black]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // The rest of the window sleeps during the show, its shortcuts included.
      if (e.metaKey || e.ctrlKey) return;
      if ((e.target as Element).closest?.("button") && (e.key === "Enter" || e.key === " ")) return;
      e.stopImmediatePropagation();
      if (live.current.press(e.key)) e.preventDefault();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, []);
  useEffect(() => {
    if (!here) return;
    let t = 0;
    const wake = () => {
      setQuiet(false);
      clearTimeout(t);
      t = window.setTimeout(() => setQuiet(true), 2500);
    };
    wake();
    addEventListener("pointermove", wake);
    return () => {
      clearTimeout(t);
      removeEventListener("pointermove", wake);
    };
  }, [here]);

  const pressed = (e: React.MouseEvent) => {
    const url = (e.target as Element).closest<HTMLElement>("[data-href]")?.dataset.href;
    if (url) follow(url);
    else click();
  };
  const size: [number, number] = [view.width, view.height];
  const say = (
    <span className="unseen" role="status" aria-live="polite">
      {over ? "End of the slides" : `Slide ${now.n}${now.s.title ? `, ${now.s.title}` : ""}`}
    </span>
  );
  if (here)
    return (
      <div className="present" ref={root} tabIndex={-1} role="dialog" aria-modal="true" aria-label="Slide show" data-quiet={quiet ? "" : undefined} onClick={pressed} onContextMenu={(e) => (e.preventDefault(), step(-1))}>
        {say}
        <Around.Provider value={around}>{over ? <p>End of the slides. Click to go back.</p> : !black && <Moving slide={now.s} beat={beat} forward={forward} size={size} width={wide(size, w, h)} />}</Around.Provider>
      </div>
    );
  const title = way === "screen" ? "Slide show on the other screen" : "Practise with notes";
  return (
    <div className="present practise" ref={root} tabIndex={-1} role="dialog" aria-modal="true" aria-label={title}>
      {say}
      <Around.Provider value={around}>
        <header>
          <span className="time">
            <Icon name="clock" /> <b>{clock(seconds)}</b>
            <Button onClick={() => setRunning(!running)}>{running ? "Pause" : "Carry on"}</Button>
            <Button onClick={() => setSeconds(0)}>Start over</Button>
          </span>
          <span className="time">
            {way === "screen" && (
              <Button aria-pressed={black} onClick={() => setBlack(!black)}>
                {black ? "Show the slide" : "Black screen"}
              </Button>
            )}
            <Button onClick={close}>{way === "screen" ? "End show" : "Done"}</Button>
          </span>
        </header>
        <section onClick={pressed} data-off={black || over ? "" : undefined}>
          <Moving slide={now.s} beat={beat} forward={forward} size={size} width={wide(size, w * 0.64 - 48, h - 132)} />
        </section>
        <aside>
          <h3>Next</h3>
          {next ? <SlidePicture slide={next.s} size={size} width={Math.min(w * 0.36 - 40, 340)} /> : <p>This is the last slide.</p>}
          <h3>Notes</h3>
          <div className="said">{now.s.notes || <span>No notes for this slide.</span>}</div>
        </aside>
        <footer>
          <Tool icon="left" label="Back" disabled={!at && !beat} onClick={() => step(-1)} />
          <span>{over ? "End of the slides" : `Slide ${now.n} of ${view.slides.length}${beat < clicks ? `, ${count(clicks - beat, "animation")} to go` : ""}`}</span>
          <Tool icon="right" label="Forward" disabled={at >= last && (over || beat >= clicks)} onClick={() => step(1)} />
        </footer>
      </Around.Provider>
    </div>
  );
}
const wide = (size: [number, number], room: number, tall: number) => Math.floor(Math.min(room, (tall * size[0]) / size[1]));

/** What people see on the other screen. The window with the notes decides what that is. */
export function Audience({ id }: { id: string }) {
  const [file] = useState(() => new OpenFile<DeckView>(id, take));
  useOpenFile(file);
  const [now, setNow] = useState<Extract<Cue, { say: "now" }> | null>(null);
  const [w, h] = useWindow();
  useEffect(() => {
    const stop = hearCues((c) => {
      if (c.file !== id) return;
      if (c.say === "now") setNow(c);
      else if (c.say === "end") setNow(null);
    });
    cue({ file: id, say: "ready" });
    const key = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey) return;
      e.preventDefault();
      cue({ file: id, say: "key", key: e.key });
    };
    addEventListener("keydown", key);
    return () => {
      stop();
      removeEventListener("keydown", key);
    };
  }, [id]);
  const view = file.ready ? file.view : null;
  const around = useMemo(() => view && aroundOf(view, id, file.stamp), [view, id, file.stamp]);
  const slide = view?.slides.find((s) => s.id === now?.slide);
  return (
    <div className="present" data-quiet="" onClick={() => cue({ file: id, say: "click" })} onContextMenu={(e) => e.preventDefault()}>
      {view && around && now && slide && !now.black && !now.over && (
        <Around.Provider value={around}>
          <Moving slide={slide} beat={now.beat} forward={now.forward} size={[view.width, view.height]} width={wide([view.width, view.height], w, h)} />
        </Around.Provider>
      )}
    </div>
  );
}

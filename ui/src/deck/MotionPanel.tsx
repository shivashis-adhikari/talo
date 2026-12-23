import { useState } from "react";
import type { Side, Step, Transition } from "../types";
import { Button, Check, confirm, Icon, Pick, Tool } from "../ui/kit";
import { beats, pose, unpose } from "./motion";
import type { Stage } from "./stage";
import { useStage } from "./Surface";

const sides: [Side, string][] = [["left", "From the left"], ["right", "From the right"], ["top", "From the top"], ["bottom", "From the bottom"]];
const away: [Side, string][] = [["left", "To the left"], ["right", "To the right"], ["top", "To the top"], ["bottom", "To the bottom"]];
const effects: Record<Step["effect"], string> = { appear: "Appear", fade: "Fade", fly: "Fly", wipe: "Wipe", zoom: "Zoom" };
const starts: [Step["start"], string][] = [["click", "On a click"], ["with", "With the one before"], ["after", "After the one before"]];

/** A number of seconds, sent once it has been typed. */
function Seconds({ label, value, onPick }: { label: string; value: number; onPick: (n: number) => void }) {
  const send = (el: HTMLInputElement) => {
    // An empty box, or something that isn't a number, goes back to what it was.
    const n = el.value.trim() ? Math.round(Math.min(60, Math.max(0, Number(el.value))) * 100) / 100 : value;
    el.value = String(n);
    if (n !== value) onPick(n);
  };
  return (
    <label className="seconds">
      <span>{label}</span>
      <input key={value} type="number" min={0} max={60} step={0.25} defaultValue={value} onBlur={(e) => send(e.target)} onKeyDown={(e) => e.key === "Enter" && send(e.currentTarget)} />
    </label>
  );
}

/** How a slide arrives, and what comes and goes on it. */
export function MotionPanel({ stage, onClose }: { stage: Stage; onClose: () => void }) {
  useStage(stage);
  const { slide, chosen, view } = stage;
  const { steps } = slide;
  const [open, setOpen] = useState<{ slide: string; at: number } | null>(null);
  const [playing, setPlaying] = useState(false);
  const t: Transition = slide.transition ?? { effect: "none", seconds: 0.5, click: true };
  const at = open?.slide === slide.id && open.at < steps.length ? open.at : -1;
  const now = steps[at];

  const arrive = (more: Partial<Transition>, all = false) => {
    const next = { ...t, ...more };
    if (next.effect === "push" || next.effect === "wipe" || next.effect === "cover") next.from ??= "right";
    else delete next.from;
    void stage.put([{ op: "set_transition", slides: all ? [] : [slide.id], transition: next.effect === "none" && next.after === undefined ? null : next }]);
  };
  const write = (list: Step[], pick = at) => {
    setOpen({ slide: slide.id, at: pick });
    void stage.put([{ op: "set_animations", slide: slide.id, steps: list }]);
  };
  const change = (more: Partial<Step>) => {
    const next = { ...now, ...more };
    if (next.effect === "fly" || next.effect === "wipe") next.from ??= "bottom";
    else delete next.from;
    if (next.effect === "appear") next.seconds = 0;
    else if (now.effect === "appear") next.seconds ||= 0.5;
    write(steps.with(at, next));
  };
  const add = () => write([...steps, ...chosen.map((s, i): Step => ({ shape: s.id, effect: "fade", start: i ? "with" : "click", seconds: 0.5, delay: 0 }))], steps.length);
  const move = (by: number) => {
    const list = [...steps];
    list.splice(at + by, 0, ...list.splice(at, 1));
    write(list, at + by);
  };
  const shape = now && slide.shapes.find((s) => s.id === now.shape);
  const lines = shape?.text?.paragraphs.flatMap((p, i) => (p.runs.length ? [i] : [])) ?? [];
  /** The lines of a text arrive one after the other instead of all at once, or the other way round. */
  const apart = (yes: boolean) => {
    const rest = steps.filter((s, i) => i === at || !(s.shape === now.shape && s.paragraph !== undefined && !!s.out === !!now.out));
    const i = rest.indexOf(now);
    const { paragraph: _, ...whole } = now;
    write(rest.toSpliced(i, 1, ...(yes ? lines.map((p): Step => ({ ...whole, paragraph: p })) : [whole])), i);
  };
  const play = async () => {
    const root = document.querySelector<HTMLElement>(".slide-area .slide");
    if (!root || playing) return;
    stage.pick([]);
    setPlaying(true);
    for (const n of beats(steps).keys()) {
      const ms = pose(root, slide, n, [view.width, view.height], true);
      await new Promise((done) => setTimeout(done, ms + 350));
    }
    unpose(root);
    setPlaying(false);
  };
  const nameOf = (s: Step) => {
    const x = slide.shapes.find((o) => o.id === s.shape);
    const text = s.paragraph === undefined ? x?.text?.paragraphs.flatMap((p) => p.runs.map((r) => r.text)).join("") : x?.text?.paragraphs[s.paragraph]?.runs.map((r) => r.text).join("");
    return text?.trim().slice(0, 60) || x?.alt || x?.name || "Object";
  };
  let click = 0;

  return (
    <aside className="panel motion" aria-label="Transitions and animations">
      <header>
        <h2>Motion</h2>
        <Tool icon="close" label="Close" onClick={onClose} />
      </header>
      <div className="panel-body">
        <h3>When this slide arrives</h3>
        <Pick label="Transition" value={t.effect} options={[["none", "No transition"], ["fade", "Fade"], ["push", "Push"], ["wipe", "Wipe"], ["cover", "Cover"], ...(t.effect === "other" ? ([["other", "Made in PowerPoint"]] as [Transition["effect"], string][]) : [])]} onChange={(effect) => effect !== "other" && arrive({ effect })} />
        {t.from && <Pick label="Direction" value={t.from} options={sides} onChange={(from) => arrive({ from })} />}
        {t.effect !== "none" && t.effect !== "other" && <Seconds label="Seconds it takes" value={t.seconds} onPick={(seconds) => arrive({ seconds })} />}
        {t.effect !== "other" && (
          <>
            <Check label="Move on without a click" checked={t.after !== undefined} onChange={(e) => arrive({ after: e.target.checked ? 5 : undefined })} />
            {t.after !== undefined && <Seconds label="Seconds until then" value={t.after} onPick={(after) => arrive({ after })} />}
            {view.slides.length > 1 && <Button onClick={() => arrive({}, true)}>Use on every slide</Button>}
          </>
        )}

        <h3>On this slide</h3>
        {slide.steps_fixed ? (
          <>
            <p className="hint">Some of these animations were made in PowerPoint and can only be changed there. TALO keeps them as they are.</p>
            <Button icon="bin" onClick={() => void confirm({ title: "Remove all animations?", body: "Everything on this slide will be there from the start.", action: "Remove", danger: true }).then((yes) => yes && write([], -1))}>
              Remove them all
            </Button>
          </>
        ) : (
          <>
            {steps.length > 0 && (
              <ol>
                {steps.map((s, i) => {
                  if (s.start === "click") click++;
                  return (
                    <li key={i}>
                      <button type="button" aria-pressed={i === at} onClick={() => (setOpen({ slide: slide.id, at: i }), stage.pick([s.shape]))}>
                        <b>{s.start === "click" ? click : ""}</b>
                        <span>
                          {nameOf(s)}
                          <small>
                            {s.out ? `${s.effect === "appear" ? "Disappear" : `${effects[s.effect]} out`}` : effects[s.effect]}
                            {s.start === "with" ? ", with the one before" : s.start === "after" ? ", after the one before" : ""}
                          </small>
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ol>
            )}
            {now && (
              <div className="step">
                <div className="row tight">
                  <Tool icon="up" label="Earlier" disabled={!at} onClick={() => move(-1)} />
                  <Tool icon="down" label="Later" disabled={at === steps.length - 1} onClick={() => move(1)} />
                  <Tool icon="bin" label="Remove animation" onClick={() => write(steps.toSpliced(at, 1), -1)} />
                </div>
                <Pick label="Arrives or leaves" value={now.out ? "out" : "in"} options={[["in", "Arrives"], ["out", "Leaves"]]} onChange={(x) => change({ out: x === "out" })} />
                <Pick label="Effect" value={now.effect} options={Object.entries(effects) as [Step["effect"], string][]} onChange={(effect) => change({ effect })} />
                {now.from && <Pick label="Direction" value={now.from} options={now.out ? away : sides} onChange={(from) => change({ from })} />}
                <Pick label="Starts" value={now.start} options={starts} onChange={(start) => change({ start })} />
                {now.effect !== "appear" && <Seconds label="Seconds it takes" value={now.seconds} onPick={(seconds) => change({ seconds })} />}
                <Seconds label="Seconds to wait first" value={now.delay} onPick={(delay) => change({ delay })} />
                {lines.length > 1 && <Check label="One line at a time" checked={now.paragraph !== undefined} onChange={(e) => apart(e.target.checked)} />}
              </div>
            )}
            <div className="row tight">
              <Button icon="add" disabled={!chosen.length} onClick={add}>
                Add animation
              </Button>
              {steps.length > 0 && (
                <Button icon="play" disabled={playing} onClick={() => void play()}>
                  Play
                </Button>
              )}
            </div>
            {!chosen.length && !steps.length && (
              <p className="hint">
                <Icon name="textbox" /> Select something on the slide first. Then choose how it appears.
              </p>
            )}
          </>
        )}
      </div>
    </aside>
  );
}

import type { Side, Slide, Step, Transition } from "../types";

/** The animations of a slide by click. The first group starts together with the slide and may be empty. */
export function beats(steps: Step[]): Step[][] {
  const out: Step[][] = [[]];
  for (const s of steps) s.start === "click" ? out.push([s]) : out[out.length - 1].push(s);
  return out;
}
/** When each animation of a group starts, in milliseconds, and when all of them are over. */
export function timed(group: Step[]): { starts: number[]; end: number } {
  let since = 0;
  let end = 0;
  const starts = group.map((s) => {
    if (s.start === "after") since = end;
    const at = since + s.delay * 1000;
    end = Math.max(end, at + s.seconds * 1000);
    return at;
  });
  return { starts, end };
}
const keyOf = (s: Step) => `${s.shape} ${s.paragraph ?? ""}`;
/** What can't be seen after `beat` clicks. */
export function unseen(steps: Step[], beat: number): Set<string> {
  const out = new Set<string>();
  const met = new Set<string>();
  for (const s of steps) {
    if (!met.has(keyOf(s)) && !s.out) out.add(keyOf(s));
    met.add(keyOf(s));
  }
  for (const s of beats(steps).slice(0, beat + 1).flat()) s.out ? out.add(keyOf(s)) : out.delete(keyOf(s));
  return out;
}

const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const opened = "inset(-20px)";
const shut: Record<Side, string> = { left: "inset(-20px calc(100% + 20px) -20px -20px)", right: "inset(-20px -20px -20px calc(100% + 20px))", top: "inset(-20px -20px calc(100% + 20px) -20px)", bottom: "inset(calc(100% + 20px) -20px -20px -20px)" };

/** Puts everything on a drawn slide the way it is after `beat` clicks. With `play` the last of those
    clicks is acted out. Gives back how long that takes, in milliseconds. */
export function pose(root: HTMLElement, slide: Slide, beat: number, size: [number, number], play: boolean): number {
  const at = (s: Step) => {
    const el = root.querySelector<HTMLElement>(`[data-shape="${CSS.escape(s.shape)}"]`);
    return s.paragraph === undefined ? el : (el?.querySelectorAll<HTMLElement>(":scope > .body > .flow > p")[s.paragraph] ?? null);
  };
  for (const a of root.getAnimations({ subtree: true })) a.cancel();
  const hidden = unseen(slide.steps, beat);
  for (const s of slide.steps) {
    const el = at(s);
    if (el) el.style.visibility = hidden.has(keyOf(s)) ? "hidden" : "";
  }
  const group = beats(slide.steps)[beat] ?? [];
  if (!play || !group.length || calm()) return 0;
  const { starts, end } = timed(group);
  for (const [i, s] of group.entries()) {
    const el = at(s);
    const shape = slide.shapes.find((x) => x.id === s.shape);
    if (!el || !shape) continue;
    const from = s.from ?? "bottom";
    const [w, h] = size;
    const away = { left: `${-shape.x - shape.w}px 0px`, right: `${w - shape.x}px 0px`, top: `0px ${-shape.y - shape.h}px`, bottom: `0px ${h - shape.y}px` }[from];
    const off: Keyframe | null = { appear: null, fade: { opacity: 0 }, fly: { translate: away }, wipe: { clipPath: shut[from] }, zoom: { scale: 0 } }[s.effect];
    const on: Keyframe | null = { appear: null, fade: { opacity: 1 }, fly: { translate: "0px 0px" }, wipe: { clipPath: opened }, zoom: { scale: 1 } }[s.effect];
    const duration = s.seconds * 1000;
    // Until its turn comes, a thing that arrives isn't there yet, and one that leaves still is.
    const wait = starts[i] + (s.out ? duration : 0);
    if (wait) el.animate([{ visibility: s.out ? "visible" : "hidden" }, { visibility: s.out ? "visible" : "hidden" }], { duration: wait });
    if (off && on && duration) el.animate(s.out ? [on, off] : [off, on], { duration, delay: starts[i], easing: s.effect === "fly" || s.effect === "zoom" ? "cubic-bezier(0.2, 0.7, 0.2, 1)" : "linear" });
  }
  return end;
}
/** Takes away what `pose` did. */
export function unpose(root: HTMLElement) {
  for (const a of root.getAnimations({ subtree: true })) a.cancel();
  for (const el of root.querySelectorAll<HTMLElement>("[data-shape], [data-shape] .flow > p")) el.style.visibility = "";
}

/** Acts out how one slide takes the place of another. */
export function arrive(now: HTMLElement, old: HTMLElement, t: Transition): Promise<unknown> {
  if (t.effect === "none" || !t.seconds || calm()) return Promise.resolve();
  const from = t.from ?? "right";
  const out = { left: "-100% 0", right: "100% 0", top: "0 -100%", bottom: "0 100%" };
  const back = { left: "right", right: "left", top: "bottom", bottom: "top" } as const;
  const how: KeyframeAnimationOptions = { duration: t.seconds * 1000, easing: t.effect === "push" || t.effect === "cover" ? "cubic-bezier(0.4, 0, 0.2, 1)" : "linear" };
  const run = [now.animate({ push: [{ translate: out[from] }, { translate: "0 0" }], cover: [{ translate: out[from] }, { translate: "0 0" }], wipe: [{ clipPath: shut[from] }, { clipPath: opened }] }[t.effect as string] ?? [{ opacity: 0 }, { opacity: 1 }], how)];
  if (t.effect === "push") run.push(old.animate([{ translate: "0 0" }, { translate: out[back[from]] }], how));
  return Promise.allSettled(run.map((a) => a.finished));
}

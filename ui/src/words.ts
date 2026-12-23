import type { Kind } from "./types";

const day = 86_400_000;
const time = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const near = new Intl.DateTimeFormat(undefined, { weekday: "long" });
const thisYear = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
const older = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric" });
const full = new Intl.DateTimeFormat(undefined, { dateStyle: "long", timeStyle: "short" });

export function when(at: number, now = Date.now()): string {
  const then = new Date(at);
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  if (now - at < 60_000) return "Just now";
  if (at >= midnight) return time.format(then);
  if (at >= midnight - day) return "Yesterday";
  if (at >= midnight - 6 * day) return near.format(then);
  return then.getFullYear() === new Date(now).getFullYear() ? thisYear.format(then) : older.format(then);
}
export const exactly = (at: number) => full.format(new Date(at));
export const timeOf = (at: number) => time.format(new Date(at));
export function dayOf(at: number, now = Date.now()): string {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  if (at >= midnight) return "Today";
  if (at >= midnight - day) return "Yesterday";
  return new Date(at).getFullYear() === new Date(now).getFullYear() ? new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" }).format(new Date(at)) : older.format(new Date(at));
}

export const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;
export const appOf: Record<Kind, "folio" | "grid" | "deck"> = { docx: "folio", xlsx: "grid", pptx: "deck" };
export const thing: Record<Kind, string> = { docx: "document", xlsx: "spreadsheet", pptx: "presentation" };
export const initials = (name: string) =>
  name
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => [...w][0])
    .filter((_, i, all) => i === 0 || i === all.length - 1)
    .join("")
    .toUpperCase();

export const mac = /Mac/.test(navigator.platform);
/** Shows a shortcut the way the person's keyboard labels it: `mod+shift+z`. */
export const keys = (s: string) =>
  s
    .split("+")
    .map((k) => ({ mod: mac ? "⌘" : "Ctrl", shift: mac ? "⇧" : "Shift", alt: mac ? "⌥" : "Alt", enter: mac ? "↩" : "Enter", delete: mac ? "⌫" : "Delete" })[k] ?? k.toUpperCase())
    .join(mac ? "" : "+");
export const isMod = (e: { metaKey: boolean; ctrlKey: boolean }) => (mac ? e.metaKey : e.ctrlKey);

/** Search answers mark what was found with two control characters. */
export const split = (text: string) => text.split(/\u0002|\u0003/).map((part, i) => ({ part, hit: i % 2 === 1 }));

export const bytes = (n: number) => (n < 1_000_000 ? `${Math.max(1, Math.round(n / 1000))} KB` : n < 1_000_000_000 ? `${(n / 1_000_000).toFixed(1)} MB` : `${(n / 1_000_000_000).toFixed(1)} GB`);
/** Who did something, including the assistant they did it with. */
export const who = (x: { name: string; via: string | null }) => x.via ?? x.name;

/** Splits text into the parts two versions share and the parts only one has. */
export type Piece = { text: string; kind: "same" | "gone" | "new" };
export function compare(before: string, after: string): Piece[] {
  const cut = (t: string) => t.match(/\s+|\p{Sc}?\p{N}+(?:[.,'’]\p{N}+)*%?|[\p{L}\p{N}]+(?:[.,'’][\p{L}\p{N}]+)*|./gsu) ?? [];
  const a = cut(before);
  const b = cut(after);
  const out: Piece[] = [];
  const add = (text: string, kind: Piece["kind"]) => {
    const last = out.at(-1);
    if (last?.kind === kind) last.text += text;
    else if (text) out.push({ text, kind });
  };
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const x = a.slice(start, a.length - end);
  const y = b.slice(start, b.length - end);
  add(a.slice(0, start).join(""), "same");
  if (x.length * y.length > 400_000) {
    add(x.join(""), "gone");
    add(y.join(""), "new");
  } else {
    const w = y.length + 1;
    const best = new Uint32Array((x.length + 1) * w);
    for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) best[i * w + j] = x[i] === y[j] ? best[(i + 1) * w + j + 1] + 1 : Math.max(best[(i + 1) * w + j], best[i * w + j + 1]);
    let i = 0;
    let j = 0;
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) {
        add(x[i++], "same");
        j++;
      } else if (i < x.length && (j === y.length || best[(i + 1) * w + j] >= best[i * w + j + 1])) add(x[i++], "gone");
      else add(y[j++], "new");
    }
  }
  add(a.slice(a.length - end).join(""), "same");
  // A lone space between two changes reads better as part of them.
  const joined: Piece[] = [];
  for (let k = 0; k < out.length; k++) {
    const p = out[k];
    if (p.kind === "same" && /^\s+$/.test(p.text) && k > 0 && k < out.length - 1) joined.push({ text: p.text, kind: "gone" }, { text: p.text, kind: "new" });
    else joined.push(p);
  }
  const done: Piece[] = [];
  let gone = "";
  let fresh = "";
  const flush = () => {
    if (gone) done.push({ text: gone, kind: "gone" });
    if (fresh) done.push({ text: fresh, kind: "new" });
    gone = fresh = "";
  };
  for (const p of joined) {
    if (p.kind === "gone") gone += p.text;
    else if (p.kind === "new") fresh += p.text;
    else {
      flush();
      done.push(p);
    }
  }
  flush();
  return done;
}

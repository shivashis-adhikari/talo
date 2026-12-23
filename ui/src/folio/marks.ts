import type { Node } from "prosemirror-model";
import { Plugin, PluginKey } from "prosemirror-state";
import { Decoration, DecorationSet } from "prosemirror-view";
import type { Comment, ListLevel, Suggestion } from "../types";
import { compare } from "../words.ts";

const fallback: Record<string, ListLevel[]> = {
  bullet: ["•", "–", "▪", "▪", "▪", "▪", "▪", "▪", "▪"].map((text, i) => ({ format: "bullet", text, start: 1, left: 36 * (i + 1), hanging: 18 })),
  number: Array.from({ length: 9 }, (_, i) => ({ format: ["decimal", "lowerLetter", "lowerRoman"][i % 3], text: `%${i + 1}.`, start: 1, left: 36 * (i + 1), hanging: 18 })),
};
export const levelsOf = (lists: Record<string, ListLevel[]>, num: string) => lists[num] ?? fallback[num] ?? fallback.bullet;

const roman = (n: number) => {
  let out = "";
  for (const [v, s] of [[1000, "m"], [900, "cm"], [500, "d"], [400, "cd"], [100, "c"], [90, "xc"], [50, "l"], [40, "xl"], [10, "x"], [9, "ix"], [5, "v"], [4, "iv"], [1, "i"]] as const) while (n >= v) (out += s), (n -= v);
  return out;
};
const letters = (n: number) => String.fromCharCode(97 + ((n - 1) % 26)).repeat(Math.floor((n - 1) / 26) + 1);
export function numeral(n: number, format: string): string {
  if (format === "lowerLetter") return letters(n);
  if (format === "upperLetter") return letters(n).toUpperCase();
  if (format === "lowerRoman") return roman(n);
  if (format === "upperRoman") return roman(n).toUpperCase();
  if (format === "decimalZero") return String(n).padStart(2, "0");
  return format === "none" ? "" : String(n);
}

/** Symbol fonts put their bullets at private code points that other fonts don't have. */
const bullet = (t: string) => (/[\uf000-\uf0ff]/.test(t) || t === "o" ? ({ "\uf0a7": "▪", o: "◦", "\uf0fc": "✓", "\uf0d8": "➢" }[t] ?? "•") : t);

/** The bullet or number of every list paragraph, and where it goes. */
export function markers(doc: Node, lists: Record<string, ListLevel[]>): { pos: number; node: Node; text: string; level: ListLevel }[] {
  const counts = new Map<string, number[]>();
  const out: { pos: number; node: Node; text: string; level: ListLevel }[] = [];
  doc.descendants((node, pos) => {
    if (node.type.name !== "paragraph") return true;
    const l = node.attrs.list as { num: string; level: number } | null;
    if (!l) return false;
    const levels = levelsOf(lists, l.num);
    const level = levels[Math.min(l.level, levels.length - 1)];
    const n = counts.get(l.num) ?? [];
    counts.set(l.num, n);
    n[l.level] = (n[l.level] ?? level.start - 1) + 1;
    n.length = l.level + 1;
    const text = level.format === "bullet" ? bullet(level.text) : level.text.replace(/%(\d)/g, (_, d) => numeral(n[d - 1] ?? levels[d - 1]?.start ?? 1, levels[d - 1]?.format ?? "decimal"));
    out.push({ pos, node, text, level });
    return false;
  });
  return out;
}

/** The text of a paragraph as the library sees it, and where each character sits in the editor. */
export function textOf(p: Node): { text: string; at: number[] } {
  let text = "";
  const at: number[] = [];
  p.forEach((c, offset) => {
    if (c.marks.some((m) => m.type.name === "tracked" && String(m.attrs.kind).startsWith("del"))) return;
    const t = c.isText ? (c.text ?? "") : c.type.name === "hard_break" ? "\n" : c.type.name === "figure" ? c.attrs.text : ["footnote", "symbol"].includes(c.attrs.kind) ? "" : (c.attrs.text ?? "");
    for (let i = 0; i < t.length; i++) at.push(offset + (c.isText ? i : 0));
    text += t;
  });
  at.push(p.content.size);
  return { text, at };
}
/** Positions in characters, as the library counts them, against positions in JavaScript text. */
export const units = (text: string, chars: number) => [...text].slice(0, chars).join("").length;

export type Extras = { lists: Record<string, ListLevel[]>; suggestions: Suggestion[]; comments: Comment[]; focus: string | null; found: { from: number; to: number }[]; current: number; quiet: boolean };
export const extrasKey = new PluginKey<{ set: DecorationSet; extras: Extras }>("extras");

function decorate(doc: Node, x: Extras): DecorationSet {
  const all: Decoration[] = markers(doc, x.lists).map(({ pos, node, text, level }) =>
    Decoration.node(pos, pos + node.nodeSize, { "data-marker": text, style: `${node.attrs.indent == null ? `padding-left:${level.left}pt;text-indent:0;` : "text-indent:0;"}--hang:${level.hanging}pt` }),
  );
  // In a table of contents the page numbers stand at the right, behind a row of dots.
  doc.forEach((p, pos) => {
    if (!p.attrs.locked || !p.isTextblock) return;
    const { text, at } = textOf(p);
    const tab = /\t\w+$/.exec(text)?.index;
    if (tab === undefined) return;
    all.push(Decoration.node(pos, pos + p.nodeSize, { class: "contents-line" }), Decoration.inline(pos + 1 + at[tab], pos + 2 + at[tab], { class: "leader" }));
  });
  const suggested = new Map<string, { s: Suggestion; n: number }[]>();
  if (!x.quiet) for (const s of x.suggestions) for (const i of s.items) if (i.state === "open") for (const d of i.diff) suggested.set(d.target, [...(suggested.get(d.target) ?? []), { s, n: i.n }]);
  const threads = new Map<string, Comment[]>();
  if (!x.quiet) for (const c of x.comments) if (!c.parent && !c.resolved && c.target) threads.set(c.target, [...(threads.get(c.target) ?? []), c]);
  if (suggested.size || threads.size)
    doc.descendants((node, pos) => {
      const id = node.attrs.id as string | undefined;
      if (!id) return true;
      for (const { s, n } of suggested.get(id) ?? []) {
        const d = s.items.find((i) => i.n === n)?.diff.find((c) => c.target === id);
        if (!d) continue;
        const on = x.focus === s.id ? " focus" : "";
        if (s.reason === "link")
          node.forEach((c, at) => void (c.type.name === "figure" && c.attrs.text === d.before && all.push(Decoration.node(pos + 1 + at, pos + 2 + at, { class: "behind", "data-tip": `Now ${d.after} in the spreadsheet` }))));
        all.push(Decoration.node(pos, pos + node.nodeSize, { class: `suggested${on}`, "data-suggestion": s.id }));
        const t = node.type.name === "paragraph" ? textOf(node) : null;
        if (t && d.before && t.text === d.before) {
          let k = 0;
          const attrs = { "data-suggestion": s.id };
          for (const p of compare(d.before, d.after)) {
            const here = pos + 1 + t.at[k];
            if (p.kind === "new") all.push(Decoration.widget(here, () => Object.assign(document.createElement("ins"), { textContent: p.text, className: `proposal${on}` }), { side: 1, key: `${s.id}${n}${k}${p.text}${on}`, ...attrs }));
            else {
              k += p.text.length;
              if (p.kind === "gone") all.push(Decoration.inline(here, pos + 1 + t.at[k], { nodeName: "del", class: `proposal${on}`, ...attrs }));
            }
          }
        }
      }
      for (const c of threads.get(id) ?? []) {
        const on = x.focus === c.id ? " focus" : "";
        const t = node.type.name === "paragraph" ? textOf(node) : null;
        const k = t && c.quote ? t.text.indexOf(c.quote) : -1;
        if (t && k >= 0) all.push(Decoration.inline(pos + 1 + t.at[k], pos + 1 + t.at[k + c.quote.length], { class: `commented${on}`, "data-comment": c.id }));
        else all.push(Decoration.node(pos, pos + node.nodeSize, { class: `commented${on}`, "data-comment": c.id }));
      }
      return true;
    });
  x.found.forEach((f, i) => f.to <= doc.content.size && all.push(Decoration.inline(f.from, f.to, { class: i === x.current ? "found current" : "found" })));
  return DecorationSet.create(doc, all);
}

export const extrasPlugin = (first: Extras) =>
  new Plugin({
    key: extrasKey,
    state: {
      init: (_, s) => ({ extras: first, set: decorate(s.doc, first) }),
      apply(tr, old) {
        const now = tr.getMeta(extrasKey) as Partial<Extras> | undefined;
        if (!now && !tr.docChanged) return old;
        const extras = now ? { ...old.extras, ...now } : old.extras;
        // Worked out again for the whole document after each edit. Mapping the old ones
        // is the next step if very long documents turn out slow.
        return { extras, set: decorate(tr.doc, extras) };
      },
    },
    props: { decorations: (s) => extrasKey.getState(s)?.set },
  });

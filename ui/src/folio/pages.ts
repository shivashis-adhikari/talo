import type { Node } from "prosemirror-model";
import { Plugin, PluginKey } from "prosemirror-state";
import { Decoration, DecorationSet, type EditorView } from "prosemirror-view";
import type { DocStyle, Page } from "../types";
import { askFonts, onFont } from "./fonts";

/** Space put into the text to push what follows onto the next page. */
type Gap = { pos: number; kind: "block" | "row" | "line"; size: number; jump: number; page: number };
export type Pages = { count: number; notes: string[][] };
export type Setup = { page: Page; styles: Map<string, DocStyle>; footnotes: Record<string, string> };

export const px = (pt: number) => (pt * 96) / 72;
export const pagesKey = new PluginKey<{ gaps: Gap[]; set: DecorationSet }>("pages");

/** The page a place in the text is on, from 1. */
export const pageAt = (view: EditorView, pos: number) => pagesKey.getState(view.state)?.gaps.findLast((g) => g.pos <= pos)?.page ?? 1;

function draw(g: Gap): HTMLElement {
  const height = `calc(${g.size.toFixed(2)}px + ${g.jump} * var(--page-gap))`;
  if (g.kind === "row") {
    const tr = document.createElement("tr");
    const td = document.createElement("td");
    tr.className = "gap";
    td.colSpan = 100;
    td.style.height = height;
    tr.append(td);
    return tr;
  }
  const el = document.createElement(g.kind === "line" ? "span" : "div");
  el.className = "gap";
  el.style.height = height;
  el.contentEditable = "false";
  return el;
}

/** Works out where pages end, the way a word processor does: lines are not split, a heading stays
    with what follows it, and a paragraph never leaves a single line behind. */
function layout(view: EditorView, setup: Setup, noteHeight: (id: string) => number): { gaps: Gap[]; pages: Pages } {
  const { page, styles } = setup;
  const root = view.dom;
  const base = root.getBoundingClientRect();
  const scale = base.width / root.offsetWidth || 1;
  const y = (v: number) => (v - base.top) / scale;
  const sheet = px(page.height);
  const room = Math.max(60, sheet - px(page.top) - px(page.bottom));

  type Item = { node: Node; pos: number; el: HTMLElement; top: number; bottom: number; mt: number; mb: number; notes: string[]; keep: boolean };
  const items: Item[] = [];
  view.state.doc.forEach((node, pos) => {
    const el = view.nodeDOM(pos);
    if (!(el instanceof HTMLElement)) return;
    const box = el.getBoundingClientRect();
    const css = getComputedStyle(el);
    const notes: string[] = [];
    node.descendants((n) => void (n.type.name === "object" && n.attrs.kind === "footnote" && notes.push(n.attrs.text)));
    const keep = node.type.name === "paragraph" && !!(node.attrs.layout?.keep_next ?? styles.get(node.attrs.style)?.para.keep_next);
    items.push({ node, pos, el, top: y(box.top), bottom: y(box.bottom), mt: parseFloat(css.marginTop) || 0, mb: parseFloat(css.marginBottom) || 0, notes, keep });
  });

  const gaps: Gap[] = [];
  const pages: Pages = { count: 1, notes: [[]] };
  let start = items[0] ? items[0].top - items[0].mt : 0;
  let first = 0;
  let limit = room;
  const note = (ids: string[]) => {
    for (const id of ids) {
      if (!pages.notes[pages.count - 1].length) limit -= 14;
      pages.notes[pages.count - 1].push(id);
      limit -= noteHeight(id);
    }
  };
  /** Starts a page. `used` is how far down the page the text got, `lost` what margins add. */
  const turn = (pos: number, kind: Gap["kind"], used: number, lost: number, next: number) => {
    let size = sheet - used - lost;
    let jump = 1;
    while (size < 0) {
      size += sheet;
      jump++;
    }
    for (let i = 0; i < jump; i++) pages.notes.push([]);
    pages.count += jump;
    gaps.push({ pos, kind, size, jump, page: pages.count });
    start = next;
    limit = room;
  };

  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    const prev = items[i - 1];
    const before = () => {
      turn(it.pos, "block", prev.bottom - start, prev.mb + it.mt, it.top);
      first = i;
    };
    if (prev && i > first && (it.node.attrs.page_break || endsPage(prev.node))) before();
    const height = it.notes.length ? it.notes.reduce((n, id) => n + noteHeight(id), 14) : 0;
    if (it.bottom - start > limit - height + 0.5) {
      if (it.node.type.name === "table") {
        const at = rows(view, it.node, it.pos);
        let placed = i === first;
        for (let r = 0; r < at.length; r++) {
          const box = at[r].el.getBoundingClientRect();
          if (y(box.bottom) - start <= limit + 0.5) continue;
          // The table moves as a whole if only its heading row would stay behind.
          if ((r === 0 || (r === 1 && it.node.child(0).attrs.header)) && !placed) {
            before();
            placed = true;
            r = -1;
          } else if (r > 0 && at[r].free && y(box.top) > start + 1) {
            turn(at[r].pos, "row", y(box.top) - start, 0, y(box.top));
            first = i;
          }
        }
        note(it.notes);
        continue;
      }
      const cut = it.node.type.name === "paragraph" ? split(view, it, start + limit - height, y) : null;
      if (cut) {
        note(it.notes);
        turn(cut.pos, "line", cut.y - start, 0, cut.y);
        first = i;
        // The rest may be longer than a page too.
        for (let more = split(view, it, start + limit, y, cut.pos); it.bottom - start > limit + 0.5 && more; more = split(view, it, start + limit, y, more.pos)) turn(more.pos, "line", more.y - start, 0, more.y);
        continue;
      }
      if (i > first) {
        // Headings move along with the text they belong to.
        let k = i;
        while (k - 1 > first && items[k - 1].keep) k--;
        const [a, b] = [items[k - 1], items[k]];
        turn(b.pos, "block", a.bottom - start, a.mb + b.mt, b.top);
        first = k;
        i = k - 1;
        continue;
      }
    }
    note(it.notes);
  }
  const last = items.at(-1);
  if (last) {
    const extra = Math.ceil((last.bottom - start - room) / sheet);
    for (let i = 0; i < extra; i++) pages.notes.push([]);
    pages.count += Math.max(0, extra);
  }
  return { gaps, pages };
}

const endsPage = (n: Node) => n.type.name === "paragraph" && n.lastChild?.type.name === "object" && n.lastChild.attrs.kind === "page_break";

function rows(view: EditorView, table: Node, at: number) {
  const out: { pos: number; el: HTMLElement; free: boolean }[] = [];
  let reach = 0;
  table.forEach((row, offset, i) => {
    const pos = at + 1 + offset;
    const el = view.nodeDOM(pos);
    // A row can't start a page while a cell from above still reaches into it.
    if (el instanceof HTMLElement) out.push({ pos, el, free: i >= reach });
    row.forEach((c) => {
      reach = Math.max(reach, i + c.attrs.rows);
    });
  });
  return out;
}

/** The last place where a paragraph can be cut so that everything before it stays above `limit`. */
function split(view: EditorView, it: { node: Node; pos: number; top: number; bottom: number; el: HTMLElement }, limit: number, y: (v: number) => number, after = 0): { pos: number; y: number } | null {
  const from = it.pos + 1;
  const to = from + it.node.content.size;
  const at = (pos: number) => {
    const c = view.coordsAtPos(pos, 1);
    return { top: y(c.top), bottom: y(c.bottom) };
  };
  // Every line's start, by jumping from line to line.
  const lines: { pos: number; top: number; bottom: number }[] = [];
  let pos = from;
  while (pos < to) {
    const here = at(pos);
    lines.push({ pos, ...here });
    let lo = pos + 1;
    let hi = to;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      const c = at(mid);
      if ((c.top + c.bottom) / 2 > here.bottom) hi = mid;
      else lo = mid + 1;
    }
    if (lo >= to) break;
    pos = lo;
  }
  const done = lines.findIndex((l) => l.pos >= after);
  let fit = 0;
  const css = getComputedStyle(it.el);
  const even = lines.length > 1 ? (it.bottom - it.top - parseFloat(css.paddingTop) - parseFloat(css.paddingBottom) - parseFloat(css.borderBottomWidth)) / lines.length : 0;
  const uniform = Math.abs(even - (parseFloat(css.lineHeight) || even)) < 0.6;
  const top = (n: number) => (uniform ? it.top + parseFloat(css.paddingTop) + even * n : (lines[n - 1].bottom + lines[n].top) / 2);
  while (fit + 1 < lines.length && top(fit + 1) <= limit + 0.5) fit++;
  if (lines.length - fit < 2) fit = lines.length - 2;
  if (fit < done + 2 || fit < 2) return null;
  return { pos: lines[fit].pos, y: top(fit) };
}

export function pagesPlugin(setup: () => Setup | null, tell: (p: Pages) => void) {
  return new Plugin({
    key: pagesKey,
    state: {
      init: () => ({ gaps: [] as Gap[], set: DecorationSet.empty }),
      apply(tr, old) {
        const now = tr.getMeta(pagesKey) as Gap[] | undefined;
        if (now) return { gaps: now, set: DecorationSet.create(tr.doc, now.map((g) => Decoration.widget(g.pos, () => draw(g), { side: -1, key: JSON.stringify(g), ignoreSelection: true }))) };
        return tr.docChanged ? { gaps: old.gaps, set: old.set.map(tr.mapping, tr.doc) } : old;
      },
    },
    props: { decorations: (s) => pagesKey.getState(s)?.set },
    view(view) {
      let frame = 0;
      let slow = 0;
      let known = "";
      const heights = new Map<string, number>();
      const ruler = document.createElement("div");
      ruler.className = "note ruler";
      const noteHeight = (width: number, notes: Record<string, string>) => (id: string) => {
        const text = notes[id] ?? "";
        const key = `${width} ${text}`;
        let h = heights.get(key);
        if (h === undefined) {
          ruler.style.width = `${width}px`;
          ruler.textContent = `00 ${text}`;
          h = ruler.offsetHeight;
          heights.set(key, h);
        }
        return h;
      };
      const run = () => {
        frame = 0;
        const s = setup();
        if (!s || view.isDestroyed || view.composing || !view.dom.offsetWidth) return;
        const began = performance.now();
        if (!ruler.isConnected) view.dom.parentElement?.append(ruler);
        const scroller = view.dom.closest<HTMLElement>("[data-scroll]");
        const top = scroller?.scrollTop ?? 0;
        // Spacers are hidden rather than removed while measuring, which leaves the text alone.
        view.dom.classList.add("measuring");
        const { gaps, pages } = layout(view, s, noteHeight(px(s.page.width - s.page.left - s.page.right), s.footnotes));
        view.dom.classList.remove("measuring");
        if (JSON.stringify(gaps) !== JSON.stringify(pagesKey.getState(view.state)?.gaps)) view.dispatch(view.state.tr.setMeta(pagesKey, gaps).setMeta("addToHistory", false));
        if (scroller && scroller.scrollTop !== top) scroller.scrollTop = top;
        const news = JSON.stringify(pages);
        if (news !== known) {
          known = news;
          tell(pages);
        }
        slow = performance.now() - began;
        askFonts();
      };
      // Short documents are laid out before the next frame is drawn. Very long ones wait for a
      // pause in typing.
      const later = () => {
        cancelAnimationFrame(frame);
        clearTimeout(timer);
        if (slow > 24) timer = window.setTimeout(run, 200);
        else frame = requestAnimationFrame(run);
      };
      let timer = 0;
      later();
      const stop = onFont(later);
      const loaded = (e: Event) => e.target instanceof HTMLImageElement && later();
      view.dom.addEventListener("load", loaded, true);
      view.dom.addEventListener("compositionend", later);
      view.dom.addEventListener("repaginate", later);
      view.dom.addEventListener("paginate", run);
      return {
        update(_, old) {
          if (old.doc !== view.state.doc) later();
        },
        destroy() {
          cancelAnimationFrame(frame);
          clearTimeout(timer);
          stop();
          ruler.remove();
        },
      };
    },
  });
}

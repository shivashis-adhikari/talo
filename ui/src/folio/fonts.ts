import type { DocStyle, Layout } from "../types.ts";

/** For each Office font: what to show it with when the computer doesn't have it, and how tall one
    line of it is. The stand-ins have the same letter widths, so lines break in the same places. */
const known: Record<string, [string, number]> = {
  calibri: ["Carlito", 1.2207],
  "calibri light": ["Carlito", 1.2207],
  aptos: ["Carlito", 1.2207],
  "aptos display": ["Carlito", 1.2207],
  carlito: ["Carlito", 1.2207],
  cambria: ["Caladea", 1.1724],
  caladea: ["Caladea", 1.1724],
  georgia: ["Tinos", 1.1362],
  "times new roman": ["Tinos", 1.1499],
  times: ["Tinos", 1.1499],
  arial: ["Arimo", 1.1499],
  helvetica: ["Arimo", 1.1499],
  verdana: ["Arimo", 1.2153],
  "courier new": ["Cousine", 1.1328],
  consolas: ["Cousine", 1.1709],
};
const serif = /serif|roman|garamond|georgia|cambria|palatino|book|century/i;
export const fontNames = ["Aptos", "Arial", "Calibri", "Cambria", "Consolas", "Courier New", "Georgia", "Helvetica", "Times New Roman", "Verdana"];
const clean = (name: string) => name.replace(/["\\;{}<>]/g, "");
export function fontStack(name: string): string {
  const stand = known[name.toLowerCase()]?.[0];
  return `"${clean(name)}"${stand ? `, "${stand}"` : ""}, ${serif.test(name) ? "serif" : "sans-serif"}`;
}
export const lineOf = (name: string) => known[name.toLowerCase()]?.[1] ?? 1.2;

const color = (c: string | null | undefined) => (c && /^[0-9a-f]{6}$/i.test(c) ? `#${c}` : null);

/** Paragraph spacing and indents as CSS. Office measures in points; the page is drawn in points too. */
export function layoutCss(l: Layout, font: string | null): string {
  const s: string[] = [];
  if (l.align) s.push(`text-align:${l.align === "justify" || l.align === "both" ? "justify" : l.align}`);
  if (l.left != null) s.push(`padding-left:${l.left}pt`);
  if (l.right != null) s.push(`padding-right:${l.right}pt`);
  if (l.first != null) s.push(`text-indent:${l.first}pt`);
  if (l.before != null) s.push(`margin-top:${l.before}pt`);
  if (l.after != null) s.push(`margin-bottom:${l.after}pt`);
  if (l.line_exact != null) s.push(`line-height:${l.line_exact}pt`);
  else if (l.line != null) s.push(`line-height:${(l.line * lineOf(font ?? "")).toFixed(4)}`);
  if (color(l.shade)) s.push(`background:${color(l.shade)}`);
  if (color(l.rule_below)) s.push(`border-bottom:0.75pt solid ${color(l.rule_below)}`);
  return s.join(";");
}

/** The document's own styles as a style sheet, limited to pages inside `scope`. */
export function styleSheet(styles: DocStyle[], scope: string): string {
  return styles
    .map((s) => {
      const at = `${scope} [data-style="${CSS.escape(s.id)}"]`;
      const rules = [`font-family:${fontStack(s.font)}`, `font-size:${s.size}pt`, `line-height:${lineOf(s.font)}`, s.bold && "font-weight:700", s.italic && "font-style:italic", s.underline && "text-decoration:underline", color(s.color) && `color:${color(s.color)}`, layoutCss(s.para, s.font)];
      const same = s.para.contextual ? `${at}:has(+ [data-style="${CSS.escape(s.id)}"]){margin-bottom:0}${at}+[data-style="${CSS.escape(s.id)}"]{margin-top:0}` : "";
      return `${at}{${rules.filter(Boolean).join(";")}}${same}`;
    })
    .join("\n");
}

const hearers = new Set<() => void>();
const asked = new WeakSet<FontFace>();
/** Asks each font to say when it has arrived. Not every web view announces that for all of them. */
export function askFonts() {
  for (const f of document.fonts) {
    if (f.status === "loaded" || asked.has(f)) continue;
    asked.add(f);
    void f.loaded.then(() => hearers.forEach((h) => h()), () => {});
  }
}
/** Text gets another size when its font arrives, so whatever measures text measures it again then. */
export function onFont(f: () => void): () => void {
  hearers.add(f);
  askFonts();
  return () => void hearers.delete(f);
}

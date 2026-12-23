export type Kind = "docx" | "xlsx" | "pptx";

export type FileInfo = {
  id: string;
  name: string;
  kind: Kind;
  path: string;
  folder: string;
  revision: number;
  created: number;
  updated: number;
  updated_by: string;
  opened: number;
  pinned: boolean;
  waiting: number;
  unsaved: boolean;
  problem: string | null;
  gone: boolean;
};
export type Template = { id: string; kind: Kind; name: string; group: string; about: string };
export type FileRef = { id: string; name: string; kind: Kind };
export type Settings = { name: string; folder: string; assistants: "suggest" | "edit"; assistants_open: boolean; welcomed: boolean; stored: number; library: string };

export type Change = { target: string; place: string; before: string; after: string };
export type SuggestionItem = { n: number; diff: Change[]; needs: number[]; state: "open" | "accepted" | "declined" | "stale"; note: string };
export type Suggestion = {
  id: string;
  file: string;
  file_name: string;
  kind: Kind;
  name: string;
  via: string | null;
  at: number;
  title: string;
  note: string;
  reason: string;
  state: "open" | "closed";
  items: SuggestionItem[];
};

export type LinkedNumber = {
  id: string;
  sheet: string;
  cell: string;
  as_shown: boolean;
  auto: boolean;
  target: string;
  text: string;
  place: string;
  state: "current" | "changed" | "cell_deleted" | "source_missing";
  next: string | null;
  suggestion: string | null;
  file: FileRef;
  source: FileRef | null;
};
export type TypedCopy = {
  id: string;
  target: string;
  place: string;
  start: number;
  length: number;
  text: string;
  around: string;
  cell: string;
  label: string;
  sure: boolean;
  value?: string;
  file: FileRef;
  source: FileRef | null;
};
export type Match = Omit<TypedCopy, "id" | "file" | "source"> & { value: string };
export type Numbers = { links: LinkedNumber[]; mentions: TypedCopy[] };

export type Comment = {
  id: string;
  parent: string | null;
  target: string;
  quote: string;
  name: string;
  via: string | null;
  body: string;
  at: number;
  edited: number | null;
  resolved: number | null;
};
export type Version = { number: number; at: number; name: string; via: string | null; summary: string; label: string | null; kept?: boolean };
export type Entry = { seq: number; at: number; name: string; via: string | null; action: string; file: string | null; detail: Record<string, unknown> };
export type Found = { file: string; name: string; kind: Kind; target: string; place: string; text: string };
export type Issue = { target: string; place: string; level: "error" | "advice"; message: string };

// ------------------------------------------------------------------------------------ documents

export type Marks = {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  color?: string;
  highlight?: string;
  size?: number;
  font?: string;
  script?: string;
  link?: string;
};
export type Inline =
  | ({ type: "text"; text: string; tracked?: { kind: string; author: string } } & Marks)
  | { type: "object"; id: string; kind: string; text?: string; src?: string; width?: number; height?: number; alt?: string }
  | ({ type: "figure"; id: string; text: string } & Marks);
export type Paragraph = {
  style?: string;
  align?: string;
  list?: { num: string; level: number };
  indent?: number;
  line?: number;
  page_break?: boolean;
  inlines?: Inline[];
};
export type Layout = {
  align?: string;
  left?: number;
  right?: number;
  first?: number;
  before?: number;
  after?: number;
  line?: number;
  line_exact?: number;
  shade?: string;
  rule_below?: string;
  contextual?: boolean;
  keep_next?: boolean;
};
export type ParagraphBlock = Paragraph & { type: "paragraph"; id: string; hash: string; layout: Layout; locked?: string; tracked?: boolean };
export type TableCell = { span: number; rows: number; fill?: string; color?: string; bold?: boolean; valign?: string; blocks: Block[] };
export type TableBlock = { type: "table"; id: string; hash: string; columns: number[]; borders: string | null; rows: { header: boolean; cells: TableCell[] }[] };
export type Block = ParagraphBlock | TableBlock | { type: "other"; id: string; label: string };
export type DocStyle = {
  id: string;
  name: string;
  listed: boolean;
  next: string;
  outline: number | null;
  font: string;
  size: number;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  color: string | null;
  para: Layout;
};
export type Page = {
  width: number;
  height: number;
  top: number;
  right: number;
  bottom: number;
  left: number;
  header: string;
  footer: string;
  page_numbers: boolean;
  header_editable: boolean;
};
export type ListLevel = { format: string; text: string; start: number; left: number; hanging: number };
export type DocView = { page: Page; styles: DocStyle[]; lists: Record<string, ListLevel[]>; blocks: Block[]; footnotes: Record<string, string>; contents?: string };

// --------------------------------------------------------------------------------- spreadsheets

/** Row, column, look, kind, shown text, and what the formula bar holds when that differs. */
export type Cell = [number, number, number, "n" | "s" | "b" | "e", string, string?];
export type Anchor = { from: [number, number, number, number]; to: [number, number, number, number] | null; size: [number, number] | null };
export type Series = { kind: string; name: string; color: string | null; values: (number | null)[] };
export type Chart = { kind: string; stacked: boolean; percent: boolean; title: string; legend: boolean; labels: string[]; series: Series[] };
export type SheetView = {
  name: string;
  cells: Cell[];
  widths: [number, number, number][];
  heights: [number, number][];
  default_width: number;
  default_height: number;
  merges: string[];
  freeze: [number, number];
  gridlines: boolean;
  charts: { id: string; anchor: Anchor; chart: Chart }[];
  images: { src: string; anchor: Anchor }[];
  lists: ListRule[];
  filter: { range: string; columns: [number, string[] | null][] } | null;
  rules: ColorRule[];
  paints: [number, number, Paint][];
  unsolved: string[];
};
export type ListRule = { ranges: string[]; options: string[]; from?: string; strict: boolean };
export type Paint = { fill?: string; color?: string; bold?: boolean; italic?: boolean; underline?: boolean; strike?: boolean; bar?: [number, string]; icon?: [string, number, number] };
export type ColorRule = { id: string; ranges: string[]; when: string | null; values: string[]; colors?: string[]; look: Paint };
export type Look = {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  color?: string;
  fill?: string;
  font: string;
  size: number;
  align?: string;
  valign?: string;
  wrap?: boolean;
  indent?: number;
  format: string;
  borders?: [Edge, Edge, Edge, Edge];
};
export type Edge = [number, string] | null;
export type Tab = { name: string; hidden: boolean; color: string | null };
export type BookView = { tabs: Tab[]; looks: Look[]; sheet: { index: number; view: SheetView } };

// -------------------------------------------------------------------------------- presentations

export type Fill = { color?: string; alpha?: number; gradient?: [number, [number, string, number][]]; image?: string };
export type SlideRun = {
  text: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  size?: number;
  color?: string;
  font?: string;
  link?: string;
  figure?: string;
};
export type SlideParagraph = {
  align: string;
  level: number;
  bullet?: string;
  numbered?: boolean;
  bullet_color?: string;
  margin: number;
  indent: number;
  line: number;
  before: number;
  after: number;
  size: number;
  /** How text typed into an empty paragraph will look. */
  look?: SlideRun;
  runs: SlideRun[];
};
export type TextBody = { anchor: string; inset: [number, number, number, number]; wrap: boolean; scale: number; tight: number; fit?: "shrink" | "grow"; paragraphs: SlideParagraph[] };
export type SlideTable = { columns: number[]; rows: { height: number; cells: { text: TextBody; fill: Fill; line: string; span: number; rows: number; covered?: boolean }[] }[] };
export type Shape = {
  id: string;
  hash: string;
  name: string;
  kind: "shape" | "picture" | "table" | "chart" | "line" | "other";
  geometry: string;
  adjust?: number[];
  path?: [number, number, string];
  x: number;
  y: number;
  w: number;
  h: number;
  rotation: number;
  flip_h?: boolean;
  flip_v?: boolean;
  fill: Fill;
  line?: { color: string; width: number; dash: boolean; head: boolean; tail: boolean };
  placeholder?: string;
  prompt?: string;
  fixed?: boolean;
  text?: TextBody;
  image?: string;
  crop?: [number, number, number, number];
  alt: string;
  table?: SlideTable;
  chart?: Chart;
};
export type Slide = { id: string; title: string; hidden: boolean; layout: string; background: Fill; shapes: Shape[]; notes: string; transition?: Transition; steps: Step[]; steps_fixed: boolean };
export type Side = "left" | "right" | "top" | "bottom";
/** How a slide arrives. `after` is when the show moves on by itself. */
export type Transition = { effect: "none" | "fade" | "push" | "wipe" | "cover" | "other"; from?: Side; seconds: number; after?: number; click: boolean };
/** One thing that comes or goes on a slide. */
export type Step = { shape: string; paragraph?: number; effect: "appear" | "fade" | "fly" | "wipe" | "zoom"; out?: boolean; start: "click" | "with" | "after"; seconds: number; delay: number; from?: Side };
export type DeckView = { width: number; height: number; slides: Slide[]; layouts: { id: string; name: string }[]; colors: string[]; fonts: string[] };

// ---------------------------------------------------------------------------------------- edits

/** An edit, exactly as `crates/engine/src/ops.rs` defines it. */
export type Op = { op: string } & Record<string, unknown>;
export type Opened<V> = { file: FileInfo; revision: number; undo: boolean; redo: boolean; view: V; trouble: string | null };
export type Saved = {
  outcome: "saved";
  revision: number;
  changes: Change[];
  undo: boolean;
  redo: boolean;
  blocks?: Record<string, Block | null>;
  page?: Page;
  lists?: Record<string, ListLevel[]>;
  sheet?: { index: number; view: SheetView; removed?: [number, number][]; partial?: boolean };
  tabs?: Tab[];
  looks?: Look[];
  view?: DeckView | DocView;
};
export type Suggested = { outcome: "suggested"; change: string; changes: Change[] };

import { useEffect, useRef, useState, type ReactNode } from "react";
import { ask, useAsk } from "../api";
import { fontNames, fontStack } from "../folio/fonts";
import type { BookView, FileInfo, Numbers, Opened } from "../types";
import { Button, Dialog, Drop, Field, Icon, Items, Pick, say, Tool, useClose, useTask, Waiting, Wrong, type IconName } from "../ui/kit";
import { count } from "../words";

/** Runs a toolbar action without taking the cursor out of the text. */
export const keepFocus = { onMouseDown: (e: React.MouseEvent) => e.preventDefault() };

const shades = [
  ["FFFFFF", "D9DEE5", "A3ACB8", "616C7B", "2E3846", "000000"],
  ["FBE3E1", "F5B7B1", "E5604E", "C0281C", "8E1B12", "5B100A"],
  ["FDEBD2", "F9CB8F", "F0953A", "C96A10", "8F4A08", "5B2F05"],
  ["FCF3C5", "F7E07A", "E9C024", "B5860C", "7D5C05", "4D3802"],
  ["DDF2E6", "A5DDBE", "3FB27F", "0F7A57", "0A5A40", "063B2A"],
  ["DCE8FC", "A9C6F7", "4C86EA", "1F5FAE", "174682", "0E2C54"],
  ["ECE1F7", "CDB2EA", "9A6BD0", "7C4FB0", "573480", "372052"],
];
export function Swatches({ value, onPick, none, extra = [] }: { value?: string | null; onPick: (hex: string | null) => void; none: string; extra?: string[] }) {
  const close = useClose();
  const pick = (h: string | null) => {
    onPick(h);
    close();
  };
  const own = [...new Set(extra)].slice(0, 10);
  return (
    <div className="swatches">
      <Button look="quiet" icon="clearFormat" onClick={() => pick(null)}>
        {none}
      </Button>
      {own.length > 0 && (
        <>
          <span className="label">In this file</span>
          <div className="row tight">{own.map((h) => <Swatch key={h} h={h} on={h === value} pick={pick} />)}</div>
        </>
      )}
      <div className="ramp">{shades.map((column) => <div key={column[0]}>{column.map((h) => <Swatch key={h} h={h} on={h === value} pick={pick} />)}</div>)}</div>
      <label className="own">
        <input type="color" defaultValue={`#${value ?? "1F5FAE"}`} onChange={(e) => onPick(e.target.value.slice(1).toUpperCase())} />
        Another colour
      </label>
    </div>
  );
}
const Swatch = ({ h, on, pick }: { h: string; on: boolean; pick: (h: string) => void }) => <button type="button" className="swatch" aria-label={`#${h}`} aria-pressed={on} style={{ background: `#${h}` }} onClick={() => pick(h)} />;

/** A tool with the current colour under its icon and a palette behind it. */
export function ColorTool({ icon, label, value, onPick, none, extra, off }: { icon: IconName; label: string; value?: string | null; onPick: (hex: string | null) => void; none: string; extra?: string[]; off?: boolean }) {
  return (
    <Drop panel="flyout" trigger={(open) => <Tool icon={icon} label={label} disabled={off} aria-expanded={open} aria-haspopup="true" className="ink" style={{ "--now": value ? `#${value}` : "transparent" } as React.CSSProperties} {...keepFocus} />}>
      <Swatches value={value} onPick={onPick} none={none} extra={extra} />
    </Drop>
  );
}

/** A narrow menu button that shows the current choice, such as a style or a font. */
export function Choice({ label, value, width, off, children }: { label: string; value: ReactNode; width: number; off?: boolean; children: ReactNode }) {
  return (
    <Drop trigger={(open) => <button type="button" className="choice" disabled={off} style={{ width }} aria-label={label} aria-haspopup="menu" aria-expanded={open} data-tip={label} {...keepFocus}><span>{value}</span><Icon name="down" size={14} /></button>}>
      {children}
    </Drop>
  );
}

export function FontPick({ value, onPick, more = [], off }: { value: string; onPick: (f: string) => void; more?: string[]; /** Nothing to change is selected. */ off?: boolean }) {
  const names = [...new Set([...more, ...fontNames, value].filter(Boolean))].sort((a, b) => a.localeCompare(b));
  return (
    <Choice label="Font" value={value || (off ? "" : "Mixed")} width={136} off={off}>
      <FontList names={names} value={value} onPick={onPick} />
    </Choice>
  );
}
function FontList({ names, value, onPick }: { names: string[]; value: string; onPick: (f: string) => void }) {
  const close = useClose();
  return names.map((n) => (
    <button
      key={n}
      type="button"
      role="menuitemradio"
      aria-checked={n === value}
      onClick={() => {
        onPick(n);
        close();
      }}
    >
      <span className="lead">{n === value && <Icon name="check" />}</span>
      <span className="what" style={{ fontFamily: fontStack(n), fontSize: 16 }}>
        {n}
      </span>
    </button>
  ));
}

const sizes = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 44, 54, 72];
export function SizePick({ value, onPick, off }: { value: number; onPick: (n: number) => void; off?: boolean }) {
  const shown = off ? "" : String(value);
  const [text, setText] = useState(shown);
  useEffect(() => setText(shown), [shown]);
  const done = () => {
    const n = Math.round(parseFloat(text.replace(",", ".")) * 2) / 2;
    if (n >= 1 && n <= 400 && n !== value) onPick(n);
    else setText(String(value));
  };
  return (
    <span className="size-pick">
      <input
        aria-label="Font size"
        disabled={off}
        data-tip="Font size"
        inputMode="decimal"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onFocus={(e) => e.target.select()}
        onBlur={done}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            onPick(Math.max(1, value + (e.key === "ArrowUp" ? 1 : -1)));
          }
        }}
      />
      <Drop align="end" trigger={(open) => <button type="button" aria-label="Font sizes" aria-expanded={open} {...keepFocus}><Icon name="down" size={14} /></button>}>
        <Items items={sizes.map((s) => ({ label: String(s), on: s === value, run: () => onPick(s) }))} />
      </Drop>
    </span>
  );
}

/** Drag or move across the squares to choose how large a new table is. */
export function TableSize({ onPick }: { onPick: (rows: number, columns: number) => void }) {
  const [at, setAt] = useState<[number, number]>([3, 3]);
  const close = useClose();
  const done = (r: number, c: number) => {
    onPick(r, c);
    close();
  };
  return (
    <div
      className="table-size"
      tabIndex={0}
      role="group"
      aria-label={`New table with ${at[0]} rows and ${at[1]} columns. Use the arrow keys to change it.`}
      onKeyDown={(e) => {
        const by = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[e.key];
        if (by) setAt(([r, c]) => [Math.min(10, Math.max(1, r + by[0])), Math.min(8, Math.max(1, c + by[1]))]);
        if (e.key === "Enter") done(...at);
        if (by || e.key === "Enter") e.preventDefault();
      }}
    >
      <div className="squares">
        {Array.from({ length: 80 }, (_, i) => {
          const [r, c] = [Math.floor(i / 8) + 1, (i % 8) + 1];
          return <i key={i} data-on={r <= at[0] && c <= at[1] ? "" : undefined} onPointerEnter={() => setAt([r, c])} onClick={() => done(r, c)} />;
        })}
      </div>
      <span className="hint">
        {at[1]} × {at[0]}
      </span>
    </div>
  );
}

const zooms = [50, 75, 90, 100, 110, 125, 150, 200];
export function useZoom(app: string, first = 100): [number, (z: number) => void] {
  const [z, set] = useState(() => Number(localStorage.getItem(`zoom ${app}`)) || first);
  return [
    z,
    (n) => {
      const v = Math.round(Math.min(400, Math.max(25, n)));
      localStorage.setItem(`zoom ${app}`, String(v));
      set(v);
    },
  ];
}
export function Zoom({ value, onPick, fit }: { value: number; onPick: (z: number) => void; fit?: () => void }) {
  return (
    <span className="zoom">
      <button type="button" aria-label="Zoom out" data-tip="Zoom out" onClick={() => onPick(value - 10)}>
        −
      </button>
      <Drop align="end" trigger={(open) => <button type="button" aria-label="Zoom" aria-expanded={open}>{value}%</button>}>
        <Items items={[...(fit ? [{ label: "Fit to window", run: fit }, "line" as const] : []), ...zooms.map((z) => ({ label: `${z}%`, on: z === value, run: () => onPick(z) }))]} />
      </Drop>
      <button type="button" aria-label="Zoom in" data-tip="Zoom in" onClick={() => onPick(value + 10)}>
        +
      </button>
    </span>
  );
}

type Finder = { search: (q: string, exact: boolean) => number; show: (i: number) => void; replace?: (i: number, by: string) => void; replaceAll?: (by: string) => number; close: () => void };
export function FindBar({ on, version }: { on: Finder; version: unknown }) {
  const [q, setQ] = useState("");
  const [by, setBy] = useState("");
  const [exact, setExact] = useState(false);
  const [n, setN] = useState(0);
  const [at, setAt] = useState(0);
  const field = useRef<HTMLInputElement>(null);
  const live = useRef(on);
  live.current = on;
  useEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);
  const last = useRef("");
  useEffect(() => {
    const found = live.current.search(q, exact);
    setN(found);
    setAt((i) => Math.min(i, Math.max(0, found - 1)));
    // Typing goes to the first match straight away. An edit elsewhere in the file doesn't.
    if (found && last.current !== `${exact} ${q}`) live.current.show(0);
    last.current = `${exact} ${q}`;
  }, [q, exact, version]);
  useEffect(() => () => void live.current.search("", false), []);
  const step = (d: number) => {
    if (!n) return;
    const i = (at + d + n) % n;
    setAt(i);
    live.current.show(i);
  };
  return (
    <div
      className="find"
      role="search"
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") on.close();
      }}
    >
      <input
        ref={field}
        value={q}
        placeholder="Find"
        aria-label="Find"
        onChange={(e) => {
          setQ(e.target.value);
          setAt(0);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") step(e.shiftKey ? -1 : 1);
        }}
      />
      <span className="hint" role="status">
        {q ? (n ? `${at + 1} of ${n}` : "Not found") : ""}
      </span>
      <Tool icon="up" label="Previous" disabled={!n} onClick={() => step(-1)} />
      <Tool icon="down" label="Next" disabled={!n} onClick={() => step(1)} />
      <Tool icon="textSize" label="Match capitals" on={exact} onClick={() => setExact(!exact)} />
      {on.replace && (
        <>
          <input value={by} placeholder="Replace with" aria-label="Replace with" onChange={(e) => setBy(e.target.value)} />
          <Button disabled={!n} onClick={() => on.replace?.(at, by)}>
            Replace
          </Button>
          <Button disabled={!n} onClick={() => say(`${count(on.replaceAll?.(by) ?? 0, "replacement")} made.`)}>
            Replace all
          </Button>
        </>
      )}
      <Tool icon="close" label="Close" onClick={on.close} />
    </div>
  );
}

export const base64 = (f: Blob) =>
  new Promise<string>((done, fail) => {
    const r = new FileReader();
    r.onload = () => done(String(r.result).split(",")[1] ?? "");
    r.onerror = () => fail(new Error("That picture couldn’t be read."));
    r.readAsDataURL(f);
  });

/** Office files take PNG, JPEG and GIF. Anything else the system can show is turned into a PNG. */
async function officePicture(f: File): Promise<Blob> {
  if (/^image\/(png|jpeg|gif)$/.test(f.type)) return f;
  const url = URL.createObjectURL(f);
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    const c = document.createElement("canvas");
    c.width = img.naturalWidth || 1200;
    c.height = img.naturalHeight || 800;
    c.getContext("2d")?.drawImage(img, 0, 0, c.width, c.height);
    return await new Promise((done, fail) => c.toBlob((b) => (b ? done(b) : fail(new Error("That picture couldn’t be read.")))));
  } catch {
    throw new Error("That file isn’t a picture TALO can use. Try a PNG or JPEG.");
  } finally {
    URL.revokeObjectURL(url);
  }
}

export type Picture = { data: string; alt: string; width: number; height: number };
export function PictureDialog({ first, onInsert, onClose }: { first?: File; onInsert: (p: Picture) => Promise<unknown>; onClose: () => void }) {
  const [file, setFile] = useState<File | undefined>(first);
  const [url, setUrl] = useState("");
  const [alt, setAlt] = useState("");
  const size = useRef<[number, number]>([0, 0]);
  const input = useRef<HTMLInputElement>(null);
  const { busy, error, run, setError } = useTask();
  useEffect(() => {
    if (!file) return;
    const u = URL.createObjectURL(file);
    setUrl(u);
    setError(null);
    return () => URL.revokeObjectURL(u);
  }, [file, setError]);
  const insert = async () => {
    if (!file) return;
    const ok = await run(async () => {
      if (file.size > 25_000_000) throw new Error("That picture is larger than 25 MB. Make it smaller first.");
      await onInsert({ data: await base64(await officePicture(file)), alt: alt.trim(), width: size.current[0], height: size.current[1] });
    });
    if (ok) onClose();
  };
  return (
    <Dialog title="Insert picture" onClose={onClose}>
      <div className="body">
        <button type="button" className="picture-drop" onClick={() => input.current?.click()} onDragOver={(e) => e.preventDefault()} onDrop={(e) => (e.preventDefault(), setFile(e.dataTransfer.files[0]))}>
          {url ? <img src={url} alt="" onLoad={(e) => (size.current = [e.currentTarget.naturalWidth, e.currentTarget.naturalHeight])} onError={() => setError("That file isn’t a picture TALO can use. Try a PNG or JPEG.")} /> : <span><Icon name="image" size={28} />Choose a picture, or drop one here</span>}
        </button>
        <input ref={input} type="file" accept="image/*" hidden onChange={(e) => e.target.files?.[0] && setFile(e.target.files[0])} />
        <Field label="Description" value={alt} maxLength={400} placeholder="What the picture shows" hint="Read aloud to people who can’t see the picture." onChange={(e) => setAlt(e.target.value)} />
        <Wrong>{error}</Wrong>
      </div>
      <footer>
        <Button onClick={onClose}>Cancel</Button>
        <Button look="primary" busy={busy} disabled={!file || !!error} onClick={() => void insert()}>
          Insert
        </Button>
      </footer>
    </Dialog>
  );
}

export const colName = (n: number): string => (n > 26 ? colName(Math.floor((n - 1) / 26)) : "") + String.fromCharCode(65 + ((n - 1) % 26));

/** Picks a cell of a spreadsheet to show as a number somewhere else. */
export function NumberDialog({ file, onInsert, onClose }: { file: FileInfo; onInsert: (id: string, text: string) => Promise<unknown>; onClose: () => void }) {
  const files = useAsk<FileInfo[]>("files");
  const linked = useAsk<Numbers>("numbers", { file: file.id });
  const sheets = files.data?.filter((f) => f.kind === "xlsx" && !f.gone) ?? [];
  const [source, setSource] = useState("");
  const [tab, setTab] = useState(0);
  const [cell, setCell] = useState<{ name: string; text: string } | null>(null);
  const [auto, setAuto] = useState(false);
  // Most likely the next number comes from the same spreadsheet as the others.
  const usual = linked.data?.links.find((l) => l.source && l.file.id === file.id)?.source?.id;
  const from = source || (linked.data || linked.error ? usual || sheets[0]?.id : undefined);
  const book = useAsk<Opened<BookView>>("open", from ? { id: from, sheet: tab } : null);
  const { busy, error, run } = useTask();
  const view = book.data?.view;
  const sheet = view?.sheet.view;
  const rows = Math.min(200, Math.max(12, ...(sheet?.cells.map((c) => c[0]) ?? [])));
  const columns = Math.min(40, Math.max(6, ...(sheet?.cells.map((c) => c[1]) ?? [])));
  const at = new Map(sheet?.cells.map((c) => [`${c[0]} ${c[1]}`, c]));
  const insert = async () => {
    if (!cell || !from || !sheet) return;
    const ok = await run(async () => {
      const made = await ask<{ id: string; text: string }>("new_link", { id: file.id, source: from, cell: `${sheet.name}!${cell.name}`, as_shown: true, auto, text: cell.text });
      await onInsert(made.id, made.text);
    });
    if (ok) onClose();
  };
  return (
    <Dialog title="Insert a linked number" wide onClose={onClose}>
      <div className="body">
        {files.data && !sheets.length ? (
          <p>There is no spreadsheet in TALO yet. Open the one your numbers come from, then try again.</p>
        ) : (
          <>
            <div className="row">
              <Pick
                label="Spreadsheet"
                value={from ?? ""}
                options={sheets.map((s) => [s.id, s.name])}
                onChange={(v) => {
                  setSource(v);
                  setTab(0);
                  setCell(null);
                }}
              />
              {view && view.tabs.filter((t) => !t.hidden).length > 1 && (
                <Pick
                  label="Sheet"
                  value={String(view.sheet.index)}
                  options={view.tabs.flatMap((t, i): [string, string][] => (t.hidden ? [] : [[String(i), t.name]]))}
                  onChange={(v) => {
                    setTab(Number(v));
                    setCell(null);
                  }}
                />
              )}
            </div>
            <div className="mini-sheet" tabIndex={-1}>
              {sheet ? (
                <table>
                  <thead>
                    <tr>
                      <td />
                      {Array.from({ length: columns }, (_, c) => (
                        <th key={c}>{colName(c + 1)}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {Array.from({ length: rows }, (_, r) => (
                      <tr key={r}>
                        <th>{r + 1}</th>
                        {Array.from({ length: columns }, (_, c) => {
                          const v = at.get(`${r + 1} ${c + 1}`);
                          const name = `${colName(c + 1)}${r + 1}`;
                          const ok = !!v?.[4] && v[3] !== "e";
                          return (
                            <td key={c} className={v?.[3] === "n" ? "n" : undefined}>
                              {ok ? (
                                <button type="button" aria-pressed={cell?.name === name} onClick={() => setCell({ name, text: v[4] })}>
                                  {v[4]}
                                </button>
                              ) : (
                                v?.[4]
                              )}
                            </td>
                          );
                        })}
                      </tr>
                    ))}
                  </tbody>
                </table>
              ) : (
                <Waiting />
              )}
            </div>
            <Check checked={auto} onChange={setAuto} />
          </>
        )}
        <Wrong>{error ?? book.error ?? files.error}</Wrong>
      </div>
      <footer>
        <span className="start">{cell && sheet ? <>Shows <b>{cell.text}</b> from {sheet.name}, {cell.name}</> : sheets.length > 0 ? "Click the cell to link to" : ""}</span>
        <Button onClick={onClose}>Cancel</Button>
        <Button look="primary" busy={busy} disabled={!cell} onClick={() => void insert()}>
          Insert
        </Button>
      </footer>
    </Dialog>
  );
}
const Check = ({ checked, onChange }: { checked: boolean; onChange: (on: boolean) => void }) => (
  <label className="check">
    <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} />
    <span>
      Update without asking
      <small>Leave this off to see each new number before it goes in.</small>
    </span>
  </label>
);

export function LinkDialog({ first, onSave, onClose }: { first: string; onSave: (url: string | null) => void; onClose: () => void }) {
  const [url, setUrl] = useState(first);
  const [error, setError] = useState<string | null>(null);
  const save = () => {
    let u = url.trim();
    if (/^[^\s@/]+@[^\s@/]+\.[^\s@/]+$/.test(u)) u = `mailto:${u}`;
    else if (u && !/^[a-z]+:/i.test(u)) u = `https://${u}`;
    if (!/^(https?:\/\/[^\s.]+\.\S+|mailto:\S+@\S+)$/i.test(u)) return setError("Enter a web address or an email address.");
    onSave(u);
    onClose();
  };
  return (
    <Dialog title={first ? "Edit link" : "Insert link"} onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <div className="body">
          <Field label="Address" value={url} placeholder="example.org" error={error} onChange={(e) => (setUrl(e.target.value), setError(null))} />
        </div>
        <footer>
          {first && (
            <Button
              className="start"
              icon="unlink"
              onClick={() => {
                onSave(null);
                onClose();
              }}
            >
              Remove link
            </Button>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit">
            Save
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}
